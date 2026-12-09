//! The IPC protocol. See `spec/architecture.md#ipc`.
//!
//! One JSON message per line, both ways. A client sends requests and gets
//! one reply per request, in order. After `subscribe` the server also sends
//! events, each with an `event` field, which replies never have.
//!
//! Requests:
//!
//! ```text
//! {"type":"command","command":"workspace 3"}  → {"ok":true} or {"ok":false,"error":"…"}
//! {"type":"get_tree"}                         → the tree, root first
//! {"type":"get_workspaces"}                   → [{"num":1,"name":"","icon":"","output":"DP-1",…}, …]
//! {"type":"get_outputs"}                      → [{"name":"DP-1",…}, …]
//! {"type":"get_inputs"}                       → [{"name":"…","type":"touchpad","settings":{…}}, …]
//! {"type":"get_bar_config"}                   → `[bar]` as JSON (see `config::Bar`)
//! {"type":"get_sound_config"}                 → `[sound]` as JSON: {"step":5}
//! {"type":"get_runner_config"}                → {"terminal":"foot","font":{…}}
//! {"type":"get_config"}                       → {"path":"/home/…/ri3/config.toml","host":"/home/…/ri3/hosts/laptop.toml"}, each or null
//! {"type":"record_keys","on":true}            → {"ok":true}, then a `keys` event
//! {"type":"subscribe","events":["window"]}    → {"ok":true}, then events
//! ```
//!
//! Events (`subscribe` takes their names):
//!
//! ```text
//! {"event":"window","change":"new","id":3,"app_id":"foot","title":"~"}
//!     change: new, close, focus, title
//! {"event":"workspace","change":"focus","num":2,"old":1}
//!     change: init (it exists now), empty (it is gone), move (to
//!     another output), focus; `old` only with focus
//! {"event":"mode","name":"resize"}
//! {"event":"reload"}
//! {"event":"output","change":"added","name":"DP-1","rect":{…}}
//!     change: added, removed
//! {"event":"bar"}                              `[bar]` changed on reload
//! {"event":"ui","action":"sound-panel","output":"DP-1"}
//!     a quick panel or sound command for `ri3-status` (see
//!     `command::UiAction`); `output` is the focused one
//! {"event":"ui","action":"session-dialog","output":"DP-1","actions":["suspend","poweroff"]}
//!     the session dialog, with the power actions logind allows
//! {"event":"lock","change":"locked"}
//!     change: locked, unlocked
//! {"event":"settings","page":"input"}          `settings` while ri3-settings runs
//! {"event":"input","name":"Logitech G502"}     a device was used (at most every 200 ms)
//! {"event":"keys","keys":"Super+Shift+p"}      the recorded keys, or null (Escape)
//! {"event":"notice","level":"error","text":"…","output":"DP-1","timeout":null}
//!     a notice for `ri3-status` to show (`notice::Level`); `output` the
//!     focused one; `timeout` the seconds it stays, null until clicked
//! ```
//!
//! The root of `get_tree` also has `layer_focus`: the namespace of the
//! layer surface that has the keyboard, or null; and `locked`: whether the
//! session is locked.
//!
//! This module has no sockets: [`Connection`] turns bytes in into lines
//! out, so the compositor and the tests share it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::command::UiAction;
use crate::config::{Bar, Config, Font, Runner, Sound};
use crate::geometry::Rect;
use crate::tree::{Layout, NodeId, NodeKind, Tree, WindowId};

#[cfg(test)]
mod tests;

/// The socket's file name in `$XDG_RUNTIME_DIR/ri3/`.
pub const SOCKET_NAME: &str = "ipc.sock";
/// The environment variable that holds the socket path.
pub const SOCKET_ENV: &str = "RI3_SOCK";

/// Where clients look for the socket: `RI3_SOCK`, else the default path.
pub fn socket_path() -> Option<std::path::PathBuf> {
    std::env::var_os(SOCKET_ENV)
        .map(Into::into)
        .or_else(default_socket_path)
}

