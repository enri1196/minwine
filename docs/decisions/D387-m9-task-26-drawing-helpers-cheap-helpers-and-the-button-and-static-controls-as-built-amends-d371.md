# D387. M9 Task 26: drawing helpers, cheap helpers and the Button and Static controls as built (amends D371)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D397, D670, D1141, D1314
- **Superseded by:** —

**Context.** Slice 7a builds:
- D371's drawing helpers, on D385's text output;
- the cheap helpers D365 gave Task 26: rectangles, characters, OEM
  conversions and wsprintfW;
- LoadString;
- the first two built-in controls, Button and Static.

Compared with native run r3 (run 44389690549) under minwine, the
`m9_focus_probe` output matches:
- 75 of the 80 `help-*` lines;
- every `ctl-*` line of the buttons and statics, their traces included;
- `ctl-dlgcode-*` and `ctl-classinfo-button` and `-static`, except the
  string atoms' values.

On the COSMIC desktop a demo window showed every button type and a static
label in the classic look.

**Decision: the controls.**
- *Where they live.* Button and Static are user32's window procedures. They
  are registered as system classes (D386) from user32's DllMain with r3's
  class data:
  - Button: style 0x8b, 8 extra bytes, the arrow cursor, no brush;
  - Static: style 0x88, 8 extra bytes, the arrow cursor, no brush.
- *Their extra bytes.*
  - A button keeps its state (BST_* and a "down" bit) in the low 32 bits
    and its font in the high 32 (GDI handles are 32-bit, D335).
  - A static keeps its image for SS_ICON and SS_BITMAP, its font otherwise.
- *Reading their own text.* Like Windows' controls, they read it with no
  WM_GETTEXT: r3's traces show none.
- *BM_SETSTYLE* changes the style with no WM_STYLECHANGING or
  WM_STYLECHANGED (`ctl-push-setstyle-def-trace`).
- *Clicking* follows r3's order (`ctl-*-click-trace`).
  - BM_CLICK on an enabled button sends WM_LBUTTONDOWN and WM_LBUTTONUP to
    itself; a disabled button does nothing.
  - The button-down takes the focus and the capture and sends
    BM_SETSTATE(TRUE).
  - The button-up sends BM_SETSTATE(FALSE), then the automatic check:
    - a check box toggles;
    - a three-state box goes 0, 1, 2, 0;
    - an automatic radio button is checked, then every other radio button
      of its WS_GROUP group is asked WM_GETDLGCODE and unchecked, walking
      from it to the group's end and around.
  - It ends by releasing the capture and sending BN_CLICKED.
  - The space bar does the same when its keys are posted.
- *Repainting.* Each change repaints at once through the control's DC.
  Each paint asks the parent with WM_CTLCOLORBTN (push buttons) or
  WM_CTLCOLORSTATIC (the others and statics). The counts are r3's:
  - BM_SETSTATE and BM_SETCHECK: one, and only when the state changes;
  - WM_SETFOCUS: one;
  - WM_KILLFOCUS: one, plus an invalidation;
  - WM_ENABLE: two;
  - WM_SETTEXT: two for a button, one for a static.
- *WM_GETDLGCODE* (`ctl-dlgcode-*`):
  - push button 0x2020, default push button 0x2010;
  - check box 0x2000, radio button 0x2040;
  - group box and static 0x100.
- *DefWindowProc's WM_CTLCOLOR\** sets COLOR_WINDOWTEXT and answers
  COLOR_3DFACE's brush, or COLOR_WINDOW's for edits and list boxes.
- *Drawing.* The classic look: push faces from DrawFrameControl, a
  default button's black frame, check and radio glyphs, an etched group
  frame, the static types (text, rectangles, frames, etched lines, icons)
  and owner-draw through WM_DRAWITEM. Visual themes are not attempted
  (D371).

**Decision: the helpers.**
- *DrawText(Ex)W* (D371) lays text out with GDI's extents in the DC's
  font:
  - `&` prefixes, with the underline unless DT_HIDEPREFIX;
  - tabs every 8 average characters, or DT_TABSTOP's length (bits 8 to
    15 of the format, or DRAWTEXTPARAMS' iTabLength);
  - word breaking at spaces (DT_EDITCONTROL also breaks long words);
  - CR, LF and CR LF line breaks;
  - alignment, and DT_VCENTER and DT_BOTTOM for a single line;
  - end, word and path ellipses, and DT_MODIFYSTRING for one line;
  - margins;
  - DT_CALCRECT.
  - *Its value* is the height, or for DT_VCENTER and DT_BOTTOM the offset
    to the text's bottom (`help-drawtext-bottom 100`). An empty string
    answers 1 with no error (`help-drawtext-empty`); otherwise it ends
    with last error 0.
  - *Widths* are the installed fonts' (D385), so `help-drawtext-calc-*`
    widths differ.
- *DrawEdge* uses the classic colours:
  - raised: 3D light and 3D dark shadow outside, highlight and shadow
    inside;
  - sunken: the reverse;
  - BF_SOFT, BF_FLAT, BF_MONO and BF_MIDDLE as documented;
  - BF_ADJUST writes back the inside (`help-drawedge-adjusted`);
  - BF_DIAGONAL is ERROR_NOT_SUPPORTED.
- *DrawFocusRect* inverts every other pixel of the outline.
- *FrameRect* draws a one-pixel border in its brush.
- *DrawFrameControl* draws buttons, menu glyphs, scroll arrows and caption
  buttons with GDI fills, not Windows' Marlett glyphs. It ends with last
  error 0; a bad type is FALSE with no error.
- *System colours.*
  - GetSysColor answers r3's table for indexes 0 to 30; the table moves to
    `nt-types`, shared by user32 and gdi.
  - GetSysColorBrush gives one stock brush per colour: DeleteObject
    answers TRUE and leaves it alive.
- *Characters.* CharUpper and CharLower (one character, a string in place,
  or a buffer) use Unicode's simple mapping when it is a single character,
  and otherwise leave the character alone (ß and İ stay, as r3 shows).
  IsCharAlpha, IsCharAlphaNumeric, IsCharUpper and IsCharLower are
  Unicode's properties.
- *OEM conversions* go through UTF-16 with the code pages' tables (D382).
  Windows applies best-fit mappings that are not reproduced: `€` to
  OEM gives `?` where Windows gives `_`, and `░` to ANSI gives `?` where
  Windows gives `¦`.
- *wsprintfW and wvsprintfW* implement Windows' documented formats with no
  floating point and a 1024-character limit.
  - wsprintfW is an assembly entry in `ptr.rs`: it spills the register
    arguments to their home slots and passes wvsprintfW the list.
  - It is exported through `.drectve`, since rustc exports only Rust
    items (D12).
- *LoadStringW and LoadStringA* read RT_STRING blocks:
  - a NULL buffer is ERROR_INVALID_PARAMETER;
  - a missing string keeps FindResource's error (1812);
  - a zero size gives the string's read-only address.

**Differences kept:**
- the class atoms' values;
- the two OEM best-fit bytes;
- the DrawText widths (fonts);
- the radio button's round look, drawn from discs.

**Amends D371** (the controls' and helpers' details above).
