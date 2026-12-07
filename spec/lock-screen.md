# Lock screen

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**. Built in [RFC 0006](../rfcs/0006-lock-screen.md).

- Uses `ext-session-lock`, so no window and no input reaches the session
  while locked, even if the lock screen crashes.
- Unlocks with the user's password, checked through PAM.
- Locks by command (`lock`), on idle after a set time, and before sleep.

```toml
[lock]
command      = "ri3-lock"   # or "swaylock -f"; default "ri3-lock"
before-sleep = true         # lock before suspend and hibernate

[idle]
lock        = 300           # seconds without input, then lock; 0 never
screens-off = 600           # seconds without input, then screens off; 0 never
```

## The lock in `ri3`

- While locked, no window is drawn or gets input. Each output shows its
  lock surface, or `background` until it has one. Key bindings do not
  run, except `Ctrl+Alt+F1`…`F12` to switch the console; commands over
  IPC still do.
- The keyboard goes to the lock surface of the focused output; a click
  on another output's lock surface moves it there.
- `locked` is sent to the lock screen once every output shows its lock
  surface, or after 1 second.
- A second lock while one is held is refused. Only the lock that holds
  the session can unlock it; an unlock from any other lock is a protocol
  error that ends that client.
- If the lock screen dies without unlocking, the session stays locked
  and `ri3` runs `[lock] command` again, waiting 1, 2, 4 … seconds as for
  the bar; after 5 failures in a minute it stops, and `ri3msg lock`
  (from another console, with `RI3_SOCK` set) tries again. Another
  locker started meanwhile takes over the lock.
- `get_tree` has `"locked": true|false` at its root; subscribers to
  `lock` get `{"event":"lock","change":"locked"|"unlocked"}`.

## Starting the lock

- `lock`: "Lock the session." Runs `[lock] command` through `sh -c`, like
  `exec`; `ri3-lock` is found next to `ri3`, then in `PATH`. Nothing
  happens while a live lock holds the session or a lock command still
  starts. Default binding `Mod+Ctrl+l`.
- **Idle:** the time since the last key, pointer or touch event. After
  `[idle] lock` seconds `ri3` runs `lock`; after `[idle] screens-off`
  seconds it turns every output off (DPMS) and draws nothing. Any input
  turns them on again, and that input goes nowhere else. While a visible
  window or panel holds an idle inhibitor (`zwp_idle_inhibit_v1`, as
  video players do), the times do not run. `reload` starts the times
  over when `[idle]` changed. In `ri3 --nested` the times do not apply,
  since the input goes to the session around it.
- **Sleep** (from a TTY): `ri3` holds a logind `delay` inhibitor for
  sleep. On `PrepareForSleep(true)` with `before-sleep`, it runs `lock`
  and lets the inhibitor go once the lock screen is up, or after 3
  seconds. It takes a new inhibitor after resume, and turns the screens
  on.
- logind's `Lock` signal for the session (`loginctl lock-session`) runs
  `lock`; `Unlock` is ignored, so only the password unlocks.
- Without logind, `ri3` logs one warning and locks only by command and
  on idle.

## `ri3-lock`

- An iced client over `ext-session-lock`, one surface per output. If
  the compositor refuses the lock, it exits with status 1.
- Each surface shows the time (`HH:MM`, large) and the date, centred,
  and under them the password field: one `●` per character, never the
  text. Under the field: `Checking…` while PAM runs, `Wrong password`
  after a failure, else `Caps Lock is on` when the letters typed say so
  (an uppercase letter without `Shift`, or a lowercase one with it).
- Keys: typing adds; `Backspace` deletes; `Escape`, `Ctrl+u` and
  `Ctrl+w` clear; `Enter` checks a non-empty password. Keys are ignored
  while PAM runs.
- PAM service `ri3-lock` when `/etc/pam.d/ri3-lock` exists (shipped in
  `crates/ri3-lock/pam.d/`, `auth include login`), else `login`. The
  user is `$USER`. Only `pam_authenticate` and `pam_acct_mgmt` run, on a
  thread; PAM sets the delay after a wrong password.
- On success the lock ends and `ri3-lock` exits 0. The password is held
  in buffers that are overwritten when cleared and when dropped.
- Colours as [the theme](theme.md) says for the lock screen, with
  `warning` for the Caps Lock note. Font: the bar's, until `[theme]
  font` is built.