/// `$XDG_RUNTIME_DIR/ri3/ipc.sock`, where the compositor puts the socket.
pub fn default_socket_path() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(|d| std::path::PathBuf::from(d).join("ri3").join(SOCKET_NAME))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Command {
        command: String,
    },
    GetTree,
    GetWorkspaces,
    GetOutputs,
    GetInputs,
    GetBarConfig,
    GetSoundConfig,
    GetRunnerConfig,
    GetBindings,
    GetConfig,
    /// The theme in use, resolved.
    GetTheme,
    /// Every theme, with the current one marked.
    GetThemes,
    /// `on`: the next key combination is sent as a `keys` event instead
    /// of running its binding; `off` stops that.
    RecordKeys {
        on: bool,
    },
    Subscribe {
        events: Vec<EventKind>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Window,
    Workspace,
    Mode,
    Reload,
    Output,
    Bar,
    Ui,
    Lock,
    Settings,
    Input,
    Keys,
    Theme,
    Notice,
}

impl EventKind {
    pub const ALL: [Self; 13] = [
        Self::Window,
        Self::Workspace,
        Self::Mode,
        Self::Reload,
        Self::Output,
        Self::Bar,
        Self::Ui,
        Self::Lock,
        Self::Settings,
        Self::Input,
        Self::Keys,
        Self::Theme,
        Self::Notice,
    ];
}

/// What `get_runner_config` gives `ri3-run`: `[runner]`, and the font it
/// draws with, `[theme] font`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunnerConfig {
    pub terminal: String,
    pub font: Font,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            terminal: Runner::default().terminal,
            font: Font::default(),
        }
    }
}

/// What `get_bindings` gives the command panel: the current mode, every
/// mode's name (`default` first), and the current mode's bindings with
/// `Mod` written as the modifier it stands for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bindings {
    pub mode: String,
    pub modes: Vec<String>,
    pub bindings: Vec<BindingInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingInfo {
    /// Such as `Super+Shift+p`.
    pub keys: String,
    /// The command text as written in the config.
    pub command: String,
}

impl Bindings {
    pub fn new(config: &Config, mode: &str) -> Self {
        let mut modes: Vec<String> = config.modes.keys().cloned().collect();
        if let Some(i) = modes.iter().position(|m| m == crate::config::DEFAULT_MODE) {
            let default = modes.remove(i);
            modes.insert(0, default);
        }
        Self {
            mode: mode.to_owned(),
            modes,
            bindings: config
                .bindings(mode)
                .iter()
                .map(|b| BindingInfo {
                    keys: b.combo.to_string(),
                    command: b.text.clone(),
                })
                .collect(),
        }
    }
}

impl Default for Bindings {
    fn default() -> Self {
        Self::new(&Config::default(), crate::config::DEFAULT_MODE)
    }
}

/// Something that happened, sent to subscribed clients.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// `change` is `new`, `close`, `focus` or `title`.
    Window {
        change: &'static str,
        id: u64,
        app_id: String,
        title: String,
    },
    /// `change` is `init`, `empty`, `move` or `focus`; with `focus`,
    /// `old` is the workspace focused before.
    Workspace {
        change: &'static str,
        num: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        old: Option<u8>,
    },
    Mode {
        name: String,
    },
    Reload,
    /// `change` is `added` or `removed`.
    Output {
        change: &'static str,
        name: String,
        rect: Rect,
    },
    Bar,
    /// `action` is a [`UiAction`] name; `output` the focused output.
    /// For `session-dialog`, `actions` are the power actions logind
    /// allows (`suspend`, `reboot`, `poweroff`).
    Ui {
        action: &'static str,
        output: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        actions: Option<Vec<&'static str>>,
    },
    /// `change` is `locked` or `unlocked`.
    Lock {
        change: &'static str,
    },
    /// `settings <page>` while `ri3-settings` runs; `page` is null for
    /// none.
    Settings {
        page: Option<&'static str>,
    },
    /// An input device was used: a key, a pointer, a touch. Sent at most
    /// every 200 ms per device, and only while a client subscribes.
    Input {
        name: String,
    },
    /// The combination recorded after `record_keys`, such as
    /// `Super+Shift+p`; null when `Escape` cancelled it.
    Keys {
        keys: Option<String>,
    },
    /// The theme in use changed; the same as `get_theme` gives.
    Theme {
        theme: Box<crate::theme::Resolved>,
    },
    /// A notice for `ri3-status` to show on `output`, the focused one;
    /// `timeout` in seconds, `None` until clicked.
    Notice {
        level: crate::notice::Level,
        text: String,
        output: String,
        timeout: Option<u64>,
    },
}

