#!/usr/bin/env python3
"""Constants for the fast fixed-point paths of D829 (crates/crt/src/math/fast*.rs).

`python3 tools/math/fast_tables.py` writes crates/crt/src/math/fast_constants.rs;
`--check` regenerates it in memory and fails on any byte difference. Python 3
and its standard library only.

Every constant is a real number rounded to nearest at a stated scale. Each is
computed from integer series at WORK bits with an absolute error below
2^-(WORK-8) (the series are summed to below one unit, with a unit lost per
term at most); the script then requires the scaled value to be more than
2^-(WORK-16) away from a rounding midpoint, so the rounding is certain.
pi is Machin's 16 atan(1/5) - 4 atan(1/239); ln is 2 atanh((x-1)/(x+1)).
"""
import sys
from pathlib import Path

WORK = 400
ONE = 1 << WORK
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "crates/crt/src/math/fast_constants.rs"


def div(a, b):
    """floor(a / b) for b > 0, a of either sign."""
    return a // b


def atan_inv(n):
    """atan(1/n) * ONE for an integer n > 1."""
    x = div(ONE, n)
    total, k, power, sign = 0, 0, x, 1
    n2 = n * n
    while power:
        total += sign * div(power, 2 * k + 1)
        power = div(power, n2)
        sign = -sign
        k += 1
    return total


PI = 16 * atan_inv(5) - 4 * atan_inv(239)


def atanh_ratio(p, q):
    """atanh(p/q) * ONE for 0 <= p < q, p/q < 1/2."""
    x = div(p * ONE, q)
    total, k, power = 0, 0, x
    while power:
        total += div(power, 2 * k + 1)
        power = div(power * p * p, q * q)
        k += 1
    return total


def ln_ratio(a, b):
    """ln(a/b) * ONE for positive integers a/b in [1/2, 2]."""
    if a == b:
        return 0
    if a > b:
        return 2 * atanh_ratio(a - b, a + b)
    return -2 * atanh_ratio(b - a, a + b)


LN2 = ln_ratio(2, 1)
LN10 = 3 * LN2 + ln_ratio(10, 8)


def atan_ratio(p, q):
    """atan(p/q) * ONE for 0 <= p <= q (q > 0), by atan(t) = atan(1/2)*... reduction:
    the series converges for |t| <= 1 slowly, so reduce with
    atan(t) = 2 atan(t / (1 + sqrt(1 + t^2))) twice, using integer square roots."""
    if p == 0:
        return 0
    t = div(p * ONE, q)
    halvings = 0
    while t > ONE // 8:
        # t / (1 + sqrt(1 + t^2)) at scale ONE
        root = isqrt(ONE * ONE + t * t)
        t = div(t * ONE, ONE + root)
        halvings += 1
    total, k, power, sign = 0, 0, t, 1
    t2 = t * t
    while power:
        total += sign * div(power, 2 * k + 1)
        power = div(power * t2, ONE * ONE)
        sign = -sign
        k += 1
    return total << halvings


