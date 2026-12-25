# D405. M9 Task 27: scope, the layout model, the IME and the user's standing approvals

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D407, D1208
- **Superseded by:** —

**Decision.** Task 27 covers its 68 ledger rows (31 user32 keyboard rows,
37 imm32 rows) plus four functions the targets import that the ledger
gives to others: `TranslateMessage` (its row moves from Task 04 to Task
27), `ToAscii`, `ImmGetIMEFileNameA` and `ImmEscapeW`. `SendInput`,
`keybd_event` and the window hooks stay post-M9. minwine presents Windows
keyboard layouts from its own tables for US, US-International and Italian,
chosen per xkb layout by matching SDL's keymap. The IME is a real input
method on the desktop (fcitx5 with Pinyin, installed by the user), seen
through SDL's text-input-v3 path. imm32 is a new guest DLL. The user
accepted these seven recommendations on 2026-11-22, before any code, and
granted a standing approval for this task's native runs.

**Context** (orientation on 2026-11-22, `master` at `62c5b0c`):
- The target imports were regenerated from Task 22's copies with
  `x86_64-w64-mingw32-objdump -p`: 2111 imports, 58 user32 and imm32 ones
  missing (`target/m9/task-27/regen/`, identical to the lists the task
  started from).
- The COSMIC compositor (cosmic-comp 1.11.0) offers
  `zwp_text_input_manager_v3`, `zwp_input_method_manager_v2`,
  `zwp_keyboard_shortcuts_inhibit_manager_v1`,
  `zwp_virtual_keyboard_manager_v1` and `zcosmic_keyboard_layout_manager_v1`
  (`target/m9/task-27/compositor-globals.txt`, from `WAYLAND_DEBUG=1
  wl-paste -l`). No CJK input method is installed; ibus has only its simple
  engine.
- The pinned SDL 3.4.20 source, read for behaviour:
  - a key event carries `raw`, the evdev code, so the physical key is known
    whatever the layout;
  - text comes only while text input is started for the window, never with
    Ctrl or Alt held, once per press and again per repeat, after xkb
    compose;
  - dead keys are invisible: their keysyms have no keymap entry, so a dead
    key is a press without text;
  - layouts are an index and a keymap each, with no name;
  - a preedit's cursor arrives in code points (SDL converts text-input-v3's
    UTF-8 byte offsets), not UTF-16 units;
  - through text-input-v3 the input method draws its own candidate window,
    and SDL receives no candidate list.

**Scope, in detail.**
- *The ledger's rows.* user32 (rule `keyboard-user32`): the key state
  (`GetKeyState`, `GetAsyncKeyState`, `Get/SetKeyboardState`), translation
  (`ToUnicode(Ex)`, `MapVirtualKey(A/W/ExW)`, `VkKeyScan(A/W/ExW)`,
  `GetKeyNameTextA/W`), the layouts (`GetKeyboardLayout`,
  `GetKeyboardLayoutList`, `GetKeyboardLayoutNameW`,
  `LoadKeyboardLayoutA/W`, `ActivateKeyboardLayout`,
  `UnloadKeyboardLayout`, `GetKeyboardType`) and the accelerators. imm32
  (rule `ime-imm32`): the 37 `Imm*` rows.
- *Added.* `TranslateMessage`: Task 04's bridge call (operation 14), which
  this task makes real, so a scope rule gives its row to Task 27. `ToAscii`
  (Notepad++) over ToUnicode. `ImmGetIMEFileNameA` (Chocolate Doom) and
  `ImmEscapeW` (Notepad++): for a layout that is not an IME, Windows
  answers 0, which is the real answer, not a stub.
- *Left out (post-M9, as the ledger says).* `SendInput` and `keybd_event`,
  and `SetWindowsHookExW`, `CallNextHookEx` and `UnhookWindowsHookEx`. Their
  imports keep the logging thunk; they are named to Task 46 as possible
  target blockers. Whether `SendInput` reaches a window on the Windows
  runner is still probed, since native fixtures may drive keys with it.
  Synthetic input through uinput or a virtual keyboard is ruled out.

**The keyboard layout model** (to be refined by decisions after the native
probe).
- *Tables.* minwine keeps Windows layout tables for US (`00000409`),
  US-International (`00020409`) and Italian (`00000410`): virtual keys,
  characters per shift state, dead keys and their compositions, key names.
  They are built from native probe output (ToUnicodeEx, MapVirtualKeyEx,
  VkKeyScanEx and GetKeyNameText on the Windows runner), never from Wine
  data (D1).
- *Which table.* Each xkb layout is matched to a table by comparing SDL's
  keymap for that layout with the tables' characters: here `us(alt-intl)`
  is `00020409` and `it` is `00000410`. An unmatched layout gets the US
  virtual keys, its characters from SDL's text, and a `layout-unknown`
  restriction line (D376's format).
- *Characters.* WM_CHAR from real keys comes from SDL's text, which is the
  compositor's own xkb and compose result. WM_DEADCHAR and ToUnicode come
  from the tables. Physical key events and composed text stay apart.
- *Switching.* A layout change sends WM_INPUTLANGCHANGE. A key held across
  a switch goes up with the virtual key it went down with.

**The IME.**
- The user installs fcitx5 with Pinyin (`fcitx5-chinese-addons`), which
  speaks input-method-v2; `fcitx5-mozc` is the alternative.
- Composition comes from SDL's editing and commit events. The candidate
  area follows ImmSetCandidateWindow, ImmSetCompositionWindow and the
  caret, passed to `SDL_SetTextInputArea` in D340's views.
- Text input is on while the focus window has an input context, as every
  Windows window has the default one; ImmAssociateContext(hwnd, NULL) turns
  it off.
- Unsupported, and bounded as such: TSF, the candidate list's contents (the
  input method draws its own window), IME UI windows, reconversion,
  conversion lists, editing a composition through ImmSetCompositionString,
  and the soft keyboard.
- `imm32.dll` is a new guest DLL at the next free base,
  `0x3FF8_1200_0000`, added to the guest DLL checks.

**The boundary with Task 28.** Task 27 owns the key-state array, including
the mouse buttons' virtual keys (VK_LBUTTON and the others). Task 28 sets
those bits when it delivers mouse buttons; until then they read as up,
and the documentation says so.

**Standing approvals (the user, 2026-11-22).**
- *Native runs.* This task's probe and fixture runs may push `master` and
  dispatch `m9-inherit-windows` without asking each time; each run is
  reported and filed unedited under `docs/m9-evidence/task27-*`.
- *The physical desktop.* Steps that need the user's hands (typing, layout
  switches, AltGr, dead keys, repeat, a key held across a focus change, the
  IME) are asked for when ready, after the probe and the first code slices,
  with the screen unlocked.

**Left as it is.** D404's deferred deactivation of the old foreground
thread stays unless the input routing needs it.

**Rules out:** a success stub for anything in scope; global key
surveillance or shortcuts the compositor grabs presented as seen; input
synthesized through uinput; layout or composition data copied from Wine or
ReactOS (D1).
