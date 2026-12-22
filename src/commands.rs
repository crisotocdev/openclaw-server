use crate::api::{CommandCatalog, SystemStatus};
use crate::confirmation::{Attempt, Rejection};
use crate::error::{self, Failure, Outcome};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::auth::Rol;
use crate::{powershell, tools};

use serde::Serialize;
use sysinfo::System;

fn format_uptime(started_at: Instant) -> String {
    let total_seconds = started_at.elapsed().as_secs();

    let days = total_seconds / 86_400;
    let hours = (total_seconds % 86_400) / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;

    let mut result = String::new();

    if days > 0 {
        result.push_str(&format!("{days}d "));
    }

    result.push_str(&format!("{hours:02}:{minutes:02}:{seconds:02}"));

    result
}

fn serialize_response<T: Serialize>(value: &T) -> Outcome {
    match serde_json::to_string(value) {
        Ok(json) => Ok(json),
        Err(error) => Err(Failure::Serialization(error.to_string())),
    }
}

fn status_response(started_at: Instant) -> Outcome {
    static METRICS: OnceLock<Mutex<(System, Instant)>> = OnceLock::new();
    let metrics = METRICS.get_or_init(|| {
        let mut system = System::new();
        // La primera muestra de CPU necesita dos lecturas separadas.
        system.refresh_cpu_usage();
        thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        system.refresh_cpu_usage();
        system.refresh_memory();
        Mutex::new((system, Instant::now()))
    });

    let mut guard = metrics.lock().unwrap_or_else(|err| err.into_inner());
    let (system, updated) = &mut *guard;
    if updated.elapsed() >= Duration::from_secs(1) {
        system.refresh_cpu_usage();
        system.refresh_memory();
        *updated = Instant::now();
    }
    let cpus = system.cpus();
    let cpu_usage = cpus.iter().map(|cpu| cpu.cpu_usage()).sum::<f32>() / cpus.len().max(1) as f32;
    let ram_used = system.used_memory() as f64 / 1024.0 / 1024.0;
    let ram_total = system.total_memory() as f64 / 1024.0 / 1024.0;
    drop(guard);

    let response = SystemStatus {
        status: "online".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime: format_uptime(started_at),
        os: std::env::consts::OS.to_string(),
        pid: std::process::id(),
        cpu: cpu_usage,

        /*
         * Convertimos bytes a MiB.
         * El frontend divide posteriormente entre 1024 para mostrar GiB.
         */
        ram_used,
        ram_total,
    };

    serialize_response(&response)
}

fn help_response(tools: impl Iterator<Item = &'static tools::Tool>) -> Outcome {
    let mut catalog = CommandCatalog {
        user: Vec::new(),
        admin: Vec::new(),
    };
    for tool in tools {
        match tool.min_role {
            Rol::User => catalog.user.push(tool.name),
            Rol::Admin => catalog.admin.push(tool.name),
        }
    }
    serialize_response(&catalog)
}

pub fn handle_message(role: Rol, message: &str, started_at: Instant) -> (bool, String) {
    error::legacy(execute_command(role, message, started_at, None))
}
pub(crate) fn execute_command(
    role: Rol,
    message: &str,
    started_at: Instant,
    attempt: Option<Attempt<'_>>,
) -> Outcome {
    dispatch(role, message, started_at, attempt, powershell::run)
}

