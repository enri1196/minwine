# D397. M9 Task 26: the dialog manager and MessageBox as built (amends D371, D367, D387, D394, D396)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D399, D442, D1141, D1235, D1236
- **Superseded by:** —

**Context.** Slice 7d builds D371's dialog manager and MessageBox. Compared
with native run r3 (run 44389690549), 151 of the 177 `dlg-*`,
`ctl-classinfo-dialog`, `state-dlg-*` and `box-*` lines of
`m9_focus_probe` match, traces included. The differences left are listed
at the end; most come from font metrics and from r3's foreground window,
which was its console.

**Decision: the logic and the state.**
- *Host-tested logic.* `controls::dialog` holds the rules, tested with
  r3's template and values:
  - both template formats, DLGTEMPLATE and DLGTEMPLATEEX;
  - the item class ordinals;
  - dialog units, with MulDiv's rounding;
  - the horizontal base unit from the 52 letters' width;
  - the tab and group order;
  - GetDlgItemInt's number (`dlg-getitemint-*`).
- *The private state.* The dialog manager's state is a heap block: font,
  base units, default id, saved focus, result, owner, flags and style.
  Its 48-bit address is in bytes 24 to 29 of DLGWINDOWEXTRA, after
  DWLP_USER. The bridge's window long (op::LONG) now takes widths 2 and 6
  for extra bytes; before, every width other than 4 was 8.
- *The class.* `#32770` is a system class with r3's data: style 0x808,
  30 extra bytes, the arrow, no brush (`ctl-classinfo-dialog`).

**Decision: creation.**
- *Styles.* The template's style gains DS_3DLOOK, and WS_CLIPSIBLINGS
  unless it is a child. The extended style gains:
  - WS_EX_CONTROLPARENT;
  - WS_EX_DLGMODALFRAME under DS_MODALFRAME;
  - WS_EX_WINDOWEDGE with a dialog frame or sizing border
    (`dlg-exstyle 0x10101`, `box-exstyle-* 0x10101`);
  - WS_EX_CONTEXTHELP under DS_CONTEXTHELP.

  DS_CONTROL drops the caption and system menu.
- *The font.* The template's point size is converted at the system DPI.
  The base units are the font's tmHeight and the 52-letter average.
- *The place.*
  - DS_CENTER centres the dialog on its owner, or on the work area.
  - Otherwise the template's position is in the owner's client unless
    DS_ABSALIGN.
  - A top-level dialog is kept on screen.
- *Items.*
  - Each item is created with WS_EX_NOPARENTNOTIFY, its creation data
    and WM_SETFONT.
  - An Edit or ListBox item with WS_BORDER gets WS_EX_CLIENTEDGE instead
    (`dlg-item-Ed exstyle=0x204`).
- *The order.*
  - The window is created hidden, and its state and DWLP_DLGPROC are set.
  - A modal dialog's owner is disabled before WM_INITDIALOG
    (`dlg-owner-enabled 0`).
  - WM_SETFONT, then the items.
  - WM_INITDIALOG, then the focus to the first tab stop when it answers
    TRUE.
  - WM_CHANGEUISTATE(UIS_INITIALIZE).
  - The show, if the template says WS_VISIBLE. A dialog that its focus
    already activated is shown with SW_SHOWNOACTIVATE
    (`dlg-modeless-create-trace`: show:1,0, posing:0x57).

**Decision: DefDlgProc.**
- *Answers.* It calls the dialog procedure and answers DWLP_MSGRESULT. A
  few messages answer the procedure's value itself:
  - the WM_CTLCOLOR* messages;
  - WM_COMPAREITEM, WM_VKEYTOITEM, WM_CHARTOITEM and WM_QUERYDRAGICON;
  - WM_INITDIALOG.
- *Erasing* asks the dialog itself with WM_CTLCOLORDLG.
- *The focus.*
  - WM_ACTIVATE saves the focused control when the dialog goes inactive,
    and restores it when the dialog becomes active.
  - WM_SETFOCUS restores it too, unless the dialog has ended.
- *Closing.* WM_CLOSE posts IDCANCEL with the Cancel button's window.
- *Default ids.*
  - DM_GETDEFID answers MAKELONG(id, DC_HASDEFID).
  - DM_SETDEFID swaps BS_DEFPUSHBUTTON between push buttons.
- *Fonts.* WM_GETFONT and WM_SETFONT keep the dialog's font.
- *Teardown.* WM_NCDESTROY deletes a font the dialog made and frees the
  state.
