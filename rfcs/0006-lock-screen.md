# Lock screen

- RFC: 0006
- Status: draft
- Spec: [lock screen](../spec/lock-screen.md),
  [architecture](../spec/architecture.md#cargo-workspace) (`ri3-lock`,
  `ext-session-lock`), [theme](../spec/theme.md) (lock screen colours),
  [configuration](../spec/configuration.md)

## Summary

Build `ri3-lock`, the lock screen, and the session lock in `ri3`: the
`ext-session-lock` protocol, a `lock` command, locking after a time
without input and before sleep, and turning the screens off when idle.
`ri3-lock` shows a clock and a password field on every output and
checks the password through PAM.

## Motivation

Without a lock screen `ri3` cannot be used as a daily session on a
laptop: there is no way to leave the computer safely, and suspend
resumes into an open session. RFC 0004 named the runner and the lock
screen as the two UIs a session needs without extra tools; the runner
is done.

## Scope

In:

- `ext-session-lock` in `ri3-wm`, so `ri3-lock`, `swaylock` or any
  other locker works.
- Crate `ri3-lock`; command `lock`; config `[lock]` and `[idle]`.
- Idle timer, `zwp_idle_inhibit_v1` (a video player keeps the screen
  on), screens off on idle, locking before sleep and on logind's
  `Lock` signal (`loginctl lock-session`).

Out, for later RFCs:

- `ext-idle-notify` for external tools such as `swayidle`.
- Key bindings that work while locked (volume, brightness).
- A background image, avatars, the keyboard layout indicator.
- The settings window's idle and lock times page.

## Guide-level explanation

`Mod+Ctrl+l` or `ri3msg lock` locks the session. Every output shows the
time and date; the focused one also shows the password field:

```
                    14:32
              Monday, 7 December

             ┌──────────────────┐
             │ ●●●●●▏           │
             └──────────────────┘
               Caps Lock is on
```

Type the password and press `Enter`. A wrong one turns the field red
and shows `Wrong password`.

```toml
[lock]
command      = "ri3-lock"   # or "swaylock -f"
before-sleep = true         # lock before suspend and hibernate

[idle]
lock        = 300           # seconds without input, then lock; 0 never
screens-off = 600           # seconds without input, then screens off; 0 never
```

## Reference-level explanation

**The session lock in `ri3`**

- `ext-session-lock-v1`. While a lock is held: no window is drawn or
  gets input; outputs show the lock surface of their output, or
  `background` until it has one. Key bindings do not run; commands
  over IPC still do.
- The keyboard goes to the lock surface on the focused output; a click
  on another output's lock surface moves it there.
- `locked` is sent once every output has a lock surface with a buffer,
  or after 1 second. A second lock while one is held is refused, as
  the protocol says.
- The lock ends only when the client sends `unlock_and_destroy`. If the
  client dies without it, the session stays locked and `ri3` runs the
  `[lock] command` again after 1 second, at most 5 times a minute
  **(proposal)**. An output plugged in while locked shows
  `background` until the client gives it a surface.
- `get_tree` gains `"locked": true|false`; the event
  `{"event":"lock","change":"locked"|"unlocked"}` is sent to
  subscribers.

**Starting the lock**

- `lock`: "Lock the session." Runs `[lock] command` through `sh -c`,
  like `exec`; `ri3-lock` is found like `ri3-run`. Nothing happens
  while locked. Default binding `Mod+Ctrl+l` **(proposal)**.
- Idle: the time since the last key, pointer or touch event. After
  `[idle] lock` seconds it runs `lock`; after `[idle] screens-off`
  seconds it turns every output off (DRM DPMS off, no rendering). Any
  input turns them on again; that event is not passed on. A visible
  surface with an idle inhibitor stops the timer while it is visible.
- Sleep: with `before-sleep`, `ri3` takes a logind `delay` inhibitor
  and, on `PrepareForSleep(true)`, runs `lock` and releases the
  inhibitor once `locked` is sent (logind waits at most its
  `InhibitDelayMaxSec`). It takes the inhibitor again after resume.
- logind's `Lock` signal on the session runs `lock`; `Unlock` is
  ignored, so only the password unlocks.
- The logind calls run on a thread and reach the loop as messages; on
  a system without logind they log one warning and do nothing.

**`ri3-lock`**

