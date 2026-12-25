# D1178. M11: __AdjustPointer, __strncnt and lgammal, which Microsoft's msvcp140.dll imports

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1265
- **Superseded by:** —

`vcruntime140.dll` exports `__AdjustPointer`, and `ucrtbase.dll` exports
`__strncnt` and `lgammal`, in both widths. With them every C runtime,
`vcruntime140` and `kernel32` import of Microsoft's `msvcp140.dll` 14.52.37025
is there, x64 (186 imports) and x86 (183). A game that ships that DLL alone
runs on our runtime below it. Before, the first `exception_ptr` made from a
thrown object ended the process at `__AdjustPointer`.

## What each does

- **`void *__AdjustPointer(void *this, const PMD &pmd)`** gives the base
  sub-object that a `PMD` places: `mdisp` bytes on, and with `pdisp >= 0` also
  through the vbtable. It is the conversion our C++ exception engine already
  makes for a catch by base class (D165). Microsoft lists the function without
  describing it (Learn, "libvcruntime APIs available in VBS enclaves"), so the
  rule comes from the C++ ABI: the test compares it with the conversions the
  compiler itself emits.
- **`size_t __strncnt(const char *str, size_t count)`**, `tchar.h`'s `_strncnt`,
  counts the characters before the terminator, at most `count` (Learn). It reads
  nothing past `count`.
- **`long double lgammal(long double x)`** is `lgamma` under its own name, since
  MSVC's `long double` is `double`. It is as partial as `lgamma` (D137).

## Inferred

`__strncnt(NULL, n)` with `n` above 0 calls the invalid parameter handler, sets
`EINVAL` and returns 0; with 0 it returns 0. Learn's page says NULL is an invalid
parameter for the whole family, and says the same of a `count` of 0. The native
runs of `_mbsnbcnt` show no handler for a `count` of 0 (D897), and this follows
them. `m11_msvcp_imports` ends with those two lines, for a Windows run to settle.

## Not done

`ucrtbase.dll` on Windows exports `__AdjustPointer` too
(`api-ms-win-crt-private-l1-1-0`). Nothing here imports it from there, so it stays
missing and visible.
