use crate::error::{Failure, Outcome};
use std::process::Command;

/// Ejecuta acciones permitidas en PowerShell
/// Devuelve siempre String para integrarse fácil con HTTP / JSON
pub fn ejecutar(accion: &str) -> String {
    run(accion).unwrap_or_else(Failure::message)
}
pub(crate) fn run(accion: &str) -> Outcome {
    let accion = accion.trim().to_uppercase();

    let script = match accion.as_str() {
        "GET_TIME" => "Get-Date | Out-String",
        "LIST_PROCESSES" => "Get-Process | Select-Object -First 10 | Out-String",
        "WHOAMI" => "whoami | Out-String",
        // Let the native process finish even after the first 20 lines.
        "SYSINFO" => "systeminfo | Select-Object -First 20 -Wait | Out-String",
        _ => return Err(Failure::ShellRejected),
    };

    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .output();

    let output = match output {
        Ok(o) => o,
        Err(e) => return Err(Failure::ShellFailed(format!("ERROR_EJECUCION: {}", e))),
    };

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        if stderr.is_empty() {
            return Err(Failure::ShellFailed("ERROR_DESCONOCIDO".to_string()));
        } else {
            return Err(Failure::ShellFailed(format!("STDERR: {}", stderr)));
        }
    }

    Ok(if stdout.is_empty() {
        "OK".to_string()
    } else {
        stdout
    })
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn sysinfo_completes_without_printing_machine_data() {
        let Ok(output) = super::run("SYSINFO") else {
            panic!("systeminfo did not finish successfully");
        };
        assert!(output != "OK" && !output.is_empty());
        assert!(output.lines().count() <= 20);
    }
}
