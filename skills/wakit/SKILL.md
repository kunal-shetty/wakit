---
name: wakit
description: Add WhatsApp to an existing project with wakit, a small self-hosted gateway to Meta's official WhatsApp Cloud API. Use when the user wants their app to send WhatsApp messages, alerts or login codes, receive or auto-reply to WhatsApp messages, connect a WhatsApp webhook, or when WhatsApp messages are not arriving or not sending.
---

# Add WhatsApp to a project with wakit

wakit runs next to the user's app. The app sends with one HTTP call and receives messages as JSON. Do not write Graph API or webhook code in the app; wakit does that.

## 1. Find out what is needed

Look at the project first: its language, web framework, and where it keeps environment variables. Then ask only what the code does not tell you:

- Send only, receive only, or both?
- Is there a Meta app with WhatsApp already? Does it already send its messages somewhere? Connecting wakit replaces that address, so get a clear yes first.

If the user only wants a "chat with us" button, a `https://wa.me/<number>` link is enough. Say so and stop.

## 2. Get wakit running

- **On the user's computer:** the desktop app, from https://github.com/kunal-shetty/wakit/releases/latest. Its four setup steps have a button for every page they need. It opens its own ngrok address, so do not install or start ngrok. It answers only while the computer is on.
- **Online all day:** the Deploy to Render button in the README, or the Dockerfile on any host.
- **To test the integration without any keys:** `cargo install --git https://github.com/kunal-shetty/wakit wakit`, then `wakit-server`. It prints messages instead of sending them.

The user types the keys into wakit or the host's settings. Never ask for them in chat, and do not print `.env` or `wakit-data.json`. If a key does get pasted into chat, tell the user to replace it.

## 3. Connect the app

Add `WAKIT_URL` and `WAKIT_API_KEY` to the app's environment and its example file. Both are on the desktop app's **Use in your code** page; on a server the key is `INTERNAL_API_KEY`. Call wakit only from the server side.

**Send:** `POST {WAKIT_URL}/api/send`, header `x-api-key`, body `{"to": "919876543210", "message": "..."}`.

- `/api/send-template` takes `{"to", "template", "language", "params": []}`.
- `/api/send-raw` takes any Cloud API message body, for images, documents and lists.
- Numbers need the country code. Errors are `{"error", "details"}` with Meta's status code.

Anything the business sends first (login codes, alerts, reminders) must use an approved template. Free text only arrives within 24 hours of the person's last message. Tell the user which templates to create.

**Receive:** add a route such as `POST /whatsapp`, and give wakit its full address: **Replies > Send messages to**, or `FORWARD_URL` on a server. With the desktop app, a localhost address works.

- It gets `{"type": "message", "id", "from", "name", "kind", "text", "timestamp", "raw"}`. `text` is null for pictures and voice notes.
- It also gets `{"type": "status", "id", "to", "status", "timestamp", "error"}`.
- Verify `x-wakit-signature`: `sha256=` + hex HMAC-SHA256 of the raw body, keyed with `WAKIT_API_KEY`. Compare in constant time, before parsing.
- Return `{"reply": "text"}` to answer, or `{"reply": false}` to stay silent. Anything else lets wakit's AI answer, if it is on.
- Answer within 30 seconds; for slow work return `{"reply": false}` and call `/api/send` later.
- The same `id` can arrive twice. Ignore repeats if handling one has side effects.

## 4. Check it

1. Start `wakit-server` without keys, with `FORWARD_URL` set to the local app's route.
2. Run `wakit-server simulate "hello"` in the same folder. The app's route should be called, and wakit should print the reply it would send.
3. Call `/api/send` from the app's code and look for `[DRY_RUN] would send`.
4. Then switch to the real one: put the desktop app's address and API key (on its **Use in your code** page) into the app's environment, set **Replies > Send messages to**, and have the user message the number from a phone.

## When something is wrong

| Symptom | Cause |
|---|---|
| "did not accept the access token" | The token from API Setup expires after a day. Use a system user token with `whatsapp_business_messaging` and `whatsapp_business_management` |
| "does not say which WhatsApp account" | Add the WhatsApp Business Account ID (on API Setup) under Advanced |
| "could not connect to .../webhook" | The server is not reachable at that address |
| Meta is linked but nothing arrives | The `messages` field is not subscribed on the WhatsApp > Configuration page |
| Error 131030, recipient not in allowed list | A test number only reaches phones on its recipient list. Add the phone on API Setup |
| Sending works but nothing arrives | Outside the 24-hour window, or the template is not approved. Look for `status failed` in wakit's output |
| 401 with "x-api-key" | `WAKIT_API_KEY` differs from wakit's `INTERNAL_API_KEY` |
| Messages arrive but the app is not called | `FORWARD_URL` is empty, or wakit prints `Could not reach your app` |
