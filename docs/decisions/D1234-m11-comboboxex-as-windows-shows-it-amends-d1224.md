# D1234. M11: ComboBoxEx as Windows shows it (amends D1224)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Four rules of the ComboBoxEx control change after run 51756426351 (Windows Server
2025, `m11_comboex` and its x86 twin, which printed the same;
`docs/m11-evidence/wow64-games/`):

- **CB_ADDSTRING answers 0** and adds no item. D1224 had CB_ERR. Observed for
  CB_ADDSTRING; that CB_INSERTSTRING and CB_DIR do the same is inferred.
- **ESC leaves the text in the edit control.** D1224 took the text of the selected
  item back. Observed: `ESC keeps the text`.
- **CBS_DROPDOWNLIST sends no CBEN_ENDEDIT**, neither when an item is chosen nor
  when the list closes. Observed: `notifications of a list closed -2`; the
  program prints the count of CBEN_ENDEDIT less 2, so none was sent by then. A
  choice that the program would have refused was made (`the selection refused 0`).
- **CBEM_GETITEM gives the parent's answer** for an image that is a callback.
  Observed: `an image the parent gives 1`. The run does not tell whether the
  control asked then, or had kept an earlier answer under CBEIF_DI_SETITEM.
  That the selected image, the overlay and the indent work alike is inferred.

**A press on the item's image does not return on Windows** while the button's
release does not come. Observed: the program printed `paint beside the edit
control` and nothing more until the runner ended it after 900 seconds, and its
next statement sends WM_LBUTTONDOWN to the image. That the control waits in a
loop as DragDetect does is inferred. minwine's press returns at once and
CBEN_DRAGBEGIN comes with a later WM_MOUSEMOVE; that stays until a run shows how
the wait ends. The program now posts a move, a release and ESC from a second
thread, prints which one ended the press, and ends itself if none does.

The run failed more lines that do not say what Windows does instead. minwine is
unchanged there and the program prints the values:

- a control with CBS_SIMPLE. Learn says that the style may not work properly;
- the window text of a CBS_DROPDOWNLIST control;
- CBEN_BEGINEDIT after RETURN and for a dropped list, and CBEN_ENDEDIT when the
  focus goes;
- the order of the WM_COMMAND codes of a choice (7, 9, 9, 8, 1 on Windows; 7, 9,
  1, 8 in minwine), which is user32's combo box's and is now also printed for a
  plain one;
- the height after CBES_EX_NOSIZELIMIT is taken away;
- where an image goes (3 on Windows, 4 in minwine) and how wide an indent is.
