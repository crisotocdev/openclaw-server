use crate::api::{CommandCatalog, SystemStatus};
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

fn serialize_response<T: Serialize>(value: &T) -> (bool, String) {
    match serde_json::to_string(value) {
        Ok(json) => (true, json),
        Err(error) => (false, format!("ERROR_SERIALIZACION: {error}")),
    }
}

fn status_response(started_at: Instant) -> (bool, String) {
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

fn help_response() -> (bool, String) {
    let response = CommandCatalog {
        user: tools::commands_for(Rol::User),
        admin: tools::commands_for(Rol::Admin),
    };

    serialize_response(&response)
}

pub fn handle_message(role: Rol, message: &str, started_at: Instant) -> (bool, String) {
    dispatch(role, message, started_at, powershell::ejecutar)
}

fn dispatch(
    role: Rol,
    message: &str,
    started_at: Instant,
    execute: impl FnOnce(&str) -> String,
) -> (bool, String) {
    let message = message.trim();

    if message.is_empty() {
        return (false, "MENSAJE_VACIO".to_string());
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
        return (false, "FORMATO_INVALIDO".to_string());
    }

    let Some(tool) = tools::find(&command) else {
        return (false, "COMANDO_DESCONOCIDO".to_string());
    };
    if !tool.allows(role) {
        return (false, "FORBIDDEN".to_string());
    }

    match tool.name {
        // =========================
        // USER + ADMIN
        // =========================
        "PING" => (true, "PONG".to_string()),

        "TIME" => (true, execute("GET_TIME")),

        "PROCESOS" => (true, execute("LIST_PROCESSES")),

        "WHOAMI" => (true, execute("WHOAMI")),

        "SYSINFO" => (true, execute("SYSINFO")),

        "VERSION" => (
            true,
            format!("MERIBOT_VERSION {}", env!("CARGO_PKG_VERSION")),
        ),

        "STATUS" => status_response(started_at),

        "HELP" => help_response(),

        // =========================
        // ADMIN ONLY
        // =========================
        "NOTA" => match Command::new("notepad.exe").spawn() {
            Ok(_) => (true, "NOTEPAD_ABIERTO".to_string()),
            Err(error) => (false, format!("ERROR_NOTEPAD: {error}")),
        },

        "VSCODE" => {
            /*
             * Primero intentamos ejecutar el comando `code`
             * disponible en el PATH.
             */
            if Command::new("cmd").args(["/C", "code"]).spawn().is_ok() {
                return (true, "VSCODE_ABIERTO".to_string());
            }

            /*
             * Instalación global de VS Code.
             */
            let program_files_path = r"C:\Program Files\Microsoft VS Code\Code.exe";

            if Command::new(program_files_path).spawn().is_ok() {
                return (true, "VSCODE_ABIERTO".to_string());
            }

            /*
             * Instalación de VS Code solo para el usuario.
             */
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let user_path = std::path::Path::new(&local_app_data)
                    .join("Programs")
                    .join("Microsoft VS Code")
                    .join("Code.exe");

                if Command::new(user_path).spawn().is_ok() {
                    return (true, "VSCODE_ABIERTO".to_string());
                }
            }

            (false, "ERROR_VSCODE: no se encontró Code.exe".to_string())
        }

        "CHROME" => {
            let paths = [
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            ];

            for path in paths {
                if Command::new(path).spawn().is_ok() {
                    return (true, "CHROME_ABIERTO".to_string());
                }
            }

            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let user_path = std::path::Path::new(&local_app_data)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe");

                if Command::new(user_path).spawn().is_ok() {
                    return (true, "CHROME_ABIERTO".to_string());
                }
            }

            (false, "ERROR_CHROME: no se encontró chrome.exe".to_string())
        }

        "PS" => {
            if argument.is_empty() {
                return (false, "FALTA_ARGUMENTO_PS".to_string());
            }

            (true, execute(argument))
        }

        // =========================
        // UNKNOWN
        // =========================
        _ => (false, "COMANDO_DESCONOCIDO".to_string()),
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
                |requested| {
                    assert_eq!(requested, action);
                    "sample output".to_owned()
                },
            );
            assert_eq!(result, (true, "sample output".to_owned()));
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
        let result = dispatch(Rol::User, "PS WHOAMI", Instant::now(), |_| {
            panic!("forbidden execution")
        });
        assert_eq!(result, (false, "FORBIDDEN".into()));
        let result = dispatch(Rol::Admin, "PS   WHOAMI ", Instant::now(), |action| {
            action.to_string()
        });
        assert_eq!(result, (true, "WHOAMI".into()));
    }
}
