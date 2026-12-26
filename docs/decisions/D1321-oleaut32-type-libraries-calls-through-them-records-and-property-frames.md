# D1321. oleaut32's type libraries, calls through them, records and property frames

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The second half of package P15 (D1320 has the first and the sources): oleaut32
reads, makes, saves and registers type libraries, calls an object's functions
by what one says of them, gives the records in them an `IRecordInfo`, and shows
property pages. The rules are in `crates/automation::typelib`, tested on the
host; the interfaces are in `guest-dlls/oleaut32/src/typelib`. Decided by the
agent building the package, and flagged for review in the pull request.
**Inferred** marks what no source states and a native run should settle.

## Where the file format comes from

**This needs the reviewer's eye, because of D1.** \[MS-OAUT\] describes the
interfaces of a type library, not its file. The format ("MSFT") has no public
specification known to us, so it was learnt by observation:

- **What was observed:** files that llvm-mingw's `widl`, which is Wine's
  compiler, and Wine's `ICreateTypeLib2` made of descriptions written by us,
  and what Wine says of files that we made. Nothing else.
- **What was not used:** Wine's or ReactOS' sources (`typelib.c`, `typelib.h`
  and any other), their tests, their type libraries.
- **What is in the tree:** no file that either program made. The host tests put
  one library together word by word and make the others with our own writer;
  the guest programs' `m11_b_p15_sampler.h` is our writer's output, and a test
  compares it. A `shop.tlb` made by widl is in the branch's history (884218a2,
  removed in 56faefb4); a squash merge leaves it out.
- **What stays of the observation:** constants of the format whose meaning is not
  known have the values that the two programs write (`write.rs` says so): the
  filler 0x57, the flag byte of a name, two words of a type's record, the number
  of buckets of the two tables.

If the reviewer holds that such values are Wine-derived data, type library
files need a new source: files that `midl` makes on a native run. Reading and
writing files are the only parts that rest on this. The interfaces, the
layout, the calls and the records come from Learn and \[MS-OAUT\].

What was not seen is refused with `TYPE_E_UNSUPFORMAT`: files of 16-bit
Automation ("SLTG"), `DECIMAL` constants, and to save a dispinterface that
refers to an interface besides `IDispatch`. That an 8-byte constant is its
`VARTYPE` and its bytes is inferred. Every offset, length and count of a file is
checked before it is followed; the tests cut a file at every byte and replace
every word of three.

## The standard library

`stdole2.tlb` is not a file here: `standard.rs` makes the library from the SDK's
declarations. What only Windows' file says is left out: the order of its types,
its texts and its aliases such as `OLE_COLOR`.

## What a library says of its types

- A declared dispinterface has its own functions only; the dispatch side of a dual
  interface has all, those of `IUnknown` and `IDispatch` included
  (\[MS-OAUT\] 2.2.44). Wine counts otherwise for the first.
- `GetRefTypeOfImplType(-1)` is the other side of a dual interface. Its dispatch
  side implements `IDispatch` (inferred).
- `IsName` and `FindName` do not look at the case, and give the library's
  spelling (Learn); Wine looks at it.
- `ITypeComp::Bind` of a variable with `INVOKE_FUNC` is `TYPE_E_TYPEMISMATCH`
  (Learn); Wine binds it.
- `TYPEFLAG_FDISPATCHABLE` is computed, as Learn says.
- `GetDocumentation2` gives the texts in the file. The function
  `DLLGetDocumentation` of a help DLL is not called: its arguments are not
  public.
- `SetSchema`, `SetMops` and `SetTypeIdldesc` are `E_NOTIMPL`. To delete a type that
  others need is `TYPE_E_INVALIDSTATE` (inferred). `AddRefTypeInfo` takes type
  information of this DLL only.
- `CreateTypeLib` saves in the present format, not in that of 16-bit
  Automation, and is `partial` therefore.

## Loading and registering

- `file\N` is resource `N` of a file; without it the first is resource 1
  (inferred).
