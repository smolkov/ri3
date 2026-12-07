# Lock screen

- RFC: 0006
- Status: done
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
time, the date and the password field:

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

Built as [the lock screen spec](../spec/lock-screen.md) says: [the lock
in `ri3`](../spec/lock-screen.md#the-lock-in-ri3), [starting the
lock](../spec/lock-screen.md#starting-the-lock) and
[`ri3-lock`](../spec/lock-screen.md#ri3-lock).

Changed from the draft while building:

- `ri3-lock` shows the password field on every output, not only the
  focused one: `iced_sessionlock` does not tell a surface's output, and
  typing goes to whichever surface has the keyboard anyway.
- A lock screen that dies is started again with the bar's waits (1, 2,
  4 … s, at most 5 failures a minute), not every second; `lock` then
  tries once more.
- Smithay unlocks on `unlock_and_destroy` from any lock object, also a
  refused one, so `ri3` checks that the request comes from the lock
  that holds the session.
- Idle does not apply in `ri3 --nested`, and logind is followed only
  from a TTY.
- Caps Lock is guessed from the letters typed: iced does not report the
  lock state.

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
   - Status: done
   - Files: `ri3-core/src/command.rs`, `ri3-core/src/config/`,
     `ri3-core/src/idle.rs`
   - Result: `lock` runs the lock command; `[lock]`, `[idle]`.
   - Tests: core unit tests.
2. **Session lock in `ri3`**
   - Status: done
   - Files: `ri3-wm/src/lock.rs`, `render/`, `input.rs`, `ipc.rs`
   - Result: any `ext-session-lock` client locks and unlocks; restart of
     the lock command after a crash; `locked` in `get_tree`, `lock`
     event.
   - Tests: smoke tests with the test client.
3. **`ri3-lock`**
   - Status: done
   - Files: `crates/ri3-lock/`
   - Result: the lock screen as above, with PAM. The guide moves into
     `readme.md`, the behaviour into `spec/lock-screen.md`. Building it
     needs the PAM headers (`libpam0g-dev`).
   - Tests: unit tests of the field; a smoke test runs the real
     `ri3-lock` on headless `ri3`, kills it and sees it come back;
     manual.
4. **Idle, screens off and sleep**
   - Status: done
   - Files: `ri3-wm/src/idle.rs`, `ri3-wm/src/logind.rs`,
     `backend/tty.rs`
   - Result: lock and screens off on idle, idle inhibit, lock before
     sleep and on `loginctl lock-session`.
   - Tests: smoke test of idle lock; manual on a TTY.

## Open questions

Answered when the RFC was accepted, with its proposals:

1. Idle: lock after 300 s, screens off after 600 s, by default.
2. `Mod+Ctrl+l` runs `lock` by default.
3. PAM: the service `ri3-lock` when `/etc/pam.d/ri3-lock` exists (the
   file is in `crates/ri3-lock/pam.d/`), else `login`.
4. `[lock] command` may run another locker, such as `swaylock -f`.
