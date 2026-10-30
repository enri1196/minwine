#!/usr/bin/env python3
"""D136 directed MPFR intervals for retained first/worst native witnesses.

Diagnostic only: never edits a gate or treats a witness sample as whole coverage.
"""
import csv
import json
from pathlib import Path
import re
import subprocess
import sys


def main():
    if len(sys.argv) < 3:
        raise SystemExit('usage: certified-witnesses.py REFERENCE_EXECUTABLE REPORT.tsv ...')
    samples = []
    for name in sys.argv[2:]:
        text = Path(name).read_text()
        rows = csv.DictReader(text[text.index('function\t'):].splitlines(), delimiter='\t')
        for row in rows:
            precision = 64 if row['precision'] == 'Binary64' else 32
            mode = ['NearestEven', 'Down', 'Up', 'TowardZero'].index(row['mode'])
            worst = re.search(r'Some\(\(\[([0-9a-f]+), ([0-9a-f]+), ([0-9a-f]+)\].*?bits: ([0-9a-f]+).*?Observation \{ bits: ([0-9a-f]+)', row['witness'])
            first = re.search(r'args=\[([0-9a-f]+), ([0-9a-f]+), ([0-9a-f]+)\].*?bits: ([0-9]+).*?reference=Observation \{ bits: ([0-9]+)', row['first_failure'])
            for kind, match, radix in [('worst', worst, 16), ('first', first, 10)]:
                if match:
                    samples.append(dict(report=name, function=row['function'], precision=precision,
                                        mode=mode, kind=kind, x=int(match[1], 16), y=int(match[2], 16),
                                        dut=int(match[4], radix), glibc=int(match[5], radix)))
    commands = ''.join(f"{r['function']} {r['precision']} {r['mode']} {r['x']:x} {r['y']:x}\n" for r in samples)
    result = subprocess.run([str(Path(sys.argv[1]).resolve())], input=commands, text=True, capture_output=True)
    if result.returncode:
        raise SystemExit(result.stderr + f'\nreference exit {result.returncode}')
    lines = result.stdout.splitlines()
    assert len(lines) == len(samples)
    for sample, line in zip(samples, lines):
        fn, precision, mode, x, y, bits, working = line.split()
        assert (fn, int(precision), int(mode), int(x, 16), int(y, 16)) == tuple(sample[k] for k in ['function', 'precision', 'mode', 'x', 'y'])
        exact = int(bits, 16)
        sample.update(certified=exact, working_bits=int(working))
        infinity = 0x7ff0000000000000 if sample['precision'] == 64 else 0x7f800000
        sign = 1 << (sample['precision']-1)
        def distance(a, b):
            if (a & (sign-1)) >= infinity or (b & (sign-1)) >= infinity:
                return None
            ordered = lambda n: (~n & ((sign << 1)-1)) if n & sign else n | sign
            return abs(ordered(a)-ordered(b))
        sample['dut_ulp'] = distance(sample['dut'], exact)
        sample['glibc_ulp'] = distance(sample['glibc'], exact)
        for key in ['x', 'y', 'dut', 'glibc', 'certified']:
            sample[key] = f'{sample[key]:016x}'
    print(json.dumps(dict(purpose='retained witness diagnostics only; no acceptance exemption',
                         reference=result.stderr.strip(), samples=samples), indent=2))


if __name__ == '__main__':
    main()
