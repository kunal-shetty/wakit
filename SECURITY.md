# Security

Please report problems privately with [GitHub's form](https://github.com/kunal-shetty/wakit/security/advisories/new), not in a public issue. Leave real tokens out of the report.

Only the latest release gets fixes.

## Running wakit safely

- Set the app secret. Without it, wakit cannot tell Meta's calls from fake ones.
- Keep `wakit-data.json` and `.env` private. They hold your keys, unencrypted.
- Use the API key only on your server, never in a web page or phone app.
- Put https in front of it. Render, Railway and ngrok do this for you.