impl Event {
    pub const fn kind(&self) -> EventKind {
        match self {
            Self::Window { .. } => EventKind::Window,
            Self::Workspace { .. } => EventKind::Workspace,
            Self::Mode { .. } => EventKind::Mode,
            Self::Reload => EventKind::Reload,
            Self::Output { .. } => EventKind::Output,
            Self::Bar => EventKind::Bar,
            Self::Ui { .. } => EventKind::Ui,
            Self::Lock { .. } => EventKind::Lock,
            Self::Settings { .. } => EventKind::Settings,
            Self::Input { .. } => EventKind::Input,
            Self::Keys { .. } => EventKind::Keys,
            Self::Theme { .. } => EventKind::Theme,
            Self::Notice { .. } => EventKind::Notice,
        }
    }

    pub const fn lock(locked: bool) -> Self {
        Self::Lock {
            change: if locked { "locked" } else { "unlocked" },
        }
    }

    /// The `notice` event for `notice` on `output`; `base` is
    /// `[notices] timeout`.
    pub fn notice(
        notice: &crate::notice::Notice,
        output: impl Into<String>,
        base: std::time::Duration,
    ) -> Self {
        Self::Notice {
            level: notice.level,
            text: notice.text.clone(),
            output: output.into(),
            timeout: notice.level.timeout(base).map(|t| t.as_secs()),
        }
    }

    /// The `ui` event that opens the session dialog on `output`, with
    /// the power actions logind allows.
    pub fn session_dialog(
        output: impl Into<String>,
        actions: &[crate::command::PowerAction],
    ) -> Self {
        Self::Ui {
            action: UiAction::SessionDialog.name(),
            output: output.into(),
            actions: Some(actions.iter().map(|a| a.name()).collect()),
        }
    }

    pub fn ui(action: UiAction, output: impl Into<String>) -> Self {
        Self::Ui {
            action: action.name(),
            output: output.into(),
            actions: None,
        }
    }
}

/// What the IPC server needs from the compositor.
pub trait Handler {
    /// Runs a command chain; the error is the message to show.
    fn command(&mut self, text: &str) -> Result<(), String>;
    fn tree(&self) -> &Tree;
    /// The checked `[bar]` section.
    fn bar(&self) -> Bar {
        Bar::default()
    }
    /// The checked `[sound]` section.
    fn sound(&self) -> Sound {
        Sound::default()
    }
    /// The checked `[runner]` section.
    fn runner(&self) -> Runner {
        Runner::default()
    }
    /// The current mode's bindings and the mode names.
    fn bindings(&self) -> Bindings {
        Bindings::default()
    }
    /// The namespace of the layer surface that has the keyboard.
    fn layer_focus(&self) -> Option<String> {
        None
    }
    /// Whether the session is locked.
    fn locked(&self) -> bool {
        false
    }
    /// Every connected output, also those turned off; empty when the
    /// backend knows nothing beyond the tree.
    fn output_info(&self) -> Vec<crate::outputs::OutputInfo> {
        Vec::new()
    }
    /// The input devices and the settings in effect.
    fn inputs(&self) -> Vec<InputInfo> {
        Vec::new()
    }
    /// The config file `ri3` reads, if any.
    fn config_path(&self) -> Option<std::path::PathBuf> {
        None
    }
    /// This machine's host file, also when it does not exist yet.
    fn host_path(&self) -> Option<std::path::PathBuf> {
        let config = self.config_path()?;
        let host = crate::config::host::host_name()?;
        Some(crate::config::host::host_path(&config, &host))
    }
    /// The theme in use.
    fn theme(&self) -> crate::theme::Resolved {
        crate::theme::Resolved::default()
    }
    /// Every theme, the current one marked.
    fn themes(&self) -> Vec<crate::theme::Entry> {
        crate::theme::list(None)
    }
    /// Text the last command printed, such as `theme list`'s; taken once.
    fn take_output(&mut self) -> Option<String> {
        None
    }
    /// Starts or stops recording a key combination.
    fn record_keys(&mut self, on: bool) -> Result<(), String> {
        let _ = on;
        Err("recording keys is not supported here".into())
    }
}

