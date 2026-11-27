# claude-listen

Give your Claude Code session its own private webhook URL. Anything that can send an HTTP request (a script, n8n, a CI job, a Shortcut) can then drop a message right into the session you're working in.

![Running claude-listen, copying the URL, an external service posting with custom parameters, and the message arriving in the session.](docs/demo.gif)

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
3. Send something, with any parameters you like:

   ```bash
   curl -X POST "$(pbpaste)&repo=doppio&priority=high" -d "the build on main failed, can you take a look?"
   ```

It lands in the session, and Claude sees `repo` and `priority` next to the message:

```
← claude-listen: the build on main failed, can you take a look?
```

Every parameter passes through like that, within [a few rules](SECURITY.md#what-passes-through). Add `&reply_to=<your endpoint>` and Claude posts its answer there.

The key rotates every 2 hours. The chat tells you when it does, and you copy the new URL. `--listen-ttl 30m` changes that, and `--listen-ttl 0` keeps one key for the whole session.

## How it works

claude-listen starts Claude Code with a small webhook server next to it. A message that passes the key check reaches your session through a Claude Code channel.

![claude-listen wraps Claude Code and runs a webhook server next to it. An external service POSTs a message with the key and any parameters, and it reaches the session as a channel message.](docs/diagrams/overview/overview.dark.png)

## Security

> [!IMPORTANT]
> Anyone with the URL can talk to your session. Read the [security considerations](SECURITY.md) before you use it.

More in [usage](docs/usage.md) and [how it works](docs/how-it-works.md).
