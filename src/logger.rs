use chrono::Local;
use std::fs::{OpenOptions, create_dir_all};
use std::io::Write;

const LOG_DIR: &str = "logs";
const LOG_PREFIX: &str = "meribot";

fn log_path_for_today() -> String {
    let date = Local::now().format("%Y-%m-%d").to_string();
    format!("{}/{}-{}.log", LOG_DIR, LOG_PREFIX, date)
}

fn write_line(line: &str) {
    // Crear carpeta logs si no existe
    if create_dir_all(LOG_DIR).is_err() {
        return;
    }

    let path = log_path_for_today();

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

use crate::auth::Rol;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Login,
    Verify,
    Discover,
    Agent(usize),
    Authenticate,
    Command(Option<&'static crate::tools::Tool>),
    Legacy,
}
impl Action {
    pub(crate) fn command(message: &str) -> Self {
        let name = message
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        Self::Command(crate::tools::find(&name))
    }

    fn label(self) -> &'static str {
        match self {
            Self::Login => "LOGIN",
            Self::Verify => "VERIFY",
            Self::Discover => "TOOLS",
            Self::Agent(_) => "agent_request",
            Self::Authenticate => "AUTH",
            Self::Legacy => "EVENT",
            Self::Command(Some(tool)) => tool.name,
            Self::Command(None) => "UNKNOWN_COMMAND",
        }
    }
}

fn line(role: Option<Rol>, action: Action, ok: bool, elapsed: Duration) -> String {
    let mut event = serde_json::json!({
        "timestamp":Local::now().to_rfc3339(),
        "role":role.map(Rol::as_str).unwrap_or("UNKNOWN"),
        "action":action.label(),
        "result":if ok {"OK"}else{"ERROR"},
        "duration_ms":elapsed.as_millis() as u64,
    });
    if let Action::Agent(calls) = action {
        event["tool_calls"] = calls.into();
    }
    format!("{event}\n")
}

pub(crate) fn record(start: Instant, role: Option<Rol>, action: Action, ok: bool) {
    write_line(&line(role, action, ok, start.elapsed()));
}

// Keep the old Rust entry points without persisting arbitrary input.
pub fn log(_ip: &str, role: &str, command: &str, _argument: &str, ok: bool) {
    let role = match role {
        "USER" => Some(Rol::User),
        "ADMIN" => Some(Rol::Admin),
        _ => None,
    };
    write_line(&line(role, Action::command(command), ok, Duration::ZERO));
}

pub fn log_text(_text: &str) {
    write_line(&line(None, Action::Legacy, false, Duration::ZERO));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_audit_has_only_metadata() {
        let entry = line(
            Some(Rol::User),
            Action::Agent(2),
            false,
            Duration::from_millis(8),
        );
        let data: serde_json::Value = serde_json::from_str(&entry).unwrap();
        assert_eq!(
            data,
            serde_json::json!({
                "timestamp":data["timestamp"],"role":"USER","action":"agent_request",
                "result":"ERROR","duration_ms":8,"tool_calls":2
            })
        );
    }

    #[test]
    fn audit_omits_arguments_and_control_characters() {
        let entry = line(
            Some(Rol::Admin),
            Action::command("ps\tprivate\nFORGED"),
            false,
            Duration::from_millis(42),
        );
        assert_eq!(entry.lines().count(), 1);
        let data: serde_json::Value = serde_json::from_str(&entry).unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(data["timestamp"].as_str().unwrap()).is_ok());
        assert_eq!(
            data,
            serde_json::json!({"timestamp":data["timestamp"],"role":"ADMIN","action":"PS","result":"ERROR","duration_ms":42})
        );
    }
    #[test]
    fn unknown_command_is_never_logged_verbatim() {
        let entry = line(
            None,
            Action::command("untrusted-input"),
            false,
            Duration::ZERO,
        );
        assert!(!entry.to_lowercase().contains("untrusted-input"));
        assert!(entry.contains("UNKNOWN_COMMAND"));
    }
}
