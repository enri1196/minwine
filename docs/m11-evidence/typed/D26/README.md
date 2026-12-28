# Native run D26 of the typing work

Run 52313319036 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 0f2ae8766 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

Asked: what a record does with references, objects and locked arrays; what `Invoke` leaves after a failure; which
flags `LoadTypeLibEx` takes; what the controls' own values are where D24 and D25 left a doubt; whether the
self-checking tests of the type libraries and the controls hold on Windows.

- **Records** (`m11_typed_records_probe`): `PutField` with `INVOKE_PROPERTYPUT` stores an object as
  `INVOKE_PROPERTYPUTREF` does; a text or `VT_EMPTY` for an object field is 80020005. A `VARIANT` field that holds a
  reference is read and copied as it is, with the same address. `PutField` and `PutFieldNoCopy` follow a reference. An
  array that is locked makes `RecordClear`, `RecordCopy` over it and `PutField` answer 8002000d.
- **`Invoke`**: the result is `VT_EMPTY` after a method that failed.
- **`LoadTypeLibEx`**: `LOAD_TLB_AS_32BIT`, `LOAD_TLB_AS_64BIT` and both together are taken, 3, 0x10 and 0x80 are
  80070057. The one that names the process' own size gives the library that is loaded already.
- **Pictures** (`m11_typed_rest_probe`): a metafile's placeable header has 1440 units to an inch. `put_KeepOriginalFormat`
  with a TRUE is 80004005 for a picture made from a handle. A picture without a description is saved as 8 bytes, and
  `PictureChanged` and `SaveAsFile` of it are S_OK.
- **The frame** (`m11_typed_frame3_probe`): the Help button is on while a page with a help file is seen, and pressing
  it calls nothing.
- **What failed**: `wide-names` of `m11_typed_typelib` (Windows does not load a library whose name has a full-width
  letter there), four checks of `m11_typed_controls`, one step of `m11_b_p15_frame`, two of `m11_b_p15_picture_own` and
  one of `m11_b_p15_font_own`. D1491 and D1493 say which minwine follows.
