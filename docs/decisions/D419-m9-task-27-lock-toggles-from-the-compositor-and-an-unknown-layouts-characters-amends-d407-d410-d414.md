# D419. M9 Task 27: lock toggles from the compositor and an unknown layout's characters (amends D407, D410, D414)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D1650
- **Superseded by:** —

**Decision.** Two gaps left by D406, D407 and D414 are closed:
- where Caps Lock's, Num Lock's and Scroll Lock's toggle bits come from;
- how an unknown layout (D407, D413) gets its characters.

**Evidence.** Run r4 of `m9_keyboard_probe`
(`docs/m9-evidence/task27-keyboard-probe-r4-windows`, run 45070397530),
family `toggles`. It turns Caps Lock and Num Lock on through SendInput with
window A foreground, reads the toggle bits of other threads and of a new
process, then turns both off with window B foreground.

**What r4 shows** (each line `Caps Num Scroll` from GetKeyState):
- *Removal.* A's own bits change when A removes the lock keys' messages,
  not when they are queued (`tg-a-before-get 0 0 0`, then
  `tg-a-after-get 1 1 0`), as D406 says for every key.
- *Other threads see it.* Once A has removed them, these all read `1 1 0`
  without any key message of their own:
  - B, an older thread not attached to A (`tg-b-stale`);
  - a thread started after (`tg-new-thread`);
  - a process started after (`tg-child`).
- *Both ways.* When B removes the keys that turn the locks off, A reads
  `0 0 0` (`tg-a-end`), though A is no longer foreground and removes
  nothing.
- *The whole array is shared.* B's, the new thread's and the child's
  arrays equal A's (`tg-*-state`). That includes the toggle bits that
  earlier families' keys left on Backspace, Enter, Escape, Home and the
  Shift and Ctrl keys.
- *Foreground and typing.* Becoming foreground changes nothing
  (`tg-b-after-foreground 1 1 0`). With Caps Lock on, B's Q gives WM_CHAR
  0x51 'Q' (`tg-b-q-trace`).
- GetAsyncKeyState does not report the toggle: the child reads 0x0
  (`tg-child-async-capital`).

**Decision: the lock toggles.**
- *The system's locks* are the compositor's. SDL toggles its Caps Lock,
  Num Lock and Scroll Lock bits when it sends the lock key's press, so each
  key event's modifiers (SDL_KMOD_CAPS 0x2000, SDL_KMOD_NUM 0x1000,
  SDL_KMOD_SCROLL 0x8000) are the locks after that key. `sys` also reports
  SDL_GetModState's locks when a surface gains the keyboard focus. The
  NT layer keeps the newest of these reports.
- *A new input state* takes its VK_CAPITAL, VK_NUMLOCK and VK_SCROLL toggle
  bits from those locks. This amends D414's initial array, which r2 saw
  with every lock off (`tg-new-thread`, `tg-child`).
- *Removal shares them.* Removing a key message updates the remover's
  array (D406). When that key is a lock key, its toggle bit is then copied
  to every input state of the process (`tg-b-stale`, `tg-a-end`).
- *Focus gain resynchronizes them.* A lock changed while another client
  had the keyboard reaches minwine only in the focus gain's report. That
  report sets the three toggle bits of every input state, as another
  program's removal does on Windows (`tg-a-end`).
- The virtual keys of the keypad keep following each key event's own Num
  Lock bit (D406).

**Kept difference.** On Windows the whole array is shared, so the toggle
bits of keys other than the locks, and the down bits, reach every thread.
minwine shares only the three lock toggles. Other keys' toggle bits mean
nothing to programs. Whether down bits cross unattached threads is not
what r4 traced, so D406's per-state rule stays for them.

**Decision: an unknown layout's characters** (D407 said "from SDL's text
for the key", without saying when SDL gives none). SDL 3.4.20 makes a
key's text only while text input is started, after xkb compose, and never
with Ctrl or Alt held. Its keymap keeps the compositor's level-3 (AltGr)
characters, so minwine can tell whether the layout has AltGr.
- *AltGr.* An unknown layout whose SDL keymap gives any character key a
  level-3 character different from its plain one has AltGr. Its right Alt
  then brings the fake left Ctrl, as D406 says for the tables with AltGr.
  So its key-down is WM_KEYDOWN and TranslateMessage gives WM_CHAR.
- *Text input* is on, for an unknown layout, for the toplevel holding the
  keyboard whenever the foreground state has a focus window, whether that
  window has an input context or not. Without it SDL gives no text, and the
  window would get no printable characters. This amends D410's "text input
  left on for a window without a context", for unknown layouts only.
- *TranslateMessage* of WM_KEYDOWN under an unknown layout:
  - When SDL gave the key text (`Text` marked as the key's, D406), it posts
    one WM_CHAR per UTF-16 unit of the newest text for that key, with the
    key message's lParam. A compose result arrives on the key that ends the
    sequence, as SDL reports it.
  - When SDL gave none, it posts the US table's result only when that is a
    control character (below 0x20, or 0x7F): Enter, Tab, Backspace, Escape
    and the Ctrl combinations. A dead key, or a printable key without text,
    posts nothing.
- *WM_SYSKEYDOWN* (Alt held, no text from SDL) posts the US table's
  WM_SYSCHAR. Mnemonics then see the letter at the key that types it (the
  moved letters of D407). A non-letter key gives US's character.
- *An input method's commit* (`Text` not made by a key) for a focus window
  without a context posts one WM_CHAR per UTF-16 unit to that window. A
  window with a context gets D418's composition messages, as before.
- The key's text is kept per thread and scan code until that key's next
  key-down, so a TranslateMessage that runs after the key-up still finds it.

**Restriction rows** (D376's format):

| Area | Kind | Behaviour | Decision |
|---|---|---|---|
| Alt and non-letter keys under an unknown layout | Absent (SDL) | WM_SYSCHAR gives US's character | D419 |

**Amends D407:** an unknown layout's characters (above). **Amends D410:**
text input for an unknown layout. **Amends D414:** a new input state's
lock toggles.

**Rules out:** characters for an unknown layout from minwine's own copy of
xkb data; WM_CHAR from both SDL's text and the US table for one key.
