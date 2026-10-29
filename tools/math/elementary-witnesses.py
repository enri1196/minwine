#!/usr/bin/env python3
"""Independent high-precision investigation; never a replacement accuracy gate."""
import decimal,json,struct

def number(bits):return decimal.Decimal(struct.unpack('<d',bits.to_bytes(8,'little'))[0])

def main():
 rows=[]
 for bits,dut,reference in [(0x3ff0000000000000,0x3ff0000000000000,0x3ff0000000000002),(0x400bb9d3beb8c86e,0x3ff83692de79078a,0x3ff83692de79078d),(0xc06a40c14bca2a8a,0xc017c6cdd538124c,0xc017c6cdd5381251)]:
  results=[]
  for precision in [180,220]:
   with decimal.localcontext() as context:
    context.prec=precision;x=number(bits)
    exact=(abs(x).ln()/3).exp()
    if x<0:exact=-exact
    ulp=abs(number(dut+1)-number(dut))
    results.append(dict(precision=precision,value=str(exact),dut_residual_ulp=str((number(dut)-exact)/ulp),reference_residual_ulp=str((number(reference)-exact)/ulp)))
  rows.append(dict(function='cbrt',input=f'{bits:016x}',dut=f'{dut:016x}',reference=f'{reference:016x}',note='diagnostic only; required 1-ULP gate remains failed',calculations=results))
 print(json.dumps(rows,indent=2))
if __name__=='__main__':main()
