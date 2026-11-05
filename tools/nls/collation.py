#!/usr/bin/env python3
"""D185: derive CompareStringW's collation table from the Unicode Collation
Algorithm's Default Unicode Collation Element Table (DUCET) 16.0.0, with the
implicit-weight classes of UTS #10 section 10.1 from the Unicode 16.0.0 UCD.
Usage (repository root):
  python3 -I tools/nls/collation.py allkeys.txt UnicodeData.txt PropList.txt Blocks.txt
No fetching; no third-party Python modules. See README.md for provenance.
Writes crates/crt/src/collation_data.rs.
"""
import hashlib
import re
import sys
from pathlib import Path

PINNED = {
    'allkeys.txt': '7b47769f4a95615ada83b6812dea1d2a76d74580b1e4d7af48d383eb902017f0',
    'UnicodeData.txt': 'ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f',
    'PropList.txt': '53d614508e2a0b2305a8aa21cd60d993de9326cdf65993660dfcce4503548583',
    'Blocks.txt': 'f3907b395d410f1b97342292ca6bc83dd12eb4b205f2a0c48efdef99e517d7b0',
}
if len(sys.argv) != 5:
    raise SystemExit(__doc__)
texts = {}
for name, path in zip(PINNED, sys.argv[1:]):
    raw = Path(path).read_bytes()
    if hashlib.sha256(raw).hexdigest() != PINNED[name]:
        raise SystemExit(f'{name} SHA-256 mismatch ({path})')
    texts[name] = raw.decode('utf-8')

def ranges_of(field):
    a, _, b = field.strip().partition('..')
    lo = int(a, 16)
    return lo, int(b, 16) if b else lo

# UnicodeData: general categories, First/Last ranges expanded.
category = {}
width = []
first = None
for line in texts['UnicodeData.txt'].splitlines():
    cols = line.split(';')
    c = int(cols[0], 16)
    tag, _, rest = cols[5].partition(' ')
    if tag in ('<wide>', '<narrow>') and len(rest.split()) == 1:
        # NORM_IGNOREWIDTH: the half-width or full-width form's counterpart.
        width.append((c, int(rest, 16)))
    if cols[1].endswith(', First>'):
        first = c
    elif cols[1].endswith(', Last>'):
        for at in range(first, c + 1):
            category[at] = cols[2]
        first = None
    else:
        category[c] = cols[2]

unified = set()
for line in texts['PropList.txt'].splitlines():
    line = line.split('#')[0]
    if ';' in line and line.split(';')[1].strip() == 'Unified_Ideograph':
        lo, hi = ranges_of(line.split(';')[0])
        unified.update(range(lo, hi + 1))

core_blocks = set()
for line in texts['Blocks.txt'].splitlines():
    line = line.split('#')[0]
    if ';' in line and line.split(';')[1].strip() in ('CJK Unified Ideographs', 'CJK Compatibility Ideographs'):
        lo, hi = ranges_of(line.split(';')[0])
        core_blocks.update(range(lo, hi + 1))
assert len(core_blocks) == 0x5200 + 0x200, 'unexpected CJK block bounds'

# allkeys: single code points, contractions, @implicitweights.
ELEMENT = re.compile(r'\[([.*])([0-9A-F]{4})\.([0-9A-F]{4})\.([0-9A-F]{4})\]')
singles = {}
contractions = {}
implicit_lines = []
for line in texts['allkeys.txt'].splitlines():
    if line.startswith('@implicitweights'):
        body = line.split('#')[0][len('@implicitweights'):]
        rng, base = body.split(';')
        lo, hi = ranges_of(rng)
        implicit_lines.append((lo, hi, int(base, 16)))
        continue
    line = line.split('#')[0].strip()
    if not line or line.startswith('@'):
        continue
    keys, weights = line.split(';')
    cps = tuple(int(k, 16) for k in keys.split())
    elements = [(v == '*', int(p, 16), int(s, 16), int(t, 16)) for v, p, s, t in ELEMENT.findall(weights)]
    assert elements and ELEMENT.sub('', weights).strip() == '', line
    target = singles if len(cps) == 1 else contractions
    assert cps not in target
    target[cps[0] if len(cps) == 1 else cps] = elements
assert max(len(k) for k in contractions) <= 3

def pack(e):
    _, p, s, t = e
    assert p <= 0xFFFF and s < 0x200 and t < 0x20
    return (p << 16) | (s << 5) | t

def is_symbol(cp, elements):
    # Learn's NORM_IGNORESYMBOLS ("symbols and punctuation"): UCD general
    # category P* or S*, or a DUCET variable element (white space etc.).
    return category.get(cp, 'Cn')[0] in 'PS' or any(e[0] for e in elements)

flat = []
offsets = {}
def place(elements):
    key = tuple(pack(e) for e in elements)
    if key not in offsets:
        offsets[key] = len(flat)
        flat.extend(key)
    assert len(key) < 32 and offsets[key] < (1 << 25)
    return (offsets[key] << 7) | len(key)

starters = {k[0] for k in contractions}
assert starters <= set(singles), 'a contraction without its first character'
single_rows = []
for cp in sorted(singles):
    v = place(singles[cp]) | (0x40 if is_symbol(cp, singles[cp]) else 0) | (0x20 if cp in starters else 0)
    single_rows.append((cp, v))
