//! Passes WhatsApp events on to your own app.
use crate::{sign, App};
use serde_json::Value;
use std::time::Duration;

/// POST the event to FORWARD_URL and return your app's JSON answer. Tries three times if your app is
/// down, so your app may see an event twice; its `id` tells you.
pub async fn deliver(app: &App, event: &Value) -> Option<Value> {
    let cfg = app.settings();
    let url = cfg.get("FORWARD_URL");
    if url.is_empty() {
        return None;
    }
    let body = event.to_string();
    let signature = sign(cfg.get("INTERNAL_API_KEY"), body.as_bytes());
    for wait in [1, 5, 0] {
        let request = app
            .http
            .post(url)
            .timeout(Duration::from_secs(30))
            .header("content-type", "application/json")
            .header("x-wakit-signature", &signature)
            .body(body.clone());
        let problem = match request.send().await {
            Ok(r) if r.status().is_success() => return r.json().await.ok(),
            Ok(r) if r.status().is_client_error() => {
                eprintln!("Your app refused a message: {}", r.status());
                return None; // asking again would not help
            }
            Ok(r) => r.status().to_string(),
            Err(e) => e.without_url().to_string(),
        };
        eprintln!("Could not reach your app: {problem}");
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
    None
}
