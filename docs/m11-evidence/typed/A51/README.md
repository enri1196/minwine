# Native run A51 of the typing work

Run 52766917395 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1432: `m11_ntdll_calls_probe` and its 32-bit form ask what ntdll's integer texts, memory comparisons, system
questions, loader calls and the kernel calls that it answers itself do with a bad or unusual argument, and what is left of a
synchronous `NtNotifyChangeKey` that an APC ends. In 32 bits the part `system` ends with 0xC0000005 at "product to no page",
so what comes after it there has no answer in this run (A52 asks again).

- **`RtlIntegerToChar`.** A negative length is a field of that many places, filled with zeros and without a NUL. An exact fit
  has no NUL. A bad place is a status. The digits are written before a NUL that has no place.
- **`RtlCharToInteger`.** It reads as far as the number goes. Bytes from 0x80 on count as blanks before it. For an empty text
  it reads on behind the NUL, which minwine does not do.
- **`RtlUnicodeStringToInteger`.** An empty text, an odd length and a refused base answer 0xC000000D and write 0.
- **`RtlIntegerToUnicodeString`.** The digits and a NUL must fit; otherwise `Length` stays.
- **Memory comparisons (32 bits).** `RtlCompareMemory` reads four bytes at once and faults behind a difference that comes
  before the end of memory. minwine finds the difference.
- **Bad places.** `NtAllocateLocallyUniqueId`, `NtQueryInstallUILanguage`, `NtQueryDefaultUILanguage`, `NtQuerySystemTime` and
  `NtQueryDefaultLocale` answer a status. `RtlQueryPerformanceCounter`, `RtlQueryPerformanceFrequency` and
  `RtlQueryElevationFlags` raise. `RtlGetCurrentProcessorNumberEx` raises in 64 bits and answers a status in 32.
- **The loader's calls** raise for a bad name, text or place. `LdrGetProcedureAddress` that finds nothing writes NULL.
  `LdrLockLoaderLock` writes 0 to both places before it refuses anything, and its flag 1 raises the status.
- **`NtNotifyChangeKey`.** After an APC nothing more is written and no event is set, and the next call on the key works.
  A bad status block is a status, also when it goes bad during the wait.
