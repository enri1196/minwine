import struct, sys
d = open(sys.argv[1], 'rb').read()
pe = struct.unpack_from('<I', d, 0x3c)[0]
nsec = struct.unpack_from('<H', d, pe+6)[0]; optsz = struct.unpack_from('<H', d, pe+20)[0]
opt = pe+24
rva_res, sz_res = struct.unpack_from('<II', d, opt+112+2*8)
secs = []
for i in range(nsec):
    s = pe+24+optsz+40*i
    vs, va, rs, rp = struct.unpack_from('<IIII', d, s+8)
    secs.append((va, max(vs, rs), rp))
def off(rva):
    for va, sz, rp in secs:
        if va <= rva < va+sz: return rva - va + rp
base = off(rva_res)
def dirents(o):
    nn, ni = struct.unpack_from('<HH', d, base+o+12)
    for i in range(nn+ni):
        name, ptr = struct.unpack_from('<II', d, base+o+16+8*i)
        yield name, ptr
def ustr(o):
    s = []
    while True:
        c = struct.unpack_from('<H', d, o)[0]; o += 2
        if c == 0: break
        s.append(chr(c))
    return ''.join(s), o
def sz_or_ord(o):
    c = struct.unpack_from('<H', d, o)[0]
    if c == 0xFFFF: return ('#%d' % struct.unpack_from('<H', d, o+2)[0]), o+4
    if c == 0: return '', o+2
    return ustr(o)
classes = {}
for t, p in dirents(0):
    if t != 5: continue
    for name, p2 in dirents(p & 0x7fffffff):
        for lang, p3 in dirents(p2 & 0x7fffffff):
            drva, dsz = struct.unpack_from('<II', d, base + p3)
            o = off(drva)
            ver, sig = struct.unpack_from('<HH', d, o)
            if sig != 0xFFFF: continue
            o0 = o
            n = struct.unpack_from('<H', d, o+16)[0]
            style = struct.unpack_from('<I', d, o+12)[0]
            o += 26
            menu, o = sz_or_ord(o); cls, o = sz_or_ord(o); title, o = ustr(o)
            if style & 0x40 or style & 0x48:
                o += 6; face, o = ustr(o)
            for i in range(n):
                o = (o + 3) & ~3
                o += 24
                wc, o = sz_or_ord(o)
                txt, o = sz_or_ord(o)
                extra = struct.unpack_from('<H', d, o)[0]; o += 2 + extra
                classes.setdefault(wc, set()).add(name)
for k, v in sorted(classes.items()): print(k, sorted(v)[:12])
