#!/usr/bin/env python3
"""D131 exact Fraction model. Binary records carry inputs, results and effects.

python3 tools/math/complex_model.py --stream
No DUT, host libm, foreign tables or external packages. See README.md.
"""
import argparse,itertools,struct,sys
from fractions import Fraction
sys.dont_write_bytecode=True
from abi_headers import common_rows
MASK=(1<<64)-1
COUNT=100000

def draws(seed):
 while True:
  seed=(seed+0x9e3779b97f4a7c15)&MASK;x=seed
  x=((x^(x>>30))*0xbf58476d1ce4e5b9)&MASK;x=((x^(x>>27))*0x94d049bb133111eb)&MASK
  yield x^(x>>31)

def parameters(precision):
 frac,bias=(52,1023) if precision==64 else (23,127)
 return frac,bias,1<<(precision-1),(2*bias+1)<<frac,1<<(frac-1)

def decode(bits,p):
 frac,bias,sign,inf,quiet=p;magnitude=bits&(sign-1);field=magnitude>>frac;m=magnitude&((1<<frac)-1)
 if field:m|=1<<frac
 e=1-bias-frac if field==0 else field-bias-frac
 value=Fraction(m<<e) if e>=0 else Fraction(m,1<<-e)
 return -value if bits&sign else value

def rounded(value,negative_zero,p,mode):
 frac,bias,sign,inf,quiet=p
 negative=value<0 or (not value and negative_zero)
 if not value:return sign if negative else 0,0,0
 numerator=abs(value.numerator);denominator=value.denominator
 exponent=numerator.bit_length()-denominator.bit_length()
 if (Fraction(2)**exponent)>abs(value):exponent-=1
 def overflow():
  infinite=mode==0 or (mode==1 and negative) or (mode==2 and not negative)
  return ((inf if infinite else inf-1)|(sign if negative else 0)),40,3
 if exponent>bias:return overflow()
 unit=max(exponent,1-bias)-frac
 if unit>=0:denominator<<=unit
 else:numerator<<=-unit
 q,r=divmod(numerator,denominator)
 increment=(2*r>denominator or (2*r==denominator and q&1)) if mode==0 else (bool(r) and ((mode==1 and negative) or (mode==2 and not negative)))
 q+=int(increment)
 output_exponent=unit+frac
 if q>=2<<frac:q>>=1;output_exponent+=1
 if output_exponent>bias:return overflow()
 magnitude=q if q<1<<frac else ((output_exponent+bias)<<frac)|(q&((1<<frac)-1))
 flags=32 if r else 0;error=0
 if r and magnitude<1<<frac:flags|=16;error=4
 return magnitude|(sign if negative else 0),flags,error

def nan(args,p):
 frac,bias,sign,inf,quiet=p
 selected=next((x for x in args if x&(sign-1)>inf),None)
 if selected is None:return None
 return selected|quiet,1 if any((x&(sign-1)>inf) and not x&quiet for x in args) else 0,0

def product(a,b,p,mode):
 frac,bias,sign,inf,quiet=p
 ax,ay=a&(sign-1),b&(sign-1)
 bad=(ax==inf and not ay) or (ay==inf and not ax)
 propagated=nan([a,b],p)
 if propagated:
  bits,flags,error=propagated
  return bits,flags|int(bad),1 if bad else error
 if bad:return sign|inf|quiet,1,1
 negative=bool((a^b)&sign)
 if ax==inf or ay==inf:return inf|(sign if negative else 0),0,0
 return rounded(decode(a,p)*decode(b,p),negative,p,mode)

def dot(a,b,c,d,subtract,p,mode):
 frac,bias,sign,inf,quiet=p
 mag=lambda x:x&(sign-1)
 bad=any((mag(x)==inf and not mag(y)) or (mag(y)==inf and not mag(x)) for x,y in [(a,b),(c,d)])
 propagated=nan([a,b,c,d],p)
 if propagated:
  bits,flags,error=propagated
  return bits,flags|int(bad),1 if bad else error
 first_negative=bool((a^b)&sign);second_negative=bool((c^d)&sign)^subtract
 first_inf=mag(a)==inf or mag(b)==inf;second_inf=mag(c)==inf or mag(d)==inf
 if bad or (first_inf and second_inf and first_negative!=second_negative):return sign|inf|quiet,1,1
 if first_inf or second_inf:return inf|(sign if (first_negative if first_inf else second_negative) else 0),0,0
 first=decode(a,p)*decode(b,p);second=decode(c,p)*decode(d,p)
 if subtract:second=-second
 value=first+second
 zero_sign=first_negative if not first and not second and first_negative==second_negative else mode==1
 return rounded(value,zero_sign,p,mode)

def evaluate(op,args,p,mode):
 a,b,c,d=args
 if op==0:real=dot(a,a,b,b,False,p,mode);imag=(0,0,0)
 elif op==1:real=dot(a,c,b,d,True,p,mode);imag=dot(a,d,b,c,False,p,mode)
 else:real=product(a,c,p,mode);imag=product(b,c,p,mode)
 return real[0],imag[0],real[1]|imag[1],real[2] or imag[2]

def boundaries(op,precision):
 frac,bias,sign,inf,quiet=parameters(precision);one=bias<<frac;half=(bias-1)<<frac
 values=[b for p,b in common_rows() if p==precision]
 for x in values:
  if op==0:
   yield [x,0,0,0];yield [0,x,0,0];yield [x,x,0,0]
  elif op==1:
   yield [x,0,one,0];yield [0,x,0,one];yield [x,x,one,one|sign];yield [x,one,one,x];yield [x,0,half,0]
  else:
   yield [x,0,one,0];yield [0,x,one|sign,0];yield [one,one,x,0];yield [x,x,half,0]
 choices=[0,sign,inf,inf|sign,inf|quiet|123,inf|1,one,one|sign]
 arity=[2,4,3][op]
 for args in itertools.product(choices,repeat=arity):yield list(args)+[0]*(4-arity)
 if op==1:
  maximum=inf-1
  yield [maximum,maximum,maximum,maximum]
  yield [maximum,maximum,maximum,maximum|sign]
  yield [one,one,one,one]

def stream():
 output=sys.stdout.buffer;output.write(b'MWCX1\0\0\0')
 record=struct.Struct('<8B6QIB3x')
 for op in range(3):
  for variant,precision in enumerate([64,32,64]):
   p=parameters(precision);frac,bias,sign,inf,quiet=p
   for mode in range(4):
    raw=draws(0x4d38425f4d415448 if precision==64 else 0x4d38425f46333221);strat=draws(0x424f554e44415259)
    for sample_set in range(3):
     iterator=boundaries(op,precision) if sample_set==2 else range(COUNT)
     for index in iterator:
      if sample_set==2:args=index
      else:
       args=[0,0,0,0]
       for j in range([2,4,3][op]):
        value=next(raw if sample_set==0 else strat)
        if sample_set==0:args[j]=value&((1<<precision)-1)
        else:
         exponent=(index+((683 if precision==64 else 85)*j))%(2*bias+1)
         args[j]=(exponent<<frac)|(value&((1<<frac)-1))|(sign if value>>63 else 0)
      real,imag,flags,error=evaluate(op,args,p,mode)
      output.write(record.pack(op,precision,mode,variant,sample_set,0,0,0,*args,real,imag,flags,error))
 output.flush()

def main():
 parser=argparse.ArgumentParser();parser.add_argument('--stream',action='store_true');args=parser.parse_args()
 if not args.stream:parser.error('--stream is required')
 stream()
if __name__=='__main__':main()
