use crate::api::{
    CmdRequest, CmdResponse, LoginRequest, LoginResponse, ServiceHelp, ServiceStatus, TokenRequest,
    VerifyTokenResponse,
};
use axum::http::{Method, header};
use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};

use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::Instant;
use tower_http::cors::{Any, CorsLayer};

use crate::{auth, commands, logger};

static STARTED_AT: OnceLock<Instant> = OnceLock::new();

pub fn build_router() -> Router {
    router_with_config(auth::environment)
}

/// Use a per-router configuration source without mutating process state.
pub fn router_with_config(config: auth::ConfigLookup) -> Router {
    STARTED_AT.get_or_init(Instant::now);

    let cors = CorsLayer::new()
        .allow_origin(Any) // para desarrollo
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);

    Router::new()
        .route("/ping", get(ping))
        .route("/help", get(help))
        .route("/status", get(status))
        .route("/login", post(login))
        .route("/auth/verify", post(verify_token))
        .route("/cmd", post(cmd))
        .route("/api/v1/tools", post(list_tools))
        .layer(cors)
        .with_state(config)
}

// ---------- HANDLERS ----------

async fn ping() -> &'static str {
    "PONG"
}

async fn status() -> Json<ServiceStatus> {
    Json(ServiceStatus {
        name: "MeriCore",
        version: env!("CARGO_PKG_VERSION"),
        online: true,
    })
}

async fn verify_token(
    State(config): State<auth::ConfigLookup>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(payload): Json<TokenRequest>,
) -> impl IntoResponse {
    let ip = addr.ip().to_string();

    match auth::resolve_role(config, &payload.token) {
        Some(role) => {
            let role_str = role.as_str();

            logger::log(&ip, role_str, "VERIFY", "", true);

            (
                StatusCode::OK,
                Json(VerifyTokenResponse {
                    ok: true,
                    role: role_str.to_string(),
                    response: "TOKEN_OK".to_string(),
                }),
            )
                .into_response()
        }
        None => {
            logger::log(&ip, "UNKNOWN", "VERIFY", "", false);

            unauthorized()
        }
    }
}

async fn login(
    State(config): State<auth::ConfigLookup>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(payload): Json<LoginRequest>,
) -> impl IntoResponse {
    let ip = addr.ip().to_string();

    let env_or = |name: &str, fallback: &str| config(name).unwrap_or_else(|| fallback.to_owned());
    // Credenciales (con defaults)
    let admin_user = env_or("MERIBOT_ADMIN_USER", "admin");
    let admin_pass = env_or("MERIBOT_ADMIN_PASS", "admin123");
    let user_user = env_or("MERIBOT_USER_USER", "user");
    let user_pass = env_or("MERIBOT_USER_PASS", "user123");

    // Tokens reales (deben existir como env)
    let admin_token = config("MERIBOT_ADMIN_TOKEN").unwrap_or_default();
    let user_token = config("MERIBOT_USER_TOKEN").unwrap_or_default();

    // ADMIN
    if payload.user == admin_user && payload.pass == admin_pass && !admin_token.is_empty() {
        logger::log(&ip, "ADMIN", "LOGIN", "", true);
        return (
            StatusCode::OK,
            Json(LoginResponse {
                ok: true,
                role: "ADMIN".to_string(),
                token: admin_token,
                response: "LOGIN_OK".to_string(),
            }),
        )
            .into_response();
    }

    // USER
    if payload.user == user_user && payload.pass == user_pass && !user_token.is_empty() {
        logger::log(&ip, "USER", "LOGIN", "", true);
        return (
            StatusCode::OK,
            Json(LoginResponse {
                ok: true,
                role: "USER".to_string(),
                token: user_token,
                response: "LOGIN_OK".to_string(),
            }),
        )
            .into_response();
    }

    // FAIL
    logger::log(&ip, "UNKNOWN", "LOGIN", "", false);
    (
        StatusCode::UNAUTHORIZED,
        Json(LoginResponse {
            ok: false,
            role: "UNKNOWN".to_string(),
            token: "".to_string(),
            response: "UNAUTHORIZED".to_string(),
        }),
    )
        .into_response()
}

async fn cmd(
    State(config): State<auth::ConfigLookup>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(payload): Json<CmdRequest>,
) -> impl IntoResponse {
    let ip = addr.ip().to_string();

    // 1) AUTH
    let role = match auth::resolve_role(config, &payload.token) {
        Some(r) => r,
        None => {
            logger::log(&ip, "UNKNOWN", "AUTH", "", false);

            let body = Json(CmdResponse {
                ok: false,
                role: "UNKNOWN".to_string(),
                command: "AUTH".to_string(),
                argument: "".to_string(),
                response: "UNAUTHORIZED".to_string(),
            });

            return (StatusCode::UNAUTHORIZED, body).into_response();
        }
    };

    // 2) Parse para log
    let msg = payload.message.trim();
    let mut parts = msg.splitn(2, ' ');
    let command = parts.next().unwrap_or("").to_uppercase();
    let argument = parts.next().unwrap_or("").to_string();

    // 3) Ejecutar comando (sin token embebido)
    let started_at = *STARTED_AT.get_or_init(Instant::now);
    let result = tokio::task::spawn_blocking(move || {
        commands::handle_message(role, &payload.message, started_at)
    })
    .await;

    let (ok, response) = match result {
        Ok((ok, resp)) => (ok, resp),
        Err(_) => {
            logger::log_text("PANIC /cmd");
            (false, "ERROR_INTERNO_CMD".to_string())
        }
    };

    // 4) Rol en texto
    let role_str = role.as_str();

    // 5) Log real
    logger::log(&ip, role_str, &command, &argument, ok);

    // 6) Respuesta
    let body = Json(CmdResponse {
        ok,
        role: role_str.to_string(),
        command,
        argument,
        response,
    });

    (StatusCode::OK, body).into_response()
}

async fn help() -> Json<ServiceHelp> {
    Json(ServiceHelp {
        name: "MeriCore",
        version: env!("CARGO_PKG_VERSION"),
        endpoints: vec![
            "GET /ping",
            "GET /help",
            "GET /status",
            "POST /login",
            "POST /auth/verify",
            "POST /cmd",
        ],
        commands: crate::tools::TOOLS
            .iter()
            .map(|tool| {
                if tool.name == "PS" {
                    "PS <ACCION>"
                } else {
                    tool.name
                }
            })
            .collect(),
        format: r#"POST /cmd JSON: { "token": "...", "message": "PING" }"#,
    })
}

async fn list_tools(
    State(config): State<auth::ConfigLookup>,
    Json(payload): Json<TokenRequest>,
) -> impl IntoResponse {
    let Some(role) = auth::resolve_role(config, &payload.token) else {
        return unauthorized();
    };
    Json(crate::api::ToolsResponse {
        ok: true,
        role,
        tools: crate::tools::TOOLS
            .iter()
            .filter(|tool| tool.allows(role))
            .map(crate::api::ToolView::from)
            .collect(),
    })
    .into_response()
}

fn unauthorized() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(VerifyTokenResponse {
            ok: false,
            role: "UNKNOWN".to_string(),
            response: "UNAUTHORIZED".to_string(),
        }),
    )
        .into_response()
}
