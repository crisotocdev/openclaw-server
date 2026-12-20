use std::env::{self, VarError};
use std::net::SocketAddr;

use meribot_core::app;

fn bind_addr(setting: Result<String, VarError>) -> Result<SocketAddr, &'static str> {
    const INVALID: &str = "MERIBOT_BIND_ADDR inválida. Usa una IP y un puerto de 1 a 65535, por ejemplo 127.0.0.1:8080.";
    let value = match setting {
        Err(VarError::NotPresent) => return Ok(SocketAddr::from(([127, 0, 0, 1], 8080))),
        Err(VarError::NotUnicode(_)) => return Err(INVALID),
        Ok(value) => value,
    };
    let addr = value.parse::<SocketAddr>().map_err(|_| INVALID)?;
    if addr.port() == 0 {
        return Err(INVALID);
    }
    Ok(addr)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    match dotenvy::dotenv() {
        Ok(_) => println!("✅ .env cargado"),
        Err(err) if err.not_found() => println!("Sin archivo .env, usando variables del sistema"),
        // El error de dotenvy puede incluir una línea con credenciales.
        Err(_) => {
            return Err(
                "No se pudo cargar .env. Revisa el formato y los permisos del archivo.".into(),
            );
        }
    }
    let addr = bind_addr(env::var("MERIBOT_BIND_ADDR"))?;

    // Chequeo rápido de tokens
    if std::env::var("MERIBOT_ADMIN_TOKEN").is_err() {
        println!("⚠️ Falta MERIBOT_ADMIN_TOKEN");
    }
    if std::env::var("MERIBOT_USER_TOKEN").is_err() {
        println!("⚠️ Falta MERIBOT_USER_TOKEN");
    }

    println!("🚀 Iniciando MeriCore...");

    let app = app::build_router();

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|err| format!("No se pudo escuchar en {addr}: {err}"))?;
    let effective = listener.local_addr()?;
    println!("MeriCore HTTP escuchando en http://{effective}");
    if !effective.ip().is_loopback() {
        eprintln!(
            "Aviso: escucha fuera de localhost. Usa una red de confianza y restringe el firewall."
        );
    }

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_address_defaults_to_ipv4_loopback() {
        let addr = bind_addr(Err(VarError::NotPresent)).unwrap();
        assert_eq!(addr.to_string(), "127.0.0.1:8080");
    }

    #[test]
    fn accepts_explicit_bind_addresses() {
        for value in ["0.0.0.0:8080", "192.168.1.20:9000", "[::1]:8081"] {
            assert_eq!(bind_addr(Ok(value.into())).unwrap().to_string(), value);
        }
    }

    #[test]
    fn invalid_bind_addresses_fail_without_echoing_input() {
        for value in [
            "",
            " ",
            "localhost:8080",
            "0.0.0.0",
            "0.0.0.0:0",
            "127.0.0.1:65536",
            "http://+:8080",
        ] {
            let error = bind_addr(Ok(value.into())).unwrap_err();
            assert!(error.contains("MERIBOT_BIND_ADDR"));
        }
        let error = bind_addr(Err(VarError::NotUnicode("private-value".into()))).unwrap_err();
        assert!(!error.contains("private-value"));
    }
}
