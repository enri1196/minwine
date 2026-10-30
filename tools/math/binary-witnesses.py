#!/usr/bin/env python3
"""D134 exact square-root interval diagnostics; does NOT replace the native gate."""
from fractions import Fraction as F
from math import isqrt
from pathlib import Path
import json
import subprocess
import sys
sys.dont_write_bytecode = True
from binary_boundaries import nearest, decode


def directed(q, precision, mode):
    bits = nearest(q, precision)
    infinity = 0x7ff0000000000000 if precision == 64 else 0x7f800000
    if bits == infinity:
        return bits - (mode in [1, 3])
    value = decode(bits, precision)
    if mode in [1, 3] and value > q:
        return bits-1
    if mode == 2 and value < q:
        return bits+1
    return bits


def model(x, y, precision, mode, working_bits):
    square = decode(x, precision)**2 + decode(y, precision)**2
    numerator = square.numerator << (2*working_bits)
    root = isqrt(numerator // square.denominator)
    exact = root*root*square.denominator == numerator
    lower = F(root, 1 << working_bits)
    upper = lower if exact else F(root+1, 1 << working_bits)
    a, b = directed(lower, precision, mode), directed(upper, precision, mode)
    assert a == b, 'interval crosses destination boundary'
    return a, dict(working_bits=working_bits, root_lower=str(lower), root_upper=str(upper), exact=exact)


def main():
    if len(sys.argv) != 2:
        raise SystemExit('usage: binary-witnesses.py PATH_TO_COMPILED_REFERENCE_PROBE')
    probe = str(Path(sys.argv[1]).resolve())
    rows = []
    # A retained class witness and a fresh D134 overflow-surface tuple, both
    # certified by exact integer squares rather than any logarithmic kernel.
    cases = [(64, 0x3fffff0, 0xfffffffffffff)]
    data = json.loads((Path(__file__).parent/'binary-certificate.json').read_text())
    for precision in [64, 32]:
        r = next(r for r in data['derivations'][0]['rows'] if r['function']=='hypot' and r['precision']==precision)
        x, y = int(r['x'], 16), int(r['y'], 16)
        cases.extend((precision, x, y+delta) for delta in [-1, 0, 1])
    for precision, x, y in cases:
        for mode in range(4):
            expected, first = model(x, y, precision, mode, 2304)
            repeated, second = model(x, y, precision, mode, 2432)
            assert expected == repeated
            result = subprocess.check_output([probe, str(precision), str(mode), f'{x:x}', f'{y:x}'], text=True).split()
            actual = int(result[0], 16)
            rows.append(dict(precision=precision, mode=mode, x=f'{x:016x}', y=f'{y:016x}',
                             independent=f'{expected:016x}', glibc=f'{actual:016x}',
                             glibc_flags=result[1], glibc_errno=int(result[2]), library=result[3],
                             mismatch=expected != actual, certificates=[first, second]))
    print(json.dumps(dict(purpose='independent diagnostics, no acceptance exemption', rows=rows), indent=2))


if __name__ == '__main__':
    main()
