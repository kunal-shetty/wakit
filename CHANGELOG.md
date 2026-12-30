# Changelog

## 0.2.0

- A desktop app for Windows, Mac and Linux, with a guided setup
- The app opens its own permanent address through ngrok; nothing to install or run
- Works with only an access token: copy the callback URL and verify token into Meta, and wakit notices when they are saved
- See messages as they come in, and what to do next
- A warning before an access token expires
- Changed: the program without a window is now called `wakit-server`, and no longer opens a browser

## 0.1.0

First release.

- Send text, templates and any other Cloud API message over HTTP
- Forward incoming messages and delivery updates to your app, which can answer in its response
- Optional AI replies
- Setup page that finds the phone number and connects Meta's webhook
- Render deploy button, Dockerfile, and downloads for Windows, macOS and Linux
