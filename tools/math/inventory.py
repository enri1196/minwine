#!/usr/bin/env python3
"""Emit all D122 DLL/name pairs and their current implementation status.

Read-only audit; never edits the generated API reference or status files.
python3 tools/math/inventory.py > target/m8b/task11/matrix.tsv
"""

import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def main():
    decisions = (ROOT / 'docs/decisions/README.md').read_text()
    matrix = decisions.split('| Family | UCRT binary64 / other |', 1)[1].split(
        "Microsoft's [math support]", 1)[0]
    status = {}
    for line in (ROOT / 'api/status.txt').read_text().splitlines():
        fields = line.split('#', 1)[0].split()
        if fields:
            status[tuple(fields[:2])] = fields[2]
    reference = {}
    for line in (ROOT / 'api/reference/exports-x64.tsv').read_text().splitlines():
        fields = line.split('\t')
        if len(fields) >= 3:
            reference[tuple(fields[:2])] = fields[2]
    exports = {}
    for dll in ('ucrtbase', 'ntdll', 'msvcrt'):
        exports[dll + '.dll'] = set()
        for line in (ROOT / f'guest-dlls/{dll}/exports.def').read_text().splitlines():
            fields = line.split(';', 1)[0].split()
            if fields:
                exports[dll + '.dll'].add(fields[0])
    rows = []
    for line in matrix.splitlines():
        if not line.startswith('| ') or '`' not in line:
            continue
        fields = [f.strip() for f in line.split('|')[1:-1]]
        assert len(fields) == 8, line
        family, *columns, contract = fields
        for index, column in enumerate(columns):
            dll = 'ucrtbase.dll' if index < 4 else ('ntdll.dll' if index == 4 else 'msvcrt.dll')
            for name in re.findall(r'`([^`]+)`', column):
                assert (dll, name) in reference, f"missing reference: {dll}!{name}"
                exported = name in exports[dll]
                state = status.get((dll, name), 'missing')
                assert exported == (state != 'missing'), f"export/status mismatch: {dll}!{name}"
                rows.append((dll, name, family, contract, reference[dll, name], state))
    assert len(rows) == len({row[:2] for row in rows}) == 427
    counts = Counter(row[0] for row in rows)
    assert counts == {'ucrtbase.dll': 403, 'ntdll.dll': 14, 'msvcrt.dll': 10}, counts
    print('dll\tname\tfamily\tcontract\tkind\tstatus')
    for row in rows:
        print('\t'.join(row))
    print(f"D122: {len(rows)} pairs; {dict(counts)}; statuses={dict(Counter(r[-1] for r in rows))}", file=sys.stderr)


if __name__ == '__main__':
    main()
