# D803. M11: hot keys fire only from the process's own focused window (amends D798)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The user decided (slice 7 answers) that a hot key
`RegisterHotKey` recorded (D798) posts `WM_HOTKEY` only while a window of
the process has the keyboard focus, and that minwine never grabs the
keyboard. D798's hot keys never fired.

## How it works

- **Where.** Each key event the compositor gives one of the process's
  windows goes through `Keyboard::key` (D406). Before its key messages are
  queued, a key-down (`WM_KEYDOWN` or `WM_SYSKEYDOWN`) is matched against
  the registrations (`nt_layer::hotkeys::HotKeys::fired`,
  `crates/runtime/src/windows.rs`).
- **The match.** It is the hot key whose virtual key is the key's, and
  whose modifiers are exactly the Alt, Ctrl, Shift and Windows keys down
  in the asynchronous key state. Either Windows key counts for `MOD_WIN`.
- **Repeats.** A repeat fires only a hot key registered without
  `MOD_NOREPEAT` (Learn).
- **What is posted.** `WM_HOTKEY` goes to the hot key's window, through
  its thread's queue, or as a thread message to the registering thread
  when it has no window:
  - wParam is the id;
  - lParam is the modifiers (without `MOD_NOREPEAT`) in the low word and
    the virtual key in the high word (Learn, `WM_HOTKEY`).
- **The key-down is not delivered** as a key message; the thread's key
  state still follows it. Its key-up is delivered. Both are **inferred**:
  Learn does not say what becomes of a hot key's own keystroke.

## Limits

`limit hotkey-delivery`:

- a keystroke made while another program has the focus fires nothing,
  because minwine takes no keystroke from the desktop;
- `WH_KEYBOARD_LL` hooks and raw input still see the key first, as before
  (D442, D431); whether Windows' hot keys come before or after them is not
  observed.

`limit hotkey-system-wide` (D798) stands: registrations stay the
process's own.

## Tests

`crates/runtime/src/windows.rs` `a_hot_key_fires_while_the_window_has_the_focus`:
Ctrl+F10 posts `WM_HOTKEY` (7, `0x00790002`), and F10's key-down is not
queued. `nt_layer::hotkeys` tests `fired`'s matching.
