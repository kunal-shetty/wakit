//! Runs the real server against a pretend Meta and a pretend AI service.
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use wakit::{config::Settings, router, sign, App};

#[derive(Clone, Debug)]
struct Call {
    path: String,
    auth: String,
    body: String,
}
type Calls = Arc<Mutex<Vec<Call>>>;

async fn fake(
    State(calls): State<Calls>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> (StatusCode, Json<Value>) {
    let path = format!("{method} {uri}");
    let body = String::from_utf8_lossy(&body).to_string();
    let auth = headers.get("authorization").map_or("", |v| v.to_str().unwrap()).to_string();
    calls.lock().unwrap().push(Call { path: path.clone(), auth: auth.clone(), body: body.clone() });
    if path == "POST /yourapp" {
        assert_eq!(headers["x-wakit-signature"], sign("key", body.as_bytes()));
        // Down for the first try, to check that it is tried again
        if body.contains("flaky") && calls.lock().unwrap().iter().filter(|c| c.path == path).count() == 1 {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({})));
        }
    }
    let fail = |code, text: &str| (StatusCode::from_u16(code).unwrap(), Json(json!({ "error": { "message": text } })));
    if auth == "Bearer bad" {
        return fail(401, "Invalid OAuth access token");
    }
    if body.contains("break the ai") && path.contains("chat") || body.contains("too late") && path.contains("messages")
    {
        return fail(400, "nope");
    }
    let answer = match path.as_str() {
        "POST /ai/chat/completions" => json!({ "choices": [{ "message": { "content": " AI says hi " } }] }),
        "POST /yourapp" if body.contains("order") => json!({ "reply": "Order 42 is on its way" }),
        "POST /yourapp" if body.contains("quiet") => json!({ "reply": false }),
        "GET /v23.0/app" => json!({ "id": "APP" }),
        p if p.starts_with("GET /v23.0/debug_token") => {
            json!({ "data": { "granular_scopes": [{ "scope": "whatsapp_business_management", "target_ids": ["WABA"] }] } })
        }
        "GET /v23.0/WABA/phone_numbers" => json!({ "data": [{ "id": "PHONE", "display_phone_number": "+1 555" }] }),
        "GET /v23.0/TWO/phone_numbers" => json!({ "data": [{ "id": "P1" }, { "id": "P2" }] }),
        _ => json!({ "success": true, "messages": [{ "id": "wamid.out" }] }),
    };
    (StatusCode::OK, Json(answer))
}

struct Bot {
    url: String,
    calls: Calls,
    http: reqwest::Client,
}

async fn listen(router: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async { axum::serve(l, router).await.unwrap() });
    url
}

const KEYS: [(&str, &str); 4] = [
    ("WHATSAPP_TOKEN", "tok"),
    ("WHATSAPP_APP_SECRET", "shh"),
    ("GROQ_API_KEY", "gsk"),
    ("WHATSAPP_PHONE_NUMBER_ID", "PHONE"),
];

impl Bot {
    async fn start(extra: &[(&str, &str)]) -> Self {
        let calls = Calls::default();
        let fake_url = listen(Router::new().fallback(fake).with_state(calls.clone())).await;
        let ai = format!("{fake_url}/ai");
        let mut all = vec![("GRAPH_BASE_URL", fake_url.as_str()), ("AI_BASE_URL", &ai)];
        all.extend([("ADMIN_PASSWORD", "admin"), ("INTERNAL_API_KEY", "key")]);
        all.extend(extra);
        let your_app = format!("{fake_url}/yourapp");
        for (_, value) in all.iter_mut().filter(|(key, _)| *key == "FORWARD_URL") {
            *value = &your_app; // its address is only known now
        }
        let url = listen(router(App::new(Settings::from_pairs(&all)))).await;
        Self { url, calls, http: reqwest::Client::new() }
    }