def isqrt(n):
    x = 1 << ((n.bit_length() + 1) // 2)
    while True:
        y = (x + n // x) // 2
        if y >= x:
            return x
        x = y


def rounded(value, scale):
    """value/ONE * 2^scale rounded to nearest, with the certainty check."""
    shift = WORK - scale
    q, r = divmod(value, 1 << shift)
    half = 1 << (shift - 1)
    assert abs(r - half) > (1 << 16), "too close to a rounding midpoint"
    return q + (1 if r > half else 0)


def factorial(n):
    out = 1
    for i in range(2, n + 1):
        out *= i
    return out


def recip_table():
    """R[j]: 10-bit reciprocals of the midpoint of [1 + j/256, 1 + (j+1)/256),
    R[0] = 1024 (r = 1) and R[255] = 512 (r = 1/2), so that the buckets next to
    1 and 2 reduce exactly."""
    table = []
    for j in range(256):
        if j == 0:
            r = 1024
        elif j == 255:
            r = 512
        else:
            # round(1024 / (1 + (j + 1/2)/256)) = round(2^19 / (512 + 2j + 1))
            num, den = 1 << 19, 512 + 2 * j + 1
            r = (2 * num + den) // (2 * den)
        table.append(r)
    return table


def check_recip(table):
    """|m r - 1| <= 2^-8 over each bucket (endpoints suffice: linear in m; the
    upper endpoint is open, so |z| < 2^-8 inside)."""
    for j, r in enumerate(table):
        for m_num in (256 + j, 256 + j + 1):
            # m = m_num/256, z = m r/1024 - 1
            z_num = m_num * r - 256 * 1024
            assert abs(z_num) <= 1024, (j, r)


def exp2_table():
    """2^(j/64) * ONE, j = 0..63: exp(j ln 2 / 64) by its Taylor series, with
    ln 2 at WORK bits (one unit lost per term at most, under 100 terms)."""
    out = []
    for j in range(64):
        x = div(j * LN2, 64)
        total, term, k = ONE, ONE, 1
        while term:
            term = div(term * x, ONE * k)
            total += term
            k += 1
        out.append(total)
    return out


def rsqrt_seeds():
    """S[i - 128] = round(2^15 / sqrt(V)) at the middle of V in [i/512, (i+1)/512),
    i = 128..511: the reciprocal square root seeds of the binary64 asin/acos
    path (fast::double). Over each bucket, |S^2 V 2^-30 - 1| < 2^-8 + 2^-11, so
    the seed's relative error is below 2^-9 + 2^-12."""
    out = []
    for i in range(128, 512):
        # sqrt(2^40 / (2i + 1)), rounded: the larger of s, s + 1 whose square
        # is below the target plus a half.
        s = isqrt((1 << 40) // (2 * i + 1))
        while (2 * s + 1) ** 2 * (2 * i + 1) <= 4 << 40:
            s += 1
        assert s < 1 << 16
        bound = (1 << 31) + (1 << 28)
        assert abs(s * s * i - (1 << 39)) < bound, i
        assert abs(s * s * (i + 1) - (1 << 39)) < bound, i
        out.append(s)
    return out


def fmt(v):
    digits = f"{v:x}"
    return "0x" + digits


def emit():
    recip = recip_table()
    check_recip(recip)
    lines = [
        "// Generated by python3 tools/math/fast_tables.py; D829. Do not edit.",
        "// Every constant is rounded to nearest at its stated scale.",
        "",
        "/// ln 2, Q124.",
        f"pub(super) const LN2_Q124: i128 = {fmt(rounded(LN2, 124))};",
        "/// 1 / ln 2, Q124.",
        f"pub(super) const INV_LN2_Q124: i128 = {fmt(rounded(div(ONE * ONE, LN2), 124))};",
        "/// 1 / ln 10, Q124.",
        f"pub(super) const INV_LN10_Q124: i128 = {fmt(rounded(div(ONE * ONE, LN10), 124))};",
        "/// ln 2, Q116.",
        f"pub(super) const LN2_Q116: i128 = {fmt(rounded(LN2, 116))};",
        "/// pi and pi/2, Q124.",
        f"pub(super) const PI_Q124: i128 = {fmt(rounded(PI, 124))};",
        f"pub(super) const HALF_PI_Q124: i128 = {fmt(rounded(PI // 2, 124))};",
    ]
    # Cody-Waite pi/2: HALF_PI_HI = floor(pi/2 * 2^100), HALF_PI_LO = the
    # rest at 2^164, rounded to nearest.
    half_pi = PI // 2
    hi = half_pi >> (WORK - 100)
    lo = rounded(half_pi - (hi << (WORK - 100)), 164)
    lines += [
        "/// pi/2 for the reduction: HI = floor(pi/2 * 2^100); LO = (pi/2 - HI 2^-100) 2^164.",
        f"pub(super) const HALF_PI_HI_Q100: i128 = {fmt(hi)};",
        f"pub(super) const HALF_PI_LO_Q164: i128 = {fmt(lo)};",
        "/// 2/pi, Q62, for the reduction's quotient.",
        f"pub(super) const TWO_OVER_PI_Q62: i128 = {fmt(rounded(div(2 * ONE * ONE, PI), 62))};",
    ]
    lines += ["", "/// R[j] for ln: 10-bit reciprocals, r = R[j] / 1024 (see fast::ln_parts).",
              "pub(super) const LOG_RECIP: [u16; 256] = ["]
    for i in range(0, 256, 16):
        lines.append("    " + ", ".join(str(r) for r in recip[i:i + 16]) + ",")
    lines += ["];", "", "/// -ln(R[j] / 1024), Q124.", "pub(super) const LOG_RECIP_LN: [i128; 256] = ["]
    for r in recip:
        lines.append(f"    {fmt(rounded(-ln_ratio(r, 1024), 124))},")
    lines += ["];", "", "/// 1 / (n + 1), Q124, n = 0..=19 (the ln(1+z) series).", "pub(super) const INV_INT_Q124: [i128; 20] = ["]
    for n in range(20):
        lines.append(f"    {fmt(rounded(div(ONE, n + 1), 124))},")
    lines += ["];", "", "/// atan(j / 64), Q124, j = 0..=64.", "pub(super) const ATAN_TABLE: [i128; 65] = ["]
    for j in range(65):
        lines.append(f"    {fmt(rounded(atan_ratio(j, 64), 124))},")
    lines += ["];", "", "/// 1 / (2n + 1), Q124, n = 0..=11 (the arctangent series).", "pub(super) const INV_ODD_Q124: [i128; 12] = ["]
    for n in range(12):
        lines.append(f"    {fmt(rounded(div(ONE, 2 * n + 1), 124))},")
    lines += ["];", "", "/// 1 / (2n + 1)!, Q124, n = 0..=16 (sine).", "pub(super) const SIN_Q124: [i128; 17] = ["]
    for n in range(17):
        lines.append(f"    {fmt(rounded(div(ONE, factorial(2 * n + 1)), 124))},")
    lines += ["];", "", "/// 1 / (2n)!, Q124, n = 0..=17 (cosine).", "pub(super) const COS_Q124: [i128; 18] = ["]
    for n in range(18):
        lines.append(f"    {fmt(rounded(div(ONE, factorial(2 * n)), 124))},")
    lines += ["];", "", "/// 2^(j / 64), Q124, j = 0..=63 (the binary64 first tier's exponential).",
              "pub(super) const EXP2_Q124: [i128; 64] = ["]
    for v in exp2_table():
        lines.append(f"    {fmt(rounded(v, 124))},")
    seeds = rsqrt_seeds()
    lines += ["];", "",
              "/// Reciprocal square root seeds, Q15: round(2^15 / sqrt(V)) at the middle of",
              "/// V in [i/512, (i+1)/512), index i - 128 for i = 128..=511; relative error",
              "/// below 2^-9 + 2^-12 over each interval (checked by the generator).",
              "pub(super) const RSQRT_SEED: [u16; 384] = ["]
    for i in range(0, 384, 16):
        lines.append("    " + ", ".join(str(s) for s in seeds[i:i + 16]) + ",")
    lines += ["];", ""]
    return "\n".join(lines)


def main():
    text = emit()
    if "--check" in sys.argv[1:]:
        if OUT.read_text() != text:
            sys.exit(f"{OUT} differs from the generator's output")
        print("fast_tables: ok")
        return
    OUT.write_text(text)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
