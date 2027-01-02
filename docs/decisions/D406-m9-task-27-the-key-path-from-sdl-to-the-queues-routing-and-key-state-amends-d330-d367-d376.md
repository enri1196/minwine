# D406. M9 Task 27: the key path from SDL to the queues, routing and key state (amends D330, D367, D376)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D414, D427, D429, D442, D1263, D1650
- **Superseded by:** —

**Decision.** Physical keys travel from SDL's key events to an input queue
per thread in the NT layer, as Windows' key messages with set-1 scan codes,
virtual keys from the thread's Windows layout (D407) and Windows' lParam
bits. They go to the logical focus window of the foreground input state,
whatever surface the compositor gave them to. Key state is kept per input
state, updated when a key message is removed from the queue; the
asynchronous state is the process's own view of the keys pressed while it
holds the keyboard. The rules are runs r1 and r2 of `m9_keyboard_probe`
(`docs/m9-evidence/task27-keyboard-probe-r1-windows`, run 45009438854;
`task27-keyboard-probe-r2-windows`, run 45009912990; Windows Server 2025
build 26100), whose `sendinput` family shows that SendInput reaches a
window on the runner, so its lines are real input.

**Context.** The pinned SDL 3.4.20 (read for behaviour) gives each key
event its evdev code (`raw`), SDL scancode and keycode, modifier state, a
repeat flag (SDL makes repeats from the compositor's repeat info) and a
nanosecond timestamp. When the keyboard focus leaves, SDL_ResetKeyboard
sends a key-up for every key still down (timestamp 0, keyboard id 0, raw 0)
before SDL_EVENT_WINDOW_FOCUS_LOST. At `wl_keyboard.enter` SDL reports the
modifier keys already down as key-down events. Today no key event leaves
`sys`, the NT layer has no input queue, `qs::KEY` is never set, and
TranslateMessage answers ERROR_NOT_SUPPORTED for key messages.

**Decision: what crosses the layers** (owned values only, no SDL or Wayland
pointer).
- `sys` turns SDL_EVENT_KEY_DOWN/UP into `WindowEvent::Key` (window id,
  evdev code, SDL scancode and keycode, modifier bits, down, repeat, and
  `reset` for SDL's reset key-ups), SDL_EVENT_TEXT_INPUT and
  SDL_EVENT_TEXT_EDITING into `Text` and `Editing` (D407, D410),
  SDL_EVENT_KEYMAP_CHANGED into `Keymap` with the current keymap's entries
  for the character keys (D407), and SDL_EVENT_KEYBOARD_ADDED/REMOVED into
  `Keyboard(present)`. A `Text` event that directly follows a key-down in
  the same poll is marked as coming from that key.
- The platform service passes them through its window-event queue
  unchanged. The runtime's `post_events` turns them into queue input with
  the logic of a new safe crate, `crates/keyboard` (no_std, no external
  dependency: scan codes, the layout tables, translation, lParam).

**Decision: scan codes and virtual keys.**
- *Scan codes* come from the evdev code through minwine's own table, from
  the Linux input event codes and Microsoft's keyboard scan code
  specification: codes 1 to 88 are the set-1 codes themselves; the
  extended keys (keypad Enter, right Ctrl, keypad /, Print Screen, right
  Alt, the navigation block, the Windows and Menu keys) are `e0`-prefixed,
  Pause is `e1 1d`, the ISO key (86) is 0x56, and the multimedia keys follow
  the specification's `e0` codes. An evdev code without a set-1 code is not
  delivered; its first occurrence is logged as `restriction key-unmapped`.
- *Virtual keys* come from the scan code through the thread's active
  Windows layout (D407), as Windows does: a layout switch changes what a
  physical key means. A key goes up with the virtual key it went down with,
  even across a layout switch.
- *AltGr.* Under a layout with AltGr (US-International, Italian) the right
  Alt brings a fake left Ctrl first: down `VK_CONTROL` 0x001D0001, then
  `VK_MENU` 0x21380001 as WM_KEYDOWN; on release the Ctrl goes up first as
  WM_SYSKEYUP 0xE01D0001, then the Alt as WM_KEYUP 0xC1380001 (r2
  `si-it-altgr-oem1`). Under US the right Alt alone is WM_SYSKEYDOWN
  0x21380001 (r1 `si-ralt-us`).

**Decision: the messages** (r1 and r2 `si-*`).
- *lParam:* repeat count (bits 0 to 15), scan code (16 to 23), extended
  (24), context (29: Alt down), previous state (30), transition (31). A key
  pressed under AltGr carries bit 29 and stays WM_KEYDOWN (r2
  `si-it-altgr-oem1`: 0x201A0001).
- *SYS or not:* WM_SYSKEYDOWN/UP when Alt is down and Ctrl is not, for F10
  (r1 `si-f10`), and for every key when the input state has no focus
  window (r1 `si-nofocus-d`, lParam 0x00200001); otherwise WM_KEYDOWN/UP.
  Alt's own release is WM_SYSKEYUP when no other key went down while it was
  held (r1 `si-alt-tap`) and WM_KEYUP otherwise (r1 `si-alt-f`).
- *Repeats.* SDL's repeats are key-downs with the previous-state bit set.
  A key-down for the same key as the newest unremoved key-down of the
  thread's input queue adds to that message's repeat count instead of
  queuing a new one (r1 `si-repeat-b`: three downs, one WM_KEYDOWN
  0x00300003).
- *Time:* the runtime's message clock (GetTickCount's) when the platform
  delivers the event; the position is the cursor's (Task 28).

**Decision: routing.** A key goes to the focus window of the foreground
input state (D367), or, when that state has no focus window, to its active
window as SYS messages; with no active window it is dropped. The surface
the compositor delivered it to does not matter (D367 and D377's routing to
the logical focus). A key-up goes to the focus window at the time of the
release, not the window that saw the key go down (r1
`si-held-c-up-after-focus-b`).

**Decision: the input queue** (amends D330).
- Each thread's queue gets an input list beside the posted messages. A
  retrieval takes, in order: sent work, posted messages, WM_QUIT, input,
  WM_PAINT, WM_TIMER (r1 `si-order`, `si-order-quit-first`). Filters apply
  to input as to posted messages (r1 `si-peek-filter-b`).
- Queued input sets QS_KEY, present and new, at once (r1
  `si-status-at-once` 0x10001); the new bit clears as D330 says, and
  GetInputState answers new key or mouse-button input (r1
  `si-inputstate 0` after GetQueueStatus cleared it). MsgWaitFor* wakes on
  QS_KEY as on any other bit.
- *Key state follows removal:* removing a key message (GetMessage,
  PeekMessage with PM_REMOVE) updates the input state's key array; a
  PM_NOREMOVE peek does not (r1 `si-keystate-a-before-get 0`,
  `si-keystate-a-after-get -127`, `si-keystate-g-after-noremove 0`).
  Posted and sent key messages never change it (r2 `ks-posted-*`,
  `ks-sent-r-after`).

**Decision: key state** (r2 `ks-*`).
- *Per input state:* 256 bytes, 0x80 down and 0x01 toggled, shared by
  attached threads. On AttachThreadInput the merged state keeps the kept
  state's array (D367's merge); after a detach both states have the array
  as it was (r2 `ks-other-after-detach-ctrl -128`,
  `ks-own-ctrl-after-detach -128`). The left and right keys (VK_LSHIFT and
  the others) are kept with their combined keys.
