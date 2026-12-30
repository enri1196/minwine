# D987. ntdll's wcsncat, mbstowcs and wcstoul read text in the ANSI code page and report no errno

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1271, D1400, D1436
- **Superseded by:** —

ntdll exports `wcsncat`, `mbstowcs` and `wcstoul` (`guest-dlls/ntdll/src/crtstr.rs`)
by the contracts Microsoft Learn gives them, with ntdll's CRT rules that
D984 took for `_snwprintf_s`: no locale, no `errno`, no invalid parameter
handler. `mbstowcs` converts in the process's ANSI code page through
`RtlMultiByteToUnicodeN` (cp1252, or UTF-8 under the UTF-8 ANSI code page
of D314), not in a CRT locale.

## Why

`preloader.dll`, the PS PC SDK packer's loader in God of War Ragnarök's
Sony helpers, imports the three from ntdll. With minwine lacking them,
`PsPcSdkAppMgr.exe` ended at its first `wcsncat` call (`ntdll.dll!wcsncat
is not implemented`, run am84; all three AppMgr starts in the `--steam`
game launch pp-gowr1), and the game then found no RPC server at
`ncalrpc:[\RPC Control\PsPcSdkAppMgrServer-<pid>]`. A comparison of every
ntdll import of the SDK's `preloader.dll`, `runtime.dll`,
`PsPcSdkAppMgr.exe`, `PsPcSdkCore.exe` and `PsPcSdk.dll` with minwine's
ntdll exports found these three missing and no others.

## The rules

- **`wcsncat`** appends at most `count` units of `src` to `dest`'s string,
  always writes a NUL after them and returns `dest` (Learn).
- **`mbstowcs`** stores at most `count` units, adds a NUL only when fewer
  than `count` were stored, and returns the units stored without the NUL;
  a NULL destination returns the units the whole string needs, `count`
  ignored (Learn). The code page is the ANSI one, as ntdll's `Rtl*`
  conversions use (inferred: ntdll has no CRT locale to read, and Learn
  names none for ntdll). A NULL source returns `(size_t)-1`, the value
  Learn gives when the invalid parameter handler lets execution continue
  (inferred, as D984 for `_snwprintf_s`).
- **`wcstoul`** is `crt::strto::int` in UTF-16 units, as ucrtbase's: "C"
  white space, a sign, `0x` when the base is 0 or 16, a leading `0` octal
  when it is 0, `ULONG_MAX` on overflow. A NULL string or a base other
  than 0 or 2 to 36 returns 0 with `*end` set to the string (Learn's value
  after the handler; inferred, no `errno`).

## What this rules out

A CRT locale, `errno` or invalid parameter handler in ntdll. A Windows run
may show ntdll's `mbstowcs` reading another code page, or a NULL argument
faulting; the status lines say what is inferred, and a probe would settle
it. The case `m11_ntdll_crt` checks Learn's rules; it has no golden.
