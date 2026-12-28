# Native run D27 of the typing work

Run 52317025655 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit b9f89c536 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

Asked: whose the palettes of a picture are and when they go, which values put into a font are heard of, when a
picture has a file, what a type library is when it is loaded for the other kind of process, under which names
libraries can be saved, what `PutFieldNoCopy` does with references, what `Invoke` leaves in the result, what combase
does with a record that lacks something, and whether the changed tests hold on Windows.

- **Palettes** (`m11_typed_last_probe`): a picture that owns its handles, or was loaded, destroys every palette that it
  ever had, at its end and not before. One that does not own them destroys none.
- **The font's listeners**: a flag is told when the value put is not the 0 or 1 that is there, so 2 and -1 always are.
  "Bold" is told when it changes. A name in other letters' case is not told.
- **A picture's file**: one that was loaded while its file is not kept has none later either. An empty picture that is
  loaded leaves the size that was there, and `SaveAsFile` of it is S_OK and writes no size.
- **`LoadTypeLibEx`** (`m11_typed_widths_probe`): 0x20 and 0x40 give the sizes of 32 and 64 bits, both together those
  that the file has. The one with the process' own sizes is the library without a flag, the others are libraries of
  their own. `LIBFLAG_FHASDISKIMAGE` is not set in the library with the sizes of the file, whose maker the probe had
  not let go; run 52106714478 has it in a library that was only loaded. Run D28 asks whether that is the maker's own.
- **Records**: `GetRecordInfoFromTypeInfo` refuses one with a pointer (80028019). `PutFieldNoCopy` follows a reference,
  and stores the text or object it finds as it is.
- **Names of files**: `SaveAllChanges` writes to the ANSI name that is most like the one it got, and fails when there is
  none. `LoadTypeLibEx` takes every name.
- **combase**: a record without a description is 80070057 for `PropVariantCopy` when it has a value, and copied when it
  has none. `PropVariantClear` frees the block with a description, and leaves it without one.
- **What failed**: `told` of `m11_typed_controls` (bold), `wide-names` of `m11_typed_typelib` (both files were one),
  `odd-fields` there and `odd-puts` of the probe (the record with a pointer), and `m11_b_p15_frame` ended in its second
  frame in both widths. D1491 and D1493 say which minwine follows.
