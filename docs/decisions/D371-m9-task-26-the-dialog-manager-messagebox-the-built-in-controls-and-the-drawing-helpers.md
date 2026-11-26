# D371. M9 Task 26: the dialog manager, MessageBox, the built-in controls and the drawing helpers

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D386, D387, D394, D395, D396, D397, D449
- **Superseded by:** —

**Context.** D365 put in scope the dialog functions, the dialog-item
helpers, MessageBoxA/W, the scroll-bar functions, the drawing helpers,
LoadStringA/W and the classes Button, Static, Edit, ListBox, ComboBox and
ScrollBar "to the extent the targets' dialogs use them", with no Wine or
ReactOS code (D1). Native run r3 of `m9_focus_probe` (run 44389690549)
traced the `ctl-*`, `dlg-*`, `box-*` and `help-draw*` lines, and r2 (run
44388701372, `docs/m9-evidence/task26-focus-probe-r2-windows`) showed
MB_OK's only button has id 2.

**Decision: where the code lives.** The dialog manager, MessageBox and the
six control classes are guest code in user32 (no_std Rust): window
procedures that draw through gdi32 and talk to their parents with
messages, exactly as a program's own controls would. The host keeps only
what every window has (D366). Each class is registered by user32 at
process start as a system class with r3's class data
(`ctl-classinfo-*`: styles, window extra bytes, cursors, no instance), and
`#32770` with DLGWINDOWEXTRA (30). Controls are drawn in the classic
(unthemed) look in Windows' system colours (`help-syscolors`); visual
themes are not attempted.

**Decision: the controls.** Each implements the messages, notifications
and styles the targets' dialogs use, with r3's orders: BM_CLICK, the
check, radio (auto radio groups as `ctl-radio*-click-trace`) and
three-state buttons, BS_DEFPUSHBUTTON and the DM_GETDEFID/DM_SETDEFID
interplay, WM_GETDLGCODE values (`ctl-dlgcode-*`), WM_CTLCOLOR* to the
parent before drawing, BN_CLICKED; Edit with single and multiple lines,
selection, replace, undo, limit (EN_MAXTEXT), ES_NUMBER (a non-digit is
refused with a beep, `ctl-edit-number-char-letter 1 50`), ES_PASSWORD,
ES_UPPERCASE, ES_READONLY, and EN_SETFOCUS/KILLFOCUS/UPDATE/CHANGE in
r3's order; ListBox with sorting, single and multiple selection, item data,
LB_ERR and its errors (ERROR_INVALID_INDEX 1413), LBN_*; ComboBox simple,
drop-down and drop-down list, with its Edit child (id 1001) and its
`ComboLBox` list, a top-level window (parent the desktop, `ctl-combo-list-*`)
shown in an SDL popup when dropped (D370) and holding the capture while
dropped (`state-ctl-cb-dropped capture=CLList`), CBN_*; Static text,
icon and frame styles; ScrollBar controls and window scroll bars with
SCROLLINFO, positions clamped to `max - page + 1`
(`ctl-sb-after-set`), GetScrollBarInfo, ShowScrollBar and the style bits
it changes, and ScrollWindow(Ex) moving the frame's pixels and invalidating
the uncovered area (`ctl-win-*`). Mouse-driven behaviour waits for Task 28's
input, keyboard for Task 27's; the message-level behaviour does not.
Controls a target does not use are not completed beyond what r3 checked.

**Decision: dialogs.**
- *Templates.* DLGTEMPLATE and DLGTEMPLATEEX from resources or memory, with
  DS_SETFONT/DS_SHELLFONT fonts; "MS Shell Dlg" maps to the system's dialog
  font, 8 point (`dlg-font-*`: height -11 at 96 DPI, weight 400); the base
  units come from that font's average character size (`dlg-base-units`,
  `dlg-mapdialogrect-4-8 6,13`). A dialog window is class `#32770` with the
  template's style plus WS_CLIPSIBLINGS and DS_3DLOOK's edge
  (`dlg-style 0x84c800c4`) and WS_EX_CONTROLPARENT, WS_EX_WINDOWEDGE and
  WS_EX_DLGMODALFRAME (`dlg-exstyle 0x10101`); items are children in
  template order (`dlg-children-zorder`), each with
  WS_EX_NOPARENTNOTIFY, the dialog font, and the class name or atom given.
  A missing resource is -1 (DialogBox) or 0 (CreateDialog) with 1812; a NULL
  template faults, as on Windows (r1).
