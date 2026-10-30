#!/usr/bin/env python3
"""D147 original turning-point and Debye polynomials; no copied tables."""
import argparse
from fractions import Fraction as F
from math import comb, factorial
from pathlib import Path
import json
import sys
sys.dont_write_bytecode = True
from generate import pi_interval
from gamma import log_interval
from bessel import log_two

ROOT = Path(__file__).resolve().parents[2]
TERMS = 40


def add(target, degree, value):
    target[degree] = target.get(degree,F(0))+value
    if not target[degree]:del target[degree]


def turning():
    exponential = [{(0,0):F(1)}]
    for k in range(1,TERMS):
        result = {}
        for j in range(1,k+1):
            for (degree,v),coefficient in exponential[k-j].items():
                add(result,(degree+2*j+1,v+1),-coefficient*F(j,k*factorial(2*j+1)))
                add(result,(degree+2*j+3,v),-coefficient*F(2*j,k*factorial(2*j+3)))
        exponential.append(result)
    derivatives = [({0:F(1)},{})]
    for _ in range(5*(TERMS-1)):
        p,q = derivatives[-1]
        a,b = {},dict(p)
        for degree,c in p.items():
            if degree:add(a,degree-1,c*degree)
        for degree,c in q.items():
            add(a,degree+1,c)
            if degree:add(b,degree-1,c*degree)
        derivatives.append((a,b))
    output = []
    for polynomial in exponential:
        p,q = {},{}
        for (degree,v),coefficient in polynomial.items():
            for source,target in zip(derivatives[degree],(p,q)):
                for power,c in source.items():
                    add(target,power+v,coefficient*c*(-1)**power)
        output.append((p,q))
    assert output[1] == ({1:F(-1,10)},{2:F(3,20)})
    return output


def debeye():
    # Substitute an exponential ansatz into Bessel's differential equation.
    # The resulting polynomial transport recurrence is integrated exactly.
    result = [{0:F(1)}]
    for _ in range(39):
        current = result[-1]
        following = {}
        for degree,c in current.items():
            if degree:
                add(following,degree+1,c*degree/2)
                add(following,degree+3,-c*degree/2)
            add(following,degree+1,c/F(8*(degree+1)))
            add(following,degree+3,-5*c/F(8*(degree+3)))
        result.append(following)
    assert result[1] == {1:F(1,8),3:F(-5,24)}
    return result


def normalized(value):
    if not value:return (0,0,False)
    negative = value<0;value=abs(value)
    exponent = value.numerator.bit_length()-value.denominator.bit_length()
    if value < F(2)**exponent:exponent-=1
    mantissa = value*F(2)**(383-exponent)
    return mantissa.numerator//mantissa.denominator,exponent,negative


