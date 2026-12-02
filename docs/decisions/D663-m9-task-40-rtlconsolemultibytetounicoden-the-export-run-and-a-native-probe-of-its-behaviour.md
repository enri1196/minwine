# D663. M9 Task 40: RtlConsoleMultiByteToUnicodeN: the export run, and a native probe of its behaviour

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D664
- **Superseded by:** —

**Decision.** Three Task 40 ledger rows were still `missing`.

**1. The export run.**
- **The run.** `m9_console_exports_probe` asks `GetProcAddress` only. It
  ran natively as run 46872370102 (windows-2025, 10.0.26100, built from
  f548b8e), filed in `docs/m9-evidence/task40-exports-r1-windows/`.
- **What 26100 exports.** Its ntdll.dll exports
  `RtlConsoleMultiByteToUnicodeN`. Its kernel32.dll exports
  `GetConsoleInputWaitHandle` and `OpenConsoleW`, and its kernelbase.dll
  exports neither.
- **The two kernel32 names** stay `wontfix-kept`, as `api/scope.txt`
  classifies them: undocumented console-host internals, not reopened in M9
  (the validation matrix's §5).
- **`RtlConsoleMultiByteToUnicodeN`** is an M9 row Task 40 owns, and is
  undocumented. The user chose to probe it natively and implement what the
  probe shows (2026-12-02).

**2. The probe, `m9_rtlconsole_probe`.** It is kernel32-only and
observation-only, and resolves the function at run time.
- **The signature.** The calls use the public ReactOS NDK declaration:
  `NTSTATUS RtlConsoleMultiByteToUnicodeN(PWCH UnicodeString, ULONG
  UnicodeSize, PULONG ResultSize, PCSTR MbString, ULONG MbSize, PULONG
  Unknown)`. Its sizes are in bytes.
- **Guarding.** Every call runs inside `__try` and prints
  `exc:<code>` if it faults. Every out-pointer starts as a sentinel, and the
  line prints what each holds afterwards, so a wrong guess about an
  argument shows up rather than being assumed.
- **What it prints, per call.** The status in hex, the result size, the
  sixth argument's value after the call, and the output units in hex.
- **The inputs.**
  - Each single byte `0x00`–`0xFF`, with room for 8 units.
  - "AB\x01\x7F\x82\xFF".
  - A UTF-8 pair `C3 A9`, under the thread's default code pages.
  - Output sizes 0, 1, 2, 3 and 4 bytes on a 4-byte input.
  - A NULL result size, and a NULL sixth argument.
  - `MbSize` 0.
  - A NULL `UnicodeString` with a nonzero size.
- **For comparison,** the same inputs through `RtlOemToUnicodeN` and
  `MultiByteToWideChar(CP_OEMCP, MB_USEGLYPHCHARS)`, and the values of
  `GetOEMCP` and `GetACP`.
- **Run.** It runs as D650 item 5 says, with `programs=m9_rtlconsole_probe`,
  and is filed unedited under
  `docs/m9-evidence/task40-rtlconsole-r1-windows/`. The entry that applies
  it comes before any code.