/// One input device for `get_inputs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputInfo {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: crate::config::DeviceKind,
    pub settings: crate::config::InputSettings,
    /// The `[input]` keys the device supports.
    #[serde(default)]
    pub supported: Vec<String>,
}

/// One client: its unfinished input line and its subscriptions.
#[derive(Debug, Default)]
pub struct Connection {
    buffer: Vec<u8>,
    subscribed: BTreeSet<EventKind>,
}

/// Longest request line; longer input closes the connection.
pub const MAX_LINE: usize = 1 << 20;

impl Connection {
    /// Takes bytes read from the client and returns the reply lines to
    /// write, each ending in `\n`. `Err` means the client misbehaved and
    /// should be dropped.
    pub fn receive(
        &mut self,
        bytes: &[u8],
        handler: &mut impl Handler,
    ) -> Result<Vec<String>, String> {
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line[..end]);
            if line.trim().is_empty() {
                continue;
            }
            let mut reply = self.request(line.trim(), handler).to_string();
            reply.push('\n');
            out.push(reply);
        }
        if self.buffer.len() > MAX_LINE {
            return Err("request line too long".into());
        }
        Ok(out)
    }

    fn request(&mut self, line: &str, handler: &mut impl Handler) -> Value {
        let request: Request = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => return json!({"ok": false, "error": format!("bad request: {e}")}),
        };
        match request {
            Request::Command { command } => match handler.command(&command) {
                Ok(()) => match handler.take_output() {
                    Some(output) => json!({"ok": true, "output": output}),
                    None => json!({"ok": true}),
                },
                Err(e) => json!({"ok": false, "error": e}),
            },
            Request::GetTree => {
                let mut tree = tree_json(handler.tree());
                tree["layer_focus"] = json!(handler.layer_focus());
                tree["locked"] = json!(handler.locked());
                tree
            }
            Request::GetWorkspaces => workspaces_json(handler.tree()),
            Request::GetOutputs => outputs_json(handler.tree(), &handler.output_info()),
            Request::GetInputs => serde_json::to_value(handler.inputs()).unwrap_or(Value::Null),
            Request::GetBarConfig => serde_json::to_value(handler.bar()).unwrap_or(Value::Null),
            Request::GetSoundConfig => serde_json::to_value(handler.sound()).unwrap_or(Value::Null),
            Request::GetRunnerConfig => serde_json::to_value(RunnerConfig {
                terminal: handler.runner().terminal,
                font: handler.theme().font,
            })
            .unwrap_or(Value::Null),
            Request::GetBindings => serde_json::to_value(handler.bindings()).unwrap_or(Value::Null),
            Request::GetConfig => {
                json!({"path": handler.config_path(), "host": handler.host_path()})
            }
            Request::GetTheme => serde_json::to_value(handler.theme()).unwrap_or(Value::Null),
            Request::GetThemes => serde_json::to_value(handler.themes()).unwrap_or(Value::Null),
            Request::RecordKeys { on } => match handler.record_keys(on) {
                Ok(()) => json!({"ok": true}),
                Err(e) => json!({"ok": false, "error": e}),
            },
            Request::Subscribe { events } => {
                self.subscribed.extend(events);
                json!({"ok": true})
            }
        }
    }

    pub fn is_subscribed(&self, kind: EventKind) -> bool {
        self.subscribed.contains(&kind)
    }

    /// The line to send this client for `event`, if it subscribed to it.
    pub fn event_line(&self, event: &Event) -> Option<String> {
        self.is_subscribed(event.kind()).then(|| event_line(event))
    }
}

