# Contributing

Bug reports, fixes and ideas are welcome. For a large change, open an issue first so we can agree on it.

## Run it

You need [Rust](https://rustup.rs). No WhatsApp account is needed: without keys, messages are printed instead of sent.

```sh
cargo run -p wakit-desktop       # the desktop app
cargo run -p wakit               # the server
cargo run -p wakit -- simulate "hello"    # in a second terminal: a pretend incoming message
```

On Linux, the desktop app needs [these packages](https://v2.tauri.app/start/prerequisites/#linux).

## Before a pull request

```sh
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The tests in `tests/bot.rs` run the real server against a pretend Meta. Add one for what you change. If you touch the tunnel, also run `cargo test -p wakit-desktop -- --ignored`, which uses the ngrok account on your computer.

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org), such as `fix: retry when Meta times out`.

## Where things are

| File | What it does |
|---|---|
| `src/lib.rs` | Web server: webhook, send API, setup page |
| `src/meta.rs` | Talks to the WhatsApp Cloud API and connects the webhook |
| `src/forward.rs` | Passes messages to the user's app |
| `src/bot.rs` | Menu, AI and fallback replies |
| `src/config.rs` | Settings |
| `src/setup.html` | The server's setup page |
| `desktop/src/main.rs` | The desktop app: window, tray icon, and what the screens can ask for |
| `desktop/src/tunnel.rs` | The public address, through ngrok |
| `desktop/ui/` | The screens, in plain HTML, CSS and JavaScript |

Never put real tokens or phone numbers in code, tests or issues.
