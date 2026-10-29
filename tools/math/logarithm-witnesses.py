#!/usr/bin/env python3
"""Independent 180-/220-digit Decimal check; no DUT/native log call.

For the failing inputs, list nearest encodings and signed residuals in ULP.
The report investigates reference accuracy; it NEVER exempts the D122 gate.
"""
import decimal
import json
import struct


def number(bits):
    return decimal.Decimal(struct.unpack('<d',bits.to_bytes(8,'little'))[0])


def main():
    rows = []
    for function,bits,dut,reference in [
        ('log10',0x3feffffffffffff8,0xbcbbcb7b1526e512,0xbcbbcb7b1526e514),
        ('log1p',0x3fdffffffffffff1,0x3fd9f323ecbf9841,0x3fd9f323ecbf9843),
    ]:
        results=[]
        for precision in [180,220]:
            with decimal.localcontext() as context:
                context.prec=precision
                x=number(bits)
                exact=x.log10() if function=='log10' else (1+x).ln()
                ulp=abs(number(dut+1)-number(dut))
                results.append(dict(precision=precision,high_precision=str(exact),
                    dut_residual_ulp=str((number(dut)-exact)/ulp),
                    reference_residual_ulp=str((number(reference)-exact)/ulp)))
        rows.append(dict(function=function,input=f'{bits:016x}',dut=f'{dut:016x}',reference=f'{reference:016x}',
                         note='diagnostic only; mandatory 1-ULP glibc gate still fails',calculations=results))
    print(json.dumps(rows,indent=2))


if __name__=='__main__':main()
