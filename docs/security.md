# Security

Anyone with the URL can put text in front of Claude while the session runs. Everything here is about keeping that URL to the people and tools you meant.

## Best practices

- Treat the URL like a password.
- Prefer `Authorization: Bearer <key>` over the key in the URL, so it stays out of logs and shell history.
- Keep the default 2-hour TTL unless an automation feeds the session.
- Close the session when you're done. The URL dies with it.

## What's already taken care of

| Risk | What stops it |
| --- | --- |
| A web page calling `127.0.0.1` | Browser requests are refused, and the page can't know the key. |
| Another computer on your network | The listener only accepts connections from your Mac. |
| Guessing the key | 256 random bits, compared in constant time, and 10 wrong tries lock the door for a minute. |
| An old URL from a log | The key rotates, and an expired key gets `401`. |
| Clipboard history apps | The copy is marked as concealed, and it clears after 3 minutes. |
| Claude being talked into leaking the key | Claude never has it. Only the listener and your clipboard do. |
| Claude running the copy itself | The listener only copies for the plugin, which proves itself with a secret it registers before Claude can act. |
| A message pretending to be you | Claude is told every message comes from an automation, labels included. Your permission prompts stay on. |
| Replies sent somewhere unexpected | Claude can only reply to the `reply_to` the sender gave, once per message. |
| Flooding | Size limits, timeouts and at most 30 messages a minute. |

What it can't protect against: software already running as your user. That software could read your files and clipboard anyway.
