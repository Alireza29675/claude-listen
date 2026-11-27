# claude-listen

Give your Claude Code session its own private webhook URL. Anything that can send an HTTP request (a script, n8n, a CI job, a Shortcut) can then drop a message right into the session you're working in.

![claude-listen wraps Claude Code and runs a webhook server next to it. An external service POSTs a message with the key, and it reaches the session as a channel message.](docs/diagrams/overview/overview.dark.png)

## Install

```bash
cargo install --git https://github.com/Alireza29675/claude-listen
```

macOS for now.

## Use

Start Claude the way you always do, with `claude-listen` in front. Every `claude` option still works.

```bash
claude-listen --resume
```

1. Claude Code asks you to confirm the development channel. Pick **I am using this for local development**.
2. Run `/claude-listen:copy-url`. The URL stays on your clipboard for 3 minutes.
3. Send something:

   ```bash
   curl -X POST "$(pbpaste)&from=ci" -d "the build on main failed, can you take a look?"
   ```

It lands in the session like this:

```
← claude-listen: the build on main failed, can you take a look?
```

Want an answer back? Add `&reply_to=<your endpoint>` and Claude posts its reply there.

The key rotates every 2 hours. The chat tells you when it does, and you copy the new URL. `--listen-ttl 30m` changes that, and `--listen-ttl 0` keeps one key for the whole session.

## Security

![You copy the URL with the plugin's proof, an external service POSTs with the key, and the server checks everything before a message reaches Claude.](docs/diagrams/security/security.dark.png)

- The URL works like a password. Anyone who has it can put text in front of Claude until the key rotates or the session ends.
- The key lives only in the server's memory. It's never printed or written to disk, and Claude never sees it.
- Only requests from your own Mac get in, and requests from browsers are refused.
- Wrong keys lock the door for a minute, and messages are capped at 30 a minute and 64 KB each by default.
- Messages count as requests from an automation, not from you, and your permission prompts stay on.
- Send the key as `Authorization: Bearer <key>` when your tool can, so it stays out of logs and shell history.
- The copied URL clears from your clipboard after 3 minutes, and clipboard-history apps skip it.

More in [usage](docs/usage.md), [how it works](docs/how-it-works.md) and [security](docs/security.md).
