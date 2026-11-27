# Usage

## Options

Everything that doesn't start with `--listen-` goes straight to `claude`.

| Option | What it does |
| --- | --- |
| `--listen-ttl <duration>` | How long a key lives before it rotates. Default `2h`. Takes `30m`, `1h30m` and so on, or `0` to keep one key for the whole session. |
| `--listen-port <port>` | Listen on a fixed port instead of a random one. |
| `--listen-max-body <size>` | Largest message accepted. Default `64KB`, up to `4MB`. |
| `--listen-help` | Show the options. |

`claude-listen -p ...` and subcommands like `claude-listen mcp list` run plain `claude`, since there's no session to listen in.

## Sending a message

```
POST http://127.0.0.1:<port>/?key=<key>
```

The body is the message: plain text or JSON, up to the size limit.

Two parameters mean something to claude-listen:

| Parameter | |
| --- | --- |
| `key` | Required. You can send it as `Authorization: Bearer <key>` instead. |
| `reply_to` | An `http` or `https` URL where Claude can post its answer. |

Every other parameter passes straight through as a label Claude can read, within [a few rules](../SECURITY.md#what-passes-through). A CI job could send:

```bash
curl -X POST "$URL&from=ci&repo=doppio&run=1234" -d "build failed on main"
```

and Claude sees:

```
<channel source="claude-listen" from="ci" message_id="m_8f2k1c0a" repo="doppio" run="1234">
build failed on main
</channel>
```

## Responses

| Status | Meaning |
| --- | --- |
| `202` | Handed to Claude Code, with `{"id": "m_..."}`. |
| `400` | A parameter isn't valid. The body says which. |
| `401` | The key is missing, wrong or expired. Copy the URL again. |
| `403` | The request came from a browser page. |
| `413` | The message is too large. |
| `429` | Too many messages, or too many wrong keys. Wait a minute. |

## Replies

With `reply_to`, Claude can answer once per message. Your endpoint gets:

```json
{ "id": "m_8f2k1c0a", "text": "Claude's answer" }
```

## What you'll see

- The development channel warning on every start. Claude Code asks this for any channel that isn't on its approved list.
- A line saying `server:claude-listen · no MCP server configured with that name` at the top. It's harmless: the listener connects a moment later.
- `claude-listen: listening on port 53412` once it's ready, and `claude-listen: key rotated` when the key changes.

## Requirements

- macOS, for the clipboard.
- Claude Code signed in with Anthropic directly (claude.ai or Console). Channels aren't available through Bedrock, Vertex or Foundry.

Tested with Claude Code 2.1.316. Channels are a research preview, so this may need updates as they change.
