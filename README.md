# claude-listen

Give your Claude Code session its own private webhook URL. Anything that can send an HTTP request (a script, n8n, a CI job, a Shortcut) can then drop a message right into the session you're working in.

```mermaid
sequenceDiagram
    participant You
    participant Listen as claude-listen
    participant Claude as Claude Code
    participant Tool as Your tool
    You->>Listen: run claude-listen in your terminal
    Listen->>Claude: start the session with a private URL
    You->>Claude: type /claude-listen:copy-url
    Claude->>Listen: ask for the URL
    Listen-->>You: URL on your clipboard
    You->>Tool: paste the URL
    Tool->>Listen: POST "the build on main failed"
    Listen->>Claude: the message appears in the chat
    Claude->>Listen: answer with the reply tool
    Listen-->>Tool: POST the answer to reply_to (if you sent one)
```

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

## Good to know

- Treat the URL like a password.
- Send the key as `Authorization: Bearer <key>` when your tool can, so it stays out of logs.
- Keep the TTL short unless an automation feeds the session.
- Messages are requests from an automation, not from you. Claude still asks before anything risky.

More in [usage](docs/usage.md), [how it works](docs/how-it-works.md) and [security](docs/security.md).
