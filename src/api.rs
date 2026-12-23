//! HTTP payloads and the nested JSON strings consumed by MeriPanel.
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct ServiceStatus {
    pub name: &'static str,
    pub version: &'static str,
    pub online: bool,
}

#[derive(Serialize, Deserialize)]
pub struct LoginRequest {
    pub user: String,
    pub pass: String,
}

#[derive(Serialize, Deserialize)]
pub struct LoginResponse {
    pub ok: bool,
    pub role: String,
    pub token: String,
    pub response: String,
}

#[derive(Serialize, Deserialize)]
pub struct TokenRequest {
    pub token: String,
}

#[derive(Serialize, Deserialize)]
pub struct VerifyTokenResponse {
    pub ok: bool,
    pub role: String,
    pub response: String,
}

#[derive(Serialize, Deserialize)]
pub struct CmdRequest {
    pub token: String,
    pub message: String,
    #[serde(
        default,
        rename = "confirmationId",
        skip_serializing_if = "Option::is_none"
    )]
    pub confirmation_id: Option<String>,
}

#[derive(Deserialize)]
pub struct AgentRequest {
    pub token: String,
    pub message: String,
}

#[derive(Serialize)]
pub struct UsedTool {
    pub id: &'static str,
    pub command: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentResponse {
    pub ok: bool,
    pub role: &'static str,
    pub response: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    pub tools_used: Vec<UsedTool>,
}

#[derive(Serialize, Deserialize)]
pub struct CmdResponse {
    pub ok: bool,
    pub role: String,
    pub command: String,
    pub argument: String,
    pub response: String,
}

#[derive(Serialize)]
pub struct ServiceHelp {
    pub name: &'static str,
    pub version: &'static str,
    pub endpoints: Vec<&'static str>,
    pub commands: Vec<&'static str>,
    pub format: &'static str,
}

#[derive(Serialize, Deserialize)]
pub struct SystemStatus {
    pub status: String,
    pub version: String,
    pub uptime: String,
    pub os: String,
    pub pid: u32,
    pub cpu: f32,

    // Estos valores se envían en MiB.
    // El frontend actualmente los divide entre 1024 para mostrarlos en GiB.
    pub ram_used: f64,
    pub ram_total: f64,
}

#[derive(Serialize)]
pub struct CommandCatalog {
    pub user: Vec<&'static str>,
    pub admin: Vec<&'static str>,
}

#[derive(Serialize)]
pub struct ToolsResponse {
    pub ok: bool,
    pub role: crate::auth::Rol,
    pub tools: Vec<ToolView>,
}

/// Preserve the first discovery schema while exposing MeriPanel field names.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolView {
    #[serde(flatten)]
    definition: &'static crate::tools::Tool,
    command: &'static str,
    minimum_role: crate::auth::Rol,
    accepts_argument: bool,
    requires_confirmation: bool,
}

impl From<&'static crate::tools::Tool> for ToolView {
    fn from(tool: &'static crate::tools::Tool) -> Self {
        Self {
            definition: tool,
            command: tool.name,
            minimum_role: tool.min_role,
            accepts_argument: tool.accepts_argument,
            requires_confirmation: tool.requires_confirmation,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfirmationResponse<'a> {
    #[serde(flatten)]
    pub body: &'a CmdResponse,
    pub code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmation_id: Option<&'a crate::confirmation::ChallengeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in_seconds: Option<u64>,
}
