# D1141. M11: what an installer's pages show: controls over each other, fonts and updates

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The Notepad++ installer's windows, opened for the first time, showed controls
missing, in the wrong font or without their picture. user32 now follows Learn
there, for both widths:

- *Group boxes.* A group box is usually made after the controls in it, so it
  paints after them. It leaves out the area of the visible siblings above it in
  z-order, instead of painting its background over them.
- *Button state and font.* A 32-bit program's LONG_PTR holds one 32-bit
  value, so the state and the font are two LONGs, at extra bytes 0 and 4.
- *Dialog fonts.* A dialog deletes the font it made from its template. A font
  the program gave it with WM_SETFONT is the program's: NSIS gives its outer
  dialog's font to each page, and lost it with the first page.
- *Bitmap statics.* SS_BITMAP shows STM_SETIMAGE's bitmap and takes its size;
  SS_REALSIZECONTROL stretches it to the control and SS_CENTERIMAGE centres
  it, and both keep the control's size.
- *Static text* is drawn with the background colour and mode the DC has after
  WM_CTLCOLORSTATIC, opaque unless the parent changed it (Learn's example for
  that message sets the colour and nothing else). With a null brush only the
  text covers what is under it.
- *RedrawWindow* with RDW_UPDATENOW or RDW_ERASENOW reaches the children too:
  with RDW_ALLCHILDREN, or without RDW_NOCHILDREN in a window that does not
  clip its children (D366 had the flags act on the regions only).
- *UpdateWindow* also paints the children that have an update region. Learn
  does not say so; Wine and ReactOS agree on it, and the native runs filed so
  far do not show it either way. Only children of the calling thread are
  painted there.

D387 and D397 described the controls and the dialog manager as first built;
D336 described UpdateWindow for windows without children.

Tests: `m11_dialog_look` and `m11_wow64_dialog_look`.
