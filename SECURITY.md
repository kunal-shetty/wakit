# Security

Please report problems privately with [GitHub's form](https://github.com/kunal-shetty/wakit/security/advisories/new), not in a public issue. Leave real tokens out of the report.

Only the latest release gets fixes.

## Running wakit safely

- Add the app secret. Without it, wakit cannot tell Meta's calls from fake ones.
- Keep `wakit-data.json` and `.env` private. They hold your keys, unencrypted. The desktop app keeps the file in your user account's app data folder.
- Use the API key only on your server, never in a web page or phone app.
- Put https in front of the server version. Render and Railway do this for you.
- The desktop app puts only the webhook, a health check and the send API on the internet. Its settings are not reachable from outside.