- An iced client over `ext-session-lock` (`iced_sessionlock`), one
  surface per output. If the compositor refuses the lock
  (`finished`), it exits with status 1.
- Each surface: the time (`HH:MM`, large) and the date, centred. The
  focused output also shows the password field: one `●` per character,
  never the text. Under it: `Caps Lock is on` while it is on, `Checking…`
  while PAM runs, `Wrong password` after a failure.
- Keys: typing adds; `Backspace` deletes; `Ctrl+u` and `Escape` clear;
  `Enter` checks a non-empty password. Keys are ignored while PAM
  runs.
- PAM service `ri3-lock`, with `/etc/pam.d/ri3-lock` (`auth include
  login`) shipped with the package; if that file is missing, the
  service `login` **(proposal)**. The user is the one running
  `ri3-lock`. Only `pam_authenticate` and `pam_acct_mgmt` run. The
  check runs on a thread; PAM sets the delay after a failure.
- On success: `unlock_and_destroy`, then exit 0. The password is held
  in a buffer that is overwritten when cleared and on exit.
- Colours as [the theme](../spec/theme.md) says for the lock screen.
  Font: the bar's, until `[theme] font` is built.

**Config**

- `[lock] command`: string, default `"ri3-lock"`, empty is an error.
  `before-sleep`: bool, default `true`.
- `[idle] lock` and `screens-off`: seconds, 0 to 86400, 0 turning it
  off; defaults 300 and 600 **(proposal)**. `reload` restarts the timer.

## Dependencies

- `iced_sessionlock` 0.19: the `ext-session-lock` client for iced, from
  the same project and version as `iced_layershell`.
- `pam-client`: the PAM conversation; links `libpam`.
- `zbus` (already used by `ri3-status`) in `ri3-wm`, for logind.

## Testing

- **`ri3-core`:** `lock`, its binding, `[lock]` and `[idle]` and their
  errors, the idle timer as a pure state (input, inhibit, deadlines).
- **`ri3-lock` unit tests:** the field and its states with a fake
  authenticator: keys, `Enter` on empty, failure, success, Caps Lock.
- **Smoke tests:** headless `ri3` and a test client (smithay client
  toolkit): lock, `locked` sent, a window mapped while locked gets no
  keyboard, `get_tree` says `locked`; the client dies and the session
  stays locked; `unlock_and_destroy` unlocks; a second lock is refused.
  `[idle] lock = 1` runs the lock command.
- **Manual:** in `ri3 --nested`: lock, wrong and right password, Caps
  Lock. On a TTY session: suspend and resume, screens off and on,
  `loginctl lock-session`, a video in `mpv` keeps the screen on,
  `kill -9` of `ri3-lock` keeps the session locked.

## Implementation plan

1. **Command and config**
   - Status: todo
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/idle.rs`
   - Result: `lock` runs the lock command; `[lock]`, `[idle]`.
   - Tests: core unit tests.
2. **Session lock in `ri3`**
   - Status: todo
   - Files: `ri3-wm/src/lock.rs`, `render/`, `input.rs`, `ipc.rs`
   - Result: any `ext-session-lock` client locks and unlocks; restart of
     the lock command after a crash; `locked` in `get_tree`, `lock`
     event.
   - Tests: smoke tests with the test client.
3. **`ri3-lock`**
   - Status: todo
   - Files: `crates/ri3-lock/`
   - Result: the lock screen as above, with PAM. The guide moves into
     `readme.md`, the behaviour into `spec/lock-screen.md`.
   - Tests: unit tests; manual.
4. **Idle, screens off and sleep**
   - Status: todo
   - Files: `ri3-wm/src/idle.rs`, `ri3-wm/src/logind.rs`,
     `backend/tty.rs`
   - Result: lock and screens off on idle, idle inhibit, lock before
     sleep and on `loginctl lock-session`.
   - Tests: smoke test of idle lock; manual on a TTY.

## Open questions

1. Default idle times: lock after 300 s and screens off after 600 s,
   or no idle lock unless configured?
2. Default binding `Mod+Ctrl+l` for `lock`?
3. PAM: ship `/etc/pam.d/ri3-lock` and fall back to `login` when it is
   missing, or require the file?
4. Should `[lock] command` allow other lockers (`swaylock`), or always
   run `ri3-lock`? Proposal: allow them, since the protocol is the same.
