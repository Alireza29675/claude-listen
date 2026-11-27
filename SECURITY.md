# Security

Anyone with the webhook URL can put text in front of Claude while your session runs. This page covers how the key keeps that URL to the people and tools you meant, and what happens to whatever they send.

![You copy the URL with the plugin's proof, an external service POSTs with the key and any parameters, and the server checks everything before a message reaches Claude.](docs/diagrams/security/security.dark.png)

## Best practices

- Treat the URL like a password.
- Prefer `Authorization: Bearer <key>` over the key in the URL, so it stays out of logs and shell history.
- Keep the default 2-hour TTL unless an automation feeds the session.
- Close the session when you're done. The URL dies with it.

## What passes through

Whatever you send reaches Claude, within a few rules.

**The body** is the message: UTF-8 text, up to 64 KB by default. Control characters are removed, and anything that looks like a `<channel>` tag is defused.

**Every parameter** becomes a label Claude can read, except:

- `key` is checked and never forwarded.
- `reply_to` must be an `http` or `https` URL. Claude can answer it once.
- `source`, `message_id` and anything starting with `listen_` are reserved.
- Names use `a-z`, `0-9` and `_`, start with a letter and are up to 32 characters. At most 10, and a name given twice is rejected.
- Values are up to 200 characters on one line, without quotes, `<`, `>`, `&`, backticks or invisible characters.

Breaking a rule gets `400` with the reason.

## What's already taken care of

| Risk | What stops it |
| --- | --- |
| A web page calling `127.0.0.1` | Browser requests are refused, and the page can't know the key. |
| Another computer on your network | The server only accepts connections from your Mac. |
| Guessing the key | 256 random bits, compared in constant time, and 10 wrong tries lock the door for a minute. |
| An old URL from a log | The key rotates, and an expired key gets `401`. |
| Clipboard history apps | The copy is marked as concealed, and it clears after 3 minutes. |
| Claude being talked into leaking the key | Claude never has it. Only the server and your clipboard do. |
| Claude running the copy itself | The server only copies for the plugin, which proves itself with a secret it registers before Claude can act. |
| A message pretending to be you | Claude is told every message comes from an automation, labels included. Your permission prompts stay on. |
| Replies sent somewhere unexpected | Claude can only reply to the `reply_to` the sender gave, once per message. |
| Flooding | Size limits, timeouts and at most 30 messages a minute. |

What it can't protect against: software already running as your user. That software could read your files and clipboard anyway.

## Reporting a problem

Please report security issues privately through [GitHub's security advisories](https://github.com/Alireza29675/claude-listen/security/advisories/new).
