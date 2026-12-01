# D122. M8 math exports, exact operations and reference tests (M8b Task 09)

- **Status:** active
- **Recorded:** 2026-10-28
- **Milestone:** M8b
- **Amended by:** D142, D622
- **Superseded by:** —

Recorded on 2026-10-28 against `2b00751` (`m8b-corpus-runner`). This is a
design decision within D103/D107/D119, with its executable-test specification
in [m8b-math.md](m8b-math.md). Task 09 changes documentation only. Features,
interfaces and commands described below are requirements for Tasks 10/11,
not claims that their implementation or accuracy tests already exist.

**Surface and basis.** Keep the existing M8 targets: the UCRT wildcard includes
unimported real and complex functions, integer arithmetic, floating-point
primitives, environment/error entry points and their reference-listed `_o_`
exposures. Keeping only the corpus's scalar imports would silently remove
existing scope. ntdll keeps its own smaller M8 set; msvcrt gets only the ten
math-related names in D119's 192-name corpus subset. DLL state, errno and
callbacks remain separate; stateless algorithms are shared, not forwarded
through another CRT's state (D103/D119/D121). API-set imports resolve to the
existing host and do not create another algorithm or count as another PE export.

The matrix is the union of D107's exact list, first-match `api/scope.txt` targets,
`api/reference/exports-x64.tsv`, `api/status.txt`, and the complete corpus import
inventory in `target/m8b/imports/` (executables **and companion DLLs**). In
particular jq requires Bessel/gamma/error functions; glslang requires `_dclass`,
`_fdclass`, `_dsign`, `_fdsign`; python313 requires `_dclass` and
`__fpe_flt_rounds`; bat requires float math. Lua and busybox drive the msvcrt
math subset. These are static import requirements, not claims about which calls
the approved corpus vectors reach. The initial corpus baseline is historical;
its goldens alone cannot test the math surface.

The matrix names **403 UCRT exports, 14 ntdll exports and 10 msvcrt exports:
427 DLL/name pairs, 404 distinct spellings**. Of UCRT's 403, 258 are base names
and 145 are `_o_` exposures. Integer and support entries are included in those
counts; none is inferred from a suffix wildcard. These are target counts, not
implemented-export counts. `__setusermatherr` already has a UCRT status entry;
its registration evidence is not evidence for the future math callers.

All names in the four UCRT columns below are retained UCRT exports. The other
two DLL columns enumerate their **retained M8** exposures, not every symbol
Windows' msvcrt happens to export. `—` means no exposure in that column. `E`
means an exact result/operation, `A` means the D107 maximum 1-ULP comparison,
and `S` means exact state, integer, classification or ABI checks. `P` identifies
the primitive contracts discussed in the test design. Source-level `*l`
overloads absent from the reference are not invented as DLL exports.

