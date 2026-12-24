# D394. M9 Task 26: the Edit control as built (amends D371)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D395, D397, D410, D411, D415, D449, D712, D713, D714, D1104
- **Superseded by:** —

**Context.** Slice 7b builds D371's Edit control. Compared with native run
r3 (run 44389690549) under minwine, 42 of the `m9_focus_probe` output's 44
`ctl-edit-*`, `ctl-create-edit-*`, `ctl-dlgcode-edit*` and
`ctl-classinfo-edit` lines match, traces included. A demo window rendered
single-line, password, read-only, disabled, wrapped multi-line, centred
and right-aligned edits, and a selection, in the classic look.

**Decision: where it lives.**
- *The procedure* is user32's, registered as a system class (D386) from
  user32's DllMain with r3's class data: style 0x88 (CS_DBLCLKS |
  CS_PARENTDC), 8 extra bytes, the I-beam cursor, no brush.
- *Its logic* is in a new workspace crate, `crates/controls`:
  - lines, wrapping, positions, words, selection, undo, the limit and
    scrolling;
  - `no_std`, with no allocator and no `unsafe`, as `rtl`, `shell` and
    `com` are;
  - tested on the host with r3's values.

  user32 runs it over guest memory and the DC's font.
- *The text* lives in an `LMEM_MOVEABLE` HLOCAL, NUL-terminated, as Windows
  keeps it. For a multi-line control, EM_GETHANDLE gives the handle out
  and EM_SETHANDLE takes an application's handle (and frees the old one).
- *The state* is 40 words in a heap block whose address is the extra
  bytes. A handler saves it before anything that sends a message, because
  the parent's handler may send messages back to the control.
- *Characters sets.* For an ANSI caller, user32 converts the Edit
  procedure's text-carrying messages, as Windows does for its edit class:
  - EM_REPLACESEL's string;
  - EM_GETLINE's buffer;
  - EM_SETPASSWORDCHAR's character.

**Decision: lines.**
- *Line ends.* A line ends at CR LF, or at the soft break CR CR LF. A lone
  CR or LF is a character.
- *Wrapping.* A multi-line control without ES_AUTOHSCROLL or WS_HSCROLL
  wraps:
  - after the last space that fits, the spaces after it hanging at the
    line's end;
  - a word longer than the line breaks where it overflows.
