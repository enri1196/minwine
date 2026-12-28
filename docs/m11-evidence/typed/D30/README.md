# Native run D30 of the typing work

Run 52326863244 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 066795c38 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- **The self-checking tests hold**: `m11_typed_typelib`, `m11_typed_controls`, `m11_b_p15_frame` and
  `m11_b_p15_picture_own` in both widths, `m11_b_p15_font` and `m11_b_p15_font_own` in 64 bits, all end with 0.
- **Which of two wrong things is said** (`odd-calls` of `m11_typed_ends_probe`): of a function that returns a record, what
  is wrong with an argument; of a parameter that is a record, first that nothing was given for it.
- **`DispCallFunc`** (`odd-calls`): 80070057 for a result that is a record, a reference to one, an array of them, VT_VOID,
  VT_HRESULT and anything that is no value. The 64-bit DLL passes a word for an argument of such a type, and takes
  VT_FILETIME's neighbours by chance; the 32-bit one is 80070057 for them too. A record as an argument is its address.
- **Which argument is wrong** (`m11_b_p15_invoke_own`, which came to its checks for the first time): it is told for every
  error of a value, also 8002000a, 80020008 and 8002000f, and never for a name. A parameter that has nothing is said before
  a name that is wrong. The address of an INT is refused for a LONG's.
- **What failed**: `bases` of `m11_typed_ends_probe` crashed again, for a type that has no attributes; it is asked once
  more. `m11_b_p15_invoke_own` ends where Windows reads the NULL parameters that Learn does not allow.
  `m11_b_p15_recordinfo_own`: a record is found by its GUID while its description is held, as run D29 says.
  `m11_b_p15_typelib_own`: as in run D28; it crashes with the damaged files.