| Family | UCRT binary64 / other | UCRT binary32 | UCRT Windows long double | UCRT `_o_` names | ntdll M8 | msvcrt M8 | Contract |
|---|---|---|---|---|---|---|---|
| acos | `acos` | `acosf` | — | `_o_acos`, `_o_acosf` | — | `acos` | A |
| acosh | `acosh` | `acoshf` | — | `_o_acosh`, `_o_acoshf` | — | — | A |
| asin | `asin` | `asinf` | — | `_o_asin`, `_o_asinf` | — | `asin` | A |
| asinh | `asinh` | `asinhf` | — | `_o_asinh`, `_o_asinhf` | — | — | A |
| atan | `atan` | `atanf` | — | `_o_atan`, `_o_atanf` | `atan` | — | A |
| atan2 | `atan2` | `atan2f` | — | `_o_atan2`, `_o_atan2f` | `atan2` | — | A |
| atanh | `atanh` | `atanhf` | — | `_o_atanh`, `_o_atanhf` | — | — | A |
| cbrt | `cbrt` | `cbrtf` | — | `_o_cbrt`, `_o_cbrtf` | — | — | A |
| ceil | `ceil` | `ceilf` | — | `_o_ceil`, `_o_ceilf` | `ceil` | — | E |
| copysign | `copysign` | `copysignf` | — | — | — | — | E |
| cos | `cos` | `cosf` | — | `_o_cos`, `_o_cosf` | `cos` | — | A |
| cosh | `cosh` | `coshf` | — | `_o_cosh`, `_o_coshf` | — | `cosh` | A |
| erf | `erf` | `erff` | — | `_o_erf`, `_o_erff` | — | — | A |
| erfc | `erfc` | `erfcf` | — | `_o_erfc`, `_o_erfcf` | — | — | A |
| exp | `exp` | `expf` | — | `_o_exp`, `_o_expf` | — | — | A |
| exp2 | `exp2` | `exp2f` | — | `_o_exp2`, `_o_exp2f` | — | — | A |
| expm1 | `expm1` | `expm1f` | — | — | — | — | A |
| fabs | `fabs` | — | — | `_o_fabs` | `fabs` | — | E |
| fdim | `fdim` | `fdimf` | — | — | — | — | E |
| floor | `floor` | `floorf` | — | `_o_floor`, `_o_floorf` | `floor` | — | E |
| fma | `fma` | `fmaf` | — | `_o_fma`, `_o_fmaf` | — | — | E |
| fmax | `fmax` | `fmaxf` | — | — | — | — | E |
| fmin | `fmin` | `fminf` | — | — | — | — | E |
| fmod | `fmod` | `fmodf` | — | `_o_fmod`, `_o_fmodf` | — | — | E |
| frexp | `frexp` | — | — | `_o_frexp` | — | `frexp` | E |
| hypot | `hypot` | — | — | `_o_hypot` | — | — | A |
| ilogb | `ilogb` | `ilogbf` | — | — | — | — | E |
| ldexp | `ldexp` | — | — | `_o_ldexp` | — | `ldexp` | E |
| lgamma | `lgamma` | `lgammaf` | — | `_o_lgamma`, `_o_lgammaf` | — | — | A |
| llrint | `llrint` | `llrintf` | — | `_o_llrint`, `_o_llrintf` | — | — | E |
| llround | `llround` | `llroundf` | — | `_o_llround`, `_o_llroundf` | — | — | E |
| log | `log` | `logf` | — | `_o_log`, `_o_logf` | `log` | — | A |
| log10 | `log10` | `log10f` | — | `_o_log10`, `_o_log10f` | — | `log10` | A |
| log1p | `log1p` | `log1pf` | — | `_o_log1p`, `_o_log1pf` | — | — | A |
| log2 | `log2` | `log2f` | — | `_o_log2`, `_o_log2f` | — | — | A |
| logb | `logb` | `logbf` | — | `_o_logb`, `_o_logbf` | — | — | E |
| lrint | `lrint` | `lrintf` | — | `_o_lrint`, `_o_lrintf` | — | — | E |
| lround | `lround` | `lroundf` | — | `_o_lround`, `_o_lroundf` | — | — | E |
| modf | `modf` | `modff` | — | `_o_modf`, `_o_modff` | — | — | E |
| nan | `nan` | `nanf` | — | `_o_nan`, `_o_nanf` | — | — | S |
| nearbyint | `nearbyint` | `nearbyintf` | — | `_o_nearbyint`, `_o_nearbyintf` | — | — | E |
| nextafter | `nextafter` | `nextafterf` | — | `_o_nextafter`, `_o_nextafterf` | — | — | E |
| pow | `pow` | `powf` | — | `_o_pow`, `_o_powf` | `pow` | — | A |
| remainder | `remainder` | `remainderf` | — | `_o_remainder`, `_o_remainderf` | — | — | E |
| remquo | `remquo` | `remquof` | — | `_o_remquo`, `_o_remquof` | — | — | E |
| rint | `rint` | `rintf` | — | `_o_rint`, `_o_rintf` | — | — | E |
| round | `round` | `roundf` | — | `_o_round`, `_o_roundf` | — | — | E |
| scalbln | `scalbln` | `scalblnf` | — | `_o_scalbln`, `_o_scalblnf` | — | — | E |
| scalbn | `scalbn` | `scalbnf` | — | `_o_scalbn`, `_o_scalbnf` | — | — | E |
| sin | `sin` | `sinf` | — | `_o_sin`, `_o_sinf` | `sin` | — | A |
| sinh | `sinh` | `sinhf` | — | `_o_sinh`, `_o_sinhf` | — | `sinh` | A |
| sqrt | `sqrt` | `sqrtf` | — | `_o_sqrt`, `_o_sqrtf` | `sqrt` | — | E |
| tan | `tan` | `tanf` | — | `_o_tan`, `_o_tanf` | `tan` | `tan` | A |
| tanh | `tanh` | `tanhf` | — | `_o_tanh`, `_o_tanhf` | — | `tanh` | A |
| tgamma | `tgamma` | `tgammaf` | — | `_o_tgamma`, `_o_tgammaf` | — | — | A |
| trunc | `trunc` | `truncf` | — | — | — | — | E |
| _chgsign | `_chgsign` | `_chgsignf` | — | — | — | — | E |
| _copysign | `_copysign` | `_copysignf` | — | — | — | — | E |
| _finite | `_finite` | `_finitef` | — | — | — | — | S |
| _fpclass | `_fpclass` | `_fpclassf` | — | `_o__fpclass`, `_o__fpclassf` | — | — | S |
| _hypot | `_hypot` | `_hypotf` | — | `_o__hypot`, `_o__hypotf` | — | — | A |
| _isnan | `_isnan` | `_isnanf` | — | — | — | — | S |
| _logb | `_logb` | `_logbf` | — | `_o__logb`, `_o__logbf` | — | — | E |
| _nextafter | `_nextafter` | `_nextafterf` | — | `_o__nextafter`, `_o__nextafterf` | — | — | E |
| _scalb | `_scalb` | `_scalbf` | — | `_o__scalb`, `_o__scalbf` | — | — | E |
| _j0 | `_j0` | — | — | `_o__j0` | — | — | A |
| _j1 | `_j1` | — | — | `_o__j1` | — | — | A |
| _jn | `_jn` | — | — | `_o__jn` | — | — | A |
| _y0 | `_y0` | — | — | `_o__y0` | — | — | A |
| _y1 | `_y1` | — | — | `_o__y1` | — | — | A |
| _yn | `_yn` | — | — | `_o__yn` | — | — | A |
| primitive _int | `_d_int` | `_fd_int` | `_ld_int` | `_o__d_int`, `_o__fd_int`, `_o__ld_int` | — | — | P |
| primitive class | `_dclass` | `_fdclass` | `_ldclass` | `_o__dclass`, `_o__fdclass`, `_o__ldclass` | — | — | P |
| primitive exp | `_dexp` | `_fdexp` | `_ldexp` | `_o__fdexp`, `_o__ldexp` | — | — | P |
| primitive log | `_dlog` | `_fdlog` | `_ldlog` | `_o__dlog`, `_o__fdlog`, `_o__ldlog` | — | — | P |
| primitive norm | `_dnorm` | `_fdnorm` | — | `_o__dnorm` | — | — | P |
| primitive pcomp | `_dpcomp` | `_fdpcomp` | `_ldpcomp` | `_o__dpcomp`, `_o__fdpcomp`, `_o__ldpcomp` | — | — | P |
| primitive poly | `_dpoly` | `_fdpoly` | `_ldpoly` | `_o__dpoly`, `_o__fdpoly`, `_o__ldpoly` | — | — | P |
| primitive scale | `_dscale` | `_fdscale` | `_ldscale` | `_o__dscale`, `_o__fdscale`, `_o__ldscale` | — | — | P |
| primitive sign | `_dsign` | `_fdsign` | `_ldsign` | `_o__dsign`, `_o__fdsign`, `_o__ldsign` | — | — | P |
| primitive sin | `_dsin` | `_fdsin` | `_ldsin` | `_o__dsin`, `_o__fdsin`, `_o__ldsin` | — | — | P |
| primitive test | `_dtest` | `_fdtest` | `_ldtest` | `_o__dtest`, `_o__ldtest` | — | — | P |
| primitive unscale | `_dunscale` | `_fdunscale` | `_ldunscale` | `_o__dunscale`, `_o__ldunscale` | — | — | P |
| cabs | `cabs` | `cabsf` | — | — | — | — | A |
| cacos | `cacos` | `cacosf` | — | — | — | — | A |
| cacosh | `cacosh` | `cacoshf` | — | — | — | — | A |
| carg | `carg` | `cargf` | — | — | — | — | A |
| casin | `casin` | `casinf` | — | — | — | — | A |
| casinh | `casinh` | `casinhf` | — | — | — | — | A |
| catan | `catan` | `catanf` | — | — | — | — | A |
| catanh | `catanh` | `catanhf` | — | — | — | — | A |
| ccos | `ccos` | `ccosf` | — | — | — | — | A |
| ccosh | `ccosh` | `ccoshf` | — | — | — | — | A |
| cexp | `cexp` | `cexpf` | — | — | — | — | A |
| cimag | `cimag` | `cimagf` | — | — | — | — | E |
| clog | `clog` | `clogf` | — | — | — | — | A |
| clog10 | `clog10` | `clog10f` | — | — | — | — | A |
| conj | `conj` | `conjf` | — | — | — | — | E |
| cpow | `cpow` | `cpowf` | — | — | — | — | A |
| cproj | `cproj` | `cprojf` | — | — | — | — | E |
| creal | `creal` | `crealf` | — | — | — | — | E |
| csin | `csin` | `csinf` | — | — | — | — | A |
| csinh | `csinh` | `csinhf` | — | — | — | — | A |
| csqrt | `csqrt` | `csqrtf` | — | — | — | — | A |
| ctan | `ctan` | `ctanf` | — | — | — | — | A |
| ctanh | `ctanh` | `ctanhf` | — | — | — | — | A |
| norm | `norm` | `normf` | `norml` | — | — | — | E |
| complex build | `_Cbuild` | `_FCbuild` | `_LCbuild` | — | — | — | E |
| complex mulcc | `_Cmulcc` | `_FCmulcc` | `_LCmulcc` | — | — | — | E |
| complex mulcr | `_Cmulcr` | `_FCmulcr` | `_LCmulcr` | — | — | — | E |
| legacy complex absolute | `_cabs` | — | — | `_o__cabs` | — | — | A |
| integer arithmetic | `abs`, `labs`, `llabs`, `imaxabs`, `_abs64`, `div`, `ldiv`, `lldiv`, `imaxdiv` | — | — | — | `abs`, `labs` | — | S |
| environment | `feclearexcept`, `fegetenv`, `fegetexceptflag`, `fegetround`, `feholdexcept`, `fesetenv`, `fesetexceptflag`, `fesetround`, `fetestexcept` | — | — | — | — | — | S |
| Windows control/status | `_clearfp`, `_control87`, `_controlfp`, `_controlfp_s`, `_fpreset`, `_set_controlfp`, `_statusfp`, `__fpe_flt_rounds` | — | — | `_o___fpe_flt_rounds`, `_o__controlfp_s` | — | — | S |
| error/exception support | `__fpecode`, `__setusermatherr`, `_fpieee_flt`, `_except1` | — | — | `_o__except1` | — | `__setusermatherr` | S |
| optional acceleration control | `_get_FMA3_enable`, `_set_FMA3_enable` | — | — | — | — | — | S |
| compiler floating marker | — | — | — | — | `_fltused` (data) | — | S |

