# claude-listen

Give your Claude Code session its own private webhook URL. anything that can send an HTTP request (a script, n8n, a CI job, an Apple Shortcut) can then drop a message right into the Claude Code session you're working in.

![Running claude-listen, copying the URL, an external service posting with custom parameters, and the message arriving in the session.](docs/demo.gif)

## Use

1. Instead of `claude <usual claude command args>`, run:

   ```bash
   claude-listen <usual claude command args>
   ```

2. Inside the session, run `/claude-listen:copy-url` to get the URL with its secure key.
3. Whenever something POSTs to that URL, your Claude gets it as a message right away.

[See more details](#the-details)

## Install

```bash
cargo install --git https://github.com/Alireza29675/claude-listen
```

macOS for now. On every start, Claude Code asks you to confirm the development channel: pick **I am using this for local development**.

## How it works

claude-listen starts Claude Code with a small webhook server next to it. A message that passes the key check reaches your session through a Claude Code channel.

![claude-listen wraps Claude Code and runs a webhook server next to it. An external service POSTs a message with the key and any parameters, and it reaches the session as a channel message.](docs/diagrams/overview/overview.dark.png)

## The details

### What is the key?

Your generated URL carries a rotating key. Without the right key, the server answers `401` and your Claude Code session never hears a thing.

Keys don't live forever. Every 2 hours the key rotates, the old URL stops working, and the chat tells you about it. Every time key rotates, including the first you open the chat you need to run `/claude-listen:copy-url` to get that URL copied in your clipboard (then it will be removed from your clipboard after 3 minutes)

#### Different TTL needed?
Use `--listen-ttl 30m` and the key rotates more often or put `--listen-ttl 1d` and you need to get a new key every day, and `--listen-ttl 0` keeps one key for the whole session as long as session is alive.

### What you can send

The body is your message, as plain text or JSON.

The query params are yours too. Add anything you like, and Claude sees it next to the message:

```bash
curl -X POST "$(pbpaste)&repo=doppio&priority=high" -d "the build on main failed, can you take a look?"
```

```
← claude-listen: the build on main failed, can you take a look?
```

Here Claude gets `repo=doppio` and `priority=high` along with the message. A few names are reserved and values are kept short and clean ([the rules](SECURITY.md#what-passes-through)). And if you'd like an answer back, add `&reply_to=<your endpoint>` and Claude posts its reply there.

## Security

At Nov 2026 that i'm writing this (ofc assisted with my AI), the situation with digital security is honestly going horrible. I put all my past 15 years of programming knowledge into making this the way that I know a software can be secure. but still check on your own.

`claude-listen` takes some security measures:
- the key lives only in memory and rotates on its own
- only your machine can reach the intermediary server unless you expose it
- browsers are turned away
- server blocks certain known attack vectors where a bad actor who also happen to have the key, wants to decieve your claude by abusing the param values ([read them here](SECURITY.md#what-passes-through))

There are also a few habits I recommend when using `claude-listen`: [Read about them in SECURITY.md](SECURITY.md).

More in [usage](docs/usage.md) and [how it works](docs/how-it-works.md).

Cheers!