pub fn event_line(event: &Event) -> String {
    let mut s = serde_json::to_string(event).unwrap_or_default();
    s.push('\n');
    s
}

const fn layout_name(layout: Layout) -> &'static str {
    match layout {
        Layout::SplitH => "splith",
        Layout::SplitV => "splitv",
        Layout::Tabbed => "tabbed",
        Layout::Stacked => "stacked",
    }
}

/// The whole tree as JSON: each node has `id`, `type`, `layout`,
/// `focused`, `focus` (children, most recent first), `nodes` and
/// `floating_nodes`, plus fields for its type and `rect` when visible.
pub fn tree_json(tree: &Tree) -> Value {
    let rects: std::collections::HashMap<NodeId, crate::geometry::Rect> = tree
        .layout_all()
        .into_iter()
        .flat_map(|(_, l)| l.rects)
        .collect();
    node_json(tree, tree.root(), &rects)
}

fn node_json(
    tree: &Tree,
    id: NodeId,
    rects: &std::collections::HashMap<NodeId, crate::geometry::Rect>,
) -> Value {
    let node = tree.node(id);
    let children =
        |ids: &[NodeId]| -> Vec<Value> { ids.iter().map(|&c| node_json(tree, c, rects)).collect() };
    let mut v = json!({
        "id": id.get(),
        "layout": layout_name(node.layout),
        "focused": tree.focused() == id,
        "focus": node.focus.iter().map(|f| f.get()).collect::<Vec<_>>(),
        "nodes": children(&node.children),
        "floating_nodes": children(&node.floating),
    });
    let extra = match &node.kind {
        NodeKind::Root => json!({"type": "root"}),
        NodeKind::Output {
            name, rect, real, ..
        } => {
            json!({
                "type": "output",
                "name": name,
                "rect": rect,
                "usable": tree.output_usable(id),
                "active": real,
            })
        }
        NodeKind::Workspace {
            num, fullscreen, ..
        } => json!({
            "type": "workspace",
            "num": num,
            "visible": tree.is_visible(id),
            "fullscreen": fullscreen.map(NodeId::get),
        }),
        NodeKind::Split => json!({"type": "split"}),
        NodeKind::Window {
            id: w,
            info,
            floating,
            ..
        } => json!({
            "type": "window",
            "window": w.0,
            "app_id": info.app_id,
            "title": info.title,
            "floating": floating.is_some(),
            "border": tree.border_of(id, floating.is_some()).0,
        }),
    };
    let obj = v.as_object_mut().expect("object");
    if let Value::Object(extra) = extra {
        obj.extend(extra);
    }
    if let Some(r) = rects.get(&id) {
        obj.insert("rect".into(), json!(r));
    }
    v
}

pub fn workspaces_json(tree: &Tree) -> Value {
    let focused = tree.focused_workspace();
    let list: Vec<Value> = tree
        .workspaces()
        .into_iter()
        .map(|ws| {
            let output = tree.output_of(ws);
            let num = tree.workspace_num(ws);
            let (name, icon) = tree.workspace_label(num);
            json!({
                "id": ws.get(),
                "num": num,
                "name": name,
                "icon": icon,
                "output": tree.output_name(output),
                "rect": tree.output_usable(output),
                "visible": tree.is_visible(ws),
                "focused": ws == focused,
            })
        })
        .collect();
    Value::Array(list)
}

/// The outputs in the tree, with what `info` adds; outputs in `info`
/// that are turned off come after, without `rect`.
pub fn outputs_json(tree: &Tree, info: &[crate::outputs::OutputInfo]) -> Value {
    let focused = tree.focused_output();
    let mut list: Vec<Value> = tree
        .outputs()
        .into_iter()
        .map(|o| {
            let name = tree.output_name(o);
            let mut v = json!({
                "id": o.get(),
                "name": name,
                "rect": tree.output_rect(o),
                "usable": tree.output_usable(o),
                "focused": o == focused,
                "current_workspace": tree.visible_workspace(o).map(|w| tree.workspace_num(w)),
            });
            if let Some(i) = info.iter().find(|i| i.name == name)
                && let (Value::Object(extra), Value::Object(out)) =
                    (serde_json::to_value(i).unwrap_or(Value::Null), &mut v)
            {
                for (k, x) in extra {
                    out.entry(k).or_insert(x);
                }
            }
            v
        })
        .collect();
    for i in info {
        if tree.output_by_name(&i.name).is_none() {
            list.push(serde_json::to_value(i).unwrap_or(Value::Null));
        }
    }
    Value::Array(list)
}