Microsoft's [math support](https://learn.microsoft.com/en-us/cpp/c-runtime-library/floating-point-support)
and [complex support](https://learn.microsoft.com/en-us/cpp/c-runtime-library/complex-math-support)
describe the source variants; the retained x64 export inventory determines
which are PE names. MSVC `long double` is binary64, not the host GNU x86-64
80-bit type ([type documentation](https://learn.microsoft.com/en-us/cpp/c-language/type-long-double)).
Thus `_ld*`, `_LC*` and `norml` use the Windows representation and are tested
against binary64 references. GNU/MinGW header-provided extended-precision
`sqrtl`, etc. do not authorize a new 80-bit DLL ABI. Similarly the absent
`fabsf`, `frexpf`, `ldexpf`, `hypotf`, `nexttoward*`, `feraiseexcept` and
`feupdateenv` are not extra PE exports: source helpers and the operations
interface may still need the corresponding operations. Do not bind a host
`*l` reference to a Windows binary64 signature.

**Scope reconciliation.** No UCRT or ntdll math target in the matrix is removed
or deferred by D122, including complex math and internal primitives. No Bessel
exception to 1 ULP is granted. Task 21 must audit every matrix entry against
actual tested evidence and apply narrow msvcrt M8 rules before its existing
whole-DLL `later` rule. The named msvcrt exclusions below already target
`later`: the reason for **each listed name** is D107/D119 (not imported by the
frozen corpus). They are an audit ledger for Task 21, not a request to remove
an existing M8 target. Any future proposal to drop a matrix entry needs a new
decision naming it, its destination and the user's scope approval.

| Family | Already-later msvcrt names (each excluded from the frozen subset) | Task 21 disposition and reason |
|---|---|---|
| acos | `acosf` | Keep `later`; absent from D119 corpus subset. |
| asin | `asinf` | Keep `later`; absent from D119 corpus subset. |
| atan | `atan`, `atanf` | Keep `later`; absent from D119 corpus subset. |
| atan2 | `atan2`, `atan2f` | Keep `later`; absent from D119 corpus subset. |
| ceil | `ceil`, `ceilf` | Keep `later`; absent from D119 corpus subset. |
| cos | `cos`, `cosf` | Keep `later`; absent from D119 corpus subset. |
| cosh | `coshf` | Keep `later`; absent from D119 corpus subset. |
| exp | `exp`, `expf` | Keep `later`; absent from D119 corpus subset. |
| fabs | `fabs` | Keep `later`; absent from D119 corpus subset. |
| floor | `floor`, `floorf` | Keep `later`; absent from D119 corpus subset. |
| fmod | `fmod`, `fmodf` | Keep `later`; absent from D119 corpus subset. |
| log | `log`, `logf` | Keep `later`; absent from D119 corpus subset. |
| log10 | `log10f` | Keep `later`; absent from D119 corpus subset. |
| modf | `modf`, `modff` | Keep `later`; absent from D119 corpus subset. |
| pow | `pow`, `powf` | Keep `later`; absent from D119 corpus subset. |
| sin | `sin`, `sinf` | Keep `later`; absent from D119 corpus subset. |
| sinh | `sinhf` | Keep `later`; absent from D119 corpus subset. |
| sqrt | `sqrt`, `sqrtf` | Keep `later`; absent from D119 corpus subset. |
| tan | `tanf` | Keep `later`; absent from D119 corpus subset. |
| _chgsign | `_chgsign`, `_chgsignf` | Keep `later`; absent from D119 corpus subset. |
| _copysign | `_copysign`, `_copysignf` | Keep `later`; absent from D119 corpus subset. |
| _finite | `_finite`, `_finitef` | Keep `later`; absent from D119 corpus subset. |
| _fpclass | `_fpclass`, `_fpclassf` | Keep `later`; absent from D119 corpus subset. |
| _hypot | `_hypot`, `_hypotf` | Keep `later`; absent from D119 corpus subset. |
| _isnan | `_isnan`, `_isnanf` | Keep `later`; absent from D119 corpus subset. |
| _logb | `_logb`, `_logbf` | Keep `later`; absent from D119 corpus subset. |
| _nextafter | `_nextafter`, `_nextafterf` | Keep `later`; absent from D119 corpus subset. |
| _scalb | `_scalb`, `_scalbf` | Keep `later`; absent from D119 corpus subset. |
| _j0 | `_j0` | Keep `later`; absent from D119 corpus subset. |
| _j1 | `_j1` | Keep `later`; absent from D119 corpus subset. |
| _jn | `_jn` | Keep `later`; absent from D119 corpus subset. |
| _y0 | `_y0` | Keep `later`; absent from D119 corpus subset. |
| _y1 | `_y1` | Keep `later`; absent from D119 corpus subset. |
| _yn | `_yn` | Keep `later`; absent from D119 corpus subset. |
| legacy complex absolute | `_cabs` | Keep `later`; absent from D119 corpus subset. |
| integer arithmetic | `_abs64`, `abs`, `div`, `labs`, `ldiv` | Keep `later`; absent from D119 corpus subset. |
| Windows control/status | `_clearfp`, `_control87`, `_controlfp`, `_fpreset`, `_set_controlfp`, `_statusfp` | Keep `later`; absent from D119 corpus subset. |
| error/exception support | `__fpecode` | Keep `later`; absent from D119 corpus subset. |
| legacy floating constant (data) | `_HUGE` | Keep `later`; absent from D119 corpus subset. |

Numeric string conversions (`strto*`, `_atodbl`, `_atoflt`, `_atoldbl` and locale
variants), decimal formatting (`_ecvt`, `_fcvt`, `_gcvt` and secure variants),
random generation, time, rotations and byte swaps retain their other CRT task
ownership. They are not exclusions from M8 and are not libm exports in this
matrix. `_atoldbl`'s legacy storage format must not be inferred from the public
MSVC `long double` rule. `_fltused` is an ntdll data/linker-support exposure,
not a function and not an algorithm to sample.

**Safe boundary.** All numerical algorithms, reduction, coefficients, special
cases, software FMA, rounding and error classification live in allocation-free
`no_std` safe `crates/crt`. No production dependency on `sys`, host libm, Rust
`std` math or another libm implementation is permitted. An ordinary safe
operations interface is supplied by the embedding DLL, or by the host harness.
It accepts typed rounding/denormal controls and values/bits, and provides
binary32/binary64 add, subtract, multiply, divide, square root, optional fused
multiply-add, environment observation, and publication of specified exceptions.
Integer implementations need not use every operation. Primitive operations
must honor the requested precision and rounding even when compiler ordinary
Rust floating expressions assume the default environment. FMA is a single
rounding operation, never an `a*b+c` substitute.

Algorithm results carry their value(s), exact integer outputs and semantic
exception/error information. Guest adapters alone marshal pointers, map
Windows constants, publish flags/traps, call the CRT's own math handler and
update its errno. ntdll must remain import-free and must not call UCRT's
errno/handler. Exact instruction wrappers live only in per-DLL `ptr.rs` or
`guest-common/src/intrinsics.rs`; guest `imports.rs` contains allowed guest FFI,
not host math. Host unsafe wrappers and reference FFI live only in `crates/sys`.
`global_asm!` follows D11's symbol/export discipline. Each unsafe operation has
its safety comment; no new unsafe-file exception is authorized.

The observed lints are unchanged: host workspace `unsafe_code = "forbid"`,
`unsafe_op_in_unsafe_fn = "deny"`, and
`clippy::undocumented_unsafe_blocks = "deny"`; `crt` inherits them. `sys` alone
opts out of `forbid`, also denying `multiple_unsafe_ops_per_block`. The guest
workspace denies implicit unsafe operations and undocumented unsafe blocks;
`check-guest-unsafe` confines the files. `cargo xtask check-lints` returned 0
(`check-lints: ok`) at the starting snapshot. Test FFI does not justify weakening
any of these levels.

**Environment and exactness.** E means the mathematically specified operation
rounded once to the destination type in its contract mode, or the exact
specified selection/decomposition/bit transformation. The four IEEE rounding
modes are nearest/even, toward zero, upward and downward. `round` is ties away
from zero regardless of that mode; `floor`, `ceil`, `trunc`, exact remainder,
decomposition, selection and stepping likewise have their own definitions.
Test all four to establish both mode dependence and independence. The design
separately checks result bits, signed zero, infinities, NaN class, subnormal
handling, invalid/pole inputs, overflow/underflow, flags, errno and handler
effects. No NaN or zero-sign mismatch is hidden inside a ULP allowance.

For finite nonzero binary64 values with bits `b`, define the ordered key as
`~b` for negative encodings and `b | 0x8000000000000000` otherwise, within
64 bits. The distance is the unsigned absolute difference of keys. Binary32
uses the same construction at 32 bits. Exact functions allow 0; A functions
allow at most 1 against the actual glibc result in the same mode, per output
component for complex results. This representable-step metric also works in
the subnormal range; it is deliberately not relative decimal error. Zeros,
infinities and NaNs are checked before computing a distance.

Windows' [control-word rules](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/control87-controlfp-control87-2)
map x64 control APIs to MXCSR and forbid x87 precision-control changes;
`_controlfp` preserves the denormal-operand exception mask. Accuracy tests use
gradual underflow (FTZ/DAZ off). Flush modes get separate control/result tests
and separate records; they never count toward the gradual-underflow result.
Hardware providers may use a scoped, masked scratch environment for primitive
evaluation, restoring it before return and publishing only the operation's
specified effects. No intermediate reduction flags may leak, and control bits,
unrelated sticky flags and x87 state must survive a math call. Unmasked guest
traps are checked in isolated guest cases; host comparisons stay masked.

Windows' [`nearbyint`](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/nearbyint-nearbyintf-nearbyintl1)
does not add inexact; `rint` does on a nonintegral finite argument. Microsoft
[`fmin`](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fmin-fminf-fminl)
specifies no exception, errno or handler effects; test this separately from
glibc, including signaling NaNs. Floating-point primitives follow their
[documented operation](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives),
not an assumption that their names are C99 functions. Differences between
Windows rules and glibc/Wine are explicit self-checks under D49, not permission
to change the accuracy threshold. Random tests support, but do not prove,
correct rounding: E implementations need an exactness argument and independent
integer/rational boundary vectors as well as glibc comparisons.

**Reference linkage.** In Tasks 10/11 introduce default-off `math-reference`
features in `sys` and `crt`, with a Linux/GNU/x86-64-only `sys` dev dependency
of `crt`, never a production edge. Only feature-gated `sys::math_reference`
wrappers link `libm`. Rust wrapper identifiers use `reference_*`, foreign
declarations `glibc_*` with explicit link names; the tested path calls
`crt::math::*` by Rust module path and exports no host `sqrt`/`sin`/etc.
Where complex ABI adaptation requires C, a host-only reference shim in `sys`
may call glibc through scalar/pointer signatures, compiled with the existing
system C compiler and no new package. It contains no implementation algorithm,
is feature/target gated, and never enters the guest or default production build.
This is a test-fixture allowance, not a C runtime implementation dependency.

Observed reference host: GNU libc **2.44**; rustc **1.97.0**
(`2d8144b7880597b6e6d3dfd63a9a9efae3f533d3`, LLVM **22.1.6**), Cargo **1.97.0**
(`c980f4866`, 2026-06-30), GCC **16.2.1** (20260810),
`x86_64-unknown-linux-gnu`. Rust stays pinned by `rust-toolchain.toml`.
Use each CI runner's glibc rather than introducing a new image/package pin;
record the full version and linked library identity in every report. The
existing workflow uses `ubuntu-24.04`; it is not a promise of local glibc 2.44.
In Tasks 10/11 the host CI job must explicitly enable the reference test target,
link and smoke-call every needed reference, fail if one is unavailable (no
skip/fallback to the implementation), and retain per-version results. Separate
default/guest builds must verify that libm/reference symbols did not enter the
shipped path. Glibc is a comparison oracle, not a correctly-rounded oracle for
all transcendentals ([glibc accuracy policy](https://sourceware.org/glibc/manual/latest/html_node/Errors-in-Math-Functions.html)).

**Sampling and records.** The fixed SplitMix64 algorithm, seeds, exact counts,
stratification and targeted vectors are specified in `m8b-math.md` and are part
of this decision: binary64 seed `0x4d38425f4d415448`, binary32 seed
`0x4d38425f46333221`, boundary seed `0x424f554e44415259`, state/ABI seed
`0x454e565f41424921`. Each numerical function/variant gets 100,000 random
inputs or tuples **plus** 100,000 exponent-stratified inputs or tuples **per
rounding mode**; boundaries are additional, never substitutions. Aliases and
each DLL exposure get ABI replay. Keep a per-function/precision/mode/provider
record of counts, worst finite distance, both result encodings and the exact
input bits/integers that reproduce it, including a witness when the maximum
is zero. Separate special-value and observable-state failures from that
maximum. No measured math accuracy is claimed in Task 09.

**CPU baseline and fallback.** Require Linux x86-64 and SSE2, already the guest
target's baseline. `sqrtsd`/`sqrtss` are the permitted exact square-root
primitives; SSE4.1 rounding instructions, AVX, FMA and x87 extended arithmetic
are not baseline requirements. Always supply safe software single-rounding
FMA in `crt`; optional FMA3 acceleration is dispatched only after CPUID's FMA,
AVX and OSXSAVE checks and XGETBV's XMM/YMM state check. Both paths satisfy the
same contracts. The FMA3 enable APIs control optional accelerated kernels,
defaulting to available acceleration and returning the effective state
([Microsoft contract](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/get-fma3-enable-set-fma3-enable)).
An unsupported CPU cannot enable them and uses the software path. Test forced
off on every runner and on/off on a capable runner; no `target-cpu=native` or
unconditional optional opcode. If SSE2/x86-64 itself is absent the platform is
unsupported and startup/build must fail visibly; no new non-x64 port is implied.
