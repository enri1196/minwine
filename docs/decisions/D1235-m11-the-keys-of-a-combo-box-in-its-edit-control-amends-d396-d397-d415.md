# D1235. M11: the keys of a combo box in its edit control (amends D396, D397, D415)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**The edit control of a combo box gives the combo box its keys**, so the list of a
CBS_DROPDOWN control opens, moves and closes by keys as that of a
CBS_DROPDOWNLIST control does. Before, those keys worked only when the combo box
itself had the focus, which it never has with an edit control: an open list could
not be closed or moved through.

**The keys.**

- The edit control passes on UP, DOWN, PAGE UP, PAGE DOWN, F4, ALT+UP and
  ALT+DOWN, and RETURN and ESC while the list is open. It keeps every other key:
  LEFT, RIGHT, HOME and END move its caret with the list open too.
- WM_KEYDOWN and WM_CHAR sent to a combo box with an edit control go to the edit
  control.
- An edit control outside a combo box is unchanged.

**The notifications** are those that D415 records for a drop-down list:
CBN_SELENDOK and CBN_SELCHANGE for a change with the list closed, CBN_SELCHANGE
alone with it open, CBN_SELENDOK and CBN_CLOSEUP when RETURN, F4 or ALT+UP closes
it, CBN_SELENDCANCEL and CBN_CLOSEUP for ESC. A CBS_SIMPLE control sends
CBN_SELENDOK before every CBN_SELCHANGE, and no CBN_SELENDCANCEL when the focus
goes (D397 sent it).

**The extended user interface** (CB_SETEXTENDEDUI): F4 does nothing, DOWN opens a
closed list and the mouse wheel does nothing over a closed one. A CBS_SIMPLE
control has none: CB_ERR, and CB_GETEXTENDEDUI stays FALSE.

**In a dialog**, WM_GETDLGCODE adds DLGC_WANTMESSAGE for a WM_KEYDOWN of RETURN or
ESC while the list is open, in the combo box and in its edit control. RETURN and
ESC then close the list; with it closed they are the default button's and
Cancel's as before.

**Where each rule comes from.**

- Observed, for a drop-down list (keyboard probe runs r3 and r4, `cc-combo-*`;
  `docs/m9-evidence/`): the orders above, except for CBS_SIMPLE.
- Documented (Learn, "Combo Box Features", "About Combo Boxes", CB_SETEXTENDEDUI,
  CBN_SELENDOK, CBN_SELENDCANCEL): the edit control passes on "certain keys", UP,
  DOWN and F4 among them; WM_KEYDOWN and WM_CHAR go to it; the extended user
  interface; the notifications of CBS_SIMPLE.
- Inferred, no filed run shows them: that the edit control passes on RETURN, ESC,
  the page keys and ALT with an arrow; that a CBS_DROPDOWN control's orders are a
  drop-down list's; that LEFT, RIGHT, HOME and END stay with the edit control;
  DLGC_WANTMESSAGE; and under the extended user interface that UP still changes
  the selection of a closed list and ALT with an arrow still opens and closes it.

**Open.** RETURN on an item that the list has selected without telling sends 9, 1,
8 in minwine. Windows sent 7, 9, 9, 8, 1 through ComboBoxEx32 (run 51756426351,
CBS_DROPDOWNLIST). D1234 leaves that to the next run, which prints it for a plain
combo box.

`ComboBoxEx32` (D1224) sits on this: RETURN in the edit control of its open list now
ends the edit with CBENF_DROPDOWN and ESC closes the list; with the list closed
both still end the edit themselves.

`m11_combo_keys` and `m11_wow64_combo_keys` check these rules and print each step's
return value, state and notifications for a run on Windows.
