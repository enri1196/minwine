# D407. M9 Task 27: keyboard layouts, TranslateMessage and the character queries (amends D405)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D413, D414, D419, D1650
- **Superseded by:** —

**Decision.** minwine presents three Windows keyboard layouts, US
(`00000409`), US-International (`00020409`) and Italian (`00000410`), with
tables generated from native run r2 of `m9_keyboard_probe`. Each thread has
an active layout, as on Windows; the compositor's current xkb layout picks
the layout by matching SDL's keymap against the tables. TranslateMessage,
ToUnicode(Ex), ToAscii, MapVirtualKey(Ex), VkKeyScan(Ex) and GetKeyNameText
answer from the thread's layout and its dead-key state, so the characters of
real keys are Windows' characters. This amends D405, which took them from
SDL's text: SDL makes no text with Ctrl or Alt held, none for Enter, Tab,
Backspace or Escape, and hides dead keys, all of which Windows translates.
SDL's text remains the source for a layout minwine has no table for, and
for the input method (D410).

**Context.** Runs r1 and r2 (`docs/m9-evidence/task27-keyboard-probe-r1-windows`,
run 45009438854; `-r2-windows`, run 45009912990; Windows Server 2025 build
26100) dumped, for each layout, MapVirtualKeyEx in its modes, ToUnicodeEx
under ten key-state arrays with no state change, every dead key followed by
the letters, space, digits, Enter, an arrow, Ctrl+A and every dead key,
VkKeyScanEx for the printable and Latin-1 characters, GetKeyNameText for
each scan code with and without the extended bit, and TranslateMessage on
about ninety built messages (`tm-*`). In r1 the layouts family's
UnloadKeyboardLayout(NULL) unloaded Italian, so r2, with the layouts loaded
again per family, is the source of the tables.

**Decision: the tables.**
- `cargo xtask keyboard-tables` reads r2's `m9_keyboard_probe-stdout.txt`
  and writes `crates/keyboard/src/tables.rs`; `--check` fails when the file
  is stale. The file is generated and never edited by hand, like
  `apiset_table.rs`. The data are Windows' observed answers, not Wine's or
  ReactOS's (D1).
- Per layout: each scan code's virtual key (plain and `e0`), each virtual
  key's characters under none, Shift, Ctrl, Shift+Ctrl, Alt, AltGr,
  Shift+AltGr, Caps Lock, Caps+Shift and Caps+AltGr, the dead keys and
  their compositions, the keypad's characters with and without Num Lock,
  VkKeyScan's answers, MapVirtualKey's VK-to-scan and VK-to-character maps,
  and the key names (plain, extended, and with bit 25).
- Another layout needs another probe run and a new decision.

**Decision: layouts and handles** (r1 and r2 `kl-*`).
- HKLs: US 0x04090409, US-International 0xF0010409 (returned
  sign-extended, 0xFFFFFFFFF0010409), Italian 0x04100410. KLIDs as above.
- *Which layout.* When SDL reports a keymap (at the first focus and on
  every xkb group change), minwine compares it with each table for the
  character keys (scan codes 0x02 to 0x0D, 0x10 to 0x1B, 0x1E to 0x29,
  0x2B to 0x35 and 0x56) at no modifier, Shift and AltGr, skipping the
  table's dead keys, which SDL does not see. A table matches when every
  plain and Shift character agrees; among matches the most AltGr agreements
  win, then the order US, US-International, Italian. Here `us(alt-intl)`
  is US-International and `it` is Italian.
- *Unknown layout.* With no match, the layout is US's virtual keys, with
  the letters at the keys that produce them in SDL's keymap; its
  characters come from SDL's text for the key (marked by `sys`, D406), and
  its control characters from the US table. It is reported as US
  (0x04090409, `00000409`), and `restriction layout-unknown` is logged
  once.
- *A group change* posts WM_INPUTLANGCHANGEREQUEST (wParam
  INPUTLANGCHANGE_SYSCHARSET, lParam the HKL) to the foreground state's
  focus window; DefWindowProc activates the layout (r2 `dp-ilcreq`: then
  WM_IME_NOTIFY 2 and WM_INPUTLANGCHANGE).
- *GetKeyboardLayoutList* lists the layouts loaded in this process, in load
  order: the matched layouts seen so far, then those LoadKeyboardLayout
  added. The compositor's configured list is not visible through SDL (row
  below).
- *LoadKeyboardLayout:* the three KLIDs give their HKLs and join the list;
  any other string, valid or not, gives the current default layout with
  error 0 (r1 `kl-load-bad`, `-empty`, `-short`, `-zero`, `-unknown`:
  0x04090409); flags outside KLF_* give NULL and ERROR_INVALID_FLAGS
  (1004). A real Windows KLID minwine has no table for gives the default
  too, with `restriction layout-table-missing` once.
