# D136. Installed MPFR as an additional diagnostic reference (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before use. The host already has libmpfr.so.6, libgmp and mpfr.h;
no installation/download is needed or authorized. Use the unmodified system
MPFR library ONLY in standalone host diagnostic tooling, never in production
crt or guest DLLs. Record version/library identity and build/link commands.
This adds independent mathematical evidence alongside the mandatory glibc
gate; it does not silently waive that gate or promote any API status.

For finite scalar results, evaluate the mathematical operation with MPFR at
256 bits once downward and once upward. Convert BOTH interval endpoints to
the destination native precision under the requested mode. Accept a reference
encoding only if both endpoints give the same bits; otherwise double working
precision up to a recorded cap and fail visibly if unresolved. The original
binary32/binary64 inputs are represented exactly. This interval construction
avoids double rounding and does not treat agreement of two approximate point
computations as a proof. Include subnormal/overflow conversion in the native
packing operation. Keep NaN payload, signed-zero policies, errno, flags and
Windows behavior as separately specified checks: MPFR's mathematical NaN is
not a substitute for a Windows ABI descriptor. Preserve inputs/results and
unresolved cases. The MPFR implementation and tables are not copied.

MPFR documents correctly rounded transcendental results and directed rounding:
[MPFR semantics](https://www.mpfr.org/mpfr-current/mpfr.html#Rounding).
Use only guaranteed correctly rounded functions (not faithful rounding).
This diagnostic dependency remains host-tool-only, dynamically linked to the
installed library; no Cargo production dependency or unsafe-lint exception.
