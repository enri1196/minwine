# Native run D11 of the typing work

Run 52180115920 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 0b7d9a1ff of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: what do VARIANTs, BSTRs and SAFEARRAYs call, and in what order? (`m11_typed_values_probe`)

- `VariantClear` sets the type to 0 before it releases or destroys; the value stays as it was.
- A record is cleared with `IRecordInfo::RecordClear`, then the description is released; it is copied with
  `GetSize` and `RecordCopy` into a zeroed block of oleaut32's own.
- `VariantCopy` clears the destination first. Over a type it does not know it calls nothing.
- A copy of a NULL BSTR is an empty one, but `SafeArrayPutElement`, `SafeArrayCopy` and `SafeArrayCopyData` keep
  NULL.
- `SafeArrayLock` loses counts when two threads call it.

The probe did not come to its end: a copy over type 0x0048 damaged the heap, and Windows ended the process. The
64-bit exit code is that, 0xC0000374. Run D12 has each question in a process of its own.
