# Keybindings

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- A binding maps a key combination to a command: `Mod+Return` →
  `exec foot`.
- `Mod` is a modifier set in the config, `Super` by default.
- Default bindings include `Super+d` → `runner`, which opens the
  [application runner](panels.md#application-runner),
  `Super+Shift+P` → `command-panel`, which
  opens the [command panel](panels.md#command-panel), `Super+Ctrl+L` →
  `lock`, which locks the session ([lock screen](lock-screen.md)),
  `Super+comma` → `settings`, which opens the
  [settings window](settings.md), `Super+Shift+E` → `session-dialog`,
  which asks how to leave the session
  ([session dialog](status-bar.md#session-dialog); `exit` ends it at
  once and has no default key), and
  `Super+Shift+T` →
  `theme-panel`, which opens the [theme panel](panels.md#theme-panel),
  and `Super+Shift+I` → `agent-panel`, which opens the
  [agent panel](agent.md#agent-panel) **(later)**. Until the agent
  exists, `Super+Shift+I` is reserved and does nothing.
- `Print`, with and without modifiers, and `Super+Shift+S` take
  [screenshots](screenshots.md#keys).
- Modes: a named set of bindings, such as `resize`, entered and left by
  command. Only the bindings of the current mode are active.
- Bindings match by key symbol, so they follow the keyboard layout.
- How bindings, modes and keyboard options are written in the config is
  in [Keys](configuration.md#keys).
