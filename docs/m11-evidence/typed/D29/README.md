# Native run D29 of the typing work

Run 52323330909 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 29fe3e026 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included. Both widths of `m11_typed_ends_probe` end with 1: its part `bases` crashed in the probe itself, which asked for
a type that Windows had not laid out (800288bd: a dispinterface with two bases). The part is asked again in run D30.

- **A picture without a description** (`m11_typed_state_probe`) can be told to keep its original format, and
  `PictureChanged` fails, until anything but `get_KeepOriginalFormat`, `IsDirty` and `PictureChanged` is called.
- **A record as a value** (`by-value`): `ITypeInfo::Invoke` refuses a function that returns one (80070057) and one that
  takes one (80020008, with the argument's number), whatever its size and the process's width. Nothing is called, and the
  result stays as it was. `DispCallFunc` for VT_RECORD is 80070057 as well.
- **A C array as a value** (`by-value`): 80020008 for a parameter, a pointer to one and a result. A wrong argument is
  said before a wrong result.
- **`GetFieldNoCopy` of a C array** (`as-they-are`): VT_BYREF|VT_ARRAY with the place of a descriptor that has the bounds
  and no data, the same one each time; `ppvDataCArray` is the field. A SAFEARRAY field that is NULL gets an empty array
  in the record itself.
- **`GetField` of a SAFEARRAY that is NULL** (`of-none`): an array without elements, with the type, the IID or the
  description of an array of its own.
- **Puts** (`other-types`): 80070057 for a C array, for a record field that is given something else, and for a record
  without a description. `PutField` with INVOKE_PROPERTYPUT puts the value of an object, not the object; NULL stays NULL.
  With INVOKE_PROPERTYPUTREF a VARIANT field takes a reference to an object too. `PutFieldNoCopy` asks an object for its
  value as well, and crashes for a NULL one.
- **Records by their GUID** (`by-guid`): a description is found again by the record's GUID for as long as one is held,
  also for another library's record.
- **Packings and widths** (`own-width` to `other-as-it-is`): sizes and offsets are those of the library's layout. A
  record of another width is described.
- **Versions** (`versions`): FFFF.FFFF is the largest version there is. FFFF.0 and n.FFFF are none.
