# D1223. M11: the up-down and hot key controls (amends D440)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1231, D1232, D1233
- **Superseded by:** —

comctl32 has the window classes `msctls_updown32` and `msctls_hotkey32` in
both widths, and `CreateUpDownControl`. They are built as D440's and D1142's
classes are: the rules in `crates/controls` (`updown`, `hotkey`), tested on the
host, the window procedures in `guest-dlls/comctl32`. ICC_UPDOWN_CLASS,
ICC_HOTKEY_CLASS and ICC_WIN95_CLASSES are TRUE from InitCommonControlsEx now;
D440 had them FALSE with ERROR_NOT_SUPPORTED.

## The up-down control

From Learn ("About Up-Down Controls" and its reference):

- the messages UDM_SETRANGE to UDM_GETPOS32 and the styles UDS_WRAP to
  UDS_NOTHOUSANDS. UDS_HOTTRACK has no effect: the control is drawn in the
  classic look, as the others are;
- a maximum smaller than the minimum turns the arrows round; the range is 100
  to 0 until it is set, so that the up arrow counts down;
- UDM_GETPOS and UDM_GETPOS32 read the buddy again and report an error for no
  buddy, no number or a number outside the range;
- a list box as the buddy has its selection set and read;
- a step asks with UDN_DELTAPOS, whose answer refuses it and whose `iDelta` the
  parent may change, and then sends WM_VSCROLL or WM_HSCROLL.

Inferred, because Learn does not say:

- the accelerations before UDM_SETACCEL (1 at once, 5 after 2 seconds, 20 after
  5) and the repeat: first after a double click's time, then every 100 ms;
- the hexadecimal text, `0x` and at least four digits;
- the scroll message of a step that moves nothing is sent, that of a refused
  step is not;
- a text equal to the one there is not set again;
- a new range leaves the position alone;
- an edit control or a list box as the buddy takes the focus on a press, and an
  edit control's text is selected at the end;
- a buddy that is replaced gets back the width the control took, while it is
  still where the control put it. A dialog with UDS_AUTOBUDDY whose program also
  sends UDM_SETBUDDY would otherwise narrow the buddy twice.

`CreateUpDownControl` is exported by name. Windows exports it at an ordinal as
well; no source in the repository says which, so none is claimed.

## The hot key control

From Learn ("About Hot Key Controls"): HKM_SETHOTKEY, HKM_GETHOTKEY and
HKM_SETRULES, whose invalid combinations get the default modifiers too; the
system font until WM_SETFONT; EN_CHANGE by WM_COMMAND when the user changes the
hot key; ENTER, TAB, SPACE, DEL, ESC and BACKSPACE are not hot keys.

Inferred:

- those six keys clear the hot key and go to DefWindowProc;
- a modifier alone shows as `Ctrl + ` with no key, and leaves nothing when it
  comes up or the focus goes;
- the words `Ctrl`, `Shift`, `Alt` and `None` and their order. The key's name is
  GetKeyNameText's;
- HKM_SETHOTKEY keeps its value as given, without the rules;
- WS_EX_CLIENTEDGE is set at creation.

`m11_updown` and `m11_hotkey` and their x86 twins write each of these as an
"observe" line where a run on Windows can settle it.

The tab control keeps its own scroll arrows (D440, D710); it does not use the
up-down control.
