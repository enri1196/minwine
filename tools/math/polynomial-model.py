#!/usr/bin/env python3
"""D157 independent exact Fraction sum-of-powers reference, no DUT arithmetic."""
import sys
from fractions import Fraction
sys.dont_write_bytecode = True
from complex_model import parameters, decode, rounded, nan


def evaluate(precision, mode, ftz, daz, x, coefficients):
    p = parameters(precision)
    fraction,bias,sign,infinity,quiet = p
    degree = len(coefficients)-1
    original = ([x] if degree else [])+coefficients
    propagated = nan(original,p)
    if propagated:
        return propagated
    def input_value(bits):
        magnitude=bits&(sign-1)
        return bits&sign if daz and 0<magnitude<1<<fraction else bits
    x=input_value(x)
    coefficients=[input_value(c) for c in coefficients]
    def finish(out):
        bits,flags,error=out
        if ftz and 0<(bits&(sign-1))<1<<fraction:
            return bits&sign,flags|48,4
        return out
    if not degree:
        return finish((coefficients[0],0,0))
    if x&(sign-1)==infinity:
        leading=next(((i,c) for i,c in reversed(list(enumerate(coefficients))) if i and c&(sign-1)),None)
        if leading:
            i,c=leading
            return infinity|(sign if bool(c&sign)^(bool(x&sign) and i%2!=0) else 0),0,0
        return finish((coefficients[0],0,0))
    infinite=[]
    for i,c in enumerate(coefficients):
        if c&(sign-1)==infinity:
            if i and not x&(sign-1):
                return sign|infinity|quiet,1,1
            infinite.append(bool(c&sign)^(bool(x&sign) and i%2!=0))
    if infinite:
        if any(s!=infinite[0] for s in infinite):
            return sign|infinity|quiet,1,1
        return infinity|(sign if infinite[0] else 0),0,0
    value=decode(x,p)
    # Independent rational exponentiation and addition; no binary word windows,
    # separate signed accumulators, truncated Horner sequence or DUT packing.
    terms=[decode(c,p)*value**i for i,c in enumerate(coefficients)]
    result=sum(terms,Fraction(0))
    if any(terms):
        negative_zero=mode==1
    else:
        signs=[bool(c&sign)^(bool(x&sign) and i%2!=0) for i,c in enumerate(coefficients)]
        negative_zero=all(signs) or (any(signs) and mode==1)
    return finish(rounded(result,negative_zero,p,mode))


def main():
    count=failures=finite=special=0
    for line in sys.stdin:
        fields=line.split()
        precision,mode,ftz,daz,degree=map(int,fields[:5])
        x=int(fields[5],16)
        coefficients=[int(s,16) for s in fields[6:7+degree]]
        assert len(coefficients)==degree+1
        actual=(int(fields[7+degree],16),int(fields[8+degree],16),int(fields[9+degree]))
        expected=evaluate(precision,mode,ftz,daz,x,coefficients)
        if actual!=expected:
            failures+=1
            if failures<=8:print('FAILED',line.rstrip(),'expected',expected,flush=True)
        p=parameters(precision)
        finite+=int(0<(expected[0]&(p[2]-1))<p[3])
        special+=int((expected[0]&(p[2]-1))>=p[3])
        count+=1
    print(f'SUMMARY count={count} finite={finite} special={special} exact_failures={failures}',flush=True)
    return int(failures!=0)


if __name__=='__main__':sys.exit(main())
