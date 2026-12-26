# D396. M9 Task 26: the ListBox and ComboBox controls as built (amends D371)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D397, D411, D449, D1235, D1314
- **Superseded by:** —

**Context.** Slice 7c ends with D371's ListBox, ComboBox and ComboLBox.
Compared with native run r3 (run 44389690549), 82 of the 88 `ctl-lb-*`,
`ctl-combo-*`, `ctl-cb-*`, `ctl-create-listbox`, `ctl-create-combo-*`,
`ctl-dlgcode-listbox`, `ctl-dlgcode-combo-*`, `ctl-classinfo-listbox`,
`-combobox`, `-combolbox` and `state-ctl-*` lines of `m9_focus_probe`
match, traces included. A demo rendered a sorted list box with its
selection and scroll bar, and a drop-down list, a drop-down and a simple
combo box.

**Decision: the ListBox class.**
- *Where it lives.* The procedure is user32's, a system class with r3's
  class data (style 0x88, 8 extra bytes, the arrow).
- *Its index logic* is in `controls::listbox`, host-tested with r3's
  sequence:
  - the sorted place, after the items that do not sort after the new one;
  - the searches, which wrap;
  - the selection and caret through inserts and deletes;
  - the top item, integral heights and the navigation keys.
- *Its storage.* The items are a heap array of records (text, data,
  selection, height). The state is words in a heap block whose address
  is the extra bytes, saved before anything that sends a message.
- *Comparisons* are CompareStringW with NORM_IGNORECASE in the list's
  locale (LB_SETLOCALE), the user's by default. They cover LBS_SORT,
  LB_FINDSTRING (prefix) and LB_FINDSTRINGEXACT (whole). A list without
  strings compares item data, and a sorted one asks WM_COMPAREITEM.
- *r3's values.*
  - Sorted adds: pear 0, apple 0, Fig 1; the insert answers its index.
  - LB_GETTEXT answers the length.
  - A bad index is LB_ERR with ERROR_INVALID_INDEX (1413), except for
    LB_SETCURSEL, which answers LB_ERR with no error and keeps the
    selection.
  - LB_SETITEMDATA answers TRUE.
  - LB_DELETESTRING answers the items left.
  - A multiple-selection list's LB_GETCURSEL answers its caret, and its
    LB_GETSELCOUNT counts.
  - A single-selection list's LB_GETSELCOUNT is LB_ERR.
  - WM_GETDLGCODE is 0x81.
- *Last errors.* Windows' item storage is reallocated for each item past
  the second, and when items go:
  - an add or insert past two items, a delete and a reset end with last
    error 0 (`ctl-lb-add-fig 1 0`, `ctl-cb-add-c 2 0`, `ctl-lb-delete 3
    0`, `ctl-lb-reset 0 0`);
  - the first two adds keep the caller's error;
  - LB_SETCURSEL draws its text at once, and DrawText ends with 0 (D387,
    `ctl-lb-setcursel 2 0`);
  - LB_SETSEL only invalidates, and keeps the caller's error
    (`ctl-lb-multi-setsel 0 12345`).
- *Painting.*
  - WM_PAINT asks the parent with WM_CTLCOLORLISTBOX twice, for the
    background and for the items (`ctl-lb-reset-trace`).
  - LB_SETCURSEL draws at once, asking once (`ctl-lb-setcursel-trace`).
  - Selected items are in COLOR_HIGHLIGHT and COLOR_HIGHLIGHTTEXT; the
    caret item gets a focus rectangle while focused.
  - Owner-draw lists get WM_MEASUREITEM, WM_DRAWITEM and WM_DELETEITEM;
    WM_DELETEITEM also goes for an item with data (Windows documentation).
  - LBS_USETABSTOPS expands tabs, and LBS_MULTICOLUMN lays items out in
    columns.
- *Bars.* A list created with WS_VSCROLL shows its bar while its items
  overflow, and hides it otherwise unless LBS_DISABLENOSCROLL (D395). It
  remembers its creation styles, since hiding a bar removes the bit.
- *Integral heights.* Without LBS_NOINTEGRALHEIGHT the window shrinks to
  whole items as it is sized (Windows documentation).
- *The user's input.*
  - A click selects by the list's kind (toggling in LBS_MULTIPLESEL), and
    a drag follows in a single-selection list.
  - The arrows, Page Up, Page Down, Home and End move the caret and
    selection; the space bar toggles in LBS_MULTIPLESEL.
  - A typed character finds the next item starting with it.
  - LBS_WANTKEYBOARDINPUT asks WM_VKEYTOITEM, and WM_CHARTOITEM for a
    list without strings.
  - LBN_SELCHANGE, LBN_DBLCLK, LBN_SETFOCUS and LBN_KILLFOCUS go under
    LBS_NOTIFY.
  - Shift and Ctrl wait for Task 27: an extended selection selects one
    item.
- *Not provided.* LB_DIR and LB_ADDFILE (DlgDirList is post-M9) answer
  LB_ERR with ERROR_NOT_SUPPORTED.
