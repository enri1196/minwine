# Native run D28 of the typing work

Run 52320629150 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit b90107664 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

Asked: what D27 left open of fonts, pictures and type libraries (`m11_typed_open_probe`, `m11_typed_fields_probe`), and
whether the changed tests hold on Windows.

- **Palettes**: a picture that owns its handles, or was loaded, destroys them always, also a halftone palette and one
  that was selected. `GetObjectType` of such a handle still says 5 afterwards; `GetObjectW` finds no palette.
- **A picture without a description**: `PictureChanged` is 80004005 and tells nobody, unless
  `put_KeepOriginalFormat(FALSE)` was called or a picture was loaded. `m11_b_p15_picture_own`, which asks for the type and
  the palette before, gets S_OK. Which call matters is asked in run D29.
- **Flags through `IDispatch`**: `put_Italic`, `put_Underline` and `put_Strikethrough` get the VARIANT_BOOL with its sign:
  TRUE is told each time, and 2 is no flag.
- **A font's connection point** works after the font's end.
- **Fields of records** (`one-field`): VT_INT and VT_UINT stay what they are. A pointer to a class, a union and an array
  of either have no description (80028019), and a record without a GUID as a field is 80070057. `GetField` of a SAFEARRAY
  that is NULL gives an array of one dimension. `GetFieldNoCopy` of a field that is an array has VT_ARRAY.
- **Puts** (`odd-puts`): `PutFieldNoCopy` converts a plain number as `PutField` does. Anything but the right array for a
  SAFEARRAY is 80070057.
- **An array's order** (`as-an-array`): `[2][3][4]` is an array whose first dimension is C's last, with the bounds reversed.
- **Locales**: the one that is asked for, its language, or 0; no other. Version FFFF.FFFF finds a library.
- **Other widths** (`seen-from-afar`): `cbSizeVft` of a dispinterface is that of the process. A dispinterface that was
  made without a base has none (8002802b). The descriptions of the records in this part are all the first one's: the
  libraries' records have the same GUIDs, so the part does not say what a record of another width is.
- **The maker's library** (`same-library`): `LoadTypeLibEx` of a file whose maker is there gives the maker's own library,
  without LIBFLAG_FHASDISKIMAGE; that is what run D27 saw. Every loaded library has `ICreateTypeLib2`.
- **What failed**: `nothing-yet` of `m11_typed_controls` (put_KeepOriginalFormat, see above), `widths` of
  `m11_typed_typelib` (the vtable of a dispinterface), and in `m11_b_p15_typelib_own` what D1321 marks inferred: a type
  that another needs is deleted (0), libraries that import each other stay, a retval parameter of a dual interface's
  `IDispatch` side, and a library that is there in English only is not found for Japanese.