- *GetKeyState* answers the byte as a SHORT (down -128, toggled 1,
  r2 `ks-q -127`); a value outside 0 to 255 answers 0. *SetKeyboardState*
  replaces the caller's state's array, toggles and mouse buttons included,
  and leaves the asynchronous state alone (r2 `ks-async-*`).
  *Get/SetKeyboardState* with a bad pointer: FALSE, ERROR_NOACCESS (998).
- *GetAsyncKeyState* answers 0x8000 for a key the process saw go down and
  not up, while one of its surfaces holds the keyboard; it does not wait for
  the message's removal (r1 `si-async-a-before-get 1`). Outside the
  keyboard focus every key answers up (D376 row below).
- *The mouse buttons* (VK_LBUTTON and the others) are in the same arrays;
  Task 28 sets them (D405).

**Decision: the edges.**
- *Focus loss.* SDL's reset key-ups are not delivered: Windows sends no
  key-up to a thread that lost the foreground. The asynchronous state is
  cleared; the threads' key arrays keep what their last removed messages
  said until new input arrives, as on Windows.
- *Focus entry.* The modifier key-downs SDL reports at `wl_keyboard.enter`
  (before any other key event after the focus gain) update the asynchronous
  state only; no message is queued for them.
- *Seat removal.* When the last keyboard goes (`Keyboard(false)`), the
  asynchronous state is cleared, as on focus loss.
- *Shortcuts the compositor keeps* (Super, Alt+Tab on COSMIC) never reach
  the process and are not invented.

**The restriction rows** (D376's format, amends D376):

| Windows behaviour | Category | What minwine does | Decision |
|---|---|---|---|
| Keys pressed in other processes (GetAsyncKeyState, global key state) | Absent (protocol) | Answered as up while the process does not hold the keyboard; `restriction async-keys-unfocused` logged once at the first such query | D406 |
| Shortcuts the compositor handles | Policy | Not delivered and not synthesized | D406 |
| Key-ups for keys released while another client had the keyboard | Absent (protocol) | Not delivered; the thread's key state stays as Windows leaves it | D406 |
| Keys without a set-1 scan code | Windows-local | Not delivered; `restriction key-unmapped` once | D406 |
| Synthetic input (SendInput, keybd_event) and hooks | Windows-local, post-M9 (D405) | Not exported | D405 |

**ABI.** Window-bridge operation **104 KEYBOARD** carries the key-state and
layout selectors (listed in `docs/abi.md` with the implementation);
operation 14 TRANSLATE keeps its number (D407).

**Amends D330** (input between WM_QUIT and WM_PAINT; QS_KEY),
**D367** (the routing of keys to the logical focus is now built) and
**D376** (the rows above).

**Rules out:** synthesizing key-ups the compositor never sent; key state
updated at queuing time; a second keyboard path outside SDL; reporting
keys pressed while another client had the keyboard.
