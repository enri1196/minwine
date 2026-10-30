#!/usr/bin/env python3
"""D150 independent x-pi/4 reduction fixtures, exact rational pi intervals."""
import argparse
import json
import struct
from fractions import Fraction
from generate import ROOT, exact_input, pi_interval


def inputs():
    values = {0, 1, 0x7fefffffffffffff}
    for field in range(1, 2047):
        values.update((field << 52) | m for m in (0, 1 << 51, (1 << 52) - 1))
    values.update(1 << k for k in range(52))
    lo, hi, _ = pi_interval(3072)
    for e in range(0, 1024, 31):
        a = float(Fraction(lo << e, 1 << 3074))
        b = float(Fraction(hi << e, 1 << 3074))
        assert a == b
        center = struct.unpack('<Q', struct.pack('<d', a))[0]
        values.update(range(center - 16, center + 17))
    return sorted(v | (sign << 63) for v in values for sign in (0, 1))


def fixture(bits, lo, hi, work):
    magnitude = bits & ((1 << 63) - 1)
    x = exact_input(magnitude) * (-1 if bits >> 63 else 1)
    if not magnitude:
        q = 0
    else:
        a, b = sorted((2 * x * (1 << work) / hi, 2 * x * (1 << work) / lo))
        q = a.numerator // a.denominator
        assert q == b.numerator // b.denominator
    coefficient = 2 * q + 1
    a, b = sorted((x - Fraction(coefficient * lo, 1 << (work + 2)),
                   x - Fraction(coefficient * hi, 1 << (work + 2))))
    negative = b < 0
    assert negative or a > 0
    if negative:
        a, b = -b, -a
    exponent = a.numerator.bit_length() - a.denominator.bit_length()
    if a < Fraction(2) ** exponent:
        exponent -= 1
    assert Fraction(2) ** exponent <= a <= b < Fraction(2) ** (exponent + 1)
    scale = Fraction(2) ** (120 - exponent)
    ma, mb = a * scale, b * scale
    ma, mb = ma.numerator // ma.denominator, mb.numerator // mb.denominator
    assert ma == mb
    return f'{bits:016x} {q % 4} {int(negative)} {ma:031x} {exponent}'


def outputs():
    values = inputs()
    rows = []
    certificates = []
    for work in (2560, 2816):
        lo, hi, terms = pi_interval(work)
        current = [fixture(bits, lo, hi, work) for bits in values]
        if rows:
            assert rows == current, 'independent precision disagreement'
        rows = current
        certificates.append(dict(bits=work, pi_lower=hex(lo), pi_upper=hex(hi), atan_terms=terms))
    return {
        'tools/math/quarter-vectors.txt': '# bits quadrant negative mantissa121 exponent\n' + '\n'.join(rows) + '\n',
        'tools/math/quarter-certificate.json': json.dumps(dict(
            decision='D150', tuples=len(rows),
            derivation='Directed rational pi intervals; q=floor(2*x/pi), residual=x-(2*q+1)*pi/4; signed zero q=0',
            coverage='Both signs; every normal exponent with 3 mantissas; every subnormal power; pi/4 multiples and +/-16 neighbors',
            certificates=certificates), indent=2) + '\n',
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    for path, content in outputs().items():
        target = ROOT / path
        if args.check:
            assert target.read_text() == content, f'stale {path}'
        else:
            target.write_text(content)
        print(f'{"checked" if args.check else "generated"} {path}')


if __name__ == '__main__':
    main()