- *Moving the focus* (WM_NEXTDLGCTL, Tab):
  - an Edit's text is selected (EM_SETSEL) before SetFocus;
  - the default push button follows the focus between push buttons.

**Decision: modal dialogs.**
- *The owner.* An invalid owner answers 0 with ERROR_INVALID_WINDOW_HANDLE
  (`dlg-modal-garbage-owner 0 1400`). A child owner is replaced by its
  top-level ancestor.
- *The loop.*
  - The dialog is shown at the loop's first idle.
  - The owner gets WM_ENTERIDLE when the queue is empty, unless
    DS_NOIDLEMSG.
  - Each message goes through IsDialogMessage, else TranslateMessage and
    DispatchMessage.
  - A WM_QUIT ends the dialog and is posted again for the caller's loop.
- *The end.* The dialog is destroyed, and the result is answered with
  last error 0 (`dlg-modal-result 44 0`).
- *EndDialog.*
  - It records the result; a second call replaces it.
  - On the first call, the owner is enabled at once, and a focus inside
    the dialog moves to the dialog.
  - Then SetWindowPos 0x97 hides the dialog, and a WM_NULL is posted to
    wake the loop.
  - A window that is no dialog is ERROR_WINDOW_NOT_DIALOG (1420); a bad
    window is 1400.

**Decision: activation** (amends D367). Activating a `#32770` window gives
the focus to nothing: the NT layer's plan has no focus step for it, and
DefDlgProc's WM_ACTIVATE restores its control's focus
(`dlg-modeless-create-trace`: the focus goes from the owner straight to
the dialog's Edit).

**Decision: the native focus** (amends D367).
- *A window shown while it is the foreground window* has the keyboard on
  Windows. The runtime asks the compositor to focus it, even under
  SWP_NOACTIVATE. The case is a dialog that its WM_INITDIALOG focus
  activated while hidden.
- *A compositor focus on a window shown without activation* stays the
  compositor's own (D367), except on the window its thread already holds
  as active: that changes no activation and gives the thread the
  foreground back. A compositor can move the focus off a new window and
  return it, and before this the box was then left without the
  foreground (`box-foreground-* box`).

**Decision: IsDialogMessage and the keyboard cues.**
- *Keys.*
  - Tab and Shift+Tab move between visible, enabled WS_TABSTOP controls,
    up to 256 children in z-order, and clear UISF_HIDEFOCUS.
  - The arrows move within a group.
  - Enter and VK_EXECUTE press the default button.
  - Escape sends IDCANCEL with the Cancel button's window.
  - WM_CHAR and WM_SYSCHAR mnemonics click their control.
  - WM_GETDLGCODE is asked first.
- *The cue state.* A window's keyboard-cue state lives with the window
  in the NT layer: bridge operation 103, op::UI_STATE.
  - DefWindowProc's WM_CHANGEUISTATE goes up to the top-level window.
  - WM_UPDATEUISTATE goes down to the children.
  - WM_QUERYUISTATE answers the state.
  - The controls hide their focus rectangles under UISF_HIDEFOCUS, and
    repaint when it changes.

**Decision: the item helpers.**
- GetDlgItemText and SetDlgItemText end with last error 0.
- GetDlgItemInt ends with last error 0. Its rules are in
  `controls::dialog` (`dlg-getitemint-*`).
- SetDlgItemInt, CheckDlgButton, CheckRadioButton, IsDlgButtonChecked and
  SendDlgItemMessage send to the item.
- MapDialogRect of a window that is no dialog is
  ERROR_WINDOW_NOT_DIALOG.

**Decision: MessageBox.** MessageBox builds a DLGTEMPLATE in heap memory
and runs it through the modal loop, as D371 planned.
- *The template.*
  - Style 0x90c801c1. Creation adds WS_CLIPSIBLINGS and DS_3DLOOK, giving
    0x94c801c5 (`box-style-*`).
  - The buttons come first, the first with WS_GROUP and the default with
    BS_DEFPUSHBUTTON. Then the icon (Static id 20, 0x50020003), then the
    text (Static id 0xFFFF, 0x50022080) (`box-child-*`).
  - The font is NONCLIENTMETRICS' lfMessageFont, in points.
  - With no caption, the caption is "Error".
- *The box's procedure at WM_INITDIALOG.*
  - It measures the text with DrawText (DT_CALCRECT | DT_WORDBREAK),
    wrapped at three fifths of the work area.
  - It sets the icon with STM_SETICON, from LoadIcon's IDI_* icons or
    MB_USERICON's.
  - It sizes the buttons to their widest label, lays them out centred
    below the text, and centres the box on a visible owner or on the
    work area.
  - It makes the MB_DEFBUTTON* button the default (DM_SETDEFID) and
    focuses it.
  - With an MB_ICON* style, it calls MessageBeep.
- *Ending.* Only the box's own buttons end it (`box-alive-after-*`).
  - MB_OK's one button is id 2 and answers IDOK.
  - A posted IDOK does nothing to an MB_OK box.
  - WM_CLOSE and Escape do nothing to MB_YESNO.
- *Other styles.*
  - MB_TOPMOST and MB_SYSTEMMODAL give WS_EX_TOPMOST.
  - MB_SETFOREGROUND gives DS_SETFOREGROUND.
  - MB_HELP adds a Help button (id 9). It calls MSGBOXPARAMS'
    lpfnMsgBoxCallback with a HELPINFO, else sends WM_HELP to the owner.
- *Results.* The answer is the button's id with last error 0
  (`box-result-*`).
- *Other functions.*
  - MessageBoxEx does not use its language.
  - The ANSI functions convert with the ANSI code page.
  - MessageBoxIndirect checks cbSize 80; otherwise it answers 0 with
    ERROR_INVALID_PARAMETER.
- *Not provided.* The layout's metrics are minwine's: Windows' message box
  layout is not documented to the pixel.

**Decision: a blit into a child's DC.**
- *The bug.* A BitBlt or StretchBlt with a source into a child window's
  DC drew at the child's origin in its top-level frame, but its source
  pixels stayed at the DC's own coordinates. Only the overlap of the two
  rectangles was drawn, with misplaced pixels, so a Static control's icon
  in the message box was cut to its corner.
- *The fix.* gdi now moves the gathered source with the destination. A
  host test covers it (`a_blit_into_a_child_dc_lands_at_the_childs_origin`).
  Top-level DCs, whose origin is (0, 0), were never affected.

**Decision: the controls' changes** (amends D387, D394, D396; r3's
dialog traces).
- *Button.*
  - A click sets the pushed state before SetFocus.
  - A radio button focused without a click sends BN_CLICKED when it is
    unchecked: Tab onto a radio button checks it
    (`dlg-isdialogmessage-tab-trace-2`: cmd:204,0).
  - WM_UPDATEUISTATE repaints a button whose cues changed.
