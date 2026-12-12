# Security

This project is a development preview. For evaluation, prefer the
[offline sample](docs/installation.md#2-start-offline). Review the
[capability list](docs/permissions.md) before linking the connected build.

## Reporting a vulnerability

Use **Security → Report a vulnerability** on the
[plugin repository](https://github.com/wjqburning/openidea-codeup/security)
if available. Otherwise, contact the [maintainer](https://github.com/wjqburning)
privately. If you cannot find a private channel, open a public issue asking
for a contact method and omit the vulnerability details.

Include the plugin and host revisions, enabled capabilities, operating system,
impact and minimal reproduction steps using synthetic data. Remove tokens,
OAuth codes, cookies, private URLs and source code from logs and screenshots.

If a token was exposed, revoke it in Yunxiao, remove the saved credential in
OpenIDEA and review recent account activity. Removing a local credential alone
does not revoke a token on the server.
