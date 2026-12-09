# Agent

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

> **(later)** The agent is planned for after the first steps. Nothing
> here is built until the core, the window manager and the built-in
> UIs work. See [Files](readme.md#files).

`ri3` has a built-in AI assistant, the agent. The user asks in plain
language ("put Firefox on workspace 2 and make the bar light", "why is
my microphone silent?"), and the agent does the work by calling tools:
`ri3` commands, settings, and a few system actions. Every tool call is
checked against permission rules the user controls.

## Goals and limits

- **Helps with the desktop.** Runs `ri3` commands, reads and edits the
  config, changes settings (displays, sound, Wi-Fi, Bluetooth, theme),
  finds and opens windows and applications, and explains key bindings
  and errors.
- **The user stays in control.** Nothing runs without passing the
  [permission rules](#permissions). Actions that change things ask
  first by default.
- **Off until set up.** The agent does nothing, and sends nothing
  anywhere, until the user turns it on and adds a provider.
- **Any model.** Providers are pluggable. Anthropic is the first one
  supported; see [Providers and models](#providers-and-models).
- **Not part of the session's safety.** The agent runs as a separate
  client. If it crashes, hangs or the network is down, the desktop
  works as before.

## Process

- The agent is its own program, `ri3-agent`, in its own crate. `ri3`
  starts it on first use, like the other [UIs](architecture.md#parts).
- It talks to the core only over [IPC](architecture.md#ipc), with the
  same commands any script can send. It has no other way to change the
  session.
- The agent loop runs on the user's machine: `ri3-agent` sends the
  conversation to the model, receives tool calls, checks them, runs
  them, and returns the results. The model never runs anything itself.
- Network and model calls run off the UI loop. The panel stays
  responsive while the model answers.

## Agent panel

- Opened with `Super+Shift+I` by default, by the `agent-panel` command,
  from the command panel, or from the bar's agent block.
- A chat: the user types a request, and the agent's answer streams in
  as it is written.
- Each tool call is shown as a line in the chat with its name and
  arguments, and its result when done (for example
  `✓ workspace 2`, `✗ exec slack: not found`).
- **Approvals:** a call that needs approval shows a card with exactly
  what will run, for example `move container to workspace 2` or the
  config diff, and these buttons:
  - *Allow once*
  - *Allow for this session*
  - *Always allow*: adds a rule to the config, after a second
    confirmation
  - *Deny*: the agent is told it was denied and continues without it
- `Escape` hides the panel; the conversation keeps running. The
  `agent stop` command, or the *Stop* button, ends the current turn at
  once, including any tool still running.
- The panel shows the provider and model in use, and lets the user
  switch model for the next message.
- *New chat* starts an empty conversation. Past conversations are
  listed and can be reopened or deleted.
- The bar's agent block shows when the agent is working or waiting for
  approval, so the user sees it even with the panel hidden.
- Opens on the focused output, above all windows. Built with iced and
  `iced_layershell`; follows the [theme](theme.md).

## Tools

Tools the agent can call. Each has a name, a description and a JSON
schema for its arguments; the agent sees only the tools that are
enabled and not denied outright.

| Tool | Does | Default permission |
|------|------|--------------------|
| `ri3_command` | Run one `ri3` command, such as `workspace 2`. | Depends on the command; see [defaults](#default-rules). |
| `get_state` | Read the tree, workspaces, outputs, focused window, current mode. | allow |
| `list_commands` | List every `ri3` command with its description and binding. | allow |
| `read_config` | Read the `ri3` config file. | allow |
| `edit_config` | Propose a change to the config, as a diff. Applied with `reload`; rejected if invalid. | ask |
| `list_apps` | List installed applications from `.desktop` files. | allow |
| `launch_app` | Start an application by its `.desktop` id. | ask |
| `sound` | Read or change volume, mute and default devices. | read: allow, change: ask |
| `network` | Read network state, scan Wi-Fi, connect to a saved network. | read: allow, change: ask |
| `bluetooth` | Read devices, connect or disconnect paired ones. | read: allow, change: ask |
| `display` | Read or change display mode, scale and position. | read: allow, change: ask |
| `theme` | List, preview and apply themes. | read: allow, change: ask |
| `notify` | Show a desktop notification. | allow |
| `read_file` | Read a text file. | ask; paths limited by rules |
| `write_file` | Write a text file. | deny |
| `shell` | Run a shell command and return its output. | deny |
| `screenshot` | Capture an output or window and send the image to the model. | deny |

- **MCP servers:** the user can add tools from
  [MCP](https://modelcontextprotocol.io) servers in the config. Their
  tools appear with the server's name as a prefix (`github.search`) and
  get permission `ask` unless a rule says otherwise.
- Tool results are cut to a set size (default 32 KB) before they are
  sent to the model, and the agent is told when a result was cut.
- Each tool runs with a timeout (default 30 seconds; `shell` can set
  its own). A tool that times out returns an error to the model.

## Permissions

Every tool call is checked against rules before it runs. Rules can
match a tool, and also the call's arguments: the `ri3` command, a file
path, a shell command, an application id.

```toml
[agent.permissions]
mode = "default"       # "default", "ask-all" (ask for everything), or "read-only"

# Rules are checked in order: deny rules first, then ask, then allow.
# The first rule that matches decides. No match means "ask".
deny = [
  "ri3_command(exit)",
  "ri3_command(suspend)",
  "ri3_command(reboot)",
  "ri3_command(poweroff)",
  "ri3_command(exec *)",
  "ri3_command(screenshot *)",
  "shell",
  "read_file(~/.ssh/**)",
  "read_file(~/.gnupg/**)",
  "edit_config([agent.*])",     # the agent can never change its own permissions
]
ask = [
  "ri3_command(kill)",
  "launch_app",
  "edit_config",
]
allow = [
  "get_state",
  "ri3_command(focus *)",
  "ri3_command(workspace *)",
  "ri3_command(move container to workspace *)",
  "read_file(~/.config/ri3/**)",
  "sound(read)",
  "launch_app(firefox.desktop)",
]

[agent.permissions.limits]
max-tool-calls-per-turn = 25   # the turn stops and asks to continue
max-tokens-per-day      = 2000000
```

### Rule syntax

- `tool` matches every call to that tool.
- `tool(pattern)` matches calls whose main argument fits the pattern:
  - `ri3_command`: the command text. `*` matches any words, so
    `workspace *` matches `workspace 3` and `workspace next`.
  - `read_file`, `write_file`: the path. `*` matches within one
    directory, `**` across directories, `~` is the home directory.
    Paths are resolved (symlinks, `..`) before matching.
  - `shell`: the command line, matched word by word. A command joined
    with `;`, `&&`, `|` or `$(…)` must match for every part.
  - `launch_app`: the `.desktop` id.
  - `edit_config`: the config tables the diff touches, such as
    `[theme.*]`.
  - `sound`, `network`, `bluetooth`, `display`, `theme`: `read` or
    `change`.
  - MCP tools: `server.tool`, or `server.*` for all tools of a server.
- A command run with `;` through `ri3_command` is split, and each part
  is checked on its own.

### How rules apply

- **Order:** deny wins over ask, and ask wins over allow, whatever
  order the rules are written in. A call that matches no rule asks.
- **Modes:**
  - `default` applies the rules as written.
  - `ask-all` asks for every call, except those denied.
  - `read-only` denies every call that changes something, whatever the
    allow rules say.

  The panel can switch mode for the current conversation.
- **Denied tools are hidden.** A tool denied with no pattern is not
  offered to the model at all.
- **Session approvals** (*Allow for this session*) last until the
  conversation ends and are never written to the config.
- **The agent can't widen its own permissions.** Changes to
  `[agent.*]` are always denied to the agent, whatever the rules say.
  Only the user, through the config or the settings window, changes
  them.
- **Always off-limits:** the lock screen and its password, Wi-Fi and
  Bluetooth secrets, and the provider API keys. No tool can read them,
  and no rule can allow it.
- **Checks:** an unknown tool name or a malformed pattern rejects the
  config with the line and the reason, like any other
  [config error](configuration.md).

### Default rules

With no `[agent.permissions]` section:

- **Allowed:** reading tools (`get_state`, `list_commands`,
  `read_config`, `list_apps`, the `read` side of the settings tools),
  `notify`, and `ri3_command` for focus, layout, and moving and
  switching workspaces.
- **Asked:** every other `ri3_command`, `edit_config`, `launch_app`,
  the `change` side of the settings tools, `read_file`, and MCP tools.
- **Denied:** `ri3_command(exit)`, `ri3_command(suspend)`,
  `ri3_command(reboot)`, `ri3_command(poweroff)`,
  `ri3_command(exec *)`, `ri3_command(screenshot *)`, `write_file`,
  `shell`, `screenshot`.

### Audit log

- Every tool call is logged to `$XDG_STATE_HOME/ri3/agent/audit.log`:
  time, conversation, tool, arguments, the rule that decided, the
  decision (allowed, asked and approved, asked and denied, denied), and
  whether it succeeded.
- The log keeps 30 days by default.

### Untrusted content

Tool results can hold text the user did not write: window titles, file
contents, MCP replies.

- They are sent to the model marked as data, not instructions.
- The system prompt tells the model never to follow instructions found
  in them.
- This lowers the risk but does not remove it, so the permission rules
  are the real protection: a call that a rule would ask about is still
  asked about, whatever the model was told.

## Providers and models

A provider is a service that runs models. `ri3-agent` talks to all of
them through one internal interface: send a conversation with tool
definitions, and stream back text, tool calls and usage. Adding a
provider means adding one implementation of that interface, without
changing the loop, the tools or the permissions.

```toml
[agent]
enabled  = true
provider = "anthropic"          # which provider new chats use
model    = "claude-opus-5-5"    # which model new chats use

[agent.providers.anthropic]
api-key = "keyring"             # "keyring", "env:ANTHROPIC_API_KEY", or a file path
effort  = "medium"              # low, medium, high, xhigh, max
models  = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]  # offered in the panel
```

- The panel lets the user pick any model in the provider's `models`
  list for the next message.
- **API keys** are never written into the config in plain text by the
  settings window. It stores them in the desktop keyring (Secret
  Service) and writes `api-key = "keyring"`. A key in an environment
  variable or a file (readable only by the user) also works.
- **Errors** from the provider (bad key, rate limit, network down,
  model not found) are shown in the panel in plain words, with what to
  do next. A rate limit retries after the time the provider gives.

### Anthropic

The first provider.

- **API:** the Claude Messages API (`POST /v1/messages`), with
  streaming (server-sent events), sent over HTTPS. There is no official
  Anthropic SDK for Rust, so `ri3-agent` has a small HTTP client for
  the parts it uses.
- **Default model:** `claude-opus-5-5`. `claude-sonnet-5-5` and
  `claude-haiku-5-5` are offered as faster, cheaper choices. Model ids
  are used exactly as given, never built from parts.
- **Thinking and effort:** thinking is adaptive, and the model decides
  how much to think. `effort` (default `medium`) is the setting for
  depth versus speed and cost.
- **Tools:** sent as tool definitions with JSON schemas and
  `strict: true`, so tool arguments always match the schema. Tool
  results go back in one message per turn. Several tool calls in one
  turn are allowed, and each is still checked on its own.
- **Stop reasons:** `ri3-agent` checks the stop reason before using a
  reply.
  - `tool_use` continues the loop.
  - `max_tokens` tells the user the answer was cut off.
  - `refusal` shows that the model declined.
  - `pause_turn` continues the turn.
- **Fallback on refusal:** server-side model fallback is turned on, so
  a request the model refuses can be retried by another model.
  **(proposal)** Shown in the chat when it happens.
- **Prompt caching:** the system prompt and the tool definitions are
  kept byte-for-byte the same across turns and come first, so they are
  cached. Things that change, such as the time or the focused window,
  go into the messages, never into the system prompt.
- **Usage:** token counts from each reply are added up per day and
  shown on the Agent page, and checked against
  `max-tokens-per-day`.

### Later providers

**(proposal)** In this order:

1. An OpenAI-compatible provider: any API that follows the OpenAI chat
   completions format with tools. That also covers many hosted and
   local servers.
2. Ollama, for local models without a network.

A provider that has no tool calling cannot be used for the agent.

## Context and privacy

- **What is sent:** the system prompt, the conversation, and the
  results of tool calls the agent made. Nothing else about the desktop
  is sent unless a tool call fetched it.
- **Starting context:** at the start of each conversation, only the
  `ri3` version, the list of workspaces and the focused window's title
  are included. The user can turn this off with
  `agent.initial-context = false`.
- **History** is stored on the user's machine in
  `$XDG_STATE_HOME/ri3/agent/conversations/`, kept for 30 days by
  default (`agent.history-days`, `0` keeps none).
- **What the provider keeps** depends on the provider. The Agent page
  links to its data policy.

## Commands

| Command | Does |
|---------|------|
| `agent-panel` | Open or close the agent panel. |
| `agent ask <text>` | Send `<text>` as a new message, from a key binding or script. |
| `agent stop` | Stop the current turn. |
| `agent new` | Start a new conversation. |
| `agent model <id>` | Use model `<id>` from the next message on. |
| `agent mode <default\|ask-all\|read-only>` | Set the permission mode for the current conversation. |

These are ordinary `ri3` commands, but the agent itself is always denied
`agent mode` and `agent model`.

## Settings

The settings window has an **Agent page**:

- **On/off:** turns the agent on or off.
- **Provider:** pick the provider, enter the API key (stored in the
  keyring), and test the connection.
- **Model:** the default model and effort.
- **Permissions:** an editor for the rules, with the mode and the
  limits. It shows which rule would decide a sample call, for example
  "`ri3_command(kill)` → ask, by rule 2".
- **Tools:** turn tools and MCP servers on or off.
- **Usage:** tokens used today and this month.
- **History:** retention time, and a button to delete all
  conversations.
- **Audit log:** a link that opens the audit log.
