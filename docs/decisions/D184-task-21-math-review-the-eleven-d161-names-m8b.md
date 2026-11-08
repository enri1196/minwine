# D184. Task 21 math review: the eleven D161 names (M8b)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-05 before implementation, by the Claude Code math-review
subagent, after the user approved implementing the 22 M8 exposure rows that
D161 and D181–D183 left `missing` (`cargo xtask api-status --list '*'
--target M8 --status missing`): `_dexp`, `_fdexp`, `_ldexp`, `_o__fdexp`,
`_o__ldexp`, `_dnorm`, `_fdnorm`, `_o__dnorm`, `_except1`, `_o__except1`,
`_fpieee_flt` in ucrtbase (11 direct exports) and their 11 API set rows
(api-ms-win-crt-math/-private/-runtime, which take the ucrtbase status). This
lifts D161's deferral for these names. It changes no scope, milestone,
D122 commitment, existing algorithm or status keyword; every new export is
`partial`. IMPLEMENTED stays 7; Tasks 18, 19 and 21 stay PROGRESS.

**Sources read.** Microsoft Learn
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
(syntax and remarks of `_dexp`/`_ldexp`/`_fdexp` and `_dnorm`/`_fdnorm`, and
the `_o_` names in its api_name list),
[_fpieee_flt](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fpieee-flt?view=msvc-170),
[Internal CRT globals and functions](https://learn.microsoft.com/en-us/cpp/c-runtime-library/internal-crt-globals-and-functions?view=msvc-170)
(lists `_except1` and `_o__except1` as undocumented implementation details),
and Microsoft's original UCRT headers as mirrored at
[corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h)
(exact prototypes, `_Inout_updates_(4)`/`(2)`, the little-endian
`_double_val`/`_float_val` word order `_D0_C = 3`) and
[fpieee.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/fpieee.h)
(`_FPIEEE_RECORD`, `_FPIEEE_VALUE`, the operation, format, rounding and
precision enumerations). No Microsoft page, header or source in the mirror
declares or describes `_except1`. The D161 addendum's Windows capture
establishes only that all eleven names exist in ucrtbase 10.0.26100.

**The oracle.** Wine 11.21 (`cargo xtask oracle`): `_dexp`, `_fdexp`,
`_ldexp`, `_dnorm`, `_fdnorm` and their `_o_` forms are unimplemented stubs
(the first call aborts: "Call from ... to unimplemented function
ucrtbase.dll._dexp"). Its `_fpieee_flt` returns 0 and never calls the
handler, for IEEE and other codes alike; Learn requires the handler call, so
Wine is not followed there. Its `_except1` works and is the only behavioural
evidence for that name.

**`_dexp`, `_ldexp`, `_fdexp`, `_o__fdexp`, `_o__ldexp` (documented).**
`short _dexp(double *px, double y, long exp)` (binary64 for `_ldexp`,
binary32 for `_fdexp`; Windows `long` is 32 bits). Store `y * 2^exp` in
`*px`, rounded once in the current MXCSR mode, and return `fpclassify` of
`y` when it is a NaN or infinity and of the stored value otherwise. The
arithmetic is D156's `_dscale` candidate applied to `y` (same rounding,
DAZ/FTZ, flags, quieted signaling NaN, errno and math-error handler policy
through the D154 App/OS state); `_o_` forms use the OS state. Unverified on
Windows: errno, the handler, status flags and the stored NaN payload, which
Learn does not mention.

**`_dnorm`, `_fdnorm`, `_o__dnorm` (documented, literal reading).**
`short _dnorm(unsigned short *ps)` over four (two for `_fdnorm`)
little-endian words, the high word last. Learn: normalize the fraction of an
underflowed value, adjust the characteristic to match, and return
`fpclassify` of the input when it is a NaN or infinity and of the output
otherwise. Chosen: a subnormal input's fraction is shifted left until its
leading one reaches the implicit-bit position, that bit is dropped, the sign
is kept and the characteristic field stays 0 (the adjusted characteristic,
`1 - shift`, is not representable in the field); the return is then
`fpclassify` of those output words (FP_SUBNORMAL, or FP_ZERO when the input
was a power of two). Zero, normal, infinite and NaN inputs are left
unchanged and their class is returned. No floating-point state or errno is
touched. **Open question:** Learn's return sentence repeats the
`_dscale` wording; a primitive whose stated job is adjusting the
characteristic plausibly returns that characteristic instead. Without a
Windows capture the literal text is followed and the row stays `partial`.

D188 correction: the old "the return is then `fpclassify` of those output
words" and "Zero, normal, infinite and NaN inputs are left unchanged" were
disproved by the715 captured tuples. D187 corrected runtime behavior; D188
corrects tests to exact observed characteristics/words (min64 input1 ->
(0,-51) at probe_math-stdout.txt:38; min32 ->(0,-22) at609). Uncaptured
legacy assertions are preserved as historical unverified claims and their
inputs are appended to the next probe, never assigned guessed native values.


**`_fpieee_flt` (documented, x64 subset).**
`int _fpieee_flt(unsigned long code, EXCEPTION_POINTERS *info,
int (*handler)(_FPIEEE_RECORD *))`. For the IEEE codes
STATUS_FLOAT_DENORMAL_OPERAND, _DIVIDE_BY_ZERO, _INEXACT_RESULT,
_INVALID_OPERATION, _OVERFLOW, _UNDERFLOW, _MULTIPLE_FAULTS and
_MULTIPLE_TRAPS it decodes the faulting instruction at the context's Rip.
The decoded subset is the SSE/SSE2 scalar forms `addss/sd`, `subss/sd`,
`mulss/sd`, `divss/sd`, `sqrtss/sd`, `minss/sd`, `maxss/sd`, `cvtss2sd`
and `cvtsd2ss` (`F3`/`F2` prefix, optional REX, register or ModRM memory
source including SIB and RIP-relative). It fills a 112-byte x64
`_FPIEEE_RECORD` (fpieee.h layout: the four bit-field words, then three
16-byte-aligned 32-byte `_FPIEEE_VALUE`s at 16, 48 and 80) with RoundingMode
from MXCSR.RC, Precision `_FpPrecision24`/`_FpPrecision53` from the
destination format, Operation the `_XMMI*`/`_XMMI2*` code, Cause the
code's exception (from the unmasked pending MXCSR flags for the two
MULTIPLE codes), Enable the unmasked exceptions, Status the MXCSR sticky
flags, the operand values and formats with OperandValid set, and Result's
format with OperandValid clear (a fault leaves no result). It calls the
handler once and returns its value. When that value is
EXCEPTION_CONTINUE_EXECUTION (-1) it writes Result.Value into the
destination register's low lane, clears the Cause flags from the context's
MXCSR (both copies) and advances Rip past the instruction. Any other code,
an instruction outside the subset, or a null pointer returns
EXCEPTION_CONTINUE_SEARCH (0) without calling the handler (Learn is
silent; for non-IEEE codes this matches the oracle). Unverified on Windows:
everything Learn leaves out, namely Precision, Status, packed and other
instruction forms, the MXCSR clearing and the null-pointer result.

