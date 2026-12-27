# D123. Task 10 exact arithmetic implementation and scoped providers (M8b)

- **Status:** active
- **Recorded:** 2026-10-28
- **Milestone:** M8b
- **Amended by:** D1329
- **Superseded by:** —

Recorded on 2026-10-28 within D122. The implementation sequence was
`docs/m8b-task10-plan.md`, removed after Task 10 (see git history). Task 10 implements D107's exact group and `fabs`,
including the retained float and `_o_` aliases; the other D122 entries remain
Task 11's obligation. ntdll links safe `crt` directly for its exact subset
(`sqrt`, `floor`, `ceil`, `fabs`), preserving its import-free DLL. This is an
internal workspace dependency, not a new external package.
`guest-common -> crt` likewise shares the safe provider adaptation between
DLLs; only its permitted intrinsic file contains instruction wrappers.
The D122-authorized host-only `crt` dev dependency on `sys` and default-off
reference features are now used.

All operations receive precision and rounding explicitly and return bit results,
secondary outputs, semantic errors and exception deltas. Except square root,
the Task 10 algorithms use integers only. Software FMA aligns exact product
and addend in a bounded integer accumulator, adds/subtracts before a single
guard/round/sticky rounding; it never uses a host multiply/add or FMA. SSE2
square root is provided through a safe trait. Its assembly provider uses a
masked private MXCSR, observes the result/flags, then restores the complete
incoming MXCSR. The caller publishes only specified final effects. No optional
opcode is required for Task 10; accelerated FMA kernels/control APIs remain
Task 11, with software FMA as the baseline.

Gradual-underflow operation is the exactness contract. DAZ explicitly maps
arithmetic inputs to signed zero, FTZ maps nonzero subnormal arithmetic outputs
to signed zero with underflow/inexact. Sign transformations, min/max, stepping
and decomposition use representations and preserve their bit contracts under
FTZ/DAZ. Tests record these modes separately. No control or preexisting flag
may be lost. Windows `nextafter` specifically raises underflow/inexact for a
step into a subnormal/zero even though the result bits are exact
([Microsoft](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/nextafter-functions));
this is distinct from tiny-and-inexact arithmetic underflow. Error publication
belongs to the owning DLL; ntdll has no CRT errno or handler side effect.

References call glibc through distinct `reference_*`/`glibc_*` identifiers,
only with `math-reference` enabled. No production `crt -> sys` edge, host libm
implementation, unsafe-file exemption, or lint change is authorized. CI runs
both debug and release reference tests and records exact reproducible input
bits plus the reference and toolchain identity.

The host Rust compiler runtime was observed to supply hidden `round`, `floor`,
`sqrt`, `fma`, etc. symbols in the reference executable. Direct `link_name`
calls reached those instead of glibc (a separate system-C probe confirmed the
rounding discrepancy). Reference wrappers therefore resolve each function in
an explicit `dlopen("libm.so.6")` handle, cache its typed address and require
`dladdr` to identify libm. No missing symbol falls back to the host executable.
Every resolved address/library is recorded before sampling. This changes only
test-reference linkage, not the implementation or its exactness threshold.

Observable effects are checked against their specified operation separately
from glibc flags. An independent system-C probe reproduced glibc 2.44's
`remainderf(0x7f073f82, 0xfede4e2d)` returning exact `0x7dc0c35c` while setting
overflow/inexact, and `ldexp(0x001fffffffffffff, -1)` returning minimum normal
with underflow/inexact (tininess before final rounding). Our exact residual
must add neither flag, and D122 explicitly chooses tininess after rounding.
The tests retain full-bit comparisons, independently assert those effect rules,
and count these cases separately instead of making glibc's intermediate effects
the Windows contract. NaN propagation/selection and permitted integral-rounding
inexact choices likewise have independent assertions. Other unexpected effect
differences remain failures. Probe source, command and output are retained in
`target/m8b/task10/`; no numerical tolerance was increased.

The expanded guest trap tests exposed M7's coarse SIGFPE mapping: Linux has no
distinct denormal-operand si_code. For SIMD trap 19 the runtime now derives the
Windows status from unmasked pending bits in the saved MXCSR, preserving the
existing fallback for other traps. The priority follows Intel's SIMD exception
rules ([architecture manual](https://cdrdv2-public.intel.com/835781/325462-sdm-vol-1-2abcd-3abcd-4.pdf)).
Unit tests cover masks/priority; real guest SEH tests exercise invalid,
denormal, overflow, underflow and inexact. This is necessary to make the exact
math exception boundary observable, not a change to syscall or exception ABI.

Callback argument widening and return narrowing also use the safe integer
conversion/packer in `crt`. Ordinary float casts in an error adapter could
otherwise raise a denormal/inexact exception before the callback or final
publication. Original binary32 arguments are widened without leaking hardware
effects; handler return values are narrowed in the current explicit rounding
mode and their required effects join the final delta. Guest tests verify a
subnormal callback argument, halfway binary32 results in every mode and unchanged
errno when the handler reports the error handled.