- *Edit.*
  - A single-line Edit created with text sends EN_UPDATE and EN_CHANGE
    (`dlg-modeless-create-trace`: cmd:201,1024 and cmd:201,768).
  - A multi-line Edit's WM_GETDLGCODE leaves out DLGC_WANTALLKEYS for
    Escape, and for Enter without ES_WANTRETURN, so the dialog takes them
    (Windows documentation of ES_WANTRETURN).
  - Losing the focus invalidates a hidden selection rather than drawing
    at once.
  - A redraw always hides and shows the caret.
- *ListBox.* The focus change redraws only when there is a caret item.
- *ComboBox.*
  - Losing the focus sends CBN_SELENDCANCEL even when not dropped
    (`dlg-isdialogmessage-escape-trace`: cmd:207,10).
  - A combo box that is not owner-drawn adds CBS_HASSTRINGS to its style
    (`dlg-item-CB style=0x50010203`).

**Differences kept:**
- *Font metrics (D385).* minwine's dialog font is 16 pixels high where r3's
  is 13. This shows in:
  - `dlg-client`, the `dlg-item-*` rectangles and
    `dlg-mapdialogrect-4-8`;
  - `dlg-base-units` (GetDialogBaseUnits 0x100007 against 0x100008).
- *The `fg=` field of `state-dlg-*`.* r3's foreground window was its
  console, so it also sent the dialog WM_NCACTIVATE(0) where minwine sends
  (1) (`dlg-modal-trace`, `dlg-modeless-create-trace`).
- *An extra WM_WINDOWPOSCHANGED(0x1803)* in a hidden dialog's z-order
  step.
- *The owner chain's WM_WINDOWPOSCHANGING(0x13)* (D379), in
  `dlg-isdialogmessage-escape-trace` and `box-owner-trace-*`.
- *The `box-owner-trace-*` lines on the live desktop.* The compositor
  moved the focus off each box about 150 ms after it appeared, to another
  client. The process lost the foreground, and the owner was not
  reactivated when the box ended. This waits for the nested compositor
  and the physical-desktop runs.

**Amends D371** (the dialog manager's and MessageBox's details above),
**D367** (a dialog's activation takes no focus step; the native focus of
a foreground window shown without activation), **D387** (the Button
changes), **D394** (the Edit changes) and **D396** (the ListBox and
ComboBox changes).
