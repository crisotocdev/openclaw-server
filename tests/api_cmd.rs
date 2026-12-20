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
    let addr: SocketAddr = ([127, 0, 0, 1], 55555).into();
    let request = Request::builder()
        .method(if body.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header("content-type", mime)
        .extension(ConnectInfo(addr))
        .body(Body::from(body.unwrap_or_default()))
        .unwrap();
    let res = meribot_core::app::router_with_config(config)
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(res.status(), status, "{path}");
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
    String::from_utf8(
        to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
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
    for action in ["Get-Process", "Get-Service"] {
        for (role, expected) in [("USER", "FORBIDDEN"), ("ADMIN", "ACCION_NO_PERMITIDA")] {
            assert_eq!(
                cmd(role, &format!("PS {action}")).await,
                json!({"ok":false,"role":role,"command":"PS","argument":action,"response":expected})
            );
        }
    }
}

#[cfg(target_os = "windows")]
#[tokio::test]
async fn admin_ps_get_time_still_succeeds() {
    let data = cmd("ADMIN", "PS GET_TIME").await;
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
        ("PS", "PS", "", false, "FALTA_ARGUMENTO_PS"),
        ("ps invalid", "PS", "invalid", false, "ACCION_NO_PERMITIDA"),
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
