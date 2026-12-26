# D1320. oleaut32's values, text, arrays, fonts and pictures

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Package P15 of the broad API work (D1270) gives oleaut32 its conversions,
arithmetic, dates, formats, safe arrays, small functions, active objects and
the standard font and picture, over host-tested rules in
`crates/automation`. Type libraries, calls through them, records and property
frames are D1321. Decided by the agent building the package, and flagged for
review in the pull request.

This amends D1280, which left oleaut32's text of numbers and currency apart
from the user's locale: it follows the user now, unless
`VARIANT_NOUSEROVERRIDE` or `LOCALE_NOUSEROVERRIDE` is given, as Learn says of
those flags.

The sources are Microsoft Learn, \[MS-OAUT\], \[MS-VBAL\], the VBA language
reference and the SDK's headers. No Wine or ReactOS file was opened. Goldens
are recorded under Wine where it agrees with Learn; where it does not, or has
no answer, a self-checking program (`m11_b_p15_*_own`) says which. **Inferred**
marks what no source states; the package's native run (r1) has nothing about
oleaut32, so a later one should settle it.

## Arithmetic and comparison

- `+`, `-`, `*`, `Fix`, `Int`, `Neg` and `VarCmp` refuse `VT_I1`, `VT_UI2`,
  `VT_UI4`, `VT_UI8`, `VT_INT` and `VT_UINT` with `DISP_E_BADVARTYPE`
  (inferred, known from Wine's answers). `/`, `\`, `Mod`, `^` and the logical
  operators take them as a Long, and as `VT_I8` or a DECIMAL what does not
  fit one.
- `VT_ERROR` is `DISP_E_TYPEMISMATCH` (\[MS-VBAL\]: error 13); Wine answers
  `DISP_E_BADVARTYPE`.
- EMPTY + X is X unchanged, a Boolean becomes an Integer. A division by EMPTY
  is `DISP_E_DIVBYZERO`, 0/0 `DISP_E_OVERFLOW`. Products of currency are
  rounded half to even.
- **Inferred:** 0 to a negative power and roots of negative numbers are
  `E_INVALIDARG`; logical operators use Long for text; a byte and EMPTY give
  an Integer; a date compared with text that is no date is compared as a
  number.

## Dates, numbers and their text

- Only the day of a `SYSTEMTIME` or `UDATE` is carried over into the next
  month. A month out of range, a day above 31 and a year above 9999 are
  errors, and so are (inferred) hours, minutes and seconds out of range.
- `VarParseNumFromStr` allows what `dwFlags` and the structure's `dwInFlags`
  together allow (inferred).
- Only the Gregorian calendar is there: `VAR_CALENDAR_HIJRI` and
  `VAR_CALENDAR_THAI` are `E_INVALIDARG`. The functions concerned are
  `partial`.
- The order of the parts of an ambiguous date is inferred.

## Formats

- **The first day of the week counts from 1 for Sunday**, as Visual Basic's
  constants do. Learn's pages of the Automation functions say Monday
  (inferred; Wine counts as we do).
- A section without a digit placeholder shows no minus; a minus stands before
  the whole section; a later section is of the first one's kind; digits
  beyond the placeholders come at the first one; `%` comes before a closing
  parenthesis. What Learn's examples do not show of these is inferred.
- An amount of `VT_NULL` is `DISP_E_TYPEMISMATCH`. A buffer that is too small
  for the tokens is `DISP_E_BUFFERTOOSMALL` (Learn); Wine has
  `TYPE_E_BUFFERTOOSMALL`.
- `ttttt` and Long Time of a whole day show 12:00:00 AM.

## Safe arrays

- `SafeArrayAllocDescriptorEx` sets the features of the type (Learn). A type
  without elements has the size 0 (inferred).
- Data that is not oleaut32's (`FADF_AUTO`, `FADF_STATIC`, `FADF_EMBEDDED`, and
  a vector's own) is zeroed and stays (inferred). To change the size of a
  vector moves its data out; `FADF_FIXEDSIZE` is `DISP_E_ARRAYISLOCKED`
  (inferred).
- `SafeArrayCopyData` wants the same shape, element size and kind of ownership.
- `BstrFromVector` of another type than bytes, or of more dimensions, is
  `DISP_E_TYPEMISMATCH` (Learn).
- `VariantClear` of a locked array is `DISP_E_ARRAYISLOCKED` and leaves the
  `VARIANT` as it was.
- A record in a `VARIANT` is copied with `IRecordInfo::RecordCreateCopy` and
  freed with `RecordDestroy`, which Learn describes as a pair (inferred; Wine
  uses `RecordCopy` and `RecordClear`).
- `SafeArrayDestroyDescriptor(NULL)` is `S_OK` (inferred).

## Small functions

- The hashes of names follow \[MS-OAUT\] 2.2.51 for every locale; the
  `SYSKIND` makes no difference. Wine differs for some locales.
- `GetAltMonthNames` returns TRUE or FALSE, as Learn says though the prototype
  has an `HRESULT`. It has Arabic (the Hijri months, inferred), Polish and
  Russian names, written down in `names.rs`.
- **Active objects** are item monikers `!{CLSID}` in the running object table of
  ole32, which is the process's own (D319, D1319): `GetActiveObject` finds
  only what the same process registered. A second registration gives
  `MK_S_MONIKERALREADYREGISTERED`; flags other than 0 and 1 are
  `E_INVALIDARG`.
- `OleTranslateColor` follows Learn's table: 0x80000100, a system colour past the
  last, and a palette index above 0xFFFF are `E_INVALIDARG`; Wine takes them.
- `DllCanUnloadNow` is `S_FALSE`. `DllRegisterServer` writes the classes of the
  font and the picture; combase finds the two without the registry.

## The standard font

- Without a description it is "System", 9.75 points, weight 400 (inferred). A
  NULL name is `E_INVALIDARG`; a size that is not positive is `E_POINTER`
  (Learn); a character set beyond a byte and a negative weight are
  `E_INVALIDARG` (inferred).
- Name and character set stay as they were set; Wine puts those of the font
  that GDI chose there (inferred). A size is rounded to whole pixels.
- Equal fonts share one `HFONT` (Learn). `ReleaseHfont` of a font that is not
  locked is `S_FALSE`, `AddRefHfont` of an unknown one `E_INVALIDARG`.
- `IDataObject` and `IPersistPropertyBag` are left out.

## The standard picture

- BMP, GIF, ICO and CUR files are read. **JPEG, PNG and metafiles fail with
  `E_FAIL`.** JPEG and PNG need a decoder in a guest DLL: the pinned zune-png is
  host-only (D441) and one for JPEG would be a new dependency, so neither is
  taken here. Metafiles wait for gdi32's (P11); a metafile that a program
  gives is held, not drawn or saved.
- The original is kept when `fRunmode` is FALSE (Learn), and dropped by
  `PictureChanged`. `lSize` is honoured, a negative one is `E_INVALIDARG`
  (inferred).
- `OleLoadPictureFile(Ex)`: a file that is not there is 0x800A0035, one that is
  no picture 0x800A01E1. `OleLoadPicturePath` takes paths and `file:` URLs;
  others need urlmon and fail.
- In a 64-bit process minwine's icon and cursor handles have more than 32
  significant bits (marks in bits 48 to 63), and `IPicture::get_Handle` gives an
  `OLE_HANDLE` of 32. The handle of an icon that comes from it cannot be used
  there. Windows' handles have 32 significant bits, so the cure is in the
  handles, not here.

## Left out

None of these is exported; a program that imports one gets the logging thunk.

- `GetVarConversionLocaleSetting`, `SetVarConversionLocaleSetting` and
  `SetOaNoCache`: Learn has no page for them and our SDK headers no
  prototype, so not even their arguments are known. A wrong count of them
  breaks a 32-bit caller's stack.
- `OaBuildVersion`: Learn says "The build number" and no more. A native run can
  tell the value.
