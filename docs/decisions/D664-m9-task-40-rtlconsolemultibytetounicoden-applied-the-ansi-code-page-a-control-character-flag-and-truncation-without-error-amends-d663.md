# D664. M9 Task 40: RtlConsoleMultiByteToUnicodeN applied: the ANSI code page, a control-character flag, and truncation without error (amends D663)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run 46888626043 of `m9_rtlconsole_probe` (D663) is
filed in `docs/m9-evidence/task40-rtlconsole-r1-windows/`. It ran on
windows-2025, 10.0.26100, built from 529415c, exit 0, with OEM code page
437 and ANSI code page 1252. Every call with the ReactOS NDK signature
returned without a fault, except the two NULL pointers noted below, so the
six-argument shape holds. minwine implements
`RtlConsoleMultiByteToUnicodeN` in ntdll as follows. "(<key>)" names a
line of the run.

**1. Conversion.**
- **Through the ANSI code page,** not the OEM one, as
  `RtlMultiByteToUnicodeN` does: `0x80` is U+20AC, `0x82` is U+201A
  (`rcm byte-80`, `byte-82`).
- **Every byte matches code page 1252,** and the five bytes 1252 leaves
  undefined (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`) map to the same value.
- **Controls are not replaced by glyphs:** `0x01` stays U+0001 and `0x7F`
  stays U+007F (`rcm mixed`).
- **UTF-8 is not decoded:** `C3 A9` is U+00C3, U+00A9 (`rcm utf8`).

**2. The sixth argument is an output flag.**
- **The rule.** It is written 1 when a converted byte is below `0x20`, and
  0 otherwise.
  - `byte-00`…`byte-1f`: `six=0x1`.
  - `byte-20`…`byte-ff`: `six=0x0`. `0x7F` does not count.
  - `mixed`: `six=0x1`.
- **No input.** `MbSize` 0, and truncation to no output, write 0.
- **Which bytes count.** In the run, input and converted bytes never
  differ for this flag. minwine looks at the converted bytes.
- **NULL.** The pointer is required: NULL faults with
  `STATUS_ACCESS_VIOLATION` (`nullsix`).

**3. Sizes and status.**
- **Always `STATUS_SUCCESS`,** even when the output is too small. The
  output holds what fits in whole units, and `ResultSize` is the bytes
  written (`outsize-0` and `-1` res 0, `-2` and `-3` res 2, `-4` res 4).
  `RtlOemToUnicodeN` gives `STATUS_BUFFER_OVERFLOW` for the same calls.
- **`ResultSize` may be NULL** (`nullres`).
- **A NULL output with a nonzero size** faults (`nullout`). `MbSize` 0
  succeeds with result 0.
- **Faults are the caller's.** minwine's guest ntdll touches the caller's
  pointers directly, so a bad pointer faults in the caller as on Windows.

**4. Validation.** A self-checking case, `m9_rtlconsole`, runs the probe
and compares every line in order with this run, embedded verbatim. It also
compares the `oem` lines (`RtlOemToUnicodeN`) and the `glyph` lines
(`MultiByteToWideChar` with `MB_USEGLYPHCHARS`); if minwine differs there,
that is a finding to fix, not an exclusion. The case's native run makes it
`native-windows`.