def airy_constants(bits):
    scale = 1 << bits
    l2,h2 = log_two(bits)
    l2,h2 = int(l2*scale),-((-h2*scale).numerator//(-h2*scale).denominator)
    def logarithm(value):
        e = value.numerator.bit_length()-value.denominator.bit_length()
        if value < F(2)**e:e-=1
        reduced = value/F(2)**e
        lo,hi = int(reduced*scale),-((-reduced*scale).numerator//(-reduced*scale).denominator)
        a,b = log_interval(lo,hi,bits)
        if e>=0:return a+e*l2,b+e*h2
        return a+e*h2,b+e*l2
    bernoulli = [F(1)]
    for n in range(1,99):
        bernoulli.append(-sum((F(comb(n+1,k))*bernoulli[k] for k in range(n)),F(0))/F(n+1))
    pi_lo,pi_hi,_ = pi_interval(bits)
    # log(2*pi) is bracketed with rational endpoint logs.
    half_log_lo = logarithm(F(2*pi_lo,scale))[0]//2
    half_log_hi = -(-logarithm(F(2*pi_hi,scale))[1]//2)
    def log_gamma(thirds):
        z = F(256*3+thirds,3)
        a,b = logarithm(z)
        factor = z-F(1,2)
        lo = (factor*a).numerator//(factor*a).denominator-int(z*scale)+half_log_lo-1
        hi = -((-factor*b).numerator//(-factor*b).denominator)-int(z*scale)+half_log_hi+1
        correction = sum((bernoulli[2*k]/F(2*k*(2*k-1))/z**(2*k-1) for k in range(1,49)),F(0))
        error = abs(bernoulli[98]/F(98*97)/z**97)
        lo += int((correction-error)*scale)-1
        hi += int((correction+error)*scale)+1
        for k in range(256):
            x,y = logarithm(F(3*k+thirds,3));lo-=y;hi-=x
        return F(lo,scale),F(hi,scale)
    def exp_bounds(lo,hi):
        if hi<0:
            a,b = exp_bounds(-hi,-lo);return 1/b,1/a
        assert lo>=0 and hi<4
        a = sum((lo**k/F(factorial(k)) for k in range(256)),F(0))
        b = sum((hi**k/F(factorial(k)) for k in range(256)),F(0))
        b += hi**256/F(factorial(256))/(1-hi/257)
        return a,b
    ln3_lo,ln3_hi = logarithm(F(3))
    ln3_lo,ln3_hi = F(ln3_lo,scale),F(ln3_hi,scale)
    g1,g2 = log_gamma(1),log_gamma(2)
    specifications = [(-2*ln3_hi/3-g2[1],-2*ln3_lo/3-g2[0]),(-ln3_hi/3-g1[1],-ln3_lo/3-g1[0]),(ln3_lo/2,ln3_hi/2)]
    output = []
    for a,b in specifications:
        lo,hi = exp_bounds(a,b)
        x,y = normalized(lo),normalized(hi)
        assert x==y,(bits,x,y)
        low = (lo*scale).numerator//(lo*scale).denominator
        high = -((-hi*scale).numerator//(-hi*scale).denominator)
        output.append(dict(lower=str(F(low,scale)),upper=str(F(high,scale)),normalized=x))
    return output


def main():
    parser = argparse.ArgumentParser();parser.add_argument('--check',action='store_true');args=parser.parse_args()
    transitions = turning();debye = debeye()
    constants = [dict(working_bits=b,constants=airy_constants(b)) for b in (512,640)]
    assert [x['normalized'] for x in constants[0]['constants']] == [x['normalized'] for x in constants[1]['constants']]
    def emit(value):
        m,e,n = normalized(value)
        limbs = ','.join(f'0x{(m>>(64*k))&((1<<64)-1):016x}' for k in range(6))
        return f'High {{ negative:{str(n).lower()}, exponent:{e}, limbs:[{limbs}] }}'
    source = '// Generated by tools/math/bessel_order.py; original rational derivation, D147.\n'
    for name,entry in zip(('AI_ZERO','NEG_AI_PRIME_ZERO','SQRT_THREE'),constants[0]['constants']):
        lo = F(entry['lower']);source+=f'const {name}: High<6> = {emit(lo)};\n'
    for k,(p,q) in enumerate(transitions):
        for name,poly in (('P',p),('Q',q)):
            source+=f'const {name}{k}: &[(usize,High<6>)] = &[\n'
            source+=''.join(f'    ({degree},{emit(c)}),\n' for degree,c in sorted(poly.items(),reverse=True))
            source+='];\n'
    source+=f"type Series = &'static [(usize,High<6>)];\n"+f'const TURNING: [(Series,Series);{TERMS}] = [\n'+''.join(f'    (P{k},Q{k}),\n' for k in range(TERMS))+'];\n'
    for k,poly in enumerate(debye):
        source+=f'const U{k}: &[(usize,High<6>)] = &[\n'+''.join(f'    ({degree},{emit(c)}),\n' for degree,c in sorted(poly.items(),reverse=True))+'];\n'
    source+='const DEBYE: [&[(usize,High<6>)];40] = ['+','.join(f'U{k}' for k in range(40))+'];\n'
    cert=dict(turning_terms=TERMS,turning=[dict(p={str(d):str(c) for d,c in p.items()},q={str(d):str(c) for d,c in q.items()}) for p,q in transitions],debye=[{str(d):str(c) for d,c in poly.items()} for poly in debye],airy=constants)
    for name,value in [('crates/crt/src/math/bessel_order_constants.rs',source),('tools/math/bessel-order-certificate.json',json.dumps(cert,indent=2)+'\n')]:
        path=ROOT/name
        if args.check:assert path.read_text()==value,name+' stale'
        else:path.write_text(value)
        print(('checked ' if args.check else 'wrote ')+name)


if __name__=='__main__':main()
