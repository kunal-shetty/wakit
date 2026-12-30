//! Settings. A value comes from, in order: the environment, a `.env` file, or what the setup page saved.
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::PathBuf,
};

/// What the setup page may change: (key, is it a secret?). Secrets are never sent back to the page.
pub const EDITABLE: [(&str, bool); 9] = [
    ("WHATSAPP_TOKEN", true),
    ("WHATSAPP_APP_SECRET", true),
    ("GROQ_API_KEY", true),
    ("WHATSAPP_PHONE_NUMBER_ID", false),
    ("WHATSAPP_BUSINESS_ACCOUNT_ID", false),
    ("FORWARD_URL", false),
    ("BOT_NAME", false),
    ("BOT_CONTEXT", false),
    ("GROQ_MODEL", false),
];

#[derive(Clone, Default)]
pub struct Settings {
    env: HashMap<String, String>,
    saved: BTreeMap<String, String>,
    path: Option<PathBuf>,
}

impl Settings {
    pub fn load() -> Self {
        let mut env = std::fs::read_to_string(".env").map(|t| parse_env(&t)).unwrap_or_default();
        env.extend(std::env::vars().filter(|(_, v)| !v.trim().is_empty()));
        let dir = env.get("DATA_DIR").cloned().unwrap_or_else(|| ".".into());
        Self::open(env, PathBuf::from(dir)).unwrap_or_else(|problem| {
            eprintln!("{problem}");
            std::process::exit(1)
        })
    }

    /// Settings kept only in `dir`, ignoring the environment. For the desktop app.
    pub fn in_folder(dir: PathBuf) -> Result<Self, String> {
        Self::open(HashMap::new(), dir)
    }

    fn open(env: HashMap<String, String>, dir: PathBuf) -> Result<Self, String> {
        let path = dir.join("wakit-data.json");
        let saved = match std::fs::read_to_string(&path) {
            // Stop here: carrying on would overwrite the file and lose the saved keys.
            Ok(t) => serde_json::from_str(&t)
                .map_err(|e| format!("{} is damaged ({e}). Fix or remove it, then start again.", path.display()))?,
            Err(_) => BTreeMap::new(),
        };
        let mut s = Self { env, saved, path: Some(path) };
        s.fill_generated();
        Ok(s)
    }

