//! The wakit desktop app: a window for the keys, and a bot that keeps running behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tunnel;

use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{
    async_runtime::{spawn, JoinHandle},
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::watch;
use tunnel::{Tunnel, TunnelError};
use wakit::{
    config::{random_key, Settings},
    meta::{self, ApiError},
    public_router, App,
};

#[derive(Clone, Default)]
enum Link {
    #[default]
    Off,
    Opening,
    Online,
    Failed(String),
}

struct Desk {
    app: Arc<App>,
    link: watch::Sender<Link>,
    task: Mutex<Option<JoinHandle<()>>>,
}

type Desktop<'a> = State<'a, Arc<Desk>>;
/// Errors reach the window as {message, needs, phones}.
type Answer = Result<(), Value>;

fn problem(text: impl Into<String>) -> Value {
    json!({ "message": text.into() })
}

fn from_meta(e: ApiError) -> Value {
    json!({ "message": e.message, "needs": e.details["needs"], "phones": e.details["phones"] })
}

impl Desk {
    fn save(&self, key: &str, value: &str) {
        self.app.save(vec![(key.into(), value.into())]);
    }

    fn start_tunnel(self: &Arc<Self>, token: String) {
        let mut task = self.task.lock().unwrap();
        if let Some(old) = task.take() {
            old.abort();
        }
        self.link.send_replace(Link::Opening);
        *task = Some(spawn(self.clone().keep_tunnel_open(token)));
    }

    async fn keep_tunnel_open(self: Arc<Self>, token: String) {
        loop {
            match Tunnel::open(&token).await {
                Ok(tunnel) => {
                    self.app.set_address(Some(tunnel.url()));
                    self.link.send_replace(Link::Online);
                    spawn(self.clone().reconnect());
                    tunnel.serve(public_router(self.app.clone())).await;
                    self.link.send_replace(Link::Opening);
                }
                Err(TunnelError { message, bad_token }) => {
                    self.link.send_replace(Link::Failed(message));
                    if bad_token {
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(15)).await;
                }
            }
        }
    }

    /// When the app starts: check the keys, and tell Meta if the address has changed.
    async fn reconnect(self: Arc<Self>) {
        let cfg = self.app.settings();
        if cfg.get("WHATSAPP_TOKEN").is_empty() {
            return;
        }
        // Failures are kept by the app and shown in the window
        if self.app.connected() || cfg.get("WHATSAPP_APP_SECRET").is_empty() {
            let _ = self.app.check().await;
        } else {
            let _ = self.app.connect(self.app.address().as_deref()).await;
        }
    }
}

/// Everything the window shows. Saved keys are only reported as present.
#[tauri::command]
fn snapshot(desk: Desktop, handle: AppHandle) -> Value {
    let app = &desk.app;
    let cfg = app.settings();
    let has = |key| !cfg.get(key).is_empty();
    let account = app.account();
    let (link, link_problem) = match &*desk.link.borrow() {
        Link::Off => ("off", None),
        Link::Opening => ("opening", None),
        Link::Online => ("online", None),
        Link::Failed(why) => ("failed", Some(why.clone())),
    };
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "setupDone": has("SETUP_DONE"),
        "link": link,
        "linkProblem": link_problem,
        "address": app.address(),
        "verifyToken": cfg.verify_token(),
        "hasToken": has("WHATSAPP_TOKEN"),
        "hasSecret": has("WHATSAPP_APP_SECRET"),
        "hasGroq": has("GROQ_API_KEY"),
        "phone": account.as_ref().map(|a| &a.phone_name),
        "appId": account.as_ref().map(|a| &a.app_id),
        "expiresAt": account.as_ref().and_then(|a| a.expires_at),
        "connected": app.connected(),
        "problem": app.problem(),
        "botName": cfg.get("BOT_NAME"),
        "botContext": cfg.get("BOT_CONTEXT"),
        "forwardUrl": cfg.get("FORWARD_URL"),
        "apiKey": cfg.get("INTERNAL_API_KEY"),
        "recent": app.recent(),
        "autostart": handle.autolaunch().is_enabled().unwrap_or(false),
    })
}

#[tauri::command]
fn ngrok_found() -> bool {
    tunnel::token_on_this_computer().is_some()
}

/// Open the public address. Without a token, use the ngrok account already on this computer.
#[tauri::command]
async fn use_ngrok(desk: Desktop<'_>, token: Option<String>) -> Answer {
    let token = match token {
        // People also copy the whole "ngrok config add-authtoken ..." command
        Some(text) => text.split_whitespace().last().map(String::from),
        None => tunnel::token_on_this_computer(),
    };
    let token = token.ok_or_else(|| problem("Paste your ngrok Authtoken first."))?;
    let mut link = desk.link.subscribe();
    desk.start_tunnel(token.clone());
    let settled = link.wait_for(|l| matches!(l, Link::Online | Link::Failed(_)));
    let link = match tokio::time::timeout(Duration::from_secs(30), settled).await {
        Ok(Ok(link)) => link.clone(),
        _ => return Err(problem("ngrok is taking too long. Check your internet connection and try again.")),
    };
    if let Link::Failed(why) = link {
        return Err(problem(why));
    }
    desk.save("NGROK_AUTHTOKEN", &token);
    Ok(())
}

