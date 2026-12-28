# Native run D33 of the typing work

Run 52331488894 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 06d8d3b15 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

`m11_typed_ends_probe` in both widths, with two new parts; the others say what they said in run D32.

- **What a function gets of a value** (`copies`): for a parameter that is a pointer the place is always another than the
  program's VARIANT, and a text or an array there is a copy; an object is the program's. That holds for a pointer to a
  VARIANT too, whatever is in it. Only of a record the function gets the program's own. For a parameter that is no pointer
  it gets the program's text, object or array.
- **How a CY comes back** (`callees`): `Invoke` passes a place for it after `this`: in 32 bits a method that takes `this`
  alone is 80020010, and what such a method returns is not read in 64 bits either. `DispCallFunc` without an object reads
  it as C returns it. (The probe's own function for a place had the two arguments in the wrong order, so that its amount
  was not seen.)
- **A function that takes more or less from the stack than was passed** (`callees`): 80020010, DISP_E_BADCALLEE, and no
  result, in 32 bits; the 64-bit DLL cannot see it.
