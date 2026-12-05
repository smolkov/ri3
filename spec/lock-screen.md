# Lock screen

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

- Uses `ext-session-lock`, so no window and no input reaches the session
  while locked, even if the lock screen crashes.
- Unlocks with the user's password, checked through PAM.
- Locks by command (`lock`), on idle after a set time, and before sleep.
