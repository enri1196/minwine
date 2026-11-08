# D147. Original Bessel kernels and full integer-order coverage (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Retain all six D122 double exports j0/j1/jn/
y0/y1/yn and the entire signed i32 order domain. Derive base J0/J1 from their
factorial power series and Y0/Y1 from differentiated harmonic-number series.
Use normalized integer arithmetic with at least 256 significand bits for the
alternating sums through |x|=64: large intermediate terms cancel and the
existing 121-bit final arithmetic alone cannot meet the error budget. Generate
Euler's constant from rational harmonic numbers and an Euler--Maclaurin
remainder, and pi from the existing independent Machin interval generator.
No implementation or coefficient table is copied from another libm.

Above 64, independently generate Hankel coefficients by
`a_k=a_(k-1)*(4*nu^2-(2*k-1)^2)/(8*k)` and bound both retained even and odd
series by their first omitted terms under DLMF 10.17(iii). Reduce x-pi/4 in
the certified reciprocal-product representation before conversion to radians;
subtracting a rounded pi/4 or forming sin(x)-cos(x) loses significant phase
bits near zeros. Root owns that shared reducer extension separately.

The preimplementation budget is <2^-125 absolute for the base small-argument
series, <2^-125 times the asymptotic amplitude above 64, and <2^-110 relative
in the final normalized arithmetic away from mathematical zero. Derivation
certificates must establish the truncation and accumulated arithmetic terms,
and targeted native input neighbors of Bessel zeros must test the cancellation
budget. Tiny J1 retains the strictly negative cubic correction so directed
rounding and after-rounding tininess are classified correctly.

General integer order requires bounded work, stable recurrence where certified,
and independently derived uniform/turning-point treatment for large orders;
never loop proportionally to an unchecked i32 order or replace difficult
finite values by zero. No partial family is promoted as complete. Exact
symmetries handle order/sign, including i32::MIN without signed overflow.
Apply the existing D122 NaN, signed zero, pole/domain, flags, errno, FTZ/DAZ
and state contract. MPFR is D142's mathematical acceptance reference with the
unchanged <=1 ULP limit; retain all glibc diagnostics independently. Require
100,000 raw plus 100,000 stratified inputs per base/precision/mode and targeted
zeros/recurrence/order/range seams, plus actual-DLL ABI/state tests. Record any
unproved region honestly; IMPLEMENTED stays 7 and Task 12 stays untouched.

Primary mathematical identities and real remainder conditions:
[DLMF 10.8](https://dlmf.nist.gov/10.8),
[DLMF 10.17](https://dlmf.nist.gov/10.17),
[DLMF 10.20](https://dlmf.nist.gov/10.20).