    /// Settings held in memory only.
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        let env = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let mut s = Self { env, ..Default::default() };
        s.fill_generated();
        s
    }

    fn fill_generated(&mut self) {
        let new: Vec<_> = ["ADMIN_PASSWORD", "INTERNAL_API_KEY"]
            .into_iter()
            .filter(|k| self.get(k).is_empty())
            .map(|k| (k.to_string(), random_key()))
            .collect();
        if !new.is_empty() {
            if let Err(e) = self.save(new) {
                eprintln!("Could not save settings ({e}); they will be lost on restart");
            }
        }
    }

    /// The value, or "" when it is not set. Placeholders from `.env.example` count as not set.
    pub fn get(&self, key: &str) -> &str {
        let real = |v: &&String| !v.trim().is_empty() && !v.starts_with("change-me");
        let found = self.env.get(key).filter(real).or_else(|| self.saved.get(key).filter(real));
        found.map_or("", |v| v.trim())
    }

    fn or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        Some(self.get(key)).filter(|v| !v.is_empty()).unwrap_or(default)
    }

    /// Set by the host or `.env`, so the setup page cannot change it.
    pub fn locked(&self, key: &str) -> bool {
        self.env.get(key).is_some_and(|v| !v.trim().is_empty() && !v.starts_with("change-me"))
    }

    pub fn save(&mut self, values: Vec<(String, String)>) -> io::Result<()> {
        self.saved.extend(values);
        let Some(path) = &self.path else { return Ok(()) };
        let tmp = path.with_extension("tmp");
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        io::Write::write_all(&mut open.open(&tmp)?, &serde_json::to_vec_pretty(&self.saved)?)?;
        std::fs::rename(tmp, path)
    }

    pub fn dry_run(&self) -> bool {
        self.get("DRY_RUN") == "true" || self.get("WHATSAPP_TOKEN").is_empty()
    }
    pub fn ai_enabled(&self) -> bool {
        self.get("AI_ENABLED") != "false" && !self.get("GROQ_API_KEY").is_empty()
    }
    pub fn bot_name(&self) -> &str {
        self.or("BOT_NAME", "Assistant")
    }
    pub fn bot_context(&self) -> &str {
        self.or("BOT_CONTEXT", "You are a friendly, helpful WhatsApp assistant.")
    }
    pub fn model(&self) -> &str {
        self.or("GROQ_MODEL", "openai/gpt-oss-120b")
    }
    /// Any service with an OpenAI-style chat API works here.
    pub fn ai_url(&self) -> String {
        format!("{}/chat/completions", self.or("AI_BASE_URL", "https://api.groq.com/openai/v1"))
    }
    pub fn graph(&self, path: &str) -> String {
        let base = self.or("GRAPH_BASE_URL", "https://graph.facebook.com");
        format!("{base}/{}/{path}", self.or("GRAPH_API_VERSION", "v23.0"))
    }
    pub fn host(&self) -> &str {
        self.or("HOST", "127.0.0.1")
    }
    pub fn port(&self) -> u16 {
        self.get("PORT").parse().unwrap_or(3000)
    }

    /// The word Meta repeats back when it checks the webhook. Derived from the keys, so nobody has to
    /// invent one and it stays the same after a redeploy.
    pub fn verify_token(&self) -> String {
        match self.get("WHATSAPP_VERIFY_TOKEN") {
            "" => {
                let key = self.or("WHATSAPP_APP_SECRET", self.get("INTERNAL_API_KEY"));
                let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("any key length");
                mac.update(b"wakit webhook verify token");
                hex(&mac.finalize().into_bytes()[..16])
            }
            set => set.to_string(),
        }
    }

    /// This server's public https address, when the host tells us.
    pub fn public_url(&self) -> Option<String> {
        let railway = self.get("RAILWAY_PUBLIC_DOMAIN");
        let url = match self.or("PUBLIC_URL", self.get("RENDER_EXTERNAL_URL")) {
            "" if !railway.is_empty() => format!("https://{railway}"),
            url => url.to_string(),
        };
        url.starts_with("https://").then(|| url.trim_end_matches('/').to_string())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn random_key() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system can make random numbers");
    hex(&b)
}

fn parse_env(text: &str) -> HashMap<String, String> {
    let line = |l: &str| {
        let l = l.trim().trim_start_matches("export ");
        let (k, v) = l.split_once('=').filter(|_| !l.starts_with('#'))?;
        let v = v.trim();
        let quoted = v.chars().next().filter(|q| "\"'`".contains(*q));
        let v = match quoted.and_then(|q| v[1..].split_once(q)) {
            Some((inside, _)) => inside,
            None if v.starts_with('#') => "",
            None => v.split(" #").next().unwrap_or("").trim(),
        };
        Some((k.trim().to_string(), v.to_string()))
    };
    text.trim_start_matches('\u{feff}').lines().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_env_files() {
        let e = parse_env("# note\nA=one two # why\nB=\"x # y\"\r\nC=\nexport D='z'\nE=a=b\nF= # empty");
        assert_eq!(e["A"], "one two");
        assert_eq!(e["B"], "x # y");
        assert_eq!((e["C"].as_str(), e["D"].as_str(), e["E"].as_str(), e["F"].as_str()), ("", "z", "a=b", ""));
        assert_eq!(e.len(), 6);
    }

    #[test]
    fn placeholders_are_replaced_by_random_keys() {
        let s = Settings::from_pairs(&[("INTERNAL_API_KEY", "change-me-internal-key")]);
        assert_eq!(s.get("INTERNAL_API_KEY").len(), 32);
        assert!(!s.locked("INTERNAL_API_KEY"));
    }

    #[test]
    fn finds_the_public_address() {
        let url = |k, v| Settings::from_pairs(&[(k, v)]).public_url();
        assert_eq!(url("RENDER_EXTERNAL_URL", "https://a.onrender.com/").unwrap(), "https://a.onrender.com");
        assert_eq!(url("RAILWAY_PUBLIC_DOMAIN", "a.up.railway.app").unwrap(), "https://a.up.railway.app");
        assert_eq!(url("PUBLIC_URL", "http://localhost:3000"), None);
    }
}
