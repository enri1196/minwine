# Native run D12 of the typing work

Run 52181547404 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c7fa05e24 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: the rest of what oleaut32 calls and in what order, how it reads JPEG pictures, what `PropVariantCopy` does
with real values of the types that D1487 left, and what a drop target hears that is revoked during a drag.

- Elements of an array are put, got and copied with one lock on the array, and released with none.
- An odd byte at the end of a BSTR counts for `VarBstrCmp`.
- JPEG pictures become 24-bit sections, grey ones too. CMYK and YCCK ones are `E_FAIL`, a PNG
  `CTL_E_INVALIDPICTURE`. A file that is cut off or damaged after its headers loads.
- `PropVariantCopy` copies a record, a `BSTR_BLOB` and a vector of them whole, and refuses a `VT_VARIANT`.
- The four FAIL of the 64-bit values probe and the one of the 32-bit one are Windows' own crashes: `copies-none`
  (`SafeArrayCopy` of an array without data), and in 64 bits a `VARIANT` or `PROPVARIANT` that says `VT_CLSID`
  with something else in it.
- The drag parts are inconclusive: the order of the two windows was not certain, and Windows asks the source more
  often than it tells a target. Runs D13 and D14 ask again.
- `menu-meanwhile` fails: Windows loses messages while another thread changes a frame's menu descriptor. minwine
  does not; the check is minwine's own from now on. Another thread of the process may call `SetWindowLongPtrW`.
