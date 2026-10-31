#!/usr/bin/env python3
"""D148 original directed rational-series constants; Python integers only."""
from pathlib import Path
import argparse
import json
import subprocess
import sys

BITS = 2688
S = 1 << BITS

def ceildiv(a, b):
    return -(-a // b)

def log_ratio(p, q):
    # log(p/q)=2 sum t^(2k+1)/(2k+1), t=(p-q)/(p+q).
    assert p >= q > 0
    n, d = p - q, p + q
    if n == 0:
        return (0, 0)
    lo, hi = n*S//d, ceildiv(n*S, d)
    tlo, thi = lo, hi
    alo = ahi = 0
    k = 0
    while True:
        alo += lo // (2*k+1)
        ahi += ceildiv(hi, 2*k+1)
        k += 1
        lo = lo*n*n//(d*d)
        hi = ceildiv(hi*n*n, d*d)
        # Bound all omitted terms by the first numerator/geometric tail.
        tail = ceildiv(hi*d*d, (2*k+1)*(d*d-n*n))
        if tail < 8:
            return (2*alo, 2*(ahi+tail))

def atan_inverse(d):
    lo, hi = S//d, ceildiv(S, d)
    alo = ahi = 0
    k = 0
    while True:
        a, b = lo//(2*k+1), ceildiv(hi, 2*k+1)
        if k % 2:
            alo -= b
            ahi -= a
        else:
            alo += a
            ahi += b
        k += 1
        lo //= d*d
        hi = ceildiv(hi, d*d)
        tail = ceildiv(hi, 2*k+1)
        if tail < 8:
            return (alo-tail, ahi+tail)

def plus(a, b):
    return (a[0]+b[0], a[1]+b[1])

def times(a, n):
    return (a[0]*n, a[1]*n)

def normalized(name, interval):
    lo, hi = interval
    if lo == 0:
        return 0, [0]*40
    exponent = lo.bit_length()-1-BITS
    shift = BITS+exponent-2559
    a, b = lo >> shift, hi >> shift
    assert a == b, (name, b-a)
    return exponent, [(a >> (64*i)) & ((1<<64)-1) for i in range(40)]

def rustfmt(root, source):
    # The committed module is the rustfmt form of the generated text (repository rustfmt.toml).
    result = subprocess.run(["rustfmt", "--config-path", str(root/"rustfmt.toml")], input=source,
                            capture_output=True, text=True, cwd=root)
    if result.returncode != 0:
        sys.exit(f"rustfmt failed: {result.stderr}")
    return result.stdout

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    ln2 = log_ratio(2, 1)
    ln10 = plus(log_ratio(5, 4), times(ln2, 3))
    a, b = atan_inverse(5), atan_inverse(239)
    pi = (16*a[0]-4*b[1], 16*a[1]-4*b[0])
    constants = {"LN2": ln2, "LN10": ln10, "PI": pi}
    constants.update({f"LOG_{i}": log_ratio(128+i, 128) for i in range(128)})
    root = Path(__file__).resolve().parents[2]
    output = ["//! D148 independently generated rational interval constants.",
              "//! Regenerate: python3 tools/math/analytic_constants.py",
              "use super::high_precision::High;", ""]
    for name, interval in constants.items():
        exponent, limbs = normalized(name, interval)
        output.append(f"const {name}: (i32, [u64; 40]) = ({exponent}, [")
        output.extend("    " + ", ".join(f"0x{x:016x}" for x in limbs[i:i+4]) + "," for i in range(0,40,4))
        output.append("]);\n")
    output.extend(["pub(super) fn constant<const N: usize>(which: usize) -> High<N> {",
                   "    let (exponent, source) = match which { 0 => LN2, 1 => LN10, _ => PI };",
                   "    High { negative: false, exponent, limbs: core::array::from_fn(|i| source[40-N+i]) }", "}",
                   "pub(super) fn logarithm<const N: usize>(index: usize) -> High<N> {",
                   "    let (exponent, source) = [" + ",".join(f"LOG_{i}" for i in range(128)) + "][index];",
                   "    High { negative: false, exponent, limbs: core::array::from_fn(|i| source[40-N+i]) }", "}"])
    source = rustfmt(root, "\n".join(output)+"\n")
    certificate = {"precision_bits": BITS, "output_significand_bits": 2560,
                   "method": "directed integer atanh series and Machin alternating atan series",
                   "all_normalized_endpoints_identical": True,
                   "constant_count": len(constants),
                   "maximum_interval_width_in_internal_units": max(b-a for a,b in constants.values())}
    outputs = {"crates/crt/src/math/analytic_constants.rs": source,
               "tools/math/analytic-certificate.json": json.dumps(certificate, indent=2)+"\n"}
    stale = []
    for path, content in outputs.items():
        target = root/path
        if args.check:
            if not target.exists() or target.read_text() != content:
                stale.append(path)
                continue
        else:
            target.write_text(content)
        print(f"{'checked' if args.check else 'wrote'} {path}")
    if stale:
        sys.exit("stale: " + ", ".join(stale))

if __name__ == "__main__":
    main()