- *GetListBoxInfo* answers the items per column.

**Decision: the ComboBox and ComboLBox classes.**
- *Registration.* Both are system classes with r3's data: ComboBox style
  0x8b and ComboLBox 0x808, 8 extra bytes each, the arrow. WM_GETDLGCODE
  is 0x81.
- *The parts.*
  - An Edit child, id 1001, except for CBS_DROPDOWNLIST
    (`ctl-combo-drop-item-*`).
  - A ComboLBox: the ListBox procedure under LBS_COMBOBOX, telling and
    asking its combo box.
  - The combo box drops WS_VSCROLL and WS_HSCROLL from itself and gives
    them to its list.
  - A drop-down's window is its face: the line's height plus six.
- *A drop-down's list* has style 0x44808041, extended style 0x80 and the
  desktop as parent, with no owner (`ctl-combo-list-*`).
  - The combo box is its creation parameter.
  - The runtime keeps it with no SDL window while hidden. When it shows,
    it becomes an SDL popup of the combo box's toplevel at its rectangle
    (`Geometry.popup_of`, `popup_live`); the popup goes when it hides.
  - SDL popups cannot move, so a new one is made for each drop.
- *Dropping down* (`ctl-cb-showdropdown-trace`, `state-ctl-cb-dropped`):
  - CBN_DROPDOWN;
  - the face repainted;
  - the list shown below the combo box without activation, at the dropped
    height or the items' if fewer, holding the capture;
  - the focus stays where it was.
- *Closing* (`ctl-cb-hidedropdown-trace`):
  - CBN_SELENDOK or CBN_SELENDCANCEL;
  - the list given back the selection (it draws twice);
  - the list hidden and the capture released;
  - SetWindowPos 0x16 on the combo box and the face repainted;
  - CBN_SELCHANGE for an accepted change, then CBN_CLOSEUP.
- *What closes it.* A click outside the list or the lost capture cancels.
  A button-up over an item chooses. F4 toggles, Enter chooses and Escape
  cancels; Alt+Down waits for Task 27.
- *The face.* A sunken edge and a DFCS_SCROLLCOMBOBOX button.
  - A drop-down list draws its selected item (WM_DRAWITEM with
    ODS_COMBOBOXEDIT when owner-drawn) and asks WM_CTLCOLOREDIT twice
    (`ctl-create-combo-list-trace`).
  - A combo box with an edit asks once (`ctl-create-combo-drop-trace`).
- *Forwarding.* The combo box forwards its children's WM_CTLCOLOR* to its
  parent. Owner-draw messages go to the parent as the combo box's own:
  ODT_COMBOBOX, its id and window.
- *Notifications from the children:*
  - EN_CHANGE and EN_UPDATE become CBN_EDITCHANGE and CBN_EDITUPDATE;
  - the edit's focus becomes CBN_SETFOCUS and CBN_KILLFOCUS;
  - LBN_SELCHANGE becomes CBN_SELCHANGE (at once for a simple combo box,
    at the close for a dropped list);
  - LBN_DBLCLK becomes CBN_DBLCLK.
- *Text.*
  - WM_SETTEXT on a combo box with an edit sets the edit's text quietly:
    no EN_UPDATE or EN_CHANGE reaches the combo box
    (`ctl-cb-drop-settext-trace`).
  - On a drop-down list, WM_SETTEXT selects the exact item or answers
    CB_ERR.
  - WM_GETTEXT answers the edit's text or the selected item's.
  - CB_SETCURSEL and CB_SELECTSTRING show the item in the face
    (`ctl-cb-text-after-*`).
- *Messages.*
  - The CB_* list messages go to the list's LB_* messages.
  - CB_LIMITTEXT, CB_GETEDITSEL and CB_SETEDITSEL go to the edit; a
    drop-down list has none: CB_ERR with ERROR_INVALID_COMBOBOX_MESSAGE
    (`ctl-cb-list-limittext -1 1422`).
  - CB_RESETCONTENT answers TRUE (`ctl-cb-reset 1`).
  - CB_SHOWDROPDOWN answers TRUE.
  - CB_DIR is CB_ERR with ERROR_NOT_SUPPORTED.
- *GetComboBoxInfo* sends CB_GETCOMBOBOXINFO. A window that is no combo
  box answers FALSE with no error, whatever cbSize
  (`ctl-combo-info-not-combo 0 12345`); a combo box wants cbSize 64
  (`ctl-combo-info-bad-cbsize 0 87`).

**Differences kept:**
- the class atoms' values;
- `ctl-create-listbox-trace`'s WM_SIZE: Windows sends L1 a WM_SIZE after
  its creation, and minwine's integral-height resize happens during
  creation, so the probe cannot see it;
- the `fg=` field of `state-ctl-*`: r3's foreground window is its console;
- the dropped list as a separate SDL popup per drop. Its look on the
  desktop waits for the physical-desktop runs.

**Amends D371** (the ListBox's, ComboBox's and ComboLBox's details above).