contraction_rows = []
for seq in sorted(contractions, key=lambda s: s + (0,) * (3 - len(s))):
    assert 0 not in seq
    padded = seq + (0,) * (3 - len(seq))
    v = place(contractions[seq]) | (0x40 if is_symbol(seq[0], contractions[seq]) else 0)
    contraction_rows.append((padded, v))

# Digits for SORT_DIGITSASNUMBERS: U+0030..0039 have consecutive primaries.
digit = [singles[0x30 + d] for d in range(10)]
assert all(len(e) == 1 for e in digit)
zero = digit[0][0][1]
assert [e[0][1] for e in digit] == list(range(zero, zero + 10))

# Hangul syllables are decomposed at run time (canonical decomposition).
for cp in range(0xAC00, 0xD7A4):
    assert cp not in singles and category.get(cp) == 'Lo'

# UTS #10 section 10.1 classes of the assigned code points DUCET does not list:
# (base, start): start 0 means AAAA = base + (CP >> 15), BBBB = (CP & 7FFF) | 8000;
# otherwise AAAA = base, BBBB = (CP - start) | 8000. Unassigned code points,
# noncharacters and surrogates get no weight (Learn: unassigned code points
# "do not receive any weight in sorting"), so they are not listed.
explicit = {}
for lo, hi, base in implicit_lines:
    start = min(l for l, _, b in implicit_lines if b == base)
    for cp in range(lo, hi + 1):
        explicit[cp] = (base, start)

def implicit(cp):
    if cp in singles or 0xAC00 <= cp <= 0xD7A3:
        return None
    if cp in explicit and category.get(cp, 'Cn') != 'Cn':
        return explicit[cp]
    if cp in unified:
        return (0xFB40 if cp in core_blocks else 0xFB80, 0)
    gc = category.get(cp, 'Cn')
    if gc in ('Cn', 'Cs'):
        return None
    return (0xFBC0, 0)

implicit_rows = []
for cp in range(0x110000):
    k = implicit(cp)
    if k is None:
        continue
    if implicit_rows and implicit_rows[-1][1] == cp - 1 and implicit_rows[-1][2:] == k:
        implicit_rows[-1] = (implicit_rows[-1][0], cp) + k
    else:
        implicit_rows.append((cp, cp) + k)

out = [
    '// Generated by tools/nls/collation.py from the Unicode Collation Algorithm\'s',
    '// DUCET 16.0.0 (allkeys.txt) and the Unicode 16.0.0 UCD; D185. Do not edit.',
    '// Unicode data: Unicode License v3, tools/nls/LICENSE-UNICODE.txt.',
    '',
    '/// Collation elements: primary << 16 | secondary << 5 | tertiary.',
    '#[rustfmt::skip]',
    'pub const ELEMENTS: &[u32] = &[',
]
for i in range(0, len(flat), 8):
    out.append('    ' + ' '.join(f'0x{e:08X},' for e in flat[i:i + 8]))
out += [
    '];',
    '',
    '/// (code point, ELEMENTS start << 7 | symbol 0x40 | contraction starter 0x20 | count).',
    '#[rustfmt::skip]',
    'pub const SINGLE: &[(u32, u32)] = &[',
]
for i in range(0, len(single_rows), 4):
    out.append('    ' + ' '.join(f'(0x{c:05X}, 0x{v:08X}),' for c, v in single_rows[i:i + 4]))
out += [
    '];',
    '',
    '/// (code points, 0-padded; ELEMENTS start << 7 | symbol 0x40 | count).',
    '#[rustfmt::skip]',
    'pub const CONTRACTIONS: &[([u32; 3], u32)] = &[',
]
for seq, v in contraction_rows:
    out.append(f'    ([0x{seq[0]:05X}, 0x{seq[1]:05X}, 0x{seq[2]:05X}], 0x{v:08X}),')
out += [
    '];',
    '',
    '/// Implicit weights (UTS #10 section 10.1.3): (first, last, base, start);',
    '/// start 0 means base + (CP >> 15) and (CP & 0x7FFF) | 0x8000.',
    '#[rustfmt::skip]',
    'pub const IMPLICIT: &[(u32, u32, u16, u32)] = &[',
]
for lo, hi, base, start in implicit_rows:
    out.append(f'    (0x{lo:05X}, 0x{hi:05X}, 0x{base:04X}, 0x{start:05X}),')
out += [
    '];',
    '',
    '/// The primary weight of U+0030 DIGIT ZERO; U+0031..0039 follow it.',
    f'pub const DIGIT_ZERO: u16 = 0x{zero:04X};',
    '',
    '/// (code point, its <wide> or <narrow> compatibility decomposition).',
    '#[rustfmt::skip]',
    'pub const WIDTH: &[(u32, u32)] = &[',
]
width.sort()
for i in range(0, len(width), 4):
    out.append('    ' + ' '.join(f'(0x{c:05X}, 0x{t:05X}),' for c, t in width[i:i + 4]))
out += [
    '];',
    '',
]
Path('crates/crt/src/collation_data.rs').write_text('\n'.join(out))
print(f'{len(single_rows)} single code points, {len(contraction_rows)} contractions, '
      f'{len(flat)} elements, {len(implicit_rows)} implicit ranges, digit zero {zero:04X}')
