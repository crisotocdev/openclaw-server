//! Internal failures. Only the compatibility adapter chooses the v1 success flag.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Unauthorized,
    Forbidden,
    Confirmation(crate::confirmation::Rejection),
    UnknownCommand,
    InvalidArgument(&'static str),
    ExecutionFailed(String),
    ShellRejected,
    ShellFailed(String),
    InternalError,
    Serialization(String),
}

pub(crate) type Outcome = Result<String, Failure>;

impl Failure {
    pub(crate) fn message(self) -> String {
        match self {
            Self::Unauthorized => "UNAUTHORIZED".into(),
            Self::Confirmation(reason) => reason.code().into(),
            Self::Forbidden => "FORBIDDEN".into(),
            Self::UnknownCommand => "COMANDO_DESCONOCIDO".into(),
            Self::InvalidArgument(reason) => reason.into(),
            Self::ExecutionFailed(detail) | Self::ShellFailed(detail) => detail,
            Self::ShellRejected => "ACCION_NO_PERMITIDA".into(),
            Self::InternalError => "ERROR_INTERNO_CMD".into(),
            Self::Serialization(detail) => format!("ERROR_SERIALIZACION: {detail}"),
        }
    }
}

pub(crate) fn legacy(result: Outcome) -> (bool, String) {
    match result {
        Ok(text) => (true, text),
        Err(error) => (false, error.message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_rejected_preserves_message_and_returns_false() {
        let rejected = crate::powershell::run("invalid");
        assert_eq!(rejected, Err(Failure::ShellRejected));
        assert_eq!(legacy(rejected), (false, "ACCION_NO_PERMITIDA".into()));
    }

    #[test]
    fn shell_failed_preserves_message_and_returns_false() {
        assert_eq!(
            legacy(Err(Failure::ShellFailed("STDERR: test".into()))),
            (false, "STDERR: test".into())
        );
    }
    #[test]
    fn execution_and_internal_failures_keep_wire_errors() {
        assert_eq!(
            legacy(Err(Failure::ExecutionFailed("ERROR_NOTEPAD: test".into()))),
            (false, "ERROR_NOTEPAD: test".into())
        );
        assert_eq!(
            legacy(Err(Failure::InternalError)),
            (false, "ERROR_INTERNO_CMD".into())
        );
    }
}
