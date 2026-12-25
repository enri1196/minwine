# D1236. M11: GetNextDlgTabItem from inside a control (amends D397)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**GetNextDlgTabItem starts at the dialog's own control that has the given window
inside.** Before, a window that is not the dialog's direct child counted as none,
and the search began at the first or last control. The focus of a combo box with an
edit control is in the edit control, so TAB from it went to the dialog's first tab
stop, and could never pass a combo box that is the first one. The same held for the
combo box inside a `ComboBoxEx32`.

Learn calls the window only "the control to be used as the starting point for the
search". That a window deeper inside stands for the dialog's control is inferred
from dialogs with drop-down combo boxes, where TAB goes on. A window outside the
dialog still counts as none. GetNextDlgGroupItem is unchanged: a combo box keeps
the arrows (DLGC_WANTARROWS).

`m11_combo_keys` and `m11_wow64_combo_keys` check TAB and both directions.
