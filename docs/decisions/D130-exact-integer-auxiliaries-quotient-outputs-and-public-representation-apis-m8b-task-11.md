# D130. Exact integer auxiliaries, quotient outputs and public representation APIs (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29 after D129. Extend the existing
integer core, Function/Outcome descriptors, per-DLL adapters and reference/
ABI harnesses. No new dependency or unsafe exemption. Exact numeric functions
remain 0 ULP; integer/classification/token/data results have nonnumeric metrics.

- remquo reuses D123's exact significand division and nearest-even residual.
  Accumulate the quotient modulo eight at every division bit; nearest-quotient
  adjustment increments that residue, and quotient sign is dividend xor divisor.
  Preserve the existing fmod/remainder output contract. Write exactly four bytes
  through the existing guarded guest pointer boundary. Compare native remquo's
  remainder exactly and at least three signed quotient bits, never its optional
  additional bits. Null output follows the project's existing required-output
  invalid-parameter policy; bad pointers remain actual guest exceptions.
- ilogb counts the exact leading significand bit and returns a signed i32.
  Windows header constants are FP_ILOGB0=INT_MIN, FP_ILOGBNAN=INT_MAX;
  the Microsoft table uses FP_ILOGBNAN for infinity as well as NaN. Special
  inputs raise invalid and get their separate semantic error checks.
- lrint/llrint use explicit ambient rounding; lround/llround use nearest-away.
  First round the significand exactly, then check signed Windows i32/i64
  representability without any Rust float cast or saturation. Valid results
  must match native-precision integer references exactly. GNU long is adapted
  from 64 to Windows 32 bits by an independent representability check.
  Invalid lrint/llrint return zero with INVALID as explicitly documented by
  Microsoft. This corrects D122's earlier blanket integer-indefinite wording;
  do not infer the Windows invalid return from glibc or SSE conversion opcodes.
  Invalid lround/llround use a provisional zero+INVALID project policy, with
  their implementation-defined invalid return/handler evidence still open.
- _fpclass[f] inspects sign/exponent/fraction and returns the exact Windows
  ten-category bit code, preserving all NaN signaling/payload and FP state.
- Integer abs/div variants use Windows widths, exact truncation-toward-zero
  quotient/remainder, and the existing safe integer core. Minimum abs is
  outside the C defined domain. Zero-divisor and signed-division-overflow
  inputs raise a real guest integer divide fault in the permitted intrinsic
  boundary rather than panic in Rust or fake a successful quotient.
- nan[f] uses an independently specified payload policy: base-0 unsigned tag
  parsing modulo the destination payload bits, positive quiet NaN, invalid
  tags/default pointer produce canonical quiet NaN without flags or errno.
  This is project construction policy, not a claim of Windows payload identity.
- _fltused is a four-byte writable compiler marker, initialized to conventional
  0x9875. Its export kind/size/access are ABI checks, never ULP samples; actual
  Windows data-value verification remains unavailable and the export stays partial.

Provenance: Microsoft [ilogb](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/ilogb-ilogbf-ilogbl2),
[lrint/llrint](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/lrint-lrintf-lrintl-llrint-llrintf-llrintl),
[lround/llround](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/lround-lroundf-lroundl-llround-llroundf-llroundl),
[remquo](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/remquo-remquof-remquol),
and [_fpclass](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fpclass-fpclassf).
Retain installed Windows-target header identities, declarations and static
layout assertions under tools; no foreign math algorithm or coefficient is used.
Actual Windows private-exp/normalization and unresolved invalid/marker ABI
checks remain explicit gaps, not grounds to stop the other implementation.
