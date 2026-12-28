# D1497. M11: Invoke gives a function copies, and takes references of one type

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

What `ITypeInfo::Invoke` passes and what a dispinterface is based on follow native runs D30 to D33
(`docs/m11-evidence/typed/`). This amends D1321 and D1493.

| before | now, as Windows | shown by, in `m11_typed_typelib` |
|---|---|---|
| For a parameter that is a pointer, a function got the address of the value in the program's VARIANT, and could write there, or free the program's text. | The address of a copy: of a text and an array too, and of the whole VARIANT for a pointer to one. An object is the program's, with a reference of its own; a record is the program's. | `values-for-pointers` |
| The address of a VT_INT was taken for a `long *`, that of a VT_UINT for an `unsigned long *`. | Only the address of exactly the parameter's type, where `int` and `unsigned int` are VT_I4 and VT_UI4: a VT_INT's address is refused (`DISP_E_TYPEMISMATCH`) for an `int *` as well. | `which-references` |
| A method that returns a CY was called without a place for it. | It gets one after `this`, as for every structure. | `a-cy` |
| A dispinterface that was made without a base had `IDispatch`; the interface that it stands for was a second base. | None, and `cImplTypes` is 1. | `stands-for`, `bases` of `m11_typed_ends_probe` |
| `LayOut` took a dispinterface that stands for an interface and has functions of its own. | `TYPE_E_BADMODULEKIND`. | `stands-for` |
| A bad address of the arguments was found after a reference to the type was taken, which the crash lost: a read whose value nobody uses is not in a release build. | It is read once before (`read_once`). | `arguments-nowhere` |

`Invoke` tells the number of a wrong argument for every error of a value, and never for a name; that a needed parameter
has nothing (`DISP_E_BADPARAMCOUNT`) is said before that a name is wrong (`DISP_E_PARAMNOTFOUND`). `DispCallFunc` refuses
(`E_INVALIDARG`) a result or an argument of a type that is no value; `VT_EMPTY` and `VT_NULL` are a word.

## Deviations

- For an argument of a type that is none, 64-bit Windows' `DispCallFunc` passes a word. We follow the 32-bit one in both.
- 32-bit Windows compares the stack after a call, and answers `DISP_E_BADCALLEE` without a result for a function that
  takes more or less than was passed, a `cdecl` one called as `stdcall` included. Ours gives the result.
- A dual interface that was made without a base has `IDispatch` as one, and is a dispinterface while it is being made.
  A dual dispinterface takes neither an interface beside `IDispatch` nor a function of `FUNC_DISPATCH`. Windows refuses
  the value of a VT_INT, and of no other whole number, for a pointer to an I8.
- `SaveAllChanges` of a library with such a type answers what `LayOut` does; Windows says `TYPE_E_CIRCULARTYPE`.

**Inferred.** A VARIANT that refers to something else than a VARIANT is passed to a pointer to a VARIANT as a copy that
refers to the same. A record whose copy fails (`VT_RECORD` without a description) fails the call. That
`DispCallFunc` with an object reads a CY as without one.
