use meribot_core::{auth::Rol, commands::handle_message};
use std::time::Instant;

#[test]
fn status_returns_metrics_on_repeated_requests() {
    let start = Instant::now();
    for _ in 0..5 {
        let (ok, json) = handle_message(Rol::User, "STATUS", start);
        assert!(ok);
        let data: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(data["status"], "online");
        assert_eq!(data["pid"], std::process::id());
        assert!(data["uptime"].is_string());
        assert!((0.0..=100.0).contains(&data["cpu"].as_f64().unwrap()));
        let total = data["ram_total"].as_f64().unwrap();
        assert!(total > 0.0);
        assert!((0.0..=total).contains(&data["ram_used"].as_f64().unwrap()));
    }
    eprintln!("5 STATUS: {:?}", start.elapsed());
}
