# D1493. M11: oleaut32's type libraries and records are typed, and answer as native runs D26 to D30 show (amends D1321)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1497
- **Superseded by:** —

**Decision.** The third and last group of oleaut32 (D1489, D1491): `typelib/`, on the classes of D1480. `old.rs`, which gave
these files the other groups' functions with numbers, is gone. What a library says of a type is a `Shown`, which can be
looked at without the library's lock; a value that is made for a call is a `Held`, and an array of arguments `Args`.

**An example.** `DispCallFunc` was `(this: Ptr, offset: Ptr, convention: u32, result: u16, n: u32, types: Ptr, args: Ptr, out: Ptr)`.
It is `(this: GuestPtr<IUnknown>, offset: Ptr, …, types: GuestPtr<u16>, args: GuestPtr<GuestPtr<Variant>>, out: GuestPtr<Variant>)`.

## Defects

Each fails in `m11_typed_typelib` on the DLL before, in both widths but for the one that is named. Windows passes the same
checks (runs D28 and D30) unless the table says that a check is ours.

| what was wrong | now | shown by |
|---|---|---|
| Libraries whose file names differ only in full width letters were one. | Two. | `wide-names` |
| Two threads that load one file could get two libraries (seen in 32 bits). | One. Windows has two at times (run D12), so "one" is ours. | `load-race` |
| A function that another thread deleted while it was read gave another error than "not found". | `TYPE_E_ELEMENTNOTFOUND`. Windows crashes: ours. | `function-race` |
| A crash in the program's memory during `GetIDsOfNames` left the library locked for ever. | Nothing of the program's is touched under a lock. Windows loses it as well: ours. | `crash-in-ids` |
| A bad address for one answer lost the texts and references of the others. | The addresses are tried first. | `nowhere-to-go` |
| A record's field still had its object while it was released: a second release, or the old one came back after a crash. | It is empty, or has the new one, first. Windows has the first fault: ours. | `clear-again`, `put-order`, `put-crash` |
| A VARIANT that the program's `IRecordInfo` changed was read again: a crash. | Read once. | `put-changing` |
| A VARIANT field that is a reference was read, copied and put as what it refers to, or was refused. | A reference is copied as one; a put follows it. | `references`, `puts-references`, `put-objects` |
| A pointer to a VARIANT and an array of objects in a record were taken for the VARIANT and the object: memory of the program was written over, or freed. | The pointer has no description, the array is one. | `odd-fields` |
| After a function that failed, `Invoke` gave the result that it had left. | `VT_EMPTY`. | `failed-invoke` |
| **A function that returns a record by value was called with an argument too few**: the record was written to the program's first argument. | `E_INVALIDARG` before the call, for `DispCallFunc` as well. | `records-by-value` |
| **A C array by value was passed as its first element.** | `DISP_E_BADVARTYPE` before the call. | `arrays-by-value` |
| `GetFieldNoCopy` said that a C array is its first element. | A descriptor of its elements, and `ppvDataCArray`. | `array-as-it-is` |
| `LoadTypeLibEx` knew no `LOAD_TLB_AS_32BIT` and `LOAD_TLB_AS_64BIT`. | Sizes are those that are asked for. | `widths` |
| `IRecordInfo::IsMatchingType` was true when the other record could not be asked. | 0. | review |

Windows also passes no record by value as an argument (`DISP_E_BADVARTYPE`, run D29). D1321 had passed it, by the rules of the
C++ ABI.

## Records, by runs D26 to D30

- No description: a union, a pointer, a pointer to a class, also as elements (`TYPE_E_UNSUPFORMAT`); a record without a GUID
  (`E_INVALIDARG`).
- `INT` and `UINT` stay what they are in a field; in a call they are `I4` and `UI4`.
- `PutField` with `INVOKE_PROPERTYPUT` puts the value of an object, not the object, unless it is NULL. What does not fit in a
  SAFEARRAY, a C array or a record field is `E_INVALIDARG`, elsewhere `DISP_E_TYPEMISMATCH`.
- A C array comes out as a SAFEARRAY whose first dimension is C's last. A SAFEARRAY that is NULL comes out as an empty one.
- A registered library is looked for in the locale that is asked for, its language and the neutral one; no other. D1321 had
  "and then any". Version FFFF.FFFF is the largest one there is.

## Deviations

- **Records of another width** have no description (`TYPE_E_UNSUPFORMAT`). Windows gives one, whose pointers are not where a
  record of this process has them.
- **Descriptions are not shared.** Windows finds one again by the record's GUID, also that of another library with other
  fields. Ours is made anew, for the type that was asked for.
- Interfaces by value and `VT_VOID`, `VT_EMPTY` or `VT_NULL` as fields are described on Windows, and refused here.
- `GetFieldNoCopy` of a SAFEARRAY that is NULL leaves it so; Windows writes an empty array into the program's record.
- `PutFieldNoCopy` puts an object as it is. Windows asks it for its default property, and crashes for a NULL one. With
  `INVOKE_PROPERTYPUTREF` it does not convert between `IUnknown` and `IDispatch`. The errors of a type that is none differ.
- `GetField`'s array of a C array has `FADF_HAVEVARTYPE`; the default property is asked while the object is held.
- A dispinterface without a base has `IDispatch` as one, and two bases are laid out; Windows has none, and refuses two.
- `LoadTypeLibEx` of a file whose maker is still there loads the file; Windows gives the maker's library. Loaded libraries have
  no `ICreateTypeLib2`. A library is saved under the name that was given, not under its best fit in the ANSI code page.
- A 16-bit library has the sizes of a 32-bit one.

**Inferred.** That a dispinterface's `cbSizeVft` is the process's in every combination of width and flag (run D28 has four
of six). That among several versions FFFF.FFFF takes the largest, not the last registered: run D29 registered 3.0 after 3.1
and got 3.1, which says it for these. What D1321 marks inferred of deleting types and of libraries that import each other is
refused by run D28 and stays as it is: Windows deletes a type that others need.

## What calls what under a lock

A library has two reader-writer locks, for what it says and for what it imports, and the DLL has two: one for imports that are
being followed and one for the list of loaded libraries. The order is import, links, body; the list is taken inside the first.
Under them oleaut32 calls the heap and the NLS functions, and nothing of the program's: neither its code nor its memory. A
file is read and a registry key opened without one.

## What this rules out

No function of `typelib/` takes a number for an address or an interface. A type of the program's library is not followed under
that library's lock.
