# D125. Exact exponent, sign and classification auxiliaries (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-28
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-28. Continue the independent shared
primitive work with `scalbn[f]`, `scalbln[f]`, `_scalb[f]`, `logb[f]`,
`_logb[f]`, `_chgsign[f]`, `_finite[f]` and `_isnan[f]`. Remaining `_o_`
exposures still require their ABI evidence/replay; this entry does not remove
them from D122. No new dependency, coefficient table or unsafe exemption.

Scaling reuses D123's exact significand/exponent packer, rounding once in the
requested mode with gradual underflow and after-rounding tininess. Windows
`long` exponents in `_scalb` and `scalbln` are i32, including on Win64;
host GNU `scalbln` receives an explicitly sign-extended host long, and `_scalb`
is compared to `ldexp`, never GNU's incompatible `scalb` prototype.
Provenance: Microsoft's [scaling contract](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/scalb?view=msvc-170)
and [C++ math declarations](https://learn.microsoft.com/en-us/cpp/standard-library/cmath?view=msvc-170).
Every finite result must be exactly rounded (0 ULP), including halfway
subnormals, directed overflow endpoints and extreme i32 exponents.

Exponent extraction counts the leading significand bit (normalizing subnormals
as integers), then encodes that small signed integer exactly in the destination
format. It is not a logarithm approximation. Zero returns negative infinity
with divide-by-zero and a pole (`_SING`) error; either infinity returns positive
infinity. Arithmetic NaNs follow D122 propagation. The owning UCRT adapter also
reports the documented domain error for quiet NaN inputs. Add a semantic `Pole`
error and map it to `_matherr` kind 2 and ERANGE at the existing guest boundary.
Source: Microsoft [logb](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/logb-logbf-logbl-logb-logbf?view=msvc-170).
The shared-interface impact query is unavailable; Codegraph node/trace results
and exact enum-match compilation checks cover the existing adapters.

Sign reversal changes only the sign bit, including signaling NaNs and zeros.
Finite/NaN classification inspects exponent/fraction fields and adds no FP
flags or error effects. These representation helpers ignore FTZ/DAZ, preserve
payloads and all caller state, and use independent bit/category tests rather
than fictitious same-named glibc symbols. Sources: Microsoft
[_chgsign](https://learn.microsoft.com/ga-ie/cpp/c-runtime-library/reference/chgsign-chgsignf-chgsignl?view=msvc-160),
[_finite](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/finite-finitef),
[_isnan](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/isnan-isnan-isnanf).
Numeric/reference tests extend the existing seeded harness, with real libm
addresses, native precisions and four modes. Guest dynamic calls check i32
exponent ABI, errors, per-DLL state, callback mutation and flag preservation.
Unavailable Windows private-primitive checks remain explicitly unperformed.