- *Tabs.*
  - The default stops are every 32 dialog units (8 average characters of
    the control's font).
  - EM_SETTABSTOPS (multi-line) takes dialog units, a quarter of the
    average width each: one value is an interval, several are places. Up
    to 64 stops are kept.
- *Line queries* (`ctl-edit-multi-*`):
  - EM_GETLINECOUNT, EM_LINEINDEX and EM_LINEFROMCHAR keep the caller's
    last error;
  - EM_LINELENGTH and EM_GETLINE end with last error 0, as reading the
    text under LocalLock leaves it: LocalUnlock documents NO_ERROR when
    the lock count reaches zero.
  - EM_GETLINE copies no NUL.
  - A single-line control is one line.

**Decision: messages in r3's orders.**
- *WM_GETDLGCODE* is 0x89 for a single-line control and 0x8d for a
  multi-line one (`ctl-dlgcode-edit*`).
- *WM_SETTEXT* ignores the limit (`ctl-edit-text-over-limit-settext`). It
  puts the selection at 0, empties the undo and clears the modified flag.
  Then:
  - a single-line control sends EN_UPDATE and EN_CHANGE and invalidates
    with no erase (`ctl-edit-settext-trace`);
  - a multi-line one sends nothing and invalidates with an erase
    (`ctl-edit-multi-settext-trace`, and Windows' documentation of
    EN_CHANGE).
- *Typing, Backspace, Delete, EM_REPLACESEL, paste, cut and clear* send
  EN_UPDATE, then draw at once (one WM_CTLCOLOR*), then send EN_CHANGE
  (`ctl-edit-char-trace`, `ctl-edit-replacesel-trace`).
- *EN_MAXTEXT.*
  - With no room under the limit, EN_MAXTEXT is sent alone and nothing
    changes (`ctl-edit-char-over-limit-trace`).
  - A longer insertion is cut to fit, and EN_MAXTEXT follows EN_CHANGE.
  - As Windows documents EN_MAXTEXT, a single-line control without
    ES_AUTOHSCROLL refuses text wider than its view. A multi-line control
    without ES_AUTOVSCROLL refuses more lines than it shows.
- *The limit.* The default limit is 30000 (`ctl-edit-limit-get-default`);
  the documentation says 32767. EM_LIMITTEXT 0 sets the documented
  maximums.
- *EM_UNDO and WM_UNDO.* Undo is single-level:
  - one record of what the last change put in and took out;
  - consecutive typing, backspacing or deleting at one place extends it;
  - undoing swaps the record, so undoing again redoes, and the restored
    text is selected;
  - EM_REPLACESEL with FALSE empties it.

  An undo sends EN_UPDATE and EN_CHANGE and invalidates with no erase
  (`ctl-edit-undo-trace`). It ends with last error 5 (`ctl-edit-undo 1 5`).
  A single-line control answers TRUE whatever happened (documented).
- *EM_SETSEL.*
  - A start of -1 deselects; 0, -1 selects all; the caret goes to the end
    given.
  - It neither scrolls nor draws while the selection is hidden
    (`ctl-edit-setsel-trace`).
  - EM_GETSEL answers -1 when a position passes 0xFFFF.
- *Typed characters.*
  - Under ES_NUMBER, a non-digit is refused with MessageBeep, whose TRUE
    and ERROR_NOT_SUPPORTED are the call's (`ctl-edit-number-char-letter
    1 50`).
  - ES_UPPERCASE and ES_LOWERCASE convert typed characters
    (`ctl-edit-uppercase-text Q`).
  - ES_OEMCONVERT sends a typed character through the OEM code page and
    back.
  - A paste is not filtered (documented).
  - Ctrl+A, C, V, X and Z (characters 1, 3, 0x16, 0x18 and 0x1A) select
    all, copy, paste, cut and undo.
  - In a multi-line control, Enter types CR LF and Tab a tab.
- *ES_PASSWORD* shows `*` (`ctl-edit-password-char 42`). A multi-line
  control ignores it. WM_COPY and WM_CUT do nothing in a password control.
- *EM_SETREADONLY and EM_SETPASSWORDCHAR* change the style as the control's
  own state, with no WM_STYLECHANGING. They repaint with an erase
  (`ctl-edit-readonly-trace`).
- *Painting.*
  - A read-only or disabled control asks its parent with
    WM_CTLCOLORSTATIC, any other with WM_CTLCOLOREDIT.
  - WM_PAINT asks twice, once for the background and once for the text;
    WM_ERASEBKGND draws nothing (`ctl-create-edit-trace`).
  - The text is drawn opaque in the DC's colours.
  - A selection shows, while focused or always under ES_NOHIDESEL, in
    COLOR_HIGHLIGHT and COLOR_HIGHLIGHTTEXT.
  - A disabled control's text is COLOR_GRAYTEXT.
- *Focus.*
  - WM_SETFOCUS makes a caret (one pixel wide, a line high), draws once,
    shows the caret and sends EN_SETFOCUS (`ctl-edit-setfocus-trace`).
  - WM_KILLFOCUS destroys the caret, draws only when a selection hides,
    and sends EN_KILLFOCUS (`ctl-edit-killfocus-trace`).
  - The selection is kept (`ctl-edit-getsel-after-focus 6 6`).
- *Scrolling.*
  - A single-line control scrolls by a third of its width past the caret.
  - A multi-line control scrolls by lines, and by thirds horizontally
    when it does not wrap.
  - EM_LINESCROLL, EM_SCROLL, EM_SCROLLCARET, WM_VSCROLL and WM_HSCROLL
    (with EN_VSCROLL and EN_HSCROLL) and the wheel (three lines a notch)
    move the view.
  - The scroll bars themselves come with slice 7c.
- *The clipboard.* Text goes through CF_UNICODETEXT. A single-line control
  pastes up to the first line break; this rule is minwine's.
- *WM_CONTEXTMENU* offers Undo, Cut, Copy, Paste, Delete and Select All,
  each enabled by the control's state. The choice is sent as its message.
- *Keys.*
  - The arrows, Home, End, Page Up, Page Down and Delete work as WM_KEYDOWN
    messages.
  - Shift and Ctrl wait for Task 27's keyboard state: until then a key
    acts unmodified, and a move collapses the selection.
- *The mouse.* A click places the caret and a drag selects, holding the
  capture. A double click selects a word and its spaces, or what an
  EM_SETWORDBREAKPROC procedure's WB_LEFT and WB_RIGHT answer.
- *Margins.* EC_USEFONTINFO's narrow margin is a third of the font's
  average width (minwine's width). WM_SETFONT applies it.
- *EM_FMTLINES* (multi-line) puts soft breaks in WM_GETTEXT's copy and its
  length, not in the text.
- *Kept and answered:*
  - EM_SETIMESTATUS and EM_GETIMESTATUS (there is no input method yet);
  - EM_GETHANDLE of a single-line control answers 0, as documented.

**Differences kept:**
- the class atom's value;
- `ctl-edit-setfocus-trace`'s WM_IME_NOTIFY 10, 15 and 11, which Windows'
  input method sends when the control places its composition window (no
  input method until Task 27);
- the wrapping and the positions follow the installed fonts (D385);
- wrapping keeps the default rule even with an EM_SETWORDBREAKPROC
  procedure.

**Amends D371** (the Edit control's details above).
