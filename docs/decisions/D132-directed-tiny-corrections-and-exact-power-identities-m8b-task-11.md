# D132. Directed tiny corrections and exact power identities (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29 after D131. D128/D129 sampling
exposed a real limitation of any fixed-width working significand: a nonzero
analytic correction can disappear before a directed final rounding. For
|x| < 2^-ceil((fraction_bits+5)/2), bound the odd-function leading correction
by |x|^3/(1-x^2). It is less than one eighth of the smaller adjacent destination
ULP. Nearest therefore returns x; directed modes choose x or its immediate
neighbor in the known correction direction. atan/asinh/tanh/sin decrease
magnitude; asin/sinh/atanh/tan increase it. The cosine correction decreases
one by x^2/2+O(x^4), below one eighth ULP at that threshold. Preserve sign,
nonzero inexact and after-rounding underflow, including a rounded signed zero.
This is independently derived from their power series, not a host workaround.

For atan2 with positive second argument and ratio exponent below -64, the
atan attenuation is smaller than 2^-128 relative. A ratio of two at-most-53-bit
integers is either exactly binary, or at least 2^-106 relative from a binary
rounding boundary. Detect the exact-binary case by removing the denominator's
powers of two and testing integer divisibility; represent its negative analytic
correction by one low working bit before final rounding. Preserve the ordinary
extended quotient otherwise. Do not copy glibc's tiny directed classifications.
Explicit pow(x,1)=x is exact, with no range error, even for subnormal x.
These corrections do not resolve other reference disagreements or establish
Windows private behavior. Retain the <=1 ULP gate and failing witnesses.
