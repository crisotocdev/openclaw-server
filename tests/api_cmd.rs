use axum::{
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::Request,
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tower::ServiceExt;

// Synthetic per-process fixtures. Never load dotenv or mutate the environment.
fn fixture(key: &str) -> String {
    format!("test-{}-{key}", std::process::id())
}
fn config(key: &str) -> Option<String> {
    Some(fixture(key))
}
fn token(role: &str) -> String {
    fixture(&format!("MERIBOT_{role}_TOKEN"))
}

async fn request(path: &str, body: Option<String>, mime: &str, status: u16) -> String {
    request_on(
        meribot_core::app::router_with_config(config),
        path,
        body,
        mime,
        status,
    )
    .await
}
async fn request_on(
    app: axum::Router,
    path: &str,
    body: Option<String>,
    mime: &str,
    status: u16,
) -> String {
    let addr: SocketAddr = ([127, 0, 0, 1], 55555).into();
    let request = Request::builder()
        .method(if body.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header("content-type", mime)
        .extension(ConnectInfo(addr))
        .body(Body::from(body.unwrap_or_default()))
        .unwrap();
    let res = app.oneshot(request).await.unwrap();
    assert_eq!(res.status(), status, "{path}");
    let cache = res.headers().get("cache-control").cloned();
    if status == 200 || status == 401 {
        assert_eq!(
            res.headers()["content-type"],
            if path == "/ping" {
                "text/plain; charset=utf-8"
            } else {
                "application/json"
            }
        );
    }
    let text = String::from_utf8(
        to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    if text.contains("\"code\":\"CONFIRMATION_REQUIRED\"") {
        assert_eq!(cache.unwrap(), "no-store");
    }
    text
}

async fn post(path: &str, body: Value, status: u16) -> Value {
    serde_json::from_str(&request(path, Some(body.to_string()), "application/json", status).await)
        .unwrap()
}

async fn cmd(role: &str, message: &str) -> Value {
    post("/cmd", json!({"token":token(role),"message":message}), 200).await
}

#[tokio::test]
async fn ping_works() {
    assert_eq!(request("/ping", None, "", 200).await, "PONG");
}

#[tokio::test]
async fn public_status_and_help() {
    let status: Value = serde_json::from_str(&request("/status", None, "", 200).await).unwrap();
    assert_eq!(
        status,
        json!({"name":"MeriCore","version":env!("CARGO_PKG_VERSION"),"online":true})
    );
    let help: Value = serde_json::from_str(&request("/help", None, "", 200).await).unwrap();
    assert_eq!(
        help,
        json!({"name":"MeriCore","version":env!("CARGO_PKG_VERSION"),
    "endpoints":["GET /ping","GET /help","GET /status","POST /login","POST /auth/verify","POST /cmd"],
    "commands":["PING","TIME","PROCESOS","WHOAMI","SYSINFO","STATUS","HELP","VERSION","NOTA","VSCODE","CHROME","PS <ACCION>"],
    "format":r#"POST /cmd JSON: { "token": "...", "message": "PING" }"#})
    );
}

#[tokio::test]
async fn login_both_roles_and_failure() {
    for role in ["ADMIN", "USER"] {
        let data = json!({"user":fixture(&format!("MERIBOT_{role}_USER")),"pass":fixture(&format!("MERIBOT_{role}_PASS"))});
        assert_eq!(
            post("/login", data, 200).await,
            json!({"ok":true,"role":role,"response":"LOGIN_OK","token":token(role)})
        );
    }
    assert_eq!(
        post("/login", json!({"user":"","pass":""}), 401).await,
        json!({"ok":false,"role":"UNKNOWN","response":"UNAUTHORIZED","token":""})
    );
}

#[tokio::test]
async fn verify_admin_and_user() {
    for role in ["ADMIN", "USER"] {
        assert_eq!(
            post(
                "/auth/verify",
                json!({"token":format!(" {} ",token(role))}),
                200
            )
            .await,
            json!({"ok":true,"role":role,"response":"TOKEN_OK"})
        );
    }
}

#[tokio::test]
async fn invalid_and_empty_tokens_return_401() {
    for invalid in ["", " \t", "unknown", &token("USER").to_lowercase()] {
        assert_eq!(
            post("/auth/verify", json!({"token":invalid}), 401).await,
            json!({"ok":false,"role":"UNKNOWN","response":"UNAUTHORIZED"})
        );
        assert_eq!(
            post(
                "/cmd",
                json!({"token":invalid,"message":"PING ignored"}),
                401
            )
            .await,
            json!({"ok":false,"role":"UNKNOWN","command":"AUTH","argument":"","response":"UNAUTHORIZED"})
        );
    }
}

#[tokio::test]
async fn cmd_admin_ping_ok() {
    assert_eq!(
        cmd("ADMIN", "PING").await,
        json!({"ok":true,"role":"ADMIN","command":"PING","argument":"","response":"PONG"})
    );
}

#[tokio::test]
async fn cmd_user_version() {
    assert_eq!(
        cmd("USER", "VERSION").await,
        json!({"ok":true,"role":"USER","command":"VERSION","argument":"","response":concat!("MERIBOT_VERSION ",env!("CARGO_PKG_VERSION"))})
    );
}

#[tokio::test]
async fn cmd_user_cannot_execute_admin_commands() {
    for name in ["NOTA", "VSCODE", "CHROME", "PS"] {
        assert_eq!(
            cmd("USER", name).await,
            json!({"ok":false,"role":"USER","command":name,"argument":"","response":"FORBIDDEN"})
        );
    }
}

#[tokio::test]
async fn user_help_excludes_ps_and_all_admin_tools() {
    let data = cmd("USER", "HELP").await;
    assert_eq!(
        data,
        json!({"ok":true,"role":"USER","command":"HELP","argument":"",
        "response":r#"{"user":["PING","TIME","PROCESOS","WHOAMI","SYSINFO","STATUS","HELP","VERSION"],"admin":[]}"#})
    );
    for name in ["PS", "NOTA", "VSCODE", "CHROME"] {
        assert!(!data["response"].as_str().unwrap().contains(name));
    }
}

#[tokio::test]
async fn admin_help_includes_all_admin_tools() {
    assert_eq!(
        cmd("ADMIN", "HELP").await,
        json!({"ok":true,"role":"ADMIN","command":"HELP","argument":"",
        "response":r#"{"user":["PING","TIME","PROCESOS","WHOAMI","SYSINFO","STATUS","HELP","VERSION"],"admin":["NOTA","VSCODE","CHROME","PS"]}"#})
    );
}

#[tokio::test]
async fn ps_checks_role_before_rejecting_unlisted_actions() {
    let app = meribot_core::app::router_with_config(config);
    for action in ["Get-Process", "Get-Service"] {
        for (role, expected) in [("USER", "FORBIDDEN"), ("ADMIN", "ACCION_NO_PERMITIDA")] {
            assert_eq!(
                if role == "ADMIN" {
                    let message = format!("PS {action}");
                    let id = challenge(&app, &message).await;
                    confirm(&app, &message, &id).await
                } else {
                    cmd(role, &format!("PS {action}")).await
                },
                json!({"ok":false,"role":role,"command":"PS","argument":action,"response":expected})
            );
        }
    }
}

#[cfg(target_os = "windows")]
#[tokio::test]
async fn admin_ps_get_time_still_succeeds() {
    let app = meribot_core::app::router_with_config(config);
    let id = challenge(&app, "PS GET_TIME").await;
    let data = confirm(&app, "PS GET_TIME", &id).await;
    assert_eq!(
        confirm(&app, "PS GET_TIME", &id).await["code"],
        "INVALID_CONFIRMATION"
    );
    assert_eq!(data["ok"], true);
    assert_eq!(data["argument"], "GET_TIME");
    assert!(!data["response"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn status_is_nested_json() {
    let data = cmd("USER", "STATUS").await;
    let inner = data["response"].as_str().unwrap();
    assert_eq!(
        data,
        json!({"ok":true,"role":"USER","command":"STATUS","argument":"","response":inner})
    );
    let s: Value = serde_json::from_str(inner).unwrap();
    assert_eq!(s.as_object().unwrap().len(), 8);
    assert_eq!(s["status"], "online");
    assert_eq!(s["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(s["pid"], std::process::id());
    assert_eq!(s["os"], std::env::consts::OS);
    assert_eq!(s["uptime"].as_str().unwrap().split(':').count(), 3);
    for key in ["cpu", "ram_used", "ram_total"] {
        assert!(s[key].is_number());
    }
}

#[tokio::test]
async fn command_errors_and_argument_echo() {
    for (message, name, arg, ok, result) in [
        ("  ", "", "", false, "MENSAJE_VACIO"),
        (
            "unknown test",
            "UNKNOWN",
            "test",
            false,
            "COMANDO_DESCONOCIDO",
        ),
        (" ping   Hi  ", "PING", "  Hi", true, "PONG"),
        ("ping\tHi", "PING\tHI", "", true, "PONG"),
    ] {
        assert_eq!(
            cmd("ADMIN", message).await,
            json!({"ok":ok,"role":"ADMIN","command":name,"argument":arg,"response":result})
        );
    }
}

#[tokio::test]
async fn malformed_requests_are_rejected() {
    request("/cmd", Some("{".into()), "application/json", 400).await;
    request("/cmd", Some("{}".into()), "text/plain", 415).await;
    request("/cmd", Some("{}".into()), "application/json", 422).await;
    request(
        "/auth/verify",
        Some(r#"{"token":1}"#.into()),
        "application/json",
        422,
    )
    .await;
    request("/cmd", None, "", 405).await;
    request("/missing", None, "", 404).await;
}

#[tokio::test]
async fn tools_reject_invalid_credentials() {
    for invalid in ["", " ", "unknown"] {
        assert_eq!(
            post("/api/v1/tools", json!({"token":invalid}), 401).await,
            json!({"ok":false,"role":"UNKNOWN","response":"UNAUTHORIZED"})
        );
    }
    request("/api/v1/tools", Some("{}".into()), "application/json", 422).await;
    request("/api/v1/tools", None, "", 405).await;
}

#[tokio::test]
async fn tools_match_help_and_filter_by_role() {
    let ids = [
        "system.ping",
        "system.time",
        "system.processes",
        "system.identity",
        "system.info",
        "system.status",
        "core.help",
        "core.version",
        "notes.open",
        "app.vscode",
        "app.chrome",
        "shell.powershell",
    ];
    for (role, count) in [("USER", 8), ("ADMIN", 12)] {
        let result = post("/api/v1/tools", json!({"token":token(role)}), 200).await;
        assert_eq!(result.as_object().unwrap().len(), 3);
        assert_eq!(result["ok"], true);
        assert_eq!(result["role"], role);
        let tools = result["tools"].as_array().unwrap();
        assert_eq!(tools.len(), count);
        let catalog: Value =
            serde_json::from_str(cmd(role, "HELP").await["response"].as_str().unwrap()).unwrap();
        let names = catalog["user"]
            .as_array()
            .unwrap()
            .iter()
            .chain(catalog["admin"].as_array().unwrap());
        assert!(names.eq(tools.iter().map(|tool| &tool["command"])));
        for (index, tool) in tools.iter().enumerate() {
            let admin = index >= 8;
            let ps = ids[index] == "shell.powershell";
            let description = tool["description"].as_str().unwrap();
            assert!(!description.trim().is_empty());
            let name = if admin {
                &catalog["admin"][index - 8]
            } else {
                &catalog["user"][index]
            };
            assert_eq!(
                tool,
                &json!({
                    "id":ids[index],"name":name,"command":name,"description":description,
                "minimumRole":if admin{"ADMIN"}else{"USER"},"acceptsArgument":ps,"requiresConfirmation":ps,
                    "category":ids[index].split_once('.').unwrap().0,
                    "min_role":if admin{"ADMIN"}else{"USER"},
                    "accepts_argument":ps,"sensitive":ps,"requires_confirmation":ps
                })
            );
        }
    }
}

#[tokio::test]
async fn tool_ids_do_not_enable_execution() {
    assert_eq!(
        cmd("ADMIN", "shell.powershell invalid").await["response"],
        "COMANDO_DESCONOCIDO"
    );
}

#[tokio::test]
async fn forged_role_and_metadata_cannot_grant_admin() {
    for (message, command) in [
        ("ps INVALID", "PS"),
        ("  vScOdE  ", "VSCODE"),
        ("PS\tINVALID", "PS\tINVALID"),
    ] {
        let data=post("/cmd",json!({"token":token("USER"),"message":message,"role":"ADMIN","minimumRole":"ADMIN","confirmed":true}),200).await;
        assert_eq!(data["ok"], false);
        assert_eq!(data["role"], "USER");
        assert_eq!(data["command"], command);
        assert_eq!(data["response"], "FORBIDDEN");
    }
    let data = post(
        "/api/v1/tools",
        json!({"token":token("USER"),"role":"ADMIN"}),
        200,
    )
    .await;
    assert_eq!(data["tools"].as_array().unwrap().len(), 8);
}

#[test]
fn registry_ids_names_and_permissions_are_consistent() {
    use meribot_core::{auth::Rol, tools::TOOLS};
    let mut ids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for tool in TOOLS {
        assert!(ids.insert(tool.id));
        assert!(names.insert(tool.name));
        assert!(tool.allows(Rol::Admin));
        assert_eq!(tool.allows(Rol::User), tool.min_role == Rol::User);
    }
}

async fn operation(app: &axum::Router, body: Value, status: u16) -> Value {
    let raw = request_on(
        app.clone(),
        "/cmd",
        Some(body.to_string()),
        "application/json",
        status,
    )
    .await;
    serde_json::from_str(&raw).unwrap()
}

async fn challenge(app: &axum::Router, message: &str) -> String {
    let data = operation(
        app,
        json!({"token":token("ADMIN"),"message":message,"confirmed":true}),
        200,
    )
    .await;
    assert_eq!(data["ok"], false);
    assert_eq!(data["role"], "ADMIN");
    assert_eq!(data["code"], "CONFIRMATION_REQUIRED");
    assert_eq!(data["response"], "CONFIRMATION_REQUIRED");
    assert_eq!(data["expiresInSeconds"], 60);
    let id = data["confirmationId"].as_str().unwrap();
    assert_eq!(id.len(), 64);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    id.to_owned()
}

async fn confirm(app: &axum::Router, message: &str, id: &str) -> Value {
    operation(
        app,
        json!({"token":token("ADMIN"),"message":message,"confirmationId":id}),
        200,
    )
    .await
}

#[tokio::test]
async fn challenges_require_authentication_and_cannot_override_permissions() {
    let app = meribot_core::app::router_with_config(config);
    let message = "PS GET_TIME";
    let id = challenge(&app, message).await;
    let invalid = operation(&app, json!({"token":"","message":message}), 401).await;
    assert_eq!(invalid["response"], "UNAUTHORIZED");
    assert!(invalid.get("confirmationId").is_none());
    let user = operation(
        &app,
        json!({"token":token("USER"),"message":message,"confirmationId":id}),
        200,
    )
    .await;
    assert_eq!(user["response"], "FORBIDDEN");
    assert_eq!(user["ok"], false);
    assert!(user.get("confirmationId").is_none());
}

#[tokio::test]
async fn confirmation_cannot_change_command_argument_or_original_text() {
    let app = meribot_core::app::router_with_config(config);
    let id = challenge(&app, "PS GET_TIME").await;
    for other in [
        "PING",
        "PS WHOAMI",
        "ps GET_TIME",
        "PS  GET_TIME",
        "PS GET_TIME ",
    ] {
        let data = confirm(&app, other, &id).await;
        assert_eq!(data["ok"], false);
        assert_eq!(data["code"], "INVALID_CONFIRMATION");
        assert!(data.get("confirmationId").is_none());
    }
}

#[tokio::test]
async fn confirmation_cannot_be_replayed_even_after_allowlist_rejection() {
    let app = meribot_core::app::router_with_config(config);
    let message = "PS Get-Service";
    let id = challenge(&app, message).await;
    let other = meribot_core::app::router_with_config(config);
    assert_eq!(
        confirm(&other, message, &id).await["code"],
        "INVALID_CONFIRMATION"
    );
    assert_eq!(
        confirm(&app, message, &id).await["response"],
        "ACCION_NO_PERMITIDA"
    );
    assert_eq!(
        confirm(&app, message, &id).await["code"],
        "INVALID_CONFIRMATION"
    );
}

#[tokio::test]
async fn concurrent_confirmations_consume_only_once() {
    let app = meribot_core::app::router_with_config(config);
    let message = "PS Get-Process";
    let id = challenge(&app, message).await;
    let (a, b) = tokio::join!(confirm(&app, message, &id), confirm(&app, message, &id));
    let mut responses = [
        a["response"].as_str().unwrap(),
        b["response"].as_str().unwrap(),
    ];
    responses.sort();
    assert_eq!(responses, ["ACCION_NO_PERMITIDA", "INVALID_CONFIRMATION"]);
}

#[tokio::test]
async fn malformed_or_invented_ids_fail_closed() {
    let app = meribot_core::app::router_with_config(config);
    for id in ["", "not-an-id", &"0".repeat(64)] {
        let data = confirm(&app, "PS GET_TIME", id).await;
        assert_eq!(data["ok"], false);
        assert_eq!(data["code"], "INVALID_CONFIRMATION");
    }
}

#[tokio::test]
async fn ps_argument_validation_occurs_only_after_confirmation() {
    let app = meribot_core::app::router_with_config(config);
    for (message, arg, expected) in [
        ("PS", "", "FALTA_ARGUMENTO_PS"),
        ("ps invalid", "invalid", "ACCION_NO_PERMITIDA"),
    ] {
        let id = challenge(&app, message).await;
        assert_eq!(
            confirm(&app, message, &id).await,
            json!({"ok":false,"role":"ADMIN","command":"PS","argument":arg,"response":expected})
        );
    }
}

// The child uses a separate directory so the test never reads real server logs.
#[tokio::test]
async fn confirmation_audit_excludes_token_and_id() {
    use std::{fs, process};
    const CHILD: &str = "MERICORE_TEST_AUDIT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = std::env::temp_dir().join(format!(
            "meri-confirm-{}-{}",
            process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        let status = process::Command::new(std::env::current_exe().unwrap())
            .current_dir(&root)
            .env(CHILD, "1")
            .args(["--exact", "confirmation_audit_excludes_token_and_id"])
            .status()
            .unwrap();
        let logged = root.join("logs").is_dir();
        fs::remove_dir_all(root).unwrap();
        assert!(status.success() && logged);
        return;
    }
    let app = meribot_core::app::router_with_config(config);
    let id = challenge(&app, "PS Get-Service").await;
    let data = confirm(&app, "PS Get-Service", &id).await;
    assert_eq!(data["response"], "ACCION_NO_PERMITIDA");
    let mut events = 0;
    for file in fs::read_dir("logs").unwrap() {
        let log = fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(
            !log.contains(&token("ADMIN")) && !log.contains(&id) && !log.contains("confirmationId")
        );
        events += log.lines().count();
    }
    assert_eq!(events, 2);
}
