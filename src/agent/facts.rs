//! Verify the specific facts returned by local queries before showing model prose.
use crate::{api::SystemStatus, error::AgentError, tools::ResultKind};

pub(super) struct Facts {
    values: Vec<String>,
    fallback: String,
}

impl Facts {
    pub(super) fn read(kind: ResultKind, data: &str) -> Result<Option<Self>, AgentError> {
        let facts = match kind {
            ResultKind::Other => return Ok(None),
            ResultKind::Clock => {
                let timestamp = chrono::DateTime::parse_from_rfc3339(data)
                    .map_err(|_| AgentError::ToolFailed)?;
                let time = timestamp.format("%H:%M:%S").to_string();
                Self {
                    fallback: format!("La hora local del computador es {time}."),
                    values: vec![time],
                }
            }
            ResultKind::Account => {
                if data.trim().is_empty() {
                    return Err(AgentError::ToolFailed);
                }
                Self {
                    fallback: format!("La cuenta que ejecuta MeriCore es «{data}»."),
                    values: vec![data.to_owned()],
                }
            }
            ResultKind::Metrics => {
                let status: SystemStatus =
                    serde_json::from_str(data).map_err(|_| AgentError::ToolFailed)?;
                let cpu = format!("{:.1}%", status.cpu);
                let used = format!("{:.2}", status.ram_used / 1024.0);
                let total = format!("{:.2}", status.ram_total / 1024.0);
                Self {
                    fallback: format!(
                        "Tu computador está en línea. La CPU está al {cpu} y se usan {used} de {total} GiB de RAM. MeriCore lleva {} activo.",
                        status.uptime
                    ),
                    values: vec![cpu, used, total],
                }
            }
        };
        Ok(Some(facts))
    }

    pub(super) fn verify(self, text: String) -> String {
        // A short Windows username can occur inside an unrelated word.
        // Likewise a longer number can contain the expected measurement.
        let word_char = |c: char| c.is_alphanumeric() || c == '_';
        let contains_value = |value: &String| {
            text.match_indices(value).any(|(start, matched)| {
                !text[..start].ends_with(word_char)
                    && !text[start + matched.len()..].starts_with(word_char)
            })
        };
        if self.values.iter().all(contains_value) {
            text
        } else {
            self.fallback
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_and_account_are_verified_against_the_execution() {
        let clock = Facts::read(ResultKind::Clock, "2026-01-01T13:09:22-03:00")
            .unwrap()
            .unwrap();
        assert_eq!(
            clock.verify("Son las 03:00".into()),
            "La hora local del computador es 13:09:22."
        );
        let account = Facts::read(ResultKind::Account, "sample").unwrap().unwrap();
        assert_eq!(
            account.verify("Tu cuenta es sample.".into()),
            "Tu cuenta es sample."
        );
        let account = Facts::read(ResultKind::Account, "sample").unwrap().unwrap();
        assert!(
            !account
                .verify("Eres otro usuario".into())
                .contains("otro usuario")
        );
    }

    #[test]
    fn account_embedded_in_an_unrelated_word_is_not_a_valid_answer() {
        for reply in [
            "Consulta la ventana de inicio.",
            "Usuario: otra_ana.",
            "Usuario: ana99.",
        ] {
            let account = Facts::read(ResultKind::Account, "ana").unwrap().unwrap();
            assert_eq!(
                account.verify(reply.into()),
                "La cuenta que ejecuta MeriCore es «ana»."
            );
        }
    }

    #[test]
    fn missing_or_incorrect_metrics_use_the_real_snapshot() {
        let status = serde_json::json!({
            "status":"online","version":"1","uptime":"01:02:03","os":"windows",
            "pid":1,"cpu":8.5,"ram_used":2048,"ram_total":8192
        });
        let facts = Facts::read(ResultKind::Metrics, &status.to_string())
            .unwrap()
            .unwrap();
        let reply = facts.verify("CPU al 50%".into());
        assert!(reply.contains("8.5%") && reply.contains("2.00 de 8.00 GiB"));
        assert!(Facts::read(ResultKind::Metrics, "{}").is_err());
    }
}
