# D1321. oleaut32's type libraries, calls through them, records and property frames

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1491, D1493, D1497, D1498
- **Superseded by:** —

The second half of package P15 (D1320 has the first and the sources): oleaut32
reads, makes, saves and registers type libraries, calls an object's functions
by what one says of them, gives the records in them an `IRecordInfo`, and shows
property pages. The rules are in `crates/automation::typelib`, tested on the
host; the interfaces are in `guest-dlls/oleaut32/src/typelib`. Decided by the
agent building the package, and flagged for review in the pull request.
**Inferred** marks what no source states and native run r2 (52106714478,
`docs/m11-evidence/base-api-waves/r2`) did not show; **(r2)** what that run says.

## Where the file format comes from

\[MS-OAUT\] describes the interfaces of a type library, not its file. The format
("MSFT") has no public specification known to us. What is here of it is what
Windows writes (r2): the run made 308 small libraries, most of them for 32-bit
and for 64-bit systems, with Windows' own `ICreateTypeLib2` in both widths
(`m11_waves_tlb_probe`), and midl compiled `m11_waves_tlb.idl`, both of our own
descriptions. The files stand in the run's output as hexadecimal digits.

- `write.rs` and `msft.rs` name after each value the library of the run that shows
  it. The host tests read every file of the run, and write it again byte by byte.
  The probe itself runs under minwine and gives the same files but for what
  follows.
- The first version was learnt from files that Wine's tools made of our
  descriptions (never from Wine's sources). Nothing rests on them any more: each
  value was compared with Windows' files, and 17 places were wrong. No file
  that Wine's tools made is in the tree. A `shop.tlb` made by widl is in the
  branch's history (884218a2, removed in 56faefb4); a squash merge leaves it out.
- The guest programs' `m11_b_p15_sampler.h` is our own writer's output, and a test
  compares it.

What the files of minwine do not have as Windows' do:

- **The order of names, texts and GUIDs** when a program goes back to an earlier
  type after it began a later one (`function/dispatch-both`, `type/later-ptr`,
  `library/dll-and-type`, `guid/order-and-key`). Windows writes them in the order of
  the calls; here it is type by type. No reader can tell.
- **`CreateTypeLib`** makes files of 16-bit Automation ("SLTG") on Windows
  (`older/enum`). They are neither read nor written: `TYPE_E_UNSUPFORMAT`; the
  function saves in the present format and is `partial`.
- The second word of an alias of an array of two dimensions: midl has 0x14 there
  once, and what it is is not known. We write 0.

What no file shows is refused when it is saved: a dispinterface that stands for an
interface other than `IDispatch` (`TYPE_E_UNSUPFORMAT`). **Inferred:** a
`SAFEARRAY` of pointers; the chain of three functions with one number; a name
that nobody owned and that a type takes over. Every offset, length and count of
a file is checked before it is followed; the tests cut a file at every byte and
replace every word of three.

## What `ICreateTypeInfo` takes (r2)

- A simple type may not be 37, 38, 64 or 72, and a constant neither EMPTY, NULL, an
  `HRESULT` nor a `FILETIME`: `DISP_E_BADVARTYPE`. A `DECIMAL` constant is written,
  small ones as it is.
- The packing of a new library is 4 in both widths. A library's locale without
  `SetLcid` is 0x409 (that it is not the user's is inferred). A packing of 0 as no
  limit is inferred.
- Two types cannot have one GUID; a class implements interfaces only; the names of
  a function's parameters are given all or none.

## The standard library

`stdole2.tlb` is not a file here: `standard.rs` makes the library from the SDK's
declarations. The numbers, GUIDs, flags, sizes and counts of its types are those that
Windows tells (r2), and by the numbers other libraries name the types without a
GUID. Windows' library has 42 types and ours 33: what the numbers 24 to 29 and 38
to 41 are, the run did not ask; a library that names one of them does not find it.
**Inferred:** the order of the functions of `IFont` and `IPicture`, which is the
SDK's, and of the interfaces of a class after the first.

## What a library says of its types

- A declared dispinterface has its own functions only; the dispatch side of a dual
  interface has all, those of `IUnknown` and `IDispatch` included
  (\[MS-OAUT\] 2.2.44). Wine counts otherwise for the first.
- The dispatch side keeps a function's LCID parameter, among its names and in its
  description, and leaves out the `retval` alone (r2). How the parameter is described
  there is inferred: Windows gives what lay in the memory.
- The custom data of a base (`GetImplTypeCustData`) is there for a class only, else
  `TYPE_E_ELEMENTNOTFOUND` (r2).
- The help file of a library that was loaded is named with the folder of the
  library's own file (r2). A name with a path of its own, and that of a library being
  made, are given as they are (inferred).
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
  process that loads it, with the packing 4 of a 32-bit one as 8 (r2). That other
  packings stay is inferred.

## Calls

Of this Windows showed the records as arguments alone (r2, `recordinfo_own`): `invoke`,
`invoke_own` and `frame` did not end on the runner.

- `puArgErr` is written for `DISP_E_TYPEMISMATCH` and `DISP_E_PARAMNOTFOUND` only
  (Learn). An unknown name and one given twice are `DISP_E_PARAMNOTFOUND`.
- An argument whose type is what the pointer parameter points to is passed by its
  own address. Another is converted into a temporary (inferred).
- A `propput` without the named argument `DISPID_PROPERTYPUT` is
  `DISP_E_PARAMNOTFOUND`; too few arguments are `DISP_E_BADPARAMCOUNT`, one left out by
  name that is needed `DISP_E_PARAMNOTOPTIONAL`.
- **Inferred:** a restricted function is `DISP_E_MEMBERNOTFOUND`; a success other
  than `S_OK` is reported as `S_OK`.
- A record of another type than the parameter's is `DISP_E_TYPEMISMATCH` (r2).
- A declared dispinterface goes to the object's own `IDispatch::Invoke`.
- The arguments that are left over are not passed on to the default property of
  a returned object, and unions are `DISP_E_BADVARTYPE`: `DispInvoke` is `partial`.
- `DispCallFunc` knows `CC_STDCALL` and `CC_CDECL`; others are `E_INVALIDARG`. That
  the offset is the function's address without an instance is inferred.

## Records

- `IRecordInfo` is there for records of this DLL's libraries that have a GUID. What is
  no record or has no GUID is `E_INVALIDARG` (r2). A field that no `VARIANT` holds is
  `TYPE_E_UNSUPFORMAT` (inferred); an unknown one `TYPE_E_FIELDNOTFOUND` (r2).
- `PutField` follows Learn's rules for `INVOKE_PROPERTYPUT`.
  `INVOKE_PROPERTYPUTREF` takes objects alone: for a field that is one, or for a
  `VARIANT`; anything else is `E_INVALIDARG`, in `PutFieldNoCopy` too (r2). The default
  property of no object is `TYPE_E_INVALIDSTATE` (r2). Wine has no `PutField`.
- A field that is an array is read as a copied `SAFEARRAY` (r2), whose first
  dimension is the array's last (inferred from what Windows showed).
- `GetFieldNoCopy` gives a `VT_BYREF` value (r2), and an address of the data for an
  array alone (inferred). `IsMatchingType` compares the GUIDs, else name and size
  (inferred).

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
