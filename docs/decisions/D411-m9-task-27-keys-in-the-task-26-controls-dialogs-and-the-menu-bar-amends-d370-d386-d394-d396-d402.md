# D411. M9 Task 27: keys in the Task 26 controls, dialogs and the menu bar (amends D370, D386, D394, D396, D402)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D412
- **Superseded by:** —

**Decision.** With real key messages, key state and TranslateMessage
(D406, D407), Task 27 completes the keyboard behaviour Task 26 left to it:
Shift and Ctrl in the Edit and ListBox controls, Alt+Down and Alt+Up in the
ComboBox, the dialog manager's mnemonics through real WM_CHAR and
WM_SYSCHAR, and the menu bar's keyboard loop opened by F10, Alt and Alt
with a letter. The exact message orders of these controls and of the bar
loop under real input come from two new families of `m9_keyboard_probe`,
`menubar` and `controls`, driven by SendInput on the runner (run r1 showed
that SendInput reaches a window there, D406), before they are implemented;
the rules taken from them go in a later decision.

**Context.** Task 26 built the controls against posted key messages
(`m9_focus_probe` run r3, D394, D396, D397): their Shift and Ctrl behaviour
waited for key state (D394, D396), the ComboBox's Alt+Down for Task 27
(D396), the menu loop matched mnemonics by virtual key until
TranslateMessage existed (D386), and the menu bar's keyboard access was
left to "once Task 27 delivers the input" (D370). Run r2 of
`m9_keyboard_probe` (`docs/m9-evidence/task27-keyboard-probe-r2-windows`,
run 45009912990) showed what opens the bar: DefWindowProc sends
WM_SYSCOMMAND(SC_KEYMENU, 0) when F10 or Alt goes up after its own
key-down with no key between (`dp-keyup-f10`, `dp-alt-tap-up`;
`dp-alt-f-up` sends nothing), and SC_KEYMENU with the character for
WM_SYSCHAR (`dp-syschar-f`, `dp-syschar-space`).

**Decision, by part.**
- *The menu bar.* DefWindowProc's WM_SYSCOMMAND(SC_KEYMENU) runs the bar's
  keyboard loop on the window's thread, inside user32, as D370's popup
  loop does: lParam 0 selects the first bar item without opening it, a
  character opens the item whose mnemonic it is (WM_MENUCHAR when none
  matches), a space opens the system menu. Arrows, Enter, Escape and the
  letters move through the bar and its popups. The order of WM_ENTERMENULOOP,
  WM_INITMENU, WM_MENUSELECT, WM_INITMENUPOPUP and the end comes from the
  `menubar` family.
- *Mnemonics in the popup loop* match the character TranslateMessage gives
  for the key under the thread's layout (amends D386, which matched by
  virtual key).
- *The Edit control:* Shift extends the selection with the arrows, Home,
  End, Page Up and Page Down; Ctrl moves by word and to the ends; Shift+Delete,
  Ctrl+Insert and Shift+Insert cut, copy and paste; details from the
  `controls` family (amends D394).
- *The ListBox:* Shift extends and Ctrl moves the caret alone in
  LBS_EXTENDEDSEL, Ctrl+Space toggles; details from the `controls` family
  (amends D396).
- *The ComboBox:* Alt+Down and Alt+Up open and close the list, as F4 does
  (amends D396).
- *Dialogs:* IsDialogMessage receives real WM_CHAR and WM_SYSCHAR; Alt
  shows the keyboard cues through DefWindowProc's WM_CHANGEUISTATE as D397
  built; any difference real input shows is recorded with the `controls`
  family's rules.
- *The `m9_focus` fixture* (amends D402): its rule skipping
  TranslateMessage's WM_CHAR ends; the lines it skipped are compared once
  TranslateMessage translates.
- *D404's deferred deactivation* of the old foreground thread stays as it
  is: the key routing (D406) does not need it.

**Amends D370** (the bar's keyboard access is built here), **D386**
(mnemonics by character), **D394** and **D396** (the keys waiting for Task
27) and **D402** (the WM_CHAR rule).

**Rules out:** a menu bar loop of a design no run traced; mnemonics matched
by virtual key once characters exist.
