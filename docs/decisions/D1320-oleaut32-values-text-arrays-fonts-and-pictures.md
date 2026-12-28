# D1320. oleaut32's values, text, arrays, fonts and pictures

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1489, D1490, D1491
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
no answer, a self-checking program (`m11_b_p15_*_own`) says which.

Native run r2 (52106714478, `docs/m11-evidence/base-api-waves/r2`) ran the
package's programs on Windows in both widths, and what it shows stands here as
it is: **(r2)** marks a rule that was changed to it or that only it states.
**Inferred** marks what no source states and that run did not reach:
`convert_own`, `dates_own`, `arrays_own`, `small_own`, `font_own` and
`picture_own` crashed there without output, and `arrays` in its last
part.

## Arithmetic and comparison

- `+`, `-`, `*`, `/`, `Abs`, `Fix`, `Int`, `Neg` and `VarCmp` refuse `VT_I1`,
  `VT_UI2`, `VT_UI4`, `VT_UI8`, `VT_INT` and `VT_UINT` with `DISP_E_BADVARTYPE`;
  `VarCmp` takes `VT_INT` (r2). `\`, `Mod` and the logical operators take the
  bits of a Long of them (r2). That `VarRound` refuses them, and that a
  `VT_UI8` beyond a Long is an overflow, is inferred.
- `VT_ERROR` is `DISP_E_TYPEMISMATCH` (\[MS-VBAL\]: error 13; r2). Wine answers
  `DISP_E_BADVARTYPE`.
- EMPTY + X is X unchanged, a Boolean becomes an Integer; a Boolean beside a
  byte is a byte (r2). A `VT_I8` that does not fit grows (r2) to a double
  (inferred). Products of currency are rounded half to even.
- A division by EMPTY or 0 is `DISP_E_DIVBYZERO` in a 64-bit process and
  `DISP_E_OVERFLOW` in a 32-bit one; 0/0 is `DISP_E_OVERFLOW` in both (r2).
- 0 to a negative power and roots of negative numbers are `E_INVALIDARG`
  (r2).
- A number is less than any text, whatever the text says (r2). That a Boolean
  is so too is inferred.
- `DECIMAL`: a quotient has the digits that Windows shows, a third 28 of them. The
  sign and the scale of a 0 differ by width (r2); which of the two operands'
  marks decides on 32 bits is inferred. A double beyond every DECIMAL is
  compared by its sign. One without a scale becomes a `VT_UI8` without a look
  at its sign (r2).
- **Inferred:** logical operators use Long for text.

## Dates, numbers and their text

- Only the day of a `SYSTEMTIME` or `UDATE` is carried over into the next
  month. A month out of range, a day above 31 and a year above 9999 are
  errors, and so are (inferred) hours, minutes and seconds out of range.
- `VarParseNumFromStr` allows what `dwFlags` and the structure's `dwInFlags`
  together allow (inferred). A thousands separator needs `NUMPRS_CURRENCY`; the
  digits of a hexadecimal or octal number are bits, so &HFF is 255 and fits no
  `VT_I1` (r2).
- `VarNumFromParseNum` makes an integer the narrowest integer type allowed that
  holds it, else a double before a currency, and a fraction a currency before a
  double (r2). That a currency must hold the fraction exactly is inferred, and so
  are the places of the other types.
- The last second of 31 December 9999 is not rounded up (r2). The names of
  weekdays are not taken in a date's text (r2).
- Only the Gregorian calendar is there: `VAR_CALENDAR_HIJRI` and
  `VAR_CALENDAR_THAI` are `E_INVALIDARG`, where Windows has the Hijri one (r2).
  The functions concerned are `partial`.
- The order of the parts of an ambiguous date is inferred beyond the texts of
  `m11_b_p15_dates`.

## Formats

- **The first day of the week counts from 1 for Sunday**, as Visual Basic's
  constants do (r2). Learn's pages of the Automation functions say Monday.
- A minus stands before the whole section, one without a digit placeholder
  included (r2). A negative number that shows as 0 has no minus and the first
  section (r2; with a third section it is inferred). Digits beyond the
  placeholders come at the first one; `%` before every digit is a character
  alone (r2). A later section is of the first one's kind (inferred).
- EMPTY and an empty text give none in a format of text, without the characters
  around it; what is left of a text comes after the whole format (r2).
- An amount of `VT_NULL` is an empty text (r2). A buffer that is too small for
  the tokens is `DISP_E_BUFFERTOOSMALL` (Learn). One of just the size that the
  function reports is too small as well (r2); that one byte more is enough is
  inferred. `VarFormatFromTokens` without tokens is `S_OK` (r2), with the text of no
  format (inferred).
- `ttttt` and Long Time of a whole day show 12:00:00 AM.

## Safe arrays

- `SafeArrayAllocDescriptorEx` sets the features of the type (Learn), and leaves
  the size of an element 0 (r2).
- Data that is not oleaut32's (`FADF_STATIC`, r2; `FADF_AUTO`, `FADF_EMBEDDED` and a
  vector's own, inferred) is zeroed and stays. To change the size of a
  vector moves its data out (inferred); `FADF_FIXEDSIZE` is
  `DISP_E_ARRAYISLOCKED` (r2).
- `SafeArrayCopyData` wants the same shape, element size and kind of ownership.
- `BstrFromVector` of another type than bytes, or of more dimensions, is
  `DISP_E_TYPEMISMATCH` (Learn).
- `VariantClear` of a locked array is `DISP_E_ARRAYISLOCKED` and leaves the
  `VARIANT` as it was.
- A record in a `VARIANT` is copied with `IRecordInfo::RecordCreateCopy` and
  freed with `RecordDestroy`, which Learn describes as a pair (inferred; Wine
  uses `RecordCopy` and `RecordClear`).
- `SafeArrayDestroyDescriptor(NULL)` and `SafeArrayDestroyData(NULL)` are `S_OK`
  (r2).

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
  The last system colour is 29 (r2).
- `DllCanUnloadNow` is `S_FALSE`. `DllRegisterServer` writes the classes of the
  font and the picture; combase finds the two without the registry.

## The standard font

- Without a description it is "System", 9.75 points, weight 400 (inferred). A
  NULL name is `E_INVALIDARG`; a size that is not positive is `E_POINTER`
  (Learn); a character set beyond a byte and a negative weight are
  `E_INVALIDARG` (inferred).
- A weight becomes 400 or 700 (r2: 100 and 400, 700 and 900). Where the
  two meet, and that it is so for a description and a stream, is inferred.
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
- A file that is no picture is `CTL_E_INVALIDPICTURE` (r2; inferred for a damaged
  one). The picture has no `IPersist` (r2). What `SelectPicture` gives as the
  bitmap is not the picture's handle, as Learn has it (r2); that it is 0 is inferred.
- `SaveAsFile` with `fSaveMemCopy` makes the file from the handle (r2), so gdi32's
  `GetDIBits` gives a DIB section of 4 bits at its own depth with its own
  colours (r2; of 1 and 8 bits inferred from it). This extends D335, whose other
  4 and 8 bit output stays unsupported.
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
