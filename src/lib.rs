//! The web server: Meta's webhook, the send API for your own app, and the setup page.
pub mod bot;
pub mod config;
pub mod forward;
pub mod meta;

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use config::{Settings, EDITABLE};
use hmac::{Hmac, Mac};
use meta::ApiError;
use serde_json::{json, Map, Value};
use sha2::Sha256;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use subtle::ConstantTimeEq;

type Chat = Arc<tokio::sync::Mutex<Vec<Value>>>;

pub struct App {
    settings: RwLock<Settings>,
    pub http: reqwest::Client,
    seen: Mutex<(HashSet<String>, VecDeque<String>)>,
    chats: Mutex<HashMap<String, Chat>>,
    message: Mutex<String>,
    problem: Mutex<Option<String>>,
    account: Mutex<Option<meta::Account>>,
    address: Mutex<Option<String>>,
    recent: Mutex<(u64, VecDeque<Value>)>,
}

impl App {
    pub fn new(settings: Settings) -> Arc<Self> {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(45)).build().expect("HTTP client");
        Arc::new(Self {
            settings: RwLock::new(settings),
            http,
            seen: Default::default(),
            chats: Default::default(),
            message: Mutex::new("Not connected yet.".into()),
            problem: Default::default(),
            account: Default::default(),
            address: Default::default(),
            recent: Default::default(),
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn save(&self, values: Vec<(String, String)>) {
        if let Err(e) = self.settings.write().unwrap().save(values) {
            eprintln!("Could not save settings ({e}); they will be lost on restart");
        }
    }

    /// False if this message id was already handled. Remembers the last 5000.
    fn first_time(&self, id: &str) -> bool {
        let (set, order) = &mut *self.seen.lock().unwrap();
        if !set.insert(id.to_string()) {
            return false;
        }
        order.push_back(id.to_string());
        if order.len() > 5000 {
            set.remove(&order.pop_front().unwrap());
        }
        true
    }

    fn chat(&self, from: &str, max: usize) -> Chat {
        let mut chats = self.chats.lock().unwrap();
        if chats.len() >= max && !chats.contains_key(from) {
            chats.retain(|_, c| Arc::strong_count(c) > 1); // keep only the ones being answered now
        }
        chats.entry(from.to_string()).or_default().clone()
    }

    fn forget(&self, from: &str) {
        self.chats.lock().unwrap().remove(from);
    }

    /// Remember a message for the list of recent ones. `kind` is in, out or failed.
    fn note(&self, kind: &str, who: &str, name: Option<&str>, text: &str) {
        let at = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
        let (count, list) = &mut *self.recent.lock().unwrap();
        *count += 1;
        list.push_back(json!({ "n": *count, "kind": kind, "who": who, "name": name, "text": text, "at": at }));
        if list.len() > 200 {
            list.pop_front();
        }
    }

    pub fn recent(&self) -> Vec<Value> {
        self.recent.lock().unwrap().1.iter().cloned().collect()
    }

    /// Something the person has to fix, such as an expired token.
    pub fn problem(&self) -> Option<String> {
        self.problem.lock().unwrap().clone()
    }

    fn set_problem(&self, problem: Option<String>) {
        *self.problem.lock().unwrap() = problem;
    }

    pub fn account(&self) -> Option<meta::Account> {
        self.account.lock().unwrap().clone()
    }

    /// The public https address people reach this server at.
    pub fn address(&self) -> Option<String> {
        self.address.lock().unwrap().clone()
    }

    pub fn set_address(&self, address: Option<String>) {
        *self.address.lock().unwrap() = address;
    }

    /// Has Meta accepted the address we have now? Remembered across restarts.
    pub fn connected(&self) -> bool {
        self.address().is_some_and(|a| a == self.settings().get("CONNECTED_URL"))
    }

    fn set_connected(&self) {
        if let Some(address) = self.address().filter(|_| !self.connected()) {
            self.save(vec![("CONNECTED_URL".into(), address)]);
        }
    }

    /// Check the saved keys with Meta, and remember what it says.
    pub async fn check(&self) -> meta::Result<meta::Account> {
        let result = meta::check(self).await;
        self.set_problem(result.as_ref().err().map(|e| e.message.clone()));
        if let Ok(account) = &result {
            *self.account.lock().unwrap() = Some(account.clone());
        }
        result
    }

    /// Check the keys and connect Meta to this address, as far as the keys allow.
    pub async fn connect(&self, public_url: Option<&str>) -> meta::Result<String> {
        self.set_address(public_url.map(String::from));
        let result = match self.check().await {
            Ok(account) => meta::connect(self, &account, public_url).await,
            Err(e) => Err(e),
        };
        let result = result.map(|(done, message)| {
            if done {
                self.set_connected();
            }
            message
        });
        self.set_problem(result.as_ref().err().map(|e| e.message.clone()));
        *self.message.lock().unwrap() = result.as_ref().map_or_else(|e| e.message.clone(), String::clone);
        result
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(json!({ "error": self.message, "details": self.details }))).into_response()
    }
}

/// Everything, including the setup page. For servers.
pub fn router(app: Arc<App>) -> Router {
    let setup = Router::new()
        .route("/", get(page))
        .route("/api/setup", get(read_setup).post(save_setup))
        .with_state(app.clone());
    public_router(app).merge(setup)
}

/// Only what Meta and your app need. The desktop app puts this on the internet.
pub fn public_router(app: Arc<App>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/webhook", get(verify_webhook).post(webhook))
        .route("/api/send", post(send))
        .route("/api/send-template", post(send_template))
        .route("/api/send-raw", post(send_raw))
        .with_state(app)
}

async fn page() -> impl IntoResponse {
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; \
             img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (headers, include_str!("setup.html"))
}

async fn health(State(app): State<Arc<App>>) -> Json<Value> {
    let cfg = app.settings();
    Json(json!({ "ok": true, "dryRun": cfg.dry_run(), "aiEnabled": cfg.ai_enabled() }))
}

fn same(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// The header must match the setting. An unset setting never matches.
async fn require(headers: &HeaderMap, header: &str, expected: &str) -> meta::Result<()> {
    let given = headers.get(header).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !expected.is_empty() && same(given, expected) {
        return Ok(());
    }
    tokio::time::sleep(Duration::from_millis(500)).await; // slows down guessing
    Err(ApiError::new(401, format!("Invalid or missing {header} header")))
}

// ---------- Webhook ----------

async fn verify_webhook(State(app): State<Arc<App>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let get = |k: &str| q.get(k).map_or("", String::as_str);
    if get("hub.mode") == "subscribe" && same(get("hub.verify_token"), &app.settings().verify_token()) {
        println!("Webhook verified by Meta");
        app.set_connected();
        return get("hub.challenge").to_string().into_response();
    }
    eprintln!("Webhook verification failed (the verify token does not match)");
    StatusCode::FORBIDDEN.into_response()
}

fn valid_signature(secret: &str, headers: &HeaderMap, body: &[u8]) -> bool {
    if secret.is_empty() {
        return true; // not configured; a warning is printed at start
    }
    let given = headers.get("x-hub-signature-256").and_then(|v| v.to_str().ok()).unwrap_or("");
    same(given, &sign(secret, body))
}

/// The signature Meta puts on a webhook call.
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(body);
    format!("sha256={}", config::hex(&mac.finalize().into_bytes()))
}

async fn webhook(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> StatusCode {
    if !valid_signature(app.settings().get("WHATSAPP_APP_SECRET"), &headers, &body) {
        eprintln!("Rejected a webhook call: bad signature");
        return StatusCode::UNAUTHORIZED;
    }
    let Ok(body) = serde_json::from_slice::<Value>(&body) else { return StatusCode::BAD_REQUEST };
    if body["object"] != "whatsapp_business_account" {
        return StatusCode::OK;
    }
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    for change in list(&body["entry"]).iter().flat_map(|e| list(&e["changes"])) {
        let value = &change["value"];
        let contacts = list(&value["contacts"]);
        for msg in list(&value["messages"]) {
            let contact = contacts.iter().find(|c| c["wa_id"] == msg["from"]);
            let name = contact.and_then(|c| c["profile"]["name"].as_str()).map(String::from);
            // Answer in the background: Meta sends the message again if it does not get a 200 quickly
            tokio::spawn(bot::handle_incoming(app.clone(), msg, name));
        }
        for s in list(&value["statuses"]) {
            let text = |v: &Value| v.as_str().unwrap_or("").to_string();
            let error = &s["errors"][0];
            let why = if error.is_null() {
                String::new()
            } else {
                format!(" ({}: {})", text(&error["title"]), text(&error["error_data"]["details"]))
            };
            println!("status {} for {}{why}", text(&s["status"]), text(&s["recipient_id"]));
            if s["status"] == "failed" {
                app.note("failed", &text(&s["recipient_id"]), None, &format!("Not delivered{why}"));
            }
            let event = json!({
                "type": "status",
                "id": s["id"],
                "to": s["recipient_id"],
                "status": s["status"],
                "timestamp": s["timestamp"],
                "error": if why.is_empty() { Value::Null } else { why.trim().into() },
            });
            let app = app.clone();
            tokio::spawn(async move { forward::deliver(&app, &event).await });
        }
    }
    StatusCode::OK
}

// ---------- Your app calls these ----------

/// Strings and numbers as text; anything else as "".
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn parse(body: &[u8]) -> meta::Result<Value> {
    let object: Map<String, Value> =
        serde_json::from_slice(body).map_err(|e| ApiError::new(400, format!("The body is not a JSON object: {e}")))?;
    Ok(Value::Object(object))
}

async fn send(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> meta::Result<Json<Value>> {
    require(&headers, "x-api-key", app.settings().get("INTERNAL_API_KEY")).await?;
    let body = parse(&body)?;
    let (to, message) = (text_of(&body["to"]), text_of(&body["message"]));
    if to.is_empty() || message.is_empty() {
        return Err(ApiError::new(400, "\"to\" and \"message\" are required"));
    }
    meta::send_text(&app, &to, &message).await.map(Json)
}

async fn send_template(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> meta::Result<Json<Value>> {
    require(&headers, "x-api-key", app.settings().get("INTERNAL_API_KEY")).await?;
    let body = parse(&body)?;
    let to = text_of(&body["to"]);
    if to.is_empty() {
        return Err(ApiError::new(400, "\"to\" is required"));
    }
    let params: Vec<String> = body["params"].as_array().into_iter().flatten().map(text_of).collect();
    let name = body["template"].as_str().unwrap_or("hello_world");
    let language = body["language"].as_str().unwrap_or("en_US");
    meta::send_template(&app, &to, name, language, &params).await.map(Json)
}

/// Any message the Cloud API supports (images, documents, lists...), passed on as it is.
async fn send_raw(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> meta::Result<Json<Value>> {
    require(&headers, "x-api-key", app.settings().get("INTERNAL_API_KEY")).await?;
    let mut body = parse(&body)?;
    let to = text_of(&body["to"]);
    if to.is_empty() || !body["type"].is_string() {
        return Err(ApiError::new(400, "\"to\" and \"type\" are required"));
    }
    body["to"] = meta::normalize_number(&to).into();
    meta::send(&app, body).await.map(Json)
}

// ---------- Setup page ----------

async fn read_setup(State(app): State<Arc<App>>, headers: HeaderMap) -> meta::Result<Json<Value>> {
    let cfg = app.settings();
    require(&headers, "x-admin-password", cfg.get("ADMIN_PASSWORD")).await?;
    let fields: Map<String, Value> = EDITABLE
        .iter()
        .map(|&(key, secret)| {
            let value = cfg.get(key);
            let shown = if secret { "" } else { value };
            (key.to_string(), json!({ "set": !value.is_empty(), "locked": cfg.locked(key), "value": shown }))
        })
        .collect();
    let message = app.message.lock().unwrap().clone();
    Ok(Json(json!({
        "fields": fields,
        "connected": app.connected() && app.problem().is_none(),
        "message": message,
        "apiKey": cfg.get("INTERNAL_API_KEY"),
        "verifyToken": cfg.verify_token(),
        "publicUrl": cfg.public_url(),
    })))
}

async fn save_setup(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> meta::Result<Json<Value>> {
    let cfg = app.settings();
    require(&headers, "x-admin-password", cfg.get("ADMIN_PASSWORD")).await?;
    let body = parse(&body)?;
    let url = text_of(&body["publicUrl"]);
    let url = url.trim().trim_end_matches('/');
    if !url.is_empty() && !url.starts_with("https://") {
        return Err(ApiError::new(400, "The public address must start with https://"));
    }
    let forward = text_of(&body["values"]["FORWARD_URL"]);
    if !forward.trim().is_empty()
        && reqwest::Url::parse(forward.trim()).map_or(true, |u| !u.scheme().starts_with("http"))
    {
        return Err(ApiError::new(400, "Your app's address must start with http:// or https://"));
    }
    let values = EDITABLE
        .iter()
        .filter(|(key, _)| !cfg.locked(key))
        .filter_map(|(key, _)| Some((key.to_string(), body["values"][*key].as_str()?.trim().to_string())))
        .collect();
    app.save(values);
    let message = app.connect(Some(url).filter(|u| !u.is_empty())).await?;
    Ok(Json(json!({ "message": message })))
}
