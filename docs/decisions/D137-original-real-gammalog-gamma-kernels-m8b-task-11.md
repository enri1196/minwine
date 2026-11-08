# D137. Original real gamma/log-gamma kernels (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Extend the existing integer Wide/log/exp and
small-angle sine/cosine kernels for tgamma[f] and lgamma[f]. Independently
derive Bernoulli numbers by the rational recurrence
`B_n=-sum(binomial(n+1,k)*B_k,k=0..n-1)/(n+1)`. No copied coefficients or
production library dependency. Generate normalized 121-bit coefficient floors
and rigorous Machin-pi/atanh-log intervals at 384/512 bits for ln(pi) and
ln(2*pi)/2; preserve inputs, rational coefficients and certificates.

For x>0 use recurrence to shift x to >=16 and DLMF 5.11.1 with 24 Stirling
terms `B_(2k)/(2k*(2k-1)*x^(2k-1))`. DLMF's positive-real remainder is bounded
by the first omitted term; at 16 the exact generated bound is <2^-124 and
monotonically decreases. Keep a conservative accumulated absolute allowance
2^-108 for small-argument log-gamma evaluation and relative allowance 2^-105
away from cancellation, including log/exp primitives. These are working error
budgets, not proof that a cancelled result meets 1 ULP. Explicitly sample
lgamma zeros, negative reflection roots and pole neighbors, retaining any
failed bound until fixed; do not promote from a generic finite pass.

For negative nonintegers use
`log|Gamma(-a)|=log(pi)-log(a)-log|sin(pi*a)|-log(Gamma(a))`.
Extract the integer/parity and binary fraction of a EXACTLY before multiplying
by pi; use symmetry to keep the sine/cosine argument within pi/4. This avoids
losing distance from a negative integer. Sign is minus the sign of sin(pi*a).
All sufficiently large binary inputs are integers and take the pole/domain
path. Tiny magnitudes below 2^-64 may use -log(a) or signed reciprocal with
an omitted absolute gamma correction <1 and a log correction <2^-63, each
well below the destination ULP at those magnitudes; still check directed
class/effect behavior. Positive integral tgamma uses factorial products,
preserving exact representable factorials and their flags. Zeros, poles,
infinities, NaNs and exact lgamma(1)=lgamma(2)=0 are separate paths.

Microsoft specifies signed infinity at tgamma signed zero, domain NaN at
negative integers/-infinity, and positive infinity at lgamma poles and either
infinity. Use existing error/handler ownership. Four new exposures remain
partial pending all native/full environment/ABI acceptance; aliases are not
guessed. Preserve 100k raw PLUS 100k stratified per precision/mode and the
unchanged <=1 ULP gate; MPFR interval diagnostics add independent evidence.

Provenance: [DLMF Stirling/remainder](https://dlmf.nist.gov/5.11),
[recurrence/reflection](https://dlmf.nist.gov/5.5), Microsoft
[tgamma](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/tgamma-tgammaf-tgammal),
[lgamma](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/lgamma-lgammaf-lgammal).
