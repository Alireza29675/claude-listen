# How it works

`claude-listen` is one small binary. When you run it, it starts `claude` with two extras, for that session only: a listener and a plugin.

```mermaid
flowchart LR
    subgraph mac[Your Mac]
        you([claude-listen]) -->|starts| claude[Claude Code]
        claude -->|starts| listener[listener<br/>127.0.0.1:random port]
        tool[Your tool] -->|POST + key| listener
        listener -->|channel message| claude
        plugin[plugin<br/>copy-url, notices] -->|copy request| listener
        listener -->|URL| clipboard[(clipboard)]
    end
```

- **The listener** is a [Claude Code channel](https://code.claude.com/docs/en/channels): an MCP server that can push messages into a running session. It makes the key in its own memory, checks every request, cleans what arrives and passes it on.
- **The plugin** adds `/claude-listen:copy-url` and the notices in the chat. The command runs without involving the model, and only when you type it.
- **The copy** happens inside the listener. It writes the URL to the clipboard itself, so the key never passes through the plugin, the chat or Claude.

## The key

```mermaid
sequenceDiagram
    participant Listener
    participant Plugin
    participant You
    Listener->>Listener: new 256-bit key
    You->>Plugin: /claude-listen:copy-url
    Plugin->>Listener: copy, please
    Listener-->>You: URL on the clipboard (3 minutes)
    Note over Listener: 2 hours later
    Listener->>Listener: new key, old one stops working
    Plugin-->>You: "key rotated"
```

## Files

```
~/.claude-listen/
├── plugin/<version>/      the plugin, written on each start
└── sessions/<id>/         one folder per running session, removed on exit
    ├── state.json         port and key generation (no secrets)
    └── control.sock       how the plugin reaches the listener
```

Both folders are readable only by you. The key is never written to disk.