**`_except1`, `_o__except1` (no Microsoft contract).** The signature
`double _except1(unsigned long flags, int op, double arg, double result,
unsigned long cw, void *unknown)` is taken from Wine's export description
(cdecl `long long double double long ptr`, seen in a web search result;
no Wine code or data is used) and its behaviour from black-box oracle
probes. Chosen: `flags` bits 0x01 overflow, 0x02 underflow, 0x04 divide by
zero, 0x08 invalid, 0x10 inexact (other bits ignored); `cw` is an MXCSR
image; the exceptions are taken in the order invalid, divide by zero,
overflow, underflow, inexact, and the first one unmasked in `cw` raises its
STATUS_FLOAT_* code through RaiseException, continuable (flags 0) with one
parameter, as the oracle shows, before MXCSR is changed. The parameter's
content is not observable through the oracle (it is not `unknown`); D184
passes the address of a candidate `_FPIEEE_RECORD` (Operation `op`,
RoundingMode and Enable from `cw`, Precision 53, Cause the raised
exception, Status every flagged exception, Operand1 `arg`, Result
`result`). If the exception is continued, `result` is returned unchanged
and MXCSR takes `cw`'s control bits, keeping its sticky flags (the oracle's
behaviour). Otherwise a masked overflow returns infinity and a masked
underflow zero (with `result`'s sign), the other results are returned
unchanged, MXCSR's control bits become `cw`'s (`cw`'s own flag bits are not
added), the caller's sticky flags stay and the raised exceptions' flags are
added. `op` and `arg` serve only the record and `unknown` is not used; errno
and the math-error handler are not touched (none in the oracle), so
`_o__except1` is the same function. Deliberate differences from Wine 11.21
(self-checked under D49, kept out of the golden): Wine drops `cw`'s DAZ and
FTZ bits, sets no sticky flag when `cw` is not the default control word,
and raises an overflow for most combinations of two or more flags even when
all are masked; D184 applies the order above. Everything about
`_except1` is unverified on Windows; the row stays `partial`.

D188 correction: the old "errno and the math-error handler are not touched"
is disproved by probe_math-stdout.txt:760-823 and956-1018. D187 implemented
the App/OS split; D188 moves56 contradictory Wine assertions to236 native
D49 replays. The old "a masked overflow returns infinity" misses max finite
for cw7f80 (915/1081) and negative infinity for result+zero with cw1f80
(768/769/771,962-964). The old "continuable (flags 0)" is flag0x80 in
all40 captured records; "Precision 53" and "Status every flagged exception"
are replaced by native record bytes (858-948,1039-1114). The old "first one
unmasked" rule fails for the captured combined inputs, including fully
masked raises (919-942 and1085-1108); D188 corrects just those combinations.
Other masks, handler/record mutation, operation mapping beyond captured ops
and cross-build stability remain unverified and have additive probe groups.


**Tests.** Host unit tests in `crt` for the pure parts (normalization,
`_except1` dispatch, instruction decoding and record layout); the cheap math
unit tests only (the `math_reference` tests and
`analytic::analytic_complex_mathematical_acceptance` time out and are not
run). Guest cases: `math_dexp_dnorm` (oracle = no; Wine lacks the
functions), `math_except1` (oracle golden, captured twice), `math_except1_windows`
and `math_fpieee` (oracle = no) and `math_fpieee_codes` (oracle golden for
the non-IEEE codes and the instructions outside the subset).
