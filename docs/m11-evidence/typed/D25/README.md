# Native run D25 of the typing work

Run 52299831369 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 4519d762e of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

Asked: do the self-checking tests of the typed controls hold on Windows; what D24 left open about the property frame,
the font's bits and the picture's handles.

- **The frame** (`m11_typed_frame2_probe`): `Show` is called once for each page. Apply and OK call `Apply` of the page
  that is seen, then of every page made so far, that one included. A status without `PROPPAGESTATUS_CLEAN` is a change.
  A page is given the keys of its own controls only. The Help button is there as soon as one page names a help file, and
  pressing it calls nothing. The frame stands 16,16 from a visible owner.
- **Fonts** (`m11_typed_controls_probe`): `put_Bold` always writes a weight, `put_Italic` looks at the lowest bit,
  `SetHdc` takes anything, a stream's name of 32 bytes is refused, a negative ratio gives a height of 1.
- **Pictures**: `SaveAsFile` without a kept file and with `fSaveMemCopy` FALSE is 80004005; `PictureChanged` keeps the
  file; an icon or cursor is saved as an icon file; `EnumConnectionPoints` is 80004001; a path is taken as it is first,
  then with its `%20` replaced.
- **What failed** in `m11_typed_controls`, `m11_typed_jpeg`, `m11_b_p15_font_own` and `m11_b_p15_picture_own` is what
  those files had inferred and Windows does otherwise, or what Windows is too slow for in the time of a part. D1491 says
  which minwine follows.
