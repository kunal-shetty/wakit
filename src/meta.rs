//! WhatsApp Cloud API (Meta Graph API): sending messages, and connecting the webhook automatically.
use crate::{config::Settings, App};
use reqwest::RequestBuilder;
use serde_json::{json, Value};

#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
    pub details: Value,
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into(), details: Value::Null }
    }
    fn context(mut self, what: &str) -> Self {
        self.message = format!("{what}: {}", self.message);
        self
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// Send a request and read the JSON answer. Used for Meta and for the AI service, which report errors alike.
pub async fn call(request: RequestBuilder) -> Result<Value> {
    // without_url: one Meta call carries the token in its address, which must not reach the logs
    let res = request.send().await.map_err(|e| {
        let e = e.without_url();
        ApiError::new(502, if e.is_timeout() { "no answer in time".into() } else { format!("could not connect ({e})") })
    })?;
    let status = res.status();
    let data: Value = res.json().await.unwrap_or_default();
    if status.is_success() {
        return Ok(data);
    }
    let message = data["error"]["message"].as_str().map(String::from);
    Err(ApiError {
        status: status.as_u16(),
        message: message.unwrap_or_else(|| format!("API error {}", status.as_u16())),
        details: data["error"].clone(),
    })
}

/// WhatsApp wants digits with the country code, e.g. 919876543210.
pub fn normalize_number(to: &str) -> String {
    to.chars().filter(char::is_ascii_digit).collect()
}

/// What a message says, for the list of recent messages.
fn summary(body: &Value) -> String {
    let text = body["text"]["body"].as_str().or(body["interactive"]["body"]["text"].as_str());
    match (text, body["template"]["name"].as_str()) {
        (Some(text), _) => text.to_string(),
        (_, Some(name)) => format!("[template: {name}]"),
        _ => format!("[{}]", body["type"].as_str().unwrap_or("message")),
    }
}

/// Send a message body and note it in the list of recent messages.
pub async fn send(app: &App, body: Value) -> Result<Value> {
    let to = body["to"].as_str().map(String::from);
    let text = summary(&body);
    let result = post(app, body).await;
    if let Some(to) = to {
        match &result {
            Ok(_) => app.note("out", &to, None, &text),
            Err(e) => app.note("failed", &to, None, &e.message),
        }
    }
    if let Err(e) = &result {
        if e.details["code"] == 190 {
            app.set_problem(Some("Meta no longer accepts your access token. Paste a new one.".into()));
        }
    }
    result
}

/// Send any Cloud API message body, or print it in practice mode.
async fn post(app: &App, mut body: Value) -> Result<Value> {
    let cfg = app.settings();
    if cfg.dry_run() {
        println!("[DRY_RUN] would send: {body}");
        return Ok(json!({ "dryRun": true, "messages": [{ "id": "dry-run" }] }));
    }
    let phone = cfg.get("WHATSAPP_PHONE_NUMBER_ID");
    if phone.is_empty() {
        return Err(ApiError::new(503, "No phone number yet. Open the setup page and press Connect."));
    }
    body["messaging_product"] = "whatsapp".into();
    call(app.http.post(cfg.graph(&format!("{phone}/messages"))).bearer_auth(cfg.get("WHATSAPP_TOKEN")).json(&body))
        .await
}

/// Free-form text. Meta only delivers it within 24 hours of the person's last message to you.
pub async fn send_text(app: &App, to: &str, text: &str) -> Result<Value> {
    let to = normalize_number(to);
    let body = json!({ "recipient_type": "individual", "to": to, "type": "text", "text": { "preview_url": true, "body": text } });
    send(app, body).await
}

/// An approved template, needed to message someone first. `params` fills {{1}}, {{2}}... in its body.
pub async fn send_template(app: &App, to: &str, name: &str, language: &str, params: &[String]) -> Result<Value> {
    let mut template = json!({ "name": name, "language": { "code": language } });
    if !params.is_empty() {
        let parameters: Vec<_> = params.iter().map(|p| json!({ "type": "text", "text": p })).collect();
        template["components"] = json!([{ "type": "body", "parameters": parameters }]);
    }
    send(app, json!({ "to": normalize_number(to), "type": "template", "template": template })).await
}

/// Up to 3 quick-reply buttons, as (id, title of at most 20 characters).
pub async fn send_buttons(app: &App, to: &str, text: &str, buttons: &[(&str, &str)]) -> Result<Value> {
    let buttons: Vec<_> =
        buttons.iter().map(|(id, title)| json!({ "type": "reply", "reply": { "id": id, "title": title } })).collect();
    let interactive = json!({ "type": "button", "body": { "text": text }, "action": { "buttons": buttons } });
    send(app, json!({ "to": normalize_number(to), "type": "interactive", "interactive": interactive })).await
}

/// Blue ticks and "typing..." while the bot thinks.
pub async fn mark_read(app: &App, message_id: &str) {
    let body = json!({ "status": "read", "message_id": message_id, "typing_indicator": { "type": "text" } });
    if let Err(e) = send(app, body).await {
        eprintln!("Could not mark a message as read: {}", e.message);
    }
}

/// What Meta says about the saved access token.
#[derive(Clone, Debug)]
pub struct Account {
    pub app_id: String,
    pub waba: String,
    pub phone_name: String,
    /// When the token stops working, in Unix seconds. None means never.
    pub expires_at: Option<i64>,
}

/// Check the keys and find the phone number. Changes nothing at Meta.
pub async fn check(app: &App) -> Result<Account> {
    let cfg = app.settings();
    let (token, secret) = (cfg.get("WHATSAPP_TOKEN"), cfg.get("WHATSAPP_APP_SECRET"));
    if token.is_empty() {
        return Err(ApiError::new(400, "The WhatsApp access token is needed."));
    }
    let get = |path: &str| app.http.get(cfg.graph(path)).bearer_auth(token);

    let meta_app = call(get("app")).await.map_err(|e| e.context("Meta did not accept the access token"))?;
    let app_id = meta_app["id"].as_str().unwrap_or_default().to_string();
    // A token may ask about itself; asking as the app also proves that the secret is right
    let (asker, blame) = match secret {
        "" => (token.to_string(), "access token"),
        _ => (format!("{app_id}|{secret}"), "app secret"),
    };
    let info = call(app.http.get(cfg.graph("debug_token")).query(&[("input_token", token)]).bearer_auth(&asker))
        .await
        .map_err(|e| e.context(&format!("Meta did not accept the {blame}")))?;

    let (waba, phone_id, phone_name) = find_phone(&cfg, &info["data"], get).await?;
    if phone_id != cfg.get("WHATSAPP_PHONE_NUMBER_ID") {
        app.save(vec![("WHATSAPP_PHONE_NUMBER_ID".into(), phone_id)]);
    }
    let expires_at = info["data"]["expires_at"].as_i64().filter(|t| *t > 0);
    Ok(Account { app_id, waba, phone_name, expires_at })
}

/// Point Meta's webhook at `url`. Without the app secret only half of it can be done from here, and the
/// person pastes the address into Meta. Returns whether it is finished, and a sentence about it.
pub async fn connect(app: &App, account: &Account, url: Option<&str>) -> Result<(bool, String)> {
    let cfg = app.settings();
    let Account { app_id, waba, phone_name, .. } = account;
    let Some(url) = url else {
        return Ok((
            false,
            format!(
                "Your keys work, and {phone_name} can send messages. To receive them, this server needs a public https address."
            ),
        ));
    };
    let secret = cfg.get("WHATSAPP_APP_SECRET");
    if !secret.is_empty() {
        let subscription = [
            ("object", "whatsapp_business_account"),
            ("callback_url", &format!("{url}/webhook")),
            ("verify_token", &cfg.verify_token()),
            ("fields", "messages"),
        ];
        let request = app.http.post(cfg.graph(&format!("{app_id}/subscriptions")));
        call(request.bearer_auth(format!("{app_id}|{secret}")).form(&subscription))
            .await
            .map_err(|e| e.context(&format!("Meta could not connect to {url}/webhook")))?;
    }
    call(app.http.post(cfg.graph(&format!("{waba}/subscribed_apps"))).bearer_auth(cfg.get("WHATSAPP_TOKEN")))
        .await
        .map_err(|e| e.context("Meta would not send this account's messages here"))?;
    if secret.is_empty() {
        let token = cfg.verify_token();
        return Ok((false, format!("In Meta, set the callback URL to {url}/webhook and the verify token to {token}")));
    }
    Ok((true, format!("Connected. Message {phone_name} on WhatsApp and the bot will answer.")))
}

/// Finds (business account, phone number id, readable name). Asks for a choice only when there are several.
async fn find_phone(
    cfg: &Settings,
    token_info: &Value,
    get: impl Fn(&str) -> RequestBuilder,
) -> Result<(String, String, String)> {
    let mut wabas: Vec<String> = match cfg.get("WHATSAPP_BUSINESS_ACCOUNT_ID") {
        "" => token_info["granular_scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["scope"].as_str().is_some_and(|s| s.starts_with("whatsapp_business_")))
            .flat_map(|s| s["target_ids"].as_array().cloned().unwrap_or_default())
            .filter_map(|id| id.as_str().map(String::from))
            .collect(),
        id => vec![id.to_string()],
    };
    wabas.sort();
    wabas.dedup();
    if wabas.is_empty() {
        let text = "Meta does not say which WhatsApp account this token is for. Add the WhatsApp Business Account ID under Advanced.";
        return Err(ApiError { status: 400, message: text.into(), details: json!({ "needs": "account" }) });
    }

    let wanted = cfg.get("WHATSAPP_PHONE_NUMBER_ID");
    let mut phones = Vec::new();
    for waba in &wabas {
        let list = call(get(&format!("{waba}/phone_numbers")))
            .await
            .map_err(|e| e.context(&format!("Could not list the phone numbers of account {waba}")))?;
        for p in list["data"].as_array().into_iter().flatten() {
            let id = p["id"].as_str().unwrap_or_default().to_string();
            let name = p["display_phone_number"].as_str().unwrap_or(&id).to_string();
            if wanted.is_empty() || wanted == id {
                phones.push((waba.clone(), id, name));
            }
        }
    }
    match phones.len() {
        1 => Ok(phones.remove(0)),
        0 if wanted.is_empty() => {
            Err(ApiError::new(400, "This WhatsApp account has no phone number yet. Add one in Meta first."))
        }
        0 => Err(ApiError::new(400, format!("Phone number ID {wanted} is not in this WhatsApp account."))),
        _ => {
            let list: Vec<_> = phones.iter().map(|(_, id, name)| format!("{name} (ID {id})")).collect();
            let message = format!("You have several numbers. Put the ID of one under Advanced: {}", list.join(", "));
            let phones: Vec<_> = phones.iter().map(|(_, id, name)| json!({ "id": id, "name": name })).collect();
            Err(ApiError { status: 400, message, details: json!({ "needs": "phone", "phones": phones }) })
        }
    }
}
