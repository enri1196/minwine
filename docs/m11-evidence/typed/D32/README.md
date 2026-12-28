# Native run D32 of the typing work

Run 52330878893 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit a041c0124 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

`m11_typed_ends_probe` in both widths, with two new parts; the others say what they said in run D31.

- **References** (`addresses`): a parameter that is a pointer takes only the address of exactly its type, 80020005 for
  every other. For `Invoke` an INT is an I4 and a UINT a UI4, whichever the library says: the address of a VT_INT is
  refused even for an INT's pointer, that of a VT_I4 is taken for it. An enumeration is an I4 too.
- **Values for a pointer** (`addresses`): the function gets the address of a copy, also when the type is right. What it
  writes there does not reach the program's VARIANT. The value of an INT is refused (80020005) for a pointer to an I8, and
  only it.
- **Results** (`addresses`): an INT is a VT_I4, a UINT a VT_UI4, an enumeration a VT_I4. In 32 bits a function that
  returns a CY and takes `this` alone from the stack is 80020010, DISP_E_BADCALLEE.
- **A dispinterface that stands for an interface** (`stands-for`): `cImplTypes` is 1 and `GetRefTypeOfImplType(1)`
  8002802b, though the names of the interface are found. With a function of its own as well, `LayOut` is 800288bd and the
  type has no attributes, which is what `bases` of run D31 met. A dual dispinterface takes both.
