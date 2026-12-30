//! The public https address. ngrok runs inside the app, and requests go straight to the router: nothing
//! listens on localhost.
use axum::Router;
use futures_util::TryStreamExt;
use ngrok::{config::TunnelBuilder, tunnel::EndpointInfo, tunnel::HttpTunnel, Error as _, Session};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::Notify;

#[derive(Debug)]
pub struct TunnelError {
    pub message: String,
    /// Trying again with the same token will not help.
    pub bad_token: bool,
}

pub struct Tunnel {
    _session: Session, // the tunnel closes when this is dropped
    listener: HttpTunnel,
}

impl Tunnel {
    pub async fn open(token: &str) -> Result<Self, TunnelError> {
        let fail = |message: &str, bad_token| TunnelError { message: message.into(), bad_token };
        let explain = |code: Option<&str>, message: String| match code {
            Some("ERR_NGROK_105" | "ERR_NGROK_106" | "ERR_NGROK_107") => {
                fail("ngrok did not accept this token. Copy the whole Authtoken and paste it again.", true)
            }
            Some("ERR_NGROK_108") => fail(
                "ngrok is already running somewhere else with this account. Close it there; wakit will try again.",
                false,
            ),
            Some("ERR_NGROK_334") => fail(
                "Your address is being used by another program. Close the other ngrok; wakit will try again.",
                false,
            ),
            Some(code) => TunnelError { message: format!("ngrok says: {message} ({code})"), bad_token: false },
            None => fail("Could not reach ngrok. Check your internet connection.", false),
        };
        let opening = async {
            let session =
                Session::builder().authtoken(token).connect().await.map_err(|e| explain(e.error_code(), e.msg()))?;
            let listener = session.http_endpoint().listen().await.map_err(|e| explain(e.error_code(), e.msg()))?;
            Ok(Self { _session: session, listener })
        };
        tokio::time::timeout(Duration::from_secs(25), opening)
            .await
            .unwrap_or_else(|_| Err(explain(None, String::new())))
    }

    pub fn url(&self) -> String {
        self.listener.url().trim_end_matches('/').to_string()
    }

    /// Answer requests until the tunnel closes.
    pub async fn serve(self, router: Router) {
        let closed = Arc::new(Notify::new());
        let incoming = Incoming { listener: self.listener, closed: closed.clone() };
        tokio::select! {
            _ = axum::serve(incoming, router) => {}
            _ = closed.notified() => {}
        }
    }
}

struct Incoming {
    listener: HttpTunnel,
    closed: Arc<Notify>,
}

impl axum::serve::Listener for Incoming {
    type Io = ngrok::conn::EndpointConn;
    type Addr = ();

    async fn accept(&mut self) -> (Self::Io, ()) {
        if let Ok(Some(connection)) = self.listener.try_next().await {
            return (connection, ());
        }
        self.closed.notify_one();
        std::future::pending().await
    }

    fn local_addr(&self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The token of an ngrok that is already set up on this computer.
pub fn token_on_this_computer() -> Option<String> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let path = if cfg!(windows) {
        folder("LOCALAPPDATA")?.join("ngrok")
    } else if cfg!(target_os = "macos") {
        folder("HOME")?.join("Library/Application Support/ngrok")
    } else {
        folder("XDG_CONFIG_HOME").or_else(|| Some(folder("HOME")?.join(".config")))?.join("ngrok")
    };
    find_token(&std::fs::read_to_string(path.join("ngrok.yml")).ok()?)
}

fn find_token(config: &str) -> Option<String> {
    let value = config.lines().find_map(|l| l.trim().strip_prefix("authtoken:"))?;
    let value = value.split(" #").next()?.trim().trim_matches(['"', '\'']);
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ngrok_config() {
        assert_eq!(find_token("version: \"3\"\nagent:\n    authtoken: abc_1\n").as_deref(), Some("abc_1"));
        assert_eq!(find_token("authtoken: \"x\" # mine").as_deref(), Some("x"));
        assert_eq!(find_token("version: 3\n# authtoken: old\nauthtoken:\n"), None);
    }

    /// Uses the ngrok account on this computer: cargo test -p wakit-desktop -- --ignored
    #[tokio::test]
    #[ignore = "needs an ngrok account"]
    async fn real_tunnel_keeps_its_address() {
        let token = token_on_this_computer().expect("ngrok is set up");
        let mut addresses = Vec::new();
        for _ in 0..2 {
            let tunnel = Tunnel::open(&token).await.unwrap();
            let url = tunnel.url();
            let app = wakit::App::new(wakit::config::Settings::from_pairs(&[]));
            let server = tokio::spawn(tunnel.serve(wakit::public_router(app)));
            let answer = reqwest::get(format!("{url}/health")).await.unwrap().text().await.unwrap();
            assert!(answer.contains("\"ok\":true"), "{answer}");
            server.abort();
            let _ = server.await;
            addresses.push(url);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        assert_eq!(addresses[0], addresses[1]);
        assert!(addresses[0].starts_with("https://"));
    }

    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn real_ngrok_refuses_a_bad_token() {
        let error = Tunnel::open("not_a_token").await.err().unwrap();
        assert!(error.bad_token, "{error:?}");
    }
}
