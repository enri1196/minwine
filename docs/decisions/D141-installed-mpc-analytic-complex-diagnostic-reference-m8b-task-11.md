# D141. Installed MPC analytic-complex diagnostic reference (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before use, after the D139 native C shim retained csqrt disagreements
up to 5 ULP and range/class/effect witnesses. The host already has libmpc and
mpc.h; no installation/download. Add ONLY standalone host mathematical
reference tooling against the unmodified installed MPC/MPFR/GMP libraries.
Record versions, verified symbol ownership and build commands. No production
or guest dependency, copied algorithm or unsafe exception.

For cabs/carg/csqrt evaluate exact native input components at 256 bits with
both components rounded downward, then upward. MPC provides correctly rounded
component results and ternary inexactness for each component. Convert each
component interval to the requested native precision with D136's strict-
endpoint handling. Require matching encodings or increase precision to a
bounded cap. Keep MPFR's exponent range wide during the operation so native
subnormal/overflow rounding happens only in the final conversion. Inputs,
per-component certificates, unresolved intervals and class/ULP failures must
be retained; special Windows NaN/branch/error policies are checked separately.
These are additional mathematical diagnostics; mandatory glibc gates remain.

Primary contract: [GNU MPC documentation](https://www.multiprecision.org/mpc/documentation.html).