- *Creation order* (`dlg-modeless-create-trace`): WM_SETFONT, the items'
  creation and their notifications, WM_INITDIALOG with the first tab stop,
  focus to the first tab stop when WM_INITDIALOG returns TRUE, then the
  show if WS_VISIBLE.
- *Modal dialogs* (`dlg-modal-trace`): DialogBox(Indirect)Param disables
  the owner (the top-level ancestor of the window given), runs a message
  loop that calls IsDialogMessage for the dialog, shows the dialog when
  the queue first goes empty (it is hidden during WM_INITDIALOG,
  `dlg-visible-in-init 0`), and returns EndDialog's value: EndDialog
  records the value (a second call replaces it, `dlg-modal-result 44`) and
  hides the dialog; the loop then re-enables the owner before the dialog
  is destroyed, so the activation returns to the owner. EndDialog of a
  window that is not a dialog is ERROR_WINDOW_NOT_DIALOG (1420) and changes
  nothing; of a modeless dialog it hides it and leaves it alive.
- *IsDialogMessage* (`dlg-isdialogmessage-*`, `dlg-focus-step-*`): Tab and
  Shift+Tab move between WS_TABSTOP items with GetNextDlgTabItem, arrow
  keys within a group with GetNextDlgGroupItem, a radio group gives the
  focus to its checked button, Enter sends the default id, Escape sends
  IDCANCEL, mnemonics click their item, keyboard UI state messages
  (WM_CHANGEUISTATE/WM_UPDATEUISTATE) follow r3, and other messages for
  the dialog or its items are translated and dispatched (TRUE); a message
  for another window is FALSE. These need Task 27's key messages to be
  produced by real keys; posted messages work now.
- *Item helpers:* GetDlgItemText/SetDlgItemText, GetDlgItemInt (sign,
  trailing characters and overflow as `dlg-getitemint-*`), SetDlgItemInt,
  SendDlgItemMessage, CheckDlgButton, CheckRadioButton, IsDlgButtonChecked,
  MapDialogRect, GetDialogBaseUnits; ERROR_CONTROL_ID_NOT_FOUND for a
  missing item.

**Decision: MessageBox** is a dialog built in memory (r3's `box-*`): class
`#32770`, style 0x94c801c5, extended style 0x10101, foreground, its owner
disabled; children are the buttons (ids IDOK..IDCONTINUE as the type
asks, MB_OK's single button with id IDCANCEL so Escape and WM_CLOSE work,
returning IDOK), a Static icon (id 20) for MB_ICON* and the text Static (id
65535); WM_CLOSE is ignored when there is no Cancel-like button (MB_YESNO).
Button texts are the English strings an en-US Windows shows (r3's
runner); localized texts wait for a UI-language decision. The layout follows Windows' documented metrics with the
message font (D343). MessageBoxA converts with the ANSI code page. With no
owner it activates its own window; the previous active window gets the
activation back on return (`box-owner-trace-*`).

**Decision: the drawing helpers.** DrawTextW/ExW (DT_CALCRECT, word
breaking, alignment, ellipsis flags, tabs, prefix handling) measure with
gdi32's text metrics and draw with its text output (`help-drawtext*`);
DrawEdge, DrawFocusRect, DrawFrameControl, FrameRect and GetSysColor/
GetSysColorBrush follow r3 (`help-drawedge-adjusted`, the system colour
table, one shared brush per colour, which DeleteObject answers TRUE for and
leaves alive, `help-syscolorbrush-after-delete same`). LoadStringA/W
read RT_STRING blocks; a missing string is ERROR_RESOURCE_DATA_NOT_FOUND
(1812), and a NULL buffer ERROR_INVALID_PARAMETER.

**Rules out:** Wine or ReactOS control or dialog code; host-side control
logic; a themed look claimed as Windows'; a success answer from a control
message the control does not implement.