fn dispatch(
    role: Rol,
    message: &str,
    started_at: Instant,
    attempt: Option<Attempt<'_>>,
    execute: impl Fn(&str) -> Outcome,
) -> Outcome {
    let original = message;
    let message = original.trim();

    if message.is_empty() {
        return Err(Failure::InvalidArgument("MENSAJE_VACIO"));
    }

    /*
     * Separamos el nombre del comando y el resto del mensaje.
     *
     * Ejemplo:
     * "PS Get-Process chrome"
     *
     * comando   = "PS"
     * argumento = "Get-Process chrome"
     */
    let command_end = message.find(char::is_whitespace).unwrap_or(message.len());

    let command = message[..command_end].to_ascii_uppercase();
    let argument = message[command_end..].trim();

    if command.is_empty() {
        return Err(Failure::InvalidArgument("FORMATO_INVALIDO"));
    }

    let Some(tool) = tools::find(&command) else {
        return Err(Failure::UnknownCommand);
    };
    if !tool.allows(role) {
        return Err(Failure::Forbidden);
    }

    if tool.requires_confirmation {
        attempt
            .ok_or(Failure::Confirmation(Rejection::Invalid))?
            .check(role, original)
            .map_err(Failure::Confirmation)?;
    } else if attempt.is_some_and(|request| request.id.is_some()) {
        // Do not execute a different operation with a supplied challenge.
        return Err(Failure::Confirmation(Rejection::Invalid));
    }

    run_tool(
        role,
        tool,
        started_at,
        Invocation::Client(argument, &execute),
    )
}

enum Invocation<'a> {
    Client(&'a str, &'a dyn Fn(&str) -> Outcome),
    Agent,
}

impl Invocation<'_> {
    fn query(self, action: &str, native: impl FnOnce() -> Outcome) -> Outcome {
        match self {
            Self::Client(_, execute) => execute(action),
            Self::Agent => native(),
        }
    }
}

/// This entry point takes a registry entry, never model-supplied command text.
pub(crate) fn execute_agent_tool(
    role: Rol,
    tool: &'static tools::Tool,
    started_at: Instant,
) -> Outcome {
    let allowed = tools::agent_tools(role)
        .find(|allowed| allowed.id == tool.id)
        .ok_or(Failure::Forbidden)?;
    run_tool(role, allowed, started_at, Invocation::Agent)
}

fn application(path: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(path);
    for key in [
        "MERIBOT_ADMIN_TOKEN",
        "MERIBOT_USER_TOKEN",
        "MERIBOT_ADMIN_PASS",
        "MERIBOT_USER_PASS",
    ] {
        command.env_remove(key);
    }
    command
}

