# D150. Quarter-phase reciprocal reduction for Bessel asymptotics (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation; coordinate with D147/D148/D149 parallel work.
Add private radians_quarter(x), reducing x-pi/4 to a nearest multiple of pi/2
using the existing 2304-bit reciprocal product. Do not subtract rounded pi from
large native x or subtract nearly equal rounded sine/cosine values.

If ordinary reduction gives q and signed r=x*2/pi-q in [-1/2,1/2], the shifted
quadrant is q-1 when r<0, otherwise q; the new residual has magnitude
1/2-|r| and opposite sign. Perform that half-unit subtraction in the full
54-limb reciprocal-product integer BEFORE normalization/radian conversion.
Both integer and half-integer interval decisions are already certified by
reduced_product's lower/upper comparisons. Handle signed zero explicitly as
quadrant0 and negative pi/4. The existing reducer interface remains unchanged.

D129's continued-fraction certificate also bounds shifted cancellation:
`|x*2/pi-q-1/2|=|4*x-(2*q+1)*pi|/(2*pi)`. Clearing binary denominators down to
2^-54 gives integer q'<=2^1026, the same proved denominator limit; dividing
by at most2^54 and2*pi<8 is covered by the certificate's conservative2^-59
factor. Thus the existing nonzero residual lower bound2^-1086 and reciprocal
error<2^-1280 give relative error<2^-194 before the121-bit normalization.
No new constant or dependency. Verify new independent rational pi-interval
fixtures across the complete binary64 exponent range, zeros, quadrant sides
and largest values; preserve all original reducer vectors/invariants.
