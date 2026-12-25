# D1224. M11: ComboBoxEx (amends D440)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1231, D1234
- **Superseded by:** —

comctl32 has the window class `ComboBoxEx32` in both widths: the parent of
user32's ComboBox, which fills it and which it draws. The items, with their
images, indents and texts, are the control's own; the combo box holds their
texts as strings, so that its keys, its search and its edit control work as they
do in a plain combo box. ICC_USEREX_CLASSES is TRUE from InitCommonControlsEx
now. Where the parts of an item go, the order of a search and the words of a
path are in `crates/controls` (`comboex`).

From Learn ("ComboBoxEx Control Reference"): the CBEM_* messages in both
character sets, the combo box messages Learn lists, the CBEN_* notifications,
texts, images and indents the parent gives, with CBEIF_DI_SETITEM, and the
`CBES_EX_*` styles. The control is as high as the combo box's face unless
CBES_EX_NOSIZELIMIT makes it smaller. An indent is 10 pixels.

Inferred, because Learn does not say:

- RETURN with a text that is an item selects it, and any other text selects
  none; ESC, and a refused CBEN_ENDEDIT, take the text of the selected item
  back; a refused choice in the list takes the selection before back;
- CBEN_ENDEDIT with CBENF_DROPDOWN is sent at CBN_SELENDOK, before the parent
  gets that message, and not when the list closes without a choice;
- CBEM_SETITEM of item -1 leaves no item selected;
- the face shows the image a selected item has, without the indent;
- CBES_EX_NOEDITIMAGEINDENT also gives the image's room to the text;
- a row is as high as the font or the images, whichever is higher;
- CBEN_DELETEITEM is sent for each item at CB_RESETCONTENT and at the end of the
  control;
- CB_ADDSTRING, CB_INSERTSTRING and CB_DIR answer CB_ERR: Learn does not list
  them, and a string without an item would be neither;
- CBEN_DRAGBEGIN's item is -1.

`m11_comboex` and its x86 twin write these as "observe" lines.

Not done: `iOverlay` is kept and given back but not drawn, because image lists
draw no overlays (D398); and the height of the dropped list is the one the
control was created with, because user32's combo box does not take another from a
later resize.
