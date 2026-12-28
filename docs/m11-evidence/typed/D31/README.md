# Native run D31 of the typing work

Run 52328492448 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit ae5572b98 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- **A server that is asked for something while it counts nothing** (`asked-meanwhile` of `m11_typed_combase`, both
  widths): `CoFreeUnusedLibrariesEx` leaves it loaded, on Windows too.
- **The self-checking tests hold**: `m11_typed_combase` and `m11_typed_typelib` end with 0 in both widths.
- **What a dispinterface is based on** (`bases` of `m11_typed_ends_probe`, which no longer crashes), the same while it is
  being made and after it was loaded: without `AddImplType` nothing, and `GetIDsOfNames` knows only its own names; with
  `IDispatch` as its base, `cFuncs` counts its own functions, and `IDispatch`'s names are found. A dual interface without a
  base has none either. While it is being made a dual interface is an interface (`typekind` 3), and a dispinterface once
  it is loaded. `LayOut` of a dispinterface with `IUnknown` beside `IDispatch` is 800288bd, `GetTypeAttr` then fails, and
  `SaveAllChanges` is 80029c84.
- **Which argument is wrong** (`m11_b_p15_invoke_own`): as in run D30. One check fails, as there: the address of an INT is
  refused for a LONG's (80020005, argument 2). It ends where Windows reads the NULL parameters that Learn does not allow.
