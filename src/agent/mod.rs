//! One authenticated, stateless conversation per HTTP request.
mod facts;
mod ollama;
#[cfg(test)]
mod tests;

use crate::{
    api::{AgentRequest, AgentResponse, UsedTool},
    auth::{self, Rol},
    commands,
    error::{AgentError, Outcome},
    logger::{self, Action},
    tools::{self, Tool},
};
use axum::{
    Extension, Json, async_trait,
    extract::{State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
pub(crate) use ollama::OllamaProvider;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_CALLS: usize = 3;
const TURN_TIMEOUT: Duration = Duration::from_secs(90);

pub(crate) trait AiProvider: Send + Sync {
    fn start(
        &self,
        message: &str,
        tools: &[&'static Tool],
    ) -> Result<Box<dyn Conversation + '_>, AgentError>;
}

pub(crate) enum Turn {
    Text(String),
    Call(String),
}

#[async_trait]
pub(crate) trait Conversation: Send {
    async fn next(
        &mut self,
        output: Option<String>,
        tools_enabled: bool,
    ) -> Result<Turn, AgentError>;
}

#[derive(Default)]
struct Execution {
    calls: usize,
    used: Vec<UsedTool>,
}

pub(crate) async fn handle(
    State(config): State<auth::ConfigLookup>,
    Extension((provider, started_at)): Extension<(Arc<dyn AiProvider>, Instant)>,
    payload: Result<Json<AgentRequest>, JsonRejection>,
) -> Response {
    let start = Instant::now();
    let payload = match payload {
        Ok(Json(payload)) => payload,
        // Axum's default deserialization diagnostics can echo untrusted input.
        Err(error) => return (error.status(), "INVALID_REQUEST").into_response(),
    };
    let role = auth::resolve_role(config, &payload.token);
    let mut execution = Execution::default();
    let message = payload.message.trim();
    let result = match role {
        None => Err(AgentError::Unauthorized),
        Some(_) if message.is_empty() || message.len() > 8192 => Err(AgentError::InvalidMessage),
        Some(role) => {
            run(
                provider.as_ref(),
                role,
                message,
                started_at,
                &mut execution,
                commands::execute_agent_tool,
            )
            .await
        }
    };
    logger::record(start, role, Action::Agent(execution.calls), result.is_ok());
    let (status, response, code) = match result {
        Ok(text) => (StatusCode::OK, text, None),
        Err(error) => {
            let (status, code) = error.wire();
            (status, code.to_owned(), Some(code))
        }
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(AgentResponse {
            ok: code.is_none(),
            role: role.map(Rol::as_str).unwrap_or("UNKNOWN"),
            response,
            code,
            tools_used: execution.used,
        }),
    )
        .into_response()
}

// Pure greetings and introductions do not need access to the computer.
// Any additional subject leaves tool selection to the model.
fn social_only(message: &str) -> bool {
    let text = message.to_lowercase();
    let mut words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .peekable();
    words.peek().is_some()
        && words.all(|word| {
            matches!(
                word,
                "hola"
                    | "buenas"
                    | "buenos"
                    | "días"
                    | "dias"
                    | "tardes"
                    | "noches"
                    | "meribot"
                    | "quién"
                    | "quien"
                    | "eres"
                    | "tú"
                    | "tu"
                    | "preséntate"
                    | "hello"
                    | "hi"
                    | "who"
                    | "are"
                    | "you"
            )
        })
}

async fn run(
    provider: &dyn AiProvider,
    role: Rol,
    message: &str,
    started_at: Instant,
    execution: &mut Execution,
    execute: fn(Rol, &'static Tool, Instant) -> Outcome,
) -> Result<String, AgentError> {
    // Do not let the model substitute another local action for explicit
    // PowerShell requests. Authorization still applies to every native call.
    if message
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("powershell") || word.eq_ignore_ascii_case("pwsh"))
    {
        return Err(AgentError::ToolNotAllowed);
    }
    let allowed: Vec<_> = if social_only(message) {
        Vec::new()
    } else {
        tools::agent_tools(role).collect()
    };
    let mut conversation = provider.start(message, &allowed)?;
    let mut output = None;
    let mut tools_enabled = !allowed.is_empty();
    let mut facts: Option<facts::Facts> = None;
    // The last iteration can only supply a final answer.
    for count in 0..=MAX_CALLS {
        let turn = tokio::time::timeout(
            TURN_TIMEOUT,
            conversation.next(output.take(), tools_enabled),
        )
        .await
        .map_err(|_| AgentError::Timeout)??;
        match turn {
            Turn::Text(text) if text.trim().is_empty() => return Err(AgentError::InvalidResponse),
            Turn::Text(text) => {
                return Ok(match facts {
                    Some(evidence) if execution.calls == 1 => evidence.verify(text),
                    _ => text,
                });
            }
            Turn::Call(_) if count == MAX_CALLS => return Err(AgentError::ToolLimitReached),
            Turn::Call(_) if !tools_enabled => return Err(AgentError::ToolNotAllowed),
            Turn::Call(id) => {
                let tool = tools::agent_tools(role)
                    .find(|tool| tool.id == id)
                    .ok_or(AgentError::ToolNotAllowed)?;
                execution.calls += 1;
                let result = tokio::task::spawn_blocking(move || execute(role, tool, started_at))
                    .await
                    .map_err(|_| AgentError::ToolFailed)??;
                execution.used.push(UsedTool {
                    id: tool.id,
                    command: tool.name,
                });
                facts = facts::Facts::read(tool.result_kind, &result)?;
                // Host-controlled text (e.g. process names) can inform a final
                // answer, but can never induce another call, even from ADMIN.
                tools_enabled = tool.allows_followup && execution.calls < MAX_CALLS;
                output = Some(result);
            }
        }
    }
    Err(AgentError::ToolLimitReached)
}
