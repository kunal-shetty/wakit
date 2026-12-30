//! Decides how to answer an incoming WhatsApp message.
use crate::{
    forward,
    meta::{self, call, Result},
    App,
};
use serde_json::{json, Value};
use std::sync::Arc;

const MAX_HISTORY: usize = 20; // messages remembered per person
const MAX_CHATS: usize = 5000; // people remembered at once
const MAX_TEXT: usize = 4000; // WhatsApp refuses texts over 4096 characters

fn keyword_reply(text: &str, bot_name: &str) -> String {
    let t = text.trim().to_lowercase();
    let first = t.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
    let is_hi = first.strip_prefix('h').is_some_and(|i| !i.is_empty() && i.chars().all(|c| c == 'i'));
    if is_hi || first == "hello" || first == "hey" {
        format!("Hi! I'm {bot_name}. Type *menu* to see what I can do.")
    } else if t.contains("help") {
        "Type *menu* for options, or just ask me a question.".into()
    } else if t.contains("thank") {
        "You're welcome! 😊".into()
    } else {
        "Thanks for your message! We'll get back to you soon. Type *menu* for options.".into()
    }
}

/// The text of any message type the bot can read; None for images, audio, stickers and so on.
fn extract_text(msg: &Value) -> Option<&str> {
    let text = match msg["type"].as_str()? {
        "text" => &msg["text"]["body"],
        "interactive" => match &msg["interactive"]["button_reply"]["title"] {
            Value::Null => &msg["interactive"]["list_reply"]["title"],
            title => title,
        },
        "button" => &msg["button"]["text"],
        _ => return None,
    };
    text.as_str().filter(|t| !t.is_empty())
}

/// Your app gets the message first and may answer it. Otherwise the AI does, if it is on.
pub async fn handle_incoming(app: Arc<App>, msg: Value, name: Option<String>) {
    let (Some(id), Some(from)) = (msg["id"].as_str(), msg["from"].as_str()) else { return };
    if !app.first_time(id) {
        return; // Meta can deliver the same message twice
    }
    let text = extract_text(&msg);
    let kind = msg["type"].as_str().unwrap_or("?");
    println!("<- {} ({from}) [{kind}]: {}", name.as_deref().unwrap_or(from), text.unwrap_or("(no text)"));

    app.note("in", from, name.as_deref(), text.unwrap_or(&format!("[{kind}]")));

    let (reader, message_id) = (app.clone(), id.to_string());
    tokio::spawn(async move { meta::mark_read(&reader, &message_id).await });

    let cfg = app.settings();
    let mut answer_here = true;
    if !cfg.get("FORWARD_URL").is_empty() {
        let event = json!({
            "type": "message",
            "id": id,
            "from": from,
            "name": name,
            "kind": kind,
            "text": text,
            "timestamp": msg["timestamp"],
            "raw": msg,
        });
        let reply = forward::deliver(&app, &event).await.map(|r| r["reply"].clone()).unwrap_or_default();
        if let Some(reply) = reply.as_str().filter(|r| !r.trim().is_empty()) {
            println!("-> {from} (from your app): {reply}");
            if let Err(e) = send_long(&app, from, reply).await {
                eprintln!("Could not answer {from}: {} {}", e.message, e.details);
            }
            return;
        }
        // "reply": false means "say nothing". Without the AI, your app does all the talking.
        answer_here = reply != false && cfg.ai_enabled();
    }
    if !answer_here {
        return;
    }
    if let Err(e) = answer(&app, from, text).await {
        eprintln!("Could not answer {from}: {} {}", e.message, e.details);
    }
}

async fn answer(app: &App, from: &str, text: Option<&str>) -> Result<()> {
    let Some(text) = text else {
        meta::send_text(app, from, "I can only read text messages for now. Please type your question 🙂").await?;
        return Ok(());
    };
    let fixed = match text.trim().to_lowercase().as_str() {
        "menu" => {
            let buttons = [("about", "About the project"), ("contact", "Talk to a human"), ("reset", "Start over")];
            meta::send_buttons(app, from, "What would you like to do?", &buttons).await?;
            return Ok(());
        }
        "reset" => {
            app.forget(from);
            Some("Conversation cleared. Ask me anything!")
        }
        "start over" => {
            app.forget(from);
            Some("Fresh start! What can I help you with?")
        }
        "talk to a human" => Some("Got it! A team member will reply to you here shortly."),
        _ => None,
    };
    if let Some(reply) = fixed {
        meta::send_text(app, from, reply).await?;
        return Ok(());
    }

    let cfg = app.settings();
    let mut reply = None;
    if cfg.ai_enabled() {
        match ai_reply(app, from, text).await {
            Ok(r) => reply = Some(r),
            Err(e) => eprintln!("AI reply failed, using a keyword reply: {}", e.message),
        }
    }
    let reply = reply.unwrap_or_else(|| keyword_reply(text, cfg.bot_name()));
    println!("-> {from}: {reply}");
    send_long(app, from, &reply).await
}

async fn send_long(app: &App, to: &str, text: &str) -> Result<()> {
    let chars: Vec<char> = text.chars().collect();
    for part in chars.chunks(MAX_TEXT) {
        meta::send_text(app, to, &part.iter().collect::<String>()).await?;
    }
    Ok(())
}

async fn ai_reply(app: &App, from: &str, text: &str) -> Result<String> {
    let cfg = app.settings();
    let chat = app.chat(from, MAX_CHATS);
    // Held until the answer arrives, so two quick messages from one person are answered in turn
    let mut history = chat.lock().await;

    let system = format!(
        "{}\n\nYour name is {}. You are chatting with people on WhatsApp.\n\
        Keep replies short (1-4 sentences) and conversational, like a real WhatsApp chat.\n\
        WhatsApp formatting only: *bold*, _italic_, plain \"-\" lists. No markdown headings, tables or links in brackets.\n\
        If you don't know something about the project, say so honestly instead of guessing.",
        cfg.bot_context(),
        cfg.bot_name()
    );
    let question = json!({ "role": "user", "content": text });
    let mut messages = vec![json!({ "role": "system", "content": system })];
    messages.extend(history.iter().cloned());
    messages.push(question.clone());

    let mut body = json!({ "model": cfg.model(), "messages": messages, "max_completion_tokens": 2000 });
    if cfg.model().starts_with("openai/gpt-oss") {
        body["reasoning_effort"] = "low".into(); // quick chat replies
        body["include_reasoning"] = false.into();
    }
    let data = call(app.http.post(cfg.ai_url()).bearer_auth(cfg.get("GROQ_API_KEY")).json(&body)).await?;
    let reply = data["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();

    history.push(question);
    history.push(json!({ "role": "assistant", "content": if reply.is_empty() { "..." } else { &reply } }));
    // Questions and answers are stored in pairs, so dropping pairs keeps a question first
    while history.len() > MAX_HISTORY {
        history.drain(..2);
    }
    Ok(if reply.is_empty() { "Sorry, I could not come up with a reply.".into() } else { reply })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_replies() {
        for hi in ["hi", " Hiii!", "hello there", "HEY"] {
            assert!(keyword_reply(hi, "Mochi").starts_with("Hi! I'm Mochi"), "{hi}");
        }
        assert!(keyword_reply("history", "M").starts_with("Thanks for your message"));
        assert!(keyword_reply("h", "M").starts_with("Thanks for your message"));
        assert!(keyword_reply("please help", "M").starts_with("Type *menu*"));
        assert!(keyword_reply("ok thanks", "M").starts_with("You're welcome"));
    }
}