- *ActivateKeyboardLayout* returns the previous HKL; HKL_NEXT and HKL_PREV
  cycle the list; a bad HKL gives 0 with error 0; KLF_SETFORPROCESS sets
  every thread of the process. A change sends the thread's focus window
  WM_IME_NOTIFY(IMN_CLOSESTATUSWINDOW), WM_IME_NOTIFY(IMN_OPENSTATUSWINDOW)
  and WM_INPUTLANGCHANGE(0, HKL), and leaving a layout with AltGr posts
  WM_KEYUP(VK_CONTROL, 0x801D0001), the release of AltGr's fake Ctrl
  (r1 `kl-activate-*-trace`).
- *UnloadKeyboardLayout* removes a loaded layout and returns TRUE; a second
  time or a bad HKL, FALSE with the last error left alone; NULL removes the
  last layout of the list and returns TRUE (r2 `kl-unload-null`).
- GetKeyboardLayoutNameW gives the active KLID; GetKeyboardLayout(thread)
  that thread's layout, 0 for an unknown thread; GetKeyboardType answers
  4, 0 and 12 for types 0, 1 and 2, and 0 otherwise (r1 `kbtype-*`).

**Decision: TranslateMessage** (r2 `tm-*`).
- It returns TRUE for WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN and WM_SYSKEYUP,
  whatever it posts, and FALSE for any other message; a message for no
  window or a bad one gives FALSE and ERROR_INVALID_WINDOW_HANDLE (1400);
  a NULL MSG faults, as on Windows.
- A key-down posts WM_CHAR (WM_SYSCHAR for WM_SYSKEYDOWN) with the
  character the thread's layout gives the virtual key (the low byte of
  wParam) under the thread's key state, and the key message's lParam cut to
  32 bits. A dead key posts WM_DEADCHAR (WM_SYSDEADCHAR) with its spacing
  character and arms the thread's dead-key state; the next character key
  posts the composed character, or, with no composition, the spacing
  character with lParam bit 25 set and then the key's own character
  (`tm-usx-then-x`: 0x022D0001 then 0x002D0001). Key-ups, Shift and the
  dead state's key-up post nothing and keep the state.
- Alt in the key state does not change the character (`tm-a-alt-key`);
  Ctrl gives control characters (Ctrl+A 0x01, Ctrl+Enter 0x0A,
  Ctrl+Backspace 0x7F, Ctrl+[ 0x1B, Ctrl+Shift+2 0x00); keys without a
  character (F1, arrows, Delete, Num Lock off on the keypad) post nothing.
- A key message for a real key whose layout is unknown posts the text SDL
  gave for it; a hand-built VK_PACKET posts WM_CHAR 0 (`tm-vkpacket-*`).

**Decision: the character queries** (r2 `tu-*`, `dead-*`, `mvk-*`,
`vkscan-*`, `kn-*`).
- *Dead-key state* is the thread's, shared by TranslateMessage, ToUnicode,
  ToUnicodeEx and ToAscii (`toascii-usx-dead-e`); a key-up between keeps it
  (`dead-keyup-between`); wFlags bit 0 (menu) does not change it; bit 2
  neither reads nor stores it (`dead-nochange-flag`). A result longer than
  the buffer is cut, and the state is consumed (`dead-small-buffer`).
- ToUnicodeEx answers 0 for a bad HKL, a zero-sized buffer, a key-up (bit
  15 of the scan code), virtual key 0 and VK_PACKET.
- MapVirtualKeyEx's modes 0 to 4 come from the tables; another mode gives 0
  and ERROR_INVALID_PARAMETER (87); a NULL HKL is the thread's layout, a
  bad one gives 0. VkKeyScanEx with a bad HKL gives 0xFFFF. The functions
  without Ex use the thread's layout.
- GetKeyNameText gives the active layout's names (Italian's are its own:
  `CTRL (DESTRA)`, `ALT GR`); it copies at most size - 1 characters and a
  terminator and returns the count, 0 for size 0 or 1 or an unknown key,
  with the last error left alone.
- The A forms (ToAscii, MapVirtualKeyA, VkKeyScanA, GetKeyNameTextA)
  convert through the system code page (D408).

**The restriction rows** (D376's format):

| Windows behaviour | Category | What minwine does | Decision |
|---|---|---|---|
| The names of the user's keyboard layouts | Absent (SDL) | Layouts matched by keymap; an unmatched one is reported as US with `layout-unknown` | D407 |
| The list of configured layouts | Absent (SDL) | The layouts seen this session and those the program loaded | D407 |
| Layouts beyond the three tables | Windows-local | LoadKeyboardLayout gives the default; `layout-table-missing` | D407 |
| Dead keys of an unknown layout | Absent (SDL) | Characters as SDL composed them; no WM_DEADCHAR | D407 |

**ABI.** TranslateMessage stays operation 14; its row moves to Task 27
(D405). The layout and query selectors are operation 104's (D406).

**Amends D405:** the characters of real keys come from the Windows tables
when the layout is matched; SDL's key text is used only for an unknown
layout.

**Rules out:** layout data from Wine, ReactOS or xkb's own tables presented
as Windows'; guessing a layout's name; WM_CHAR from both the table and
SDL's text for one key.
