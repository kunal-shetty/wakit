use serde_json::json;
use std::{sync::Arc, time::Duration};
use wakit::{config::Settings, router, sign, App};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => serve().await,
        Some("simulate") => simulate(&args[1..].join(" ")).await,
        Some("--version") => println!("wakit {}", env!("CARGO_PKG_VERSION")),
        Some(_) => println!(
            "wakit                      start the bot and its setup page\n\
             wakit simulate \"hello\"     send a pretend WhatsApp message to the running bot"
        ),
    }
}

async fn serve() {
    let cfg = Settings::load();
    let address = (cfg.host().to_string(), cfg.port());
    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Could not use port {}: {e}. Set PORT to use another one.", cfg.port());
            std::process::exit(1);
        }
    };
    let app = App::new(cfg.clone());

    let local = format!("http://localhost:{}", cfg.port());
    println!("wakit is running on {}", cfg.public_url().unwrap_or(local.clone()));
    if cfg.locked("ADMIN_PASSWORD") {
        println!("Setup page: {local}/ (sign in with your ADMIN_PASSWORD)");
    } else {
        // After the #, so browsers never send it over the network
        let link = format!("{local}/#{}", cfg.get("ADMIN_PASSWORD"));
        println!("Setup page: {link}");
        if cfg.dry_run() && cfg.host() == "127.0.0.1" && cfg.get("NO_BROWSER").is_empty() {
            open_browser(&link);
        }
    }
    if cfg.dry_run() {
        println!("Practice mode: messages are printed here, not sent, until you add your WhatsApp keys");
    } else if cfg.get("WHATSAPP_APP_SECRET").is_empty() {
        println!("Warning: without WHATSAPP_APP_SECRET, anyone can send this server fake messages");
    }
    println!("AI replies: {}", if cfg.ai_enabled() { cfg.model() } else { "off (simple keyword replies)" });

    if let (Some(url), false) = (cfg.public_url(), cfg.dry_run()) {
        tokio::spawn(connect_on_start(app.clone(), url));
    }
    axum::serve(listener, router(app)).with_graceful_shutdown(stop_signal()).await.expect("server");
}

/// On a host that tells us our address, go live without anyone opening the setup page.
/// Retries, because a host takes a while to send traffic to a new server and Meta checks it at once.
async fn connect_on_start(app: Arc<App>, url: String) {
    for wait in [5, 10, 20, 40, 60, 60, 120, 120] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        match app.connect(Some(&url)).await {
            Ok(message) => return println!("{message}"),
            Err(e) => eprintln!("Not connected to WhatsApp yet: {}", e.message),
        }
    }
    eprintln!("Giving up. Fix the problem above, then restart or press Connect on the setup page.");
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("signal handler");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

fn open_browser(url: &str) {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let _ = std::process::Command::new(program).args(args).arg(url).spawn();
}

/// Sends a fake incoming message to the local server, signed the way Meta signs it.
async fn simulate(text: &str) {
    let cfg = Settings::load();
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis();
    let body = json!({
        "object": "whatsapp_business_account",
        "entry": [{ "id": "TEST", "changes": [{ "field": "messages", "value": {
            "messaging_product": "whatsapp",
            "contacts": [{ "wa_id": "910000000000", "profile": { "name": "Test User" } }],
            "messages": [{
                "from": "910000000000",
                "id": format!("wamid.TEST{now}"),
                "type": "text",
                "text": { "body": if text.is_empty() { "hello" } else { text } },
            }],
        } }] }],
    })
    .to_string();
    let request = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/webhook", cfg.port()))
        .header("x-hub-signature-256", sign(cfg.get("WHATSAPP_APP_SECRET"), body.as_bytes()))
        .body(body);
    match request.send().await {
        Ok(r) => println!("The bot answered {}. Its reply is in the bot's own window.", r.status()),
        Err(_) => println!("Could not reach the bot on port {}. Is it running?", cfg.port()),
    }
}