/// Save WhatsApp keys, check them with Meta, and connect as far as they allow. Wrong keys are not kept.
#[tauri::command]
async fn use_whatsapp(desk: Desktop<'_>, values: Value) -> Answer {
    const KEYS: [&str; 4] =
        ["WHATSAPP_TOKEN", "WHATSAPP_APP_SECRET", "WHATSAPP_PHONE_NUMBER_ID", "WHATSAPP_BUSINESS_ACCOUNT_ID"];
    let given = |key: &str| values[key].as_str().map(|v| v.trim().to_string());
    let before = desk.app.settings();
    let mut new: Vec<(String, String)> = KEYS.iter().filter_map(|k| Some((k.to_string(), given(k)?))).collect();
    if given("WHATSAPP_TOKEN").is_some_and(|t| t != before.get("WHATSAPP_TOKEN")) {
        // The new token may be for another account, so look its number up again
        for key in ["WHATSAPP_PHONE_NUMBER_ID", "WHATSAPP_BUSINESS_ACCOUNT_ID"] {
            if given(key).is_none() {
                new.push((key.into(), String::new()));
            }
        }
    }
    desk.app.save(new);
    let address = desk.app.address();
    match desk.app.connect(address.as_deref()).await {
        Ok(_) => Ok(()),
        // The token is fine, but it reaches several numbers or hides its account: ask, and keep it
        Err(e) if e.details["needs"].is_string() => Err(from_meta(e)),
        Err(e) => {
            desk.app.save(KEYS.iter().map(|k| (k.to_string(), before.get(k).to_string())).collect());
            Err(from_meta(e))
        }
    }
}

#[tauri::command]
async fn save_replies(desk: Desktop<'_>, values: Value) -> Answer {
    let given = |key: &str| values[key].as_str().map(|v| v.trim().to_string());
    if let Some(url) = given("FORWARD_URL").filter(|u| !u.is_empty()) {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(problem("Your app's address must start with http:// or https://"));
        }
    }
    if let Some(key) = given("GROQ_API_KEY").filter(|k| !k.is_empty()) {
        let models = desk.app.settings().ai_url().replace("/chat/completions", "/models");
        if let Err(e) = meta::call(desk.app.http.get(models).bearer_auth(key)).await {
            return Err(problem(format!("Groq did not accept this key: {}", e.message)));
        }
    }
    let keys = ["BOT_NAME", "BOT_CONTEXT", "GROQ_API_KEY", "FORWARD_URL"];
    desk.app.save(keys.iter().filter_map(|k| Some((k.to_string(), given(k)?))).collect());
    Ok(())
}

#[tauri::command]
fn set_setup_done(desk: Desktop, done: bool) {
    desk.save("SETUP_DONE", if done { "yes" } else { "" });
}

#[tauri::command]
fn set_autostart(handle: AppHandle, on: bool) -> Answer {
    let auto = handle.autolaunch();
    if on { auto.enable() } else { auto.disable() }.map_err(|e| problem(e.to_string()))
}

#[tauri::command]
fn open_link(handle: AppHandle, url: String) -> Answer {
    if !url.starts_with("https://") {
        return Err(problem("Only https links can be opened"));
    }
    handle.opener().open_url(url, None::<&str>).map_err(|e| problem(e.to_string()))
}

fn show(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn main() {
    tauri::Builder::default()
        // First, so a second start only shows the window that is already there
        .plugin(tauri_plugin_single_instance::init(|handle, _, _| show(handle)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(Default::default(), Some(vec!["--hidden"])))
        .setup(|tauri| {
            let folder = tauri.path().app_data_dir()?;
            std::fs::create_dir_all(&folder)?;
            let desk = Arc::new(Desk {
                app: App::new(Settings::in_folder(folder)?),
                link: watch::Sender::default(),
                task: Default::default(),
            });
            let cfg = desk.app.settings();
            if cfg.get("WHATSAPP_VERIFY_TOKEN").is_empty() {
                // People copy this one by hand, so keep it short and never change it
                desk.save("WHATSAPP_VERIFY_TOKEN", &format!("wakit-{}", &random_key()[..12]));
            }
            if !cfg.get("NGROK_AUTHTOKEN").is_empty() {
                desk.start_tunnel(cfg.get("NGROK_AUTHTOKEN").into());
            }
            tauri.manage(desk);

            let open = MenuItem::with_id(tauri, "open", "Open wakit", true, None::<&str>)?;
            let quit = MenuItem::with_id(tauri, "quit", "Quit", true, None::<&str>)?;
            TrayIconBuilder::new()
                .icon(tauri.default_window_icon().ok_or("no icon")?.clone())
                .tooltip("wakit")
                .menu(&Menu::with_items(tauri, &[&open, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|handle, event| match event.id.as_ref() {
                    "quit" => handle.exit(0),
                    _ => show(handle),
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, .. } = event {
                        show(tray.app_handle());
                    }
                })
                .build(tauri)?;
            if !std::env::args().any(|a| a == "--hidden") {
                show(tauri.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Keep answering messages once it is set up; before that, closing means quit
                let desk = window.state::<Arc<Desk>>();
                if desk.app.settings().get("SETUP_DONE").is_empty() {
                    window.app_handle().exit(0);
                } else {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            ngrok_found,
            use_ngrok,
            use_whatsapp,
            save_replies,
            set_setup_done,
            set_autostart,
            open_link
        ])
        .run(tauri::generate_context!())
        .expect("wakit could not start");
}