/// What events are derived from: the parts of the tree clients watch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Windows with app id and title, by id.
    windows: std::collections::BTreeMap<WindowId, (String, String)>,
    focus: Option<WindowId>,
    workspace: Option<u8>,
    /// Existing workspaces and the output each is on.
    workspaces: std::collections::BTreeMap<u8, String>,
    /// Outputs by name.
    outputs: std::collections::BTreeMap<String, Rect>,
}

impl Snapshot {
    pub fn take(tree: &Tree) -> Self {
        let windows = tree
            .windows()
            .map(|(w, n)| {
                let info = tree.window_info(n).cloned().unwrap_or_default();
                (w, (info.app_id, info.title))
            })
            .collect();
        let ws = tree.focused_workspace();
        let workspaces = tree
            .workspaces()
            .into_iter()
            .map(|w| {
                (
                    tree.workspace_num(w),
                    tree.output_name(tree.output_of(w)).to_owned(),
                )
            })
            .collect();
        let outputs = tree
            .outputs()
            .into_iter()
            .map(|o| (tree.output_name(o).to_owned(), tree.output_rect(o)))
            .collect();
        Self {
            windows,
            workspaces,
            outputs,
            focus: tree.keyboard_focus(),
            workspace: tree
                .get(ws)
                .filter(|n| n.is_workspace())
                .map(|_| tree.workspace_num(ws)),
        }
    }

    /// Events that turn `self` into `new`, in a stable order: outputs
    /// added, closed windows, new windows and title changes by window
    /// id, workspaces created and moved, workspace focus, workspaces
    /// gone, window focus, then outputs removed.
    pub fn events(&self, new: &Self) -> Vec<Event> {
        let window = |change, id: WindowId, (app_id, title): &(String, String)| Event::Window {
            change,
            id: id.0,
            app_id: app_id.clone(),
            title: title.clone(),
        };
        let output = |change, name: &String, rect: &Rect| Event::Output {
            change,
            name: name.clone(),
            rect: *rect,
        };
        let workspace = |change, num| Event::Workspace {
            change,
            num,
            old: None,
        };
        let mut out = Vec::new();
        for (name, rect) in &new.outputs {
            if !self.outputs.contains_key(name) {
                out.push(output("added", name, rect));
            }
        }
        for (&id, info) in &self.windows {
            if !new.windows.contains_key(&id) {
                out.push(window("close", id, info));
            }
        }
        for (&id, info) in &new.windows {
            match self.windows.get(&id) {
                None => out.push(window("new", id, info)),
                Some(old) if old.1 != info.1 => out.push(window("title", id, info)),
                Some(_) => {}
            }
        }
        for (&num, on) in &new.workspaces {
            match self.workspaces.get(&num) {
                None => out.push(workspace("init", num)),
                Some(old) if old != on => out.push(workspace("move", num)),
                Some(_) => {}
            }
        }
        if new.workspace != self.workspace
            && let Some(num) = new.workspace
        {
            out.push(Event::Workspace {
                change: "focus",
                num,
                old: self.workspace,
            });
        }
        for &num in self.workspaces.keys() {
            if !new.workspaces.contains_key(&num) {
                out.push(workspace("empty", num));
            }
        }
        if new.focus != self.focus
            && let Some(id) = new.focus
            && let Some(info) = new.windows.get(&id)
        {
            out.push(window("focus", id, info));
        }
        for (name, rect) in &self.outputs {
            if !new.outputs.contains_key(name) {
                out.push(output("removed", name, rect));
            }
        }
        out
    }
}
