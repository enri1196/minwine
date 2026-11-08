# D160. Candidate opaque floating-environment object semantics (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Supersede D145's missing-only restriction for
candidate object APIs, without asserting an unestablished Windows encoding or
relaxing acceptance. Microsoft's valid fesetenv input domain is a saved
environment object or FE_DFL_ENV; the reserved two-word field representation
is implementation-defined. The public x64 default object is exactly
{0x3f00003f,0}. Implement independently documented save/restore, default,
hold/restore and selective exception-flag round trips over current SSE state.
Every export remains partial until actual Windows raw-object and x87-scope
contracts are established; no candidate layout is a claim about Windows bytes.

Use an explicit candidate control cookie0x3f000000 plus low10compact SSE bits:
six exception masks, two rounding bits, DAZ and FTZ. The second word carries
six raw sticky bits. This maps the known default object to MXCSR0x1f80 exactly.
Reject unsupported candidate encodings without changing state; accept hardware
controls only through the existing constrained validated boundary. Saving and
querying are pure. Setting restores snapshot controls/status without raising
exceptions; holding saves then masks/clears all six SSE exceptions while
preserving rounding, FTZ/DAZ and x87. This SSE-only scope is explicit project
policy, not verified Windows behavior.

The candidate fexcept_t scalar stores supported Windows FE bits0..4; selective
setting changes only requested sticky bits and never raises exceptions. Preserve
denormal-operand status and unrelated controls for flag-only calls. No arbitrary
raw MXCSR writer is public. Preserve CRT errno/doserrno/last-error, independent
threads and actual saved/continued fault contexts. Implement only the five
reference-listed native object names; no _o_ twins exist in the retained union.
Test100,000 states per relevant mode/API, every old status, supported FTZ/DAZ and
exception mask, unaligned/canary/bad pointers, default and hold/restore, invalid
candidate encodings, x87 preservation and thread isolation. The standalone
Windows capture probe records real bytes/scope when such an environment exists.

Primary contracts: original Microsoft
[fenv.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/fenv.h),
[fegetenv](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetenv1?view=msvc-170),
[fesetenv](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fesetenv1?view=msvc-170),
[feholdexcept](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/feholdexcept2?view=msvc-170),
[fegetexceptflag](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetexceptflag2?view=msvc-170)
and [fesetexceptflag](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fesetexceptflag2?view=msvc-170).
