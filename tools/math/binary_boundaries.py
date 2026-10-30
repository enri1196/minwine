#!/usr/bin/env python3
"""D134 independent hypot/pow range surfaces; no DUT or host-libm calls."""
import argparse
from decimal import Decimal, localcontext
from fractions import Fraction as F
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[2]


def nearest(value, precision):
    """One integer nearest-even rounding, including subnormals (no float cast)."""
    q = F(value)
    sign = (1 << (precision-1)) if q < 0 else 0
    q = abs(q)
    if not q:
        return sign
    fraction, bias = (52, 1023) if precision == 64 else (23, 127)
    exponent = q.numerator.bit_length() - q.denominator.bit_length()
    if q < F(2)**exponent:
        exponent -= 1
    shift = max(exponent-fraction, 1-bias-fraction)
    scaled = q / F(2)**shift
    integer, remainder = divmod(scaled.numerator, scaled.denominator)
    if 2*remainder > scaled.denominator or (2*remainder == scaled.denominator and integer % 2):
        integer += 1
    if integer >= 1 << (fraction+1):
        integer >>= 1
        shift += 1
    if shift+fraction > bias:
        return sign | ((2*bias+1) << fraction)
    return sign | (integer if integer < 1 << fraction else
                   ((shift+fraction+bias) << fraction) | (integer-(1 << fraction)))


def decode(bits, precision):
    fraction, bias = (52, 1023) if precision == 64 else (23, 127)
    magnitude = bits & ((1 << (precision-1))-1)
    field = magnitude >> fraction
    mantissa = magnitude & ((1 << fraction)-1)
    value = F(mantissa | ((1 << fraction) if field else 0)) * F(2)**(max(field, 1)-bias-fraction)
    return -value if bits >> (precision-1) else value


def dec(q):
    return Decimal(q.numerator)/Decimal(q.denominator)


def derive(digits):
    rows, certificate = set(), []
    with localcontext() as context:
        context.prec = digits
        for precision, fraction, bias in [(64, 52, 1023), (32, 23, 127)]:
            sign = 1 << (precision-1)
            maximum = (2-F(2)**-fraction)*F(2)**bias
            ulp = F(2)**(bias-fraction)
            normal = F(2)**(1-bias)
            sub = F(2)**(1-bias-fraction)
            targets = [maximum, maximum+ulp/2, F(2)**(bias+1),
                       normal-sub/2, normal, normal+sub/2, sub/2, sub, 3*sub/2]
            # Exact binary bases, including both immediate neighbors of one.
            bases = [F(1)-F(2)**(-fraction-1), F(1)+F(2)**-fraction,
                     F(1, 2), F(3, 4), F(5, 4), F(3, 2), F(2), F(3), F(10)]
            for base in bases:
                x = nearest(base, precision)
                for target in targets:
                    y_value = dec(target).ln()/dec(base).ln()
                    y = nearest(y_value, precision)
                    rows.add(('pow', precision, x, y))
                    certificate.append(dict(function='pow', precision=precision, x=f'{x:016x}',
                                            target=str(target), exponent=str(y_value), y=f'{y:016x}'))
            for n in [0, 1, 2, 3, 31, 32, 63, 64, (1 << fraction)-1,
                      1 << fraction, (1 << (fraction+1))-1, 1 << (fraction+1)]:
                for base in [-F(1), -F(2), -F(1, 2), -F(3, 2)]:
                    for exponent in [-n, n]:
                        rows.add(('pow', precision, nearest(base, precision), nearest(exponent, precision)))
            for target in targets[:6]:
                for part in [F(1, 4), F(1, 2), F(3, 4), 1-F(2)**-fraction]:
                    x = nearest(target*part, precision)
                    exact_x = decode(x, precision)
                    if exact_x >= target:
                        continue
                    y_value = dec(target*target-exact_x*exact_x).sqrt()
                    y = nearest(y_value, precision)
                    certificate.append(dict(function='hypot', precision=precision, x=f'{x:016x}',
                                            target=str(target), other=str(y_value), y=f'{y:016x}'))
                    for a, b in [(x, y), (y, x)]:
                        for s in [0, sign]:
                            for t in [0, sign]:
                                rows.add(('hypot', precision, a | s, b | t))
            for a, b in [(3, 4), (5, 12), (8, 15), (7, 24)]:
                for exponent in [1-bias-fraction, 1-bias, 0, bias-5]:
                    x, y = nearest(F(a)*F(2)**exponent, precision), nearest(F(b)*F(2)**exponent, precision)
                    rows.add(('hypot', precision, x, y))
            for gap in [63, 64, 65, 120, 121, 122, bias]:
                rows.add(('hypot', precision, nearest(maximum, precision), nearest(maximum/F(2)**gap, precision)))
    return sorted(rows), certificate


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    for precision, fraction, bias, one in [(64, 52, 1023, 0x3ff0000000000000), (32, 23, 127, 0x3f800000)]:
        half = F(2)**(-fraction-1)
        assert nearest(1+half, precision) == one
        assert nearest(1+3*half, precision) == one+2
        # A binary64 detour would lose this binary32 just-above-midpoint bit.
        assert nearest(1+half+F(2)**-200, precision) == one+1
        sub = F(2)**(1-bias-fraction)
        assert nearest(sub/2, precision) == 0
        assert nearest(3*sub/2, precision) == 2
        assert nearest(F(2)**(1-bias)-sub/2, precision) == 1 << fraction
    rows, certificate = derive(240)
    repeated, extra = derive(300)
    assert rows == repeated
    text = '# function precision x y radius: independently derived D134 binary thresholds\n'
    header = '// Generated by tools/math/binary_boundaries.py; independent binary inputs.\n'
    header += 'static const struct { int function, precision; uint64_t x, y; int radius; } binary_boundaries[] = {\n'
    for fun, precision, x, y in rows:
        text += f'{fun} {precision} {x:016x} {y:016x} 16\n'
        header += f'    {{{8 if fun == "hypot" else 15},{precision},UINT64_C(0x{x:016x}),UINT64_C(0x{y:016x}),16}},\n'
    header += '};\n'
    outputs = {
        'tools/math/binary-boundaries.txt': text,
        'tools/math/binary-certificate.json': json.dumps(dict(derivations=[
            dict(decimal_digits=240, rows=certificate), dict(decimal_digits=300, rows=extra)],
            tuples=len(rows), neighborhood='axis +/-16 in both input coordinates'), indent=2)+'\n',
        'tests/guest-progs/math_binary_boundaries.h': header,
    }
    for name, value in outputs.items():
        path = ROOT/name
        if args.check:
            assert path.read_text() == value, name+' stale'
        else:
            path.write_text(value)
        print(('checked ' if args.check else 'wrote ')+name)


if __name__ == '__main__':
    main()
