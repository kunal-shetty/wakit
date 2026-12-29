# Contributing

Bug reports, fixes and ideas are welcome. For a large change, open an issue first so we can agree on it.

## Run it

You need [Rust](https://rustup.rs). No WhatsApp account is needed: without keys, messages are printed instead of sent.

```sh
cargo run                        # starts wakit and opens the setup page
cargo run -- simulate "hello"    # in a second terminal: a pretend incoming message
```

## Before a pull request

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests in `tests/bot.rs` run the real server against a pretend Meta. Add one for what you change.

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org), such as `fix: retry when Meta times out`.

## Where things are

| File | What it does |
|---|---|
| `src/lib.rs` | Web server: webhook, send API, setup page |
| `src/meta.rs` | Talks to the WhatsApp Cloud API and connects the webhook |
| `src/forward.rs` | Passes messages to the user's app |
| `src/bot.rs` | Menu, AI and fallback replies |
| `src/config.rs` | Settings |
| `src/setup.html` | The setup page |

Never put real tokens or phone numbers in code, tests or issues.