    async fn post(&self, path: &str, header: (&str, &str), body: Value) -> (u16, Value) {
        let r = self.http.post(format!("{}{path}", self.url)).header(header.0, header.1).body(body.to_string());
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or_default())
    }

    async fn incoming(&self, id: &str, msg: Value) -> u16 {
        let mut msg = msg;
        msg["id"] = id.into();
        msg["from"] = "9100".into();
        let body = json!({ "object": "whatsapp_business_account", "entry": [{ "changes": [{ "value": { "messages": [msg] } }] }] });
        self.post("/webhook", ("x-hub-signature-256", &sign("shh", body.to_string().as_bytes())), body).await.0
    }

    async fn text(&self, id: &str, text: &str) -> u16 {
        self.incoming(id, json!({ "type": "text", "text": { "body": text } })).await
    }

    fn matching(&self, part: &str) -> Vec<Call> {
        self.calls.lock().unwrap().iter().filter(|c| c.path.contains(part)).cloned().collect()
    }

    /// Bodies sent to WhatsApp, leaving out read receipts, once there are `n`.
    async fn sent(&self, n: usize) -> Vec<Value> {
        for _ in 0..100 {
            let all: Vec<Value> =
                self.matching("/messages").iter().map(|c| serde_json::from_str(&c.body).unwrap()).collect();
            let sent: Vec<Value> = all.into_iter().filter(|b| b["status"].is_null()).collect();
            if sent.len() >= n {
                return sent;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("expected {n} messages, calls were {:?}", self.calls.lock().unwrap());
    }
}

#[tokio::test]
async fn answers_with_ai_and_remembers_the_chat() {
    let bot = Bot::start(&KEYS).await;
    assert_eq!(bot.text("1", "what do you sell?").await, 200);
    let sent = bot.sent(1).await;
    assert_eq!(sent[0]["text"]["body"], "AI says hi");
    assert_eq!((&sent[0]["to"], &sent[0]["messaging_product"]), (&json!("9100"), &json!("whatsapp")));

    bot.text("1", "what do you sell?").await; // Meta repeats itself: ignored
    bot.text("2", "and prices?").await;
    bot.sent(2).await;
    let ai = bot.matching("/ai/");
    assert_eq!(ai.len(), 2);
    let second: Value = serde_json::from_str(&ai[1].body).unwrap();
    let said: Vec<_> =
        second["messages"].as_array().unwrap().iter().skip(1).map(|m| m["content"].as_str().unwrap()).collect();
    assert_eq!(said, ["what do you sell?", "AI says hi", "and prices?"]);
    assert_eq!(second["reasoning_effort"], "low");

    bot.text("3", "Reset").await;
    assert_eq!(bot.sent(3).await[2]["text"]["body"], "Conversation cleared. Ask me anything!");
    bot.text("4", "hey").await;
    bot.sent(4).await;
    assert!(!bot.matching("/ai/")[2].body.contains("prices"));
}

#[tokio::test]
async fn menu_pictures_and_ai_trouble() {
    let bot = Bot::start(&KEYS).await;
    bot.text("1", "MENU ").await;
    assert_eq!(bot.sent(1).await[0]["interactive"]["action"]["buttons"][2]["reply"]["title"], "Start over");
    bot.incoming("2", json!({ "type": "image" })).await;
    assert!(bot.sent(2).await[1]["text"]["body"].as_str().unwrap().starts_with("I can only read text"));
    bot.incoming(
        "3",
        json!({ "type": "interactive", "interactive": { "button_reply": { "title": "Talk to a human" } } }),
    )
    .await;
    assert!(bot.sent(3).await[2]["text"]["body"].as_str().unwrap().starts_with("Got it!"));
    bot.text("4", "hello, break the ai").await;
    assert!(bot.sent(4).await[3]["text"]["body"].as_str().unwrap().starts_with("Hi! I'm Assistant"));
}

#[tokio::test]
async fn your_app_answers_first_then_the_ai() {
    let bot = Bot::start(&[&KEYS[..], &[("FORWARD_URL", "")]].concat()).await;
    bot.text("1", "where is my order?").await;
    assert_eq!(bot.sent(1).await[0]["text"]["body"], "Order 42 is on its way");
    let event: Value = serde_json::from_str(&bot.matching("/yourapp")[0].body).unwrap();
    assert_eq!((&event["from"], &event["text"]), (&json!("9100"), &json!("where is my order?")));

    bot.text("2", "quiet please").await;
    bot.text("3", "anything else").await; // your app has no reply, so the AI answers
    assert_eq!(bot.sent(2).await[1]["text"]["body"], "AI says hi");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(bot.sent(2).await.len(), 2, "quiet was not answered");
    assert_eq!(bot.matching("/ai/").len(), 1);
}

#[tokio::test]
async fn forwards_statuses_and_retries_without_the_ai() {
    let keys = [KEYS[0], KEYS[1], KEYS[3], ("FORWARD_URL", "")];
    let bot = Bot::start(&keys).await;
    bot.text("1", "flaky order").await;
    assert_eq!(bot.sent(1).await[0]["text"]["body"], "Order 42 is on its way");
    assert_eq!(bot.matching("/yourapp").len(), 2);

    bot.text("2", "menu").await; // no reply from your app and no AI: stay silent
    let status = json!({ "id": "w", "status": "failed", "recipient_id": "9100", "errors": [{ "title": "Too late" }] });
    let body = json!({ "object": "whatsapp_business_account", "entry": [{ "changes": [{ "value": { "statuses": [status] } }] }] });
    bot.post("/webhook", ("x-hub-signature-256", &sign("shh", body.to_string().as_bytes())), body).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(bot.matching("/yourapp").iter().any(|c| c.body.contains("Too late")));
    assert_eq!(bot.sent(1).await.len(), 1);
}

#[tokio::test]
async fn webhook_checks_who_is_calling() {
    let bot = Bot::start(&KEYS).await;
    assert_eq!(bot.post("/webhook", ("x-hub-signature-256", "sha256=00"), json!({})).await.0, 401);
    assert_eq!(bot.post("/webhook", ("x-other", ""), json!({})).await.0, 401);
    let token = Settings::from_pairs(&KEYS).verify_token();
    let get = |t: String| {
        bot.http.get(format!("{}/webhook?hub.mode=subscribe&hub.challenge=42&hub.verify_token={t}", bot.url)).send()
    };
    assert_eq!(get("wrong".into()).await.unwrap().status(), 403);
    assert_eq!(get(token).await.unwrap().text().await.unwrap(), "42");
}

#[tokio::test]
async fn send_api() {
    let bot = Bot::start(&KEYS).await;
    let hello = json!({ "to": "+91 98-76", "message": "hi" });
    assert_eq!(bot.post("/api/send", ("x-api-key", "wrong"), hello.clone()).await.0, 401);
    let key = ("x-api-key", "key");
    assert_eq!(bot.post("/api/send", key, json!({ "to": "1" })).await.0, 400);
    assert_eq!(bot.post("/api/send", key, hello).await.0, 200);
    let template = json!({ "to": 919876, "template": "otp", "params": ["Kunal", 42] });
    assert_eq!(bot.post("/api/send-template", key, template).await.0, 200);
    let (status, body) = bot.post("/api/send", key, json!({ "to": "1", "message": "too late" })).await;
    assert_eq!((status, &body["error"]), (400, &json!("nope")));

    let image = json!({ "to": "+1 2", "type": "image", "image": { "link": "https://x/y.png" } });
    assert_eq!(bot.post("/api/send-raw", key, image).await.0, 200);
    assert_eq!(bot.post("/api/send-raw", key, json!([1])).await.0, 400);

    let sent = bot.sent(4).await;
    assert_eq!((&sent[3]["to"], &sent[3]["image"]["link"]), (&json!("12"), &json!("https://x/y.png")));
    assert_eq!(sent[0]["to"], "919876");
    assert_eq!(sent[1]["to"], "919876");
    assert_eq!(sent[1]["template"]["components"][0]["parameters"][1]["text"], "42");
}

#[tokio::test]
async fn setup_connects_everything_from_two_keys() {
    let bot = Bot::start(&[]).await;
    let admin = ("x-admin-password", "admin");
    let values = json!({ "WHATSAPP_TOKEN": " tok ", "WHATSAPP_APP_SECRET": "shh", "ADMIN_PASSWORD": "hacked" });
    let body = json!({ "values": values, "publicUrl": "https://bot.example/" });
    assert_eq!(bot.post("/api/setup", ("x-admin-password", "guess"), body.clone()).await.0, 401);
    let (status, answer) = bot.post("/api/setup", admin, body).await;
    assert_eq!(status, 200, "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("+1 555"));

    let sub = &bot.matching("/APP/subscriptions")[0];
    assert_eq!(sub.auth, "Bearer APP|shh");
    assert!(sub.body.contains("callback_url=https%3A%2F%2Fbot.example%2Fwebhook"), "{}", sub.body);
    assert_eq!(bot.matching("POST /v23.0/WABA/subscribed_apps")[0].auth, "Bearer tok");

    // The page can see that keys are saved, but not the keys; and the password did not change
    let page = bot.http.get(format!("{}/api/setup", bot.url)).header(admin.0, admin.1).send().await.unwrap();
    let page = page.text().await.unwrap();
    assert!(!page.contains("\"tok\"") && !page.contains("shh"));
    let page: Value = serde_json::from_str(&page).unwrap();
    assert_eq!(page["fields"]["WHATSAPP_TOKEN"]["set"], true);
    assert_eq!(page["fields"]["WHATSAPP_PHONE_NUMBER_ID"]["value"], "PHONE");
    assert_eq!(page["connected"], true);
}

#[tokio::test]
async fn setup_explains_problems() {
    let bot = Bot::start(&[]).await;
    let admin = ("x-admin-password", "admin");
    let try_it =
        |values: Value, url: &'static str| bot.post("/api/setup", admin, json!({ "values": values, "publicUrl": url }));
    let error = |r: (u16, Value)| r.1["error"].as_str().unwrap_or_default().to_string();
    assert!(error(try_it(json!({}), "").await).contains("access token is needed"));
    assert!(error(try_it(json!({}), "http://x").await).contains("https://"));
    assert!(error(try_it(json!({ "FORWARD_URL": "ftp://x" }), "").await).contains("Your app's address"));
    let bad = json!({ "WHATSAPP_TOKEN": "bad", "WHATSAPP_APP_SECRET": "shh" });
    assert!(error(try_it(bad, "").await).contains("did not accept the access token"));
    let two = json!({ "WHATSAPP_TOKEN": "tok", "WHATSAPP_BUSINESS_ACCOUNT_ID": "TWO" });
    assert!(error(try_it(two, "").await).contains("ID P2"));
    let (_, ok) = try_it(json!({ "WHATSAPP_PHONE_NUMBER_ID": "P2" }), "").await;
    assert!(ok["message"].as_str().unwrap().contains("needs a public https address"));
    assert!(bot.matching("subscriptions").is_empty());
}

#[tokio::test]
async fn connects_by_hand_without_the_app_secret() {
    let calls = Calls::default();
    let fake_url = listen(Router::new().fallback(fake).with_state(calls.clone())).await;
    let app = App::new(Settings::from_pairs(&[("GRAPH_BASE_URL", &fake_url), ("WHATSAPP_TOKEN", "tok")]));
    let url = listen(wakit::public_router(app.clone())).await;
    app.connect(Some("https://me.example")).await.unwrap();
    assert_eq!(app.account().unwrap().phone_name, "+1 555");
    let paths: Vec<_> = calls.lock().unwrap().iter().map(|c| c.path.clone()).collect();
    assert!(paths.contains(&"POST /v23.0/WABA/subscribed_apps".to_string()));
    assert!(!paths.iter().any(|p| p.contains("subscriptions")));
    assert!(!app.connected());

    // Meta checks the address the person pasted
    let token = app.settings().verify_token();
    let check = format!("{url}/webhook?hub.mode=subscribe&hub.challenge=7&hub.verify_token={token}");
    assert_eq!(reqwest::get(check).await.unwrap().text().await.unwrap(), "7");
    assert!(app.connected());
    // The setup page is not on the internet
    for path in ["/", "/api/setup"] {
        assert_eq!(reqwest::get(format!("{url}{path}")).await.unwrap().status(), 404);
    }
    app.set_address(Some("https://moved.example".into()));
    assert!(!app.connected());
}
