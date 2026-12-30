# 💬 wakit

**Add WhatsApp to anything. Paste your keys, copy one address, done.**

[![CI](https://github.com/kunal-shetty/wakit/actions/workflows/ci.yml/badge.svg)](https://github.com/kunal-shetty/wakit/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

wakit is a desktop app that connects your WhatsApp number to an AI, to your own project, or to both.

![The wakit app showing a callback URL and a verify token to copy into Meta](docs/link.jpg)

## Get it

| Windows | Mac | Linux |
|---|---|---|
| [Download](https://github.com/kunal-shetty/wakit/releases/latest/download/wakit-windows-setup.exe) | [Download](https://github.com/kunal-shetty/wakit/releases/latest/download/wakit-mac.dmg) | [AppImage](https://github.com/kunal-shetty/wakit/releases/latest/download/wakit-linux.AppImage) or [deb](https://github.com/kunal-shetty/wakit/releases/latest/download/wakit-linux.deb) |

wakit is not code-signed yet, so your computer will warn you the first time. [How to open it](GUIDE.md#1-install-wakit).

## Set it up

The app takes you through four steps, with a button for every page you need:

1. **Your address.** Paste a free ngrok token. wakit runs ngrok itself, so there is nothing else to install.
2. **Your number.** Paste the access token from Meta. wakit finds the number.
3. **Link Meta.** Copy the callback URL and verify token into Meta. The address stays the same, so you do this once.
4. **Say hi.** Message your number and watch it answer.

The [guide](GUIDE.md) explains each step, and what to do when something does not work.

## What you can do with it

- **Let an AI answer.** Add a free Groq key and describe your business.
- **Receive messages in your own app**, as plain JSON. Answer by returning `{"reply": "..."}`.
- **Send messages from your own app** with one HTTP call.

It uses Meta's official WhatsApp Cloud API, not an automated WhatsApp Web login.

## Use it from your app

The app's **Use in your code** page has your address and API key, ready to copy.

### Send

```js
await fetch('https://YOUR-ADDRESS/api/send', {
  method: 'POST',
  headers: { 'x-api-key': process.env.WAKIT_API_KEY },
  body: JSON.stringify({ to: '919876543210', message: 'Your order is ready' }),
});
```

```python
requests.post("https://YOUR-ADDRESS/api/send",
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

On the **Replies** page, fill in **Send messages to** (`FORWARD_URL` on a server). Your app gets:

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

## Run it on a server

The desktop app answers while your computer is on. To answer all day, run the server version, which has no window.

[![Deploy to Render](https://render.com/images/deploy-to-render-button.svg)](https://render.com/deploy?repo=https://github.com/kunal-shetty/wakit)

Render asks for your keys and starts it. With the app secret, it links itself to Meta; without it, the log shows what to copy into Meta. On Render's free plan the server sleeps when idle, so the first message after a quiet spell is answered late.

With Docker:

```sh
docker build -t wakit https://github.com/kunal-shetty/wakit.git
docker run -p 3000:3000 -v wakit:/data --env-file .env wakit
```

With Rust: `cargo install --git https://github.com/kunal-shetty/wakit wakit`, then run `wakit-server`.

The server needs an https address. It has a setup page at `/`, or takes these as environment variables or in a `.env` file:

| Setting | Meaning |
|---|---|
| `WHATSAPP_TOKEN` | Access token from Meta |
| `WHATSAPP_APP_SECRET` | App secret: links Meta automatically and turns away fake messages |
| `FORWARD_URL` | Where your app receives messages |
| `GROQ_API_KEY`, `GROQ_MODEL` | Turns on AI replies |
| `BOT_NAME`, `BOT_CONTEXT` | The AI's name, and what it should know |
| `AI_BASE_URL` | Another AI service with an OpenAI-style API |
| `INTERNAL_API_KEY` | The `x-api-key` your app sends. Made up for you if empty |
| `ADMIN_PASSWORD` | Opens the setup page. Made up for you if empty |
| `PUBLIC_URL` | The server's https address. Render and Railway fill it in themselves |
| `WHATSAPP_PHONE_NUMBER_ID`, `WHATSAPP_BUSINESS_ACCOUNT_ID` | Only if you have several numbers |
| `HOST`, `PORT`, `DATA_DIR` | Default to `127.0.0.1`, `3000` and the current folder |
| `DRY_RUN=true` | Prints messages instead of sending them |

## Using Claude Code?

Copy [`skills/wakit`](skills/wakit) to `~/.claude/skills/`, then ask Claude to "add WhatsApp to this project".

## Should you use something else?

| Project | Choose it when |
|---|---|
| [WAHA](https://github.com/devlikeapro/waha), [WPPConnect Server](https://github.com/wppconnect-team/wppconnect-server), [GOWA](https://github.com/aldinokemal/go-whatsapp-web-multidevice) | You want to log in by QR code with an ordinary account. This is unofficial, and WhatsApp can ban the number |
| [Evolution API](https://github.com/evolution-foundation/evolution-api) | You need many numbers and many integrations on one server |
| [pywa](https://github.com/david-lev/pywa), [whatsapp-api-js](https://github.com/Secreto31126/whatsapp-api-js) | You want a library inside your Python or TypeScript code |
| [whatsapp-cloud-inbox](https://github.com/gokapso/whatsapp-cloud-inbox) | You want an inbox for people to answer in |

wakit is for one number, the official API, and people who do not want to run a server.

## Limits

- One phone number at a time.
- The desktop app answers only while your computer is on, awake and online.
- ngrok's free plan has [monthly limits](https://ngrok.com/docs/pricing-limits/free-plan-limits).
- Chat history for the AI is kept in memory and is lost on restart.
- Voice notes and pictures reach your app through `raw`; the AI only reads text.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems [privately](SECURITY.md).

[MIT](LICENSE). Not affiliated with WhatsApp or Meta.
