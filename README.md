# 💬 wakit

**Add WhatsApp to any project. Paste your keys, get a simple HTTP API.**

[![CI](https://github.com/kunal-shetty/wakit/actions/workflows/ci.yml/badge.svg)](https://github.com/kunal-shetty/wakit/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

wakit is one small program that sits between WhatsApp and your app, whatever language your app is in.

- **Send** a message with one HTTP call.
- **Receive** messages as plain JSON at an address in your app. Answer by returning `{"reply": "..."}`.
- **AI replies**, if you want them, for whatever your app does not answer.
- **Sets itself up.** It finds your phone number and connects Meta's webhook for you.

It uses Meta's official WhatsApp Cloud API, not an automated WhatsApp Web login.

## Start

### In the cloud

[![Deploy to Render](https://render.com/images/deploy-to-render-button.svg)](https://render.com/deploy?repo=https://github.com/kunal-shetty/wakit)

Render asks for your keys, builds wakit and starts it. It then connects itself to WhatsApp; the log says `Connected`.
Your API key is `INTERNAL_API_KEY` on the service's Environment page.

On Render's free plan the server sleeps when idle, so the first message after a quiet spell is answered late.

### On your computer

1. Download wakit for Windows, macOS or Linux from [Releases](https://github.com/kunal-shetty/wakit/releases) and run it. A setup page opens in your browser.
2. Meta needs a public address to reach you. Run `ngrok http 3000` and paste the https address it shows under **Advanced**.
3. Paste your keys and press **Connect**.

Without keys, wakit runs in practice mode: it prints messages instead of sending them. Try it with `wakit simulate "hello"`.

### Anywhere else

With Docker:

```sh
docker build -t wakit https://github.com/kunal-shetty/wakit.git
docker run -p 3000:3000 -v wakit:/data --env-file .env wakit
```

With Rust: `cargo install --git https://github.com/kunal-shetty/wakit`

## The keys

| Key | Where to find it |
|---|---|
| Access token | [Your Meta app](https://developers.facebook.com/apps) → WhatsApp → API Setup. This one expires after a day. To stay online, create a system user in Business Settings and give it a token with `whatsapp_business_messaging` and `whatsapp_business_management`. |
| App secret | Same app → App settings → Basic |
| Groq key (optional, for AI) | [console.groq.com/keys](https://console.groq.com/keys) |

No number yet? Meta gives every app a free test number. Add your own phone to its recipient list first.

> A Meta app sends its WhatsApp messages to one address. Connecting wakit replaces the address that was there.

## Use it from your app

### Send

```js
await fetch('https://YOUR-WAKIT/api/send', {
  method: 'POST',
  headers: { 'x-api-key': process.env.WAKIT_API_KEY },
  body: JSON.stringify({ to: '919876543210', message: 'Your order is ready' }),
});
```

```python
requests.post("https://YOUR-WAKIT/api/send",
              headers={"x-api-key": os.environ["WAKIT_API_KEY"]},
              json={"to": "919876543210", "message": "Your order is ready"})
```

| Endpoint | Body |
|---|---|
| `POST /api/send` | `{"to", "message"}` |
| `POST /api/send-template` | `{"to", "template", "language", "params": ["Asha", "42"]}` |
| `POST /api/send-raw` | Any [Cloud API message](https://developers.facebook.com/docs/whatsapp/cloud-api/guides/send-messages), such as an image: `{"to", "type": "image", "image": {"link": "https://..."}}` |

Numbers need the country code. Meta's answer is returned as it is; errors come back as `{"error", "details"}`.

**WhatsApp's 24-hour rule:** free text and media only arrive if the person wrote to you in the last 24 hours. To write first, for example with a login code or an alert, use a template that Meta has approved.

### Receive

Set `FORWARD_URL`, or fill in "Send incoming messages to" on the setup page. Your app gets:

```json
{
  "type": "message",
  "id": "wamid.HBg...",
  "from": "919876543210",
  "name": "Asha",
  "kind": "text",
  "text": "where is my order?",
  "timestamp": "1767000000",
  "raw": {}
}
```

`raw` is the message exactly as Meta sent it. Your app can answer in the response:

```js
app.post('/whatsapp', express.json(), (req, res) => {
  if (req.body.type === 'message') return res.json({ reply: `You said: ${req.body.text}` });
  res.json({}); // delivery updates: { type: "status", id, to, status, error }
});
```

| Your app returns | What happens |
|---|---|
| `{"reply": "text"}` | wakit sends the text |
| `{"reply": false}` | Nothing is sent |
| Anything else | The AI answers if it is on; otherwise nothing is sent |

Answer within 30 seconds, or return `{"reply": false}` and call `/api/send` later. If your app is down, wakit tries three times, so the same `id` can arrive twice.

To be sure a call came from wakit, check `x-wakit-signature`. It is `sha256=` followed by the HMAC-SHA256 of the raw body, keyed with your API key.

## Settings

Set these on the setup page, as environment variables, or in a `.env` file. The environment wins over `.env`, and `.env` over the page.

| Setting | Meaning |
|---|---|
| `WHATSAPP_TOKEN`, `WHATSAPP_APP_SECRET` | Your Meta keys |
| `FORWARD_URL` | Where your app receives messages |
| `GROQ_API_KEY`, `GROQ_MODEL` | Turns on AI replies |
| `BOT_NAME`, `BOT_CONTEXT` | The AI's name, and what it should know |
| `AI_BASE_URL` | Another AI service with an OpenAI-style API |
| `INTERNAL_API_KEY` | The `x-api-key` your app sends. Made up for you if empty |
| `ADMIN_PASSWORD` | Opens the setup page. Made up for you if empty |
| `PUBLIC_URL` | This server's https address. Render and Railway fill it in themselves |
| `WHATSAPP_PHONE_NUMBER_ID`, `WHATSAPP_BUSINESS_ACCOUNT_ID` | Only if you have several numbers |
| `HOST`, `PORT`, `DATA_DIR` | Default to `127.0.0.1`, `3000` and the current folder |
| `DRY_RUN=true` | Practice mode |

What you enter on the setup page is saved in `wakit-data.json`, unencrypted. Keep that file private.

## Using Claude Code?

Copy [`skills/wakit`](skills/wakit) to `~/.claude/skills/`, then ask Claude to "add WhatsApp to this project".

## Should you use something else?

| Project | Choose it when |
|---|---|
| [WAHA](https://github.com/devlikeapro/waha), [WPPConnect Server](https://github.com/wppconnect-team/wppconnect-server), [GOWA](https://github.com/aldinokemal/go-whatsapp-web-multidevice) | You want to log in by QR code with an ordinary account. This is unofficial, and WhatsApp can ban the number |
| [Evolution API](https://github.com/evolution-foundation/evolution-api) | You need many numbers and many integrations on one server |
| [pywa](https://github.com/david-lev/pywa), [whatsapp-api-js](https://github.com/Secreto31126/whatsapp-api-js) | You want a library inside your Python or TypeScript code |
| [whatsapp-cloud-inbox](https://github.com/gokapso/whatsapp-cloud-inbox) | You want an inbox for people to answer in |

wakit is for one number, the official API, and very little setup.

## Limits

- One phone number per server.
- Chat history for the AI is kept in memory and is lost on restart.
- Voice notes and pictures reach your app through `raw`; the AI only reads text.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems [privately](SECURITY.md).

[MIT](LICENSE). Not affiliated with WhatsApp or Meta.
