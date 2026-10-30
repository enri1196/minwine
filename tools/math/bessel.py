#!/usr/bin/env python3
"""D147: original Bessel constants and exact rational remainder certificates."""
import argparse
from fractions import Fraction as F
from math import comb, factorial
from pathlib import Path
from decimal import Decimal, localcontext
import json
import sys
sys.dont_write_bytecode = True
from generate import pi_interval
from binary_boundaries import nearest

ROOT = Path(__file__).resolve().parents[2]


def log_two(bits):
    # ln2 = 2 atanh(1/3), all positive rational terms.
    total = sum((F(2, (2*k+1)*3**(2*k+1)) for k in range(bits)), F(0))
    tail = F(2, (2*bits+1)*3**(2*bits+1)) / (1-F(1,9))
    return total, total+tail


def zeros(digits, gamma):
    """Original Decimal harmonic/factorial series; numerical input anchors.

    These are independently repeated at two precisions and never expected
    answers. The exact rational truncation bound is recorded separately.
    """
    with localcontext() as context:
        context.prec = digits
        gamma = Decimal(gamma.numerator)/Decimal(gamma.denominator)
        def values(x):
            square = -x*x/4
            t0,j0 = Decimal(1),Decimal(1)
            t1,j1 = x/2,x/2
            harmonic,h0,h1 = Decimal(0),Decimal(0),Decimal(0)
            for k in range(1,256):
                t0 *= square/Decimal(k*k)
                t1 *= square/Decimal(k*(k+1))
                harmonic += 1/Decimal(k)
                j0 += t0;j1 += t1
                h0 += harmonic*t0;h1 += Decimal(k)*harmonic*t0
            l = (x/2).ln()+gamma
            return [j0,j1,l*j0-h0,l*j1-j0/x+2*h1/x]
        brackets = [[] for _ in range(4)]
        previous_x = Decimal(1)/16
        previous = values(previous_x)
        for k in range(2,1025):
            x = Decimal(k)/16
            current = values(x)
            for fun in range(4):
                if (current[fun]>0) != (previous[fun]>0):
                    brackets[fun].append((previous_x,x))
            previous_x,previous = x,current
        roots = []
        for fun,items in enumerate(brackets):
            for a,b in items:
                left = values(a)[fun]>0
                for _ in range(100):
                    mid = (a+b)/2
                    if (values(mid)[fun]>0)==left:a=mid
                    else:b=mid
                enc = {str(p):f'{nearest((a+b)/2,p):016x}' for p in (32,64)}
                roots.append(dict(function=('j0','j1','y0','y1')[fun],lower=str(a),upper=str(b),encoded=enc))
        return roots


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    bernoulli = [F(1)]
    for n in range(1,99):
        bernoulli.append(-sum((F(comb(n+1,k))*bernoulli[k] for k in range(n)), F(0))/F(n+1))
    harmonic = sum((F(1,k) for k in range(1,129)), F(0))
    correction = sum((bernoulli[2*k]/F(2*k*128**(2*k)) for k in range(1,49)), F(0))
    next_term = abs(bernoulli[98]/F(98*128**98))
    assert next_term < F(1, 1 << 420)
    constants = {}
    certificates = []
    for bits in (384,512):
        a,b = log_two(bits)
        # Euler--Maclaurin has the first omitted term's sign and bound.
        ga,gb = harmonic-7*b-F(1,256)+correction-next_term, harmonic-7*a-F(1,256)+correction+next_term
        p,q,terms = pi_interval(bits)
        entries = {}
        for name,lo,hi in [('EULER_GAMMA',ga,gb),('TWO_OVER_PI',F(2 << bits,q),F(2 << bits,p))]:
            u,v = (lo*(1 << 120)).numerator//(lo*(1 << 120)).denominator,(hi*(1 << 120)).numerator//(hi*(1 << 120)).denominator
            assert u == v, (name,bits)
            if name in constants:
                assert constants[name] == u
            constants[name] = u
            entries[name] = dict(lower=str(lo),upper=str(hi),q120=hex(u))
        certificates.append(dict(working_bits=bits,machin_terms=terms,constants=entries))
    asymptotic = []
    for nu in (0,1):
        a = F(1)
        omitted = {}
        for k in range(1,50):
            a *= F(4*nu*nu-(2*k-1)**2,8*k)
            if k in (48,49):
                bound = abs(a)/64**k
                assert bound < F(1,1 << 130)
                omitted[str(k)] = str(bound)
        asymptotic.append(dict(order=nu,first_omitted_at_64=omitted))
    tail = F(1024)**256/F(factorial(256)**2)
    ratio = F(1024,257**2)
    tail /= 1-ratio
    assert tail < F(1,1 << 800)
    # A rational certificate e^64 < 2^93 bounds absolute series sums.
    exp_sum = sum((F(64**k,factorial(k)) for k in range(512)), F(0))
    exp_tail = F(64**512,factorial(512))/(1-F(64,513))
    assert exp_sum+exp_tail < 1 << 93
    root_derivations = [dict(decimal_digits=d,roots=zeros(d,(ga+gb)/2)) for d in (120,180)]
    assert [r['encoded'] for r in root_derivations[0]['roots']] == [r['encoded'] for r in root_derivations[1]['roots']]
    anchors = [(p,int(r['encoded'][str(p)],16),16) for p in (32,64) for r in root_derivations[0]['roots']]
    for p in (32,64):
        with localcontext() as context:
            context.prec = 160
            values = [F(n,16) for n in range(1,1057)]
            values += [F(2)**e for e in (-1074,-1073,-1023,-1022,-150,-149,-127,-126,-66,-65,-64,-63,5,6,7,10,20,30,31,32,52,53,1000)]
            for v in values:
                bits = nearest(Decimal(v.numerator)/Decimal(v.denominator),p)
                infinity = 0x7ff0000000000000 if p==64 else 0x7f800000
                if bits < infinity:
                    anchors += [(p,bits,16),(p,bits | (1 << (p-1)),16)]
    anchors = sorted(set(anchors))
    source = '// Generated by python3 tools/math/bessel.py; original interval derivations, D147.\n'
    for name,value in constants.items():
        source += f'pub(super) const {name}: i128 = 0x{value:032x};\n'
    cert = dict(constants=certificates,euler_maclaurin_N=128,euler_maclaurin_terms=48,
                euler_maclaurin_remainder=str(next_term),power_series_omitted_k=256,
                power_series_tail_at_64=str(tail),absolute_series_sum_bound='2^93',
                exp64_upper=str(exp_sum+exp_tail),asymptotic=asymptotic,root_derivations=root_derivations)
    boundaries = '# precision bits radius: Bessel zeros, series/asymptotic/tiny/range seams\n'+''.join(f'{p} {b:016x} {r}\n' for p,b,r in anchors)
    header = '// Generated by tools/math/bessel.py, D147; input anchors only.\nstatic const struct { int precision; uint64_t bits; int radius; } bessel_boundaries[] = {\n'+''.join(f'    {{{p},UINT64_C(0x{b:016x}),{r}}},\n' for p,b,r in anchors)+'};\n'
    for name,value in [('crates/crt/src/math/bessel_constants.rs',source),('tools/math/bessel-certificate.json',json.dumps(cert,indent=2)+'\n'),('tools/math/bessel-boundaries.txt',boundaries),('tests/guest-progs/math_bessel_boundaries.h',header)]:
        path = ROOT/name
        if args.check:
            assert path.read_text() == value, name+' stale'
        else:
            path.write_text(value)
        print(('checked ' if args.check else 'wrote ')+name)


if __name__ == '__main__':
    main()
