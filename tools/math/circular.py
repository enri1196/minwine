#!/usr/bin/env python3
"""D129 continued-fraction certificate for relative circular reduction."""
import argparse,json,sys
from fractions import Fraction
from pathlib import Path
sys.dont_write_bytecode=True
from generate import pi_interval
ROOT=Path(__file__).resolve().parents[2]

def certificate(bits):
    lo,hi,terms=pi_interval(bits)
    low,high=Fraction(lo,1<<bits),Fraction(hi,1<<bits)
    a,b=low,high
    p0,p1,q0,q1=0,1,1,0
    quotients=[]
    bound=1<<1026
    while True:
        digit=a.__floor__()
        assert digit==b.__floor__(),'continued fraction not certified'
        quotients.append(digit)
        p,q=digit*p1+p0,digit*q1+q0
        if q>bound:break
        p0,p1,q0,q1=p1,p,q1,q
        a,b=1/(b-digit),1/(a-digit)
    error_a=q1*low-p1;error_b=q1*high-p1
    assert error_a*error_b>0
    next_a=q*low-p;next_b=q*high-p
    assert next_a*next_b>0 and error_a*next_a<0
    determinant=p1*q-p*q1
    assert abs(determinant)==1
    lower=min(abs(error_a),abs(error_b))
    exponent=lower.numerator.bit_length()-lower.denominator.bit_length()
    if Fraction(2)**exponent>lower:exponent-=1
    assert Fraction(2)**exponent<=lower
    # See README: convert |q*pi-p| to residual in quarter-turn units,
    # including negative source exponent down to -54, quadrant half-ties.
    residual_exponent=exponent-59
    assert residual_exponent > -1120, 'insufficient relative reduction guard'
    return dict(working_bits=bits,pi_lower=hex(lo),pi_upper=hex(hi),atan_terms=terms,
                denominator_limit=hex(bound),continued_fraction=quotients,
                last_p=hex(p1),last_q=hex(q1),next_p=hex(p),next_q=hex(q),
                determinant=determinant,last_error_negative=error_b<0,next_error_negative=next_b<0,
                linear_form_error_lower_numerator=hex(lower.numerator),
                linear_form_error_lower_denominator=hex(lower.denominator),
                linear_form_power_lower=exponent,quarter_turn_power_lower=residual_exponent,
                reciprocal_absolute_error_power_upper=-1280,
                relative_error_power_upper=-1280-residual_exponent)

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--check',action='store_true');args=parser.parse_args()
    a=certificate(3072);b=certificate(3328)
    assert a['continued_fraction']==b['continued_fraction']
    assert a['quarter_turn_power_lower']==b['quarter_turn_power_lower']
    text=json.dumps([a,b],indent=2)+'\n'
    path=ROOT/'tools/math/circular-certificate.json'
    if args.check:assert path.read_text()==text
    else:path.write_text(text)
    print('certified',a['quarter_turn_power_lower'],'quarter-turn lower bound;',a['relative_error_power_upper'],'relative reciprocal error upper; continued fraction terms',len(a['continued_fraction']))
if __name__=='__main__':main()
