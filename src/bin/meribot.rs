use reqwest::blocking::Client;
use serde_json::json;

use meribot_core::token_store;

fn help() {
    println!(
        r#"Uso:
  meribot set-token <TOKEN>     Guarda token (verifica con server)
  meribot whoami               Muestra rol del token guardado
  meribot cmd <COMANDO>        Ejecuta comando (ej: PING)
  meribot logout               Cierra la sesión local

Ejemplos:
  meribot set-token <TOKEN>
  meribot whoami
  meribot cmd PING
"#
    );
}

fn api_base() -> String {
    std::env::var("MERIBOT_API").unwrap_or_else(|_| "http://127.0.0.1:8080".to_string())
}

/// Lee el token guardado o termina el programa con un mensaje claro.
fn require_token() -> String {
    match token_store::load_token() {
        Ok(Some(t)) => t,
        Ok(None) => {
            eprintln!("❌ No hay token guardado. Usa: meribot set-token <TOKEN>");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("❌ Error leyendo token: {e}");
            std::process::exit(1);
        }
    }
}

// ✅ Ajustado a tu server: endpoint /login
fn verify_token(token: &str) -> Result<String, String> {
    let url = format!("{}/login", api_base());

    // En tus pruebas estabas usando { user, pass }.
    // Aquí tratamos token como "pass" para validar rápido.
    let body = json!({ "user": "admin", "pass": token });

    let client = Client::new();
    let res = client
        .post(url)
        .json(&body)
        .send()
        .map_err(|e| format!("No se pudo conectar: {e}"))?;

    let status = res.status();
    let text = res.text().unwrap_or_default();

    if !status.is_success() {
        return Err(format!("HTTP {}: {}", status.as_u16(), text));
    }

    // Tu server responde "LOGIN_OK" si es válido
    if text.contains("LOGIN_OK") {
        if text.contains("ADMIN") {
            Ok("ADMIN".into())
        } else {
            Ok("USER".into())
        }
    } else {
        Err(text)
    }
}

fn send_cmd(token: &str, command: &str) -> Result<(), String> {
    let url = format!("{}/cmd", api_base());

    let body = json!({
        "token": token,
        "message": command
    });

    let client = Client::new();
    let res = client
        .post(url)
        .json(&body)
        .send()
        .map_err(|e| format!("No se pudo conectar: {e}"))?;

    let status = res.status();
    let text = res.text().unwrap_or_default();

    if !status.is_success() {
        return Err(format!("HTTP {}: {}", status.as_u16(), text));
    }

    println!("{}", text);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 2 {
        help();
        return;
    }

    match args[1].as_str() {
        "set-token" => {
            if args.len() < 3 {
                eprintln!("Falta TOKEN");
                return;
            }

            let token = &args[2];

            match verify_token(token) {
                Ok(role) => {
                    token_store::save_token(token).expect("No pude guardar token");
                    println!("✅ Token guardado. Rol: {}", role);
                }
                Err(e) => eprintln!("❌ Token inválido: {}", e),
            }
        }

        "whoami" => {
            let token = require_token();

            match verify_token(&token) {
                Ok(role) => println!("✅ Rol: {}", role),
                Err(e) => println!("❌ Token guardado pero inválido: {}", e),
            }
        }

        "cmd" => {
            if args.len() < 3 {
                eprintln!("Falta comando");
                return;
            }

            let command = args[2..].join(" ");
            let token = require_token();

            if let Err(e) = send_cmd(&token, &command) {
                eprintln!("❌ Error: {}", e);
            }
        }

        "logout" => {
            if let Err(e) = token_store::delete_token() {
                eprintln!("❌ No pude borrar token: {}", e);
            } else {
                println!("✅ Sesión local cerrada");
            }
        }

        _ => help(),
    }
}