- `LoadRegTypeLib` takes the version asked for, else the greatest minor version
  of the same major (Learn). It looks for the locale asked for, its language,
  the neutral one, and then any (the last is inferred).
- An interface that is dual or `oleautomation` is registered with the proxy
  {00020424-…}, a dispinterface with {00020420-…}.
- `RegisterTypeLibForUser` writes under `HKEY_CURRENT_USER\Software\Classes`;
  Wine writes nothing there.
- `UnRegisterTypeLib` of what is not registered is `TYPE_E_REGISTRYACCESS`
  (inferred; Wine: `E_INVALIDARG`).
- A library of the other pointer width has its records laid out again for the
  process that loads it (inferred).

## Calls

- `puArgErr` is written for `DISP_E_TYPEMISMATCH` and `DISP_E_PARAMNOTFOUND` only
  (Learn). An unknown name and one given twice are `DISP_E_PARAMNOTFOUND`.
- An argument whose type is what the pointer parameter points to is passed by its
  own address. Another is converted into a temporary (inferred).
- A `propput` without the named argument `DISPID_PROPERTYPUT` is
  `DISP_E_PARAMNOTFOUND`; too few arguments are `DISP_E_BADPARAMCOUNT`, one left out by
  name that is needed `DISP_E_PARAMNOTOPTIONAL`.
- **Inferred:** a restricted function is `DISP_E_MEMBERNOTFOUND`; a success other
  than `S_OK` is reported as `S_OK`; a record of another type than the
  parameter's is `DISP_E_TYPEMISMATCH`.
- A declared dispinterface goes to the object's own `IDispatch::Invoke`.
- The arguments that are left over are not passed on to the default property of
  a returned object, and unions are `DISP_E_BADVARTYPE`: `DispInvoke` is `partial`.
- `DispCallFunc` knows `CC_STDCALL` and `CC_CDECL`; others are `E_INVALIDARG`. That
  the offset is the function's address without an instance is inferred.

## Records

- `IRecordInfo` is there for records of this DLL's libraries. A union and a field that no
  `VARIANT` holds are `TYPE_E_UNSUPFORMAT`; an unknown field is
  `TYPE_E_FIELDNOTFOUND` (inferred).
- `PutField` follows Learn's rules for `INVOKE_PROPERTYPUT` and
  `INVOKE_PROPERTYPUTREF`. Wine has no `PutField`.
- **Inferred:** a field that is an array is read as a copied `SAFEARRAY`;
  `GetFieldNoCopy` gives a `VT_BYREF` value and the field's address;
  `IsMatchingType` compares the GUIDs, else name and size.

## The property frame

comctl32 has no `PropertySheetW` yet, so the frame is a dialog box of oleaut32's own: a tab
for each page, OK, Cancel, Apply and Help, and its own message loop.

- From Learn: the order `SetPageSite`, `GetPageInfo`, `SetObjects`, `Activate`,
  `Show`; the page of the initial property through `IPerPropertyBrowsing`;
  `TranslateAccelerator` of the page before the frame's;
  `GetPageContainer` always fails, here with `E_NOTIMPL`.
- **Inferred:**
  - a page keeps its window while another is shown;
  - a page that cannot be made, or the first that cannot be shown, ends the frame
    with its error; one that fails later leaves the page before it;
  - no object, no page, a wrong `cbStructSize` and a reserved argument that is not
    0 are `E_INVALIDARG`; `OnStatusChange` with no or an unknown bit too;
  - the position is in client coordinates of the owner;
  - Cancel is `S_OK`, a frame that cannot get a window (no display)
    `E_UNEXPECTED`;
  - a `WM_QUIT` ends the frame and is posted again for the program's loop.
- A page without help of its own gets none: there is no help system. Both
  functions are `partial` for that.

## Ordinals

About 55 ordinals of oleaut32 are known from native run r2 (D321). The others
have numbers of our own from 1000 up.