fn run_tool(
    role: Rol,
    tool: &tools::Tool,
    started_at: Instant,
    invocation: Invocation<'_>,
) -> Outcome {
    match tool.name {
        // =========================
        // USER + ADMIN
        // =========================
        "PING" => Ok("PONG".to_string()),

        "TIME" => invocation.query("GET_TIME", || Ok(chrono::Local::now().to_rfc3339())),

        "PROCESOS" => invocation.query("LIST_PROCESSES", || {
            let mut system = System::new();
            system.refresh_processes_specifics(sysinfo::ProcessRefreshKind::new());
            let names: Vec<_> = system
                .processes()
                .values()
                .take(10)
                .map(|p| p.name())
                .collect();
            serialize_response(&names)
        }),

        "WHOAMI" => invocation.query("WHOAMI", || {
            std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" })
                .map_err(|_| Failure::InternalError)
        }),

        "SYSINFO" => invocation.query("SYSINFO", || {
            serialize_response(&serde_json::json!({
                "os": System::long_os_version(),
                "kernel": System::kernel_version(),
                "architecture": std::env::consts::ARCH,
            }))
        }),

        "VERSION" => Ok(format!("MERIBOT_VERSION {}", env!("CARGO_PKG_VERSION"))),

        "STATUS" => status_response(started_at),

        "HELP" => match invocation {
            Invocation::Client(..) => help_response(tools::available_to(role)),
            Invocation::Agent => help_response(tools::agent_tools(role)),
        },

        // =========================
        // ADMIN ONLY
        // =========================
        "NOTA" => match application("notepad.exe").spawn() {
            Ok(_) => Ok("NOTEPAD_ABIERTO".to_string()),
            Err(error) => Err(Failure::ExecutionFailed(format!("ERROR_NOTEPAD: {error}"))),
        },

        "VSCODE" => {
            /*
             * Primero intentamos ejecutar el comando `code`
             * disponible en el PATH.
             */
            if matches!(invocation, Invocation::Client(..))
                && application("cmd").args(["/C", "code"]).spawn().is_ok()
            {
                return Ok("VSCODE_ABIERTO".to_string());
            }

            /*
             * Instalación global de VS Code.
             */
            let program_files_path = r"C:\Program Files\Microsoft VS Code\Code.exe";

            if application(program_files_path).spawn().is_ok() {
                return Ok("VSCODE_ABIERTO".to_string());
            }

            /*
             * Instalación de VS Code solo para el usuario.
             */
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let user_path = std::path::Path::new(&local_app_data)
                    .join("Programs")
                    .join("Microsoft VS Code")
                    .join("Code.exe");

                if application(user_path).spawn().is_ok() {
                    return Ok("VSCODE_ABIERTO".to_string());
                }
            }

            Err(Failure::ExecutionFailed(
                "ERROR_VSCODE: no se encontró Code.exe".to_string(),
            ))
        }

        "CHROME" => {
            let paths = [
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            ];

            for path in paths {
                if application(path).spawn().is_ok() {
                    return Ok("CHROME_ABIERTO".to_string());
                }
            }

            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let user_path = std::path::Path::new(&local_app_data)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe");

                if application(user_path).spawn().is_ok() {
                    return Ok("CHROME_ABIERTO".to_string());
                }
            }

            Err(Failure::ExecutionFailed(
                "ERROR_CHROME: no se encontró chrome.exe".to_string(),
            ))
        }

        "PS" => {
            let Invocation::Client(argument, execute) = invocation else {
                return Err(Failure::Forbidden);
            };
            if argument.is_empty() {
                return Err(Failure::InvalidArgument("FALTA_ARGUMENTO_PS"));
            }

            execute(argument)
        }

        // =========================
        // UNKNOWN
        // =========================
        _ => Err(Failure::UnknownCommand),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_mapping(command: &str, action: &str) {
        for role in [Rol::User, Rol::Admin] {
            let result = dispatch(
                role,
                &format!("{command} ignored"),
                Instant::now(),
                None,
                |requested| {
                    assert_eq!(requested, action);
                    Ok("sample output".to_owned())
                },
            );
            assert_eq!(result, Ok("sample output".to_owned()));
        }
    }
    #[test]
    fn time() {
        check_mapping("TIME", "GET_TIME");
    }
    #[test]
    fn whoami() {
        check_mapping("WHOAMI", "WHOAMI");
    }
    #[test]
    fn sysinfo() {
        check_mapping("SYSINFO", "SYSINFO");
    }
    #[test]
    fn procesos() {
        check_mapping("PROCESOS", "LIST_PROCESSES");
    }
    #[test]
    fn ps_checks_role_before_calling_executor() {
        let result = dispatch(Rol::User, "PS WHOAMI", Instant::now(), None, |_| {
            panic!("forbidden execution")
        });
        assert_eq!(result, Err(Failure::Forbidden));
        let store = crate::confirmation::Confirmations::default();
        let token = std::process::id().to_string();
        let attempt = |id| Attempt {
            store: &store,
            token: &token,
            id,
        };
        let message = "PS   WHOAMI ";
        let result = dispatch(
            Rol::Admin,
            message,
            Instant::now(),
            Some(attempt(None)),
            |_| panic!("unconfirmed execution"),
        );
        let Err(Failure::Confirmation(Rejection::Required(id))) = result else {
            panic!("expected challenge")
        };

        let result = dispatch(
            Rol::Admin,
            message,
            Instant::now(),
            Some(attempt(Some(id.as_str()))),
            |action| Ok(action.to_owned()),
        );
        assert_eq!(result, Ok("WHOAMI".into()));
        assert_eq!(
            handle_message(Rol::Admin, message, Instant::now()),
            (false, "INVALID_CONFIRMATION".into())
        );
    }
}
