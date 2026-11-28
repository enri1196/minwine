#!/usr/bin/env python3
"""Build the PNG icon fixtures of D441 with the standard library only.

Every image is drawn here from arithmetic patterns, so the fixtures carry
no third party's artwork. zlib (Python's own) compresses the image data;
the PNG encoder, its five filters and Adam7 interlacing are written out
below. The output is the same each run with the same zlib.

Two sets:

- crates/nt-layer/src/cursors/png/fixtures/: host unit tests of
  nt_layer::cursors::png. NAME.png is a PNG file and NAME.bgra the pixels
  the decoder must give for it (top-down B, G, R, A bytes, straight alpha),
  computed here from the pattern, not by decoding. A bad_*.png has no
  .bgra: it must fail. Covered: every colour type and bit depth, tRNS,
  the filters, Adam7, split IDAT, ancillary chunks (gAMA, sRGB, an iCCP
  that would inflate to 32 MiB, tEXt, zTXt, a private chunk) and an APNG,
  and failures (truncated, a bad CRC, a declared size over 256 or zero,
  no IEND, an unknown critical chunk, a palette image without PLTE, a
  tRNS longer than its palette, an IDAT that inflates past its size, an
  IHDR depth the colour type does not allow).
- tests/guest-progs/png_icons/ and tests/guest-progs/png_icons.rc: the
  resources of tests/guest-progs/png_icons.c (case png_icons): RT_ICON
  images as DIBs and PNGs, RT_GROUP_ICON directories written here (so a
  directory entry can disagree with its PNG), a PNG cursor and a
  Common-Controls 6 manifest.

Usage: python3 tools/icons/make_png_icons.py (from anywhere; paths are
relative to the repository).
"""

import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HOST = ROOT / "crates/nt-layer/src/cursors/png/fixtures"
GUEST = ROOT / "tests/guest-progs/png_icons"
RC = ROOT / "tests/guest-progs/png_icons.rc"

SIGNATURE = b"\x89PNG\r\n\x1a\n"
CHANNELS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


def pack_row(samples, depth):
    """One scanline's samples (a flat list) as bytes."""
    if depth == 16:
        return b"".join(struct.pack(">H", v) for v in samples)
    if depth == 8:
        return bytes(samples)
    out, acc, n = bytearray(), 0, 0
    for v in samples:
        acc = (acc << depth) | v
        n += depth
        if n == 8:
            out.append(acc)
            acc, n = 0, 0
    if n:
        out.append(acc << (8 - n))
    return bytes(out)


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def filter_rows(rows, bpp):
    """Filter each row, the filter type cycling 0..4 down the rows."""
    out, prev = bytearray(), bytes(len(rows[0])) if rows else b""
    for i, row in enumerate(rows):
        f = i % 5
        line = bytearray([f])
        for x, v in enumerate(row):
            a = row[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            pred = [0, a, b, (a + b) // 2, paeth(a, b, c)][f]
            line.append((v - pred) & 0xFF)
        out += line
        prev = row
    return bytes(out)


ADAM7 = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]


def image_data(w, h, colour, depth, pixel, interlace):
    ch = CHANNELS[colour]
    bpp = max(1, ch * depth // 8)
    passes = ADAM7 if interlace else [(0, 0, 1, 1)]
    raw = b""
    for x0, y0, dx, dy in passes:
        xs = range(x0, w, dx)
        ys = range(y0, h, dy)
        if not xs or not ys:
            continue
        rows = [pack_row([s for x in xs for s in pixel(x, y)], depth) for y in ys]
        raw += filter_rows(rows, bpp)
    return raw


def png(w, h, colour, depth, pixel, plte=None, trns=None, interlace=0, before=(), after_idat=(), split=1,
        idat=None):
    ihdr = struct.pack(">IIBBBBB", w, h, depth, colour, 0, 0, interlace)
    out = SIGNATURE + chunk(b"IHDR", ihdr)
    for c in before:
        out += c
    if plte is not None:
        out += chunk(b"PLTE", b"".join(bytes(e) for e in plte))
    if trns is not None:
        out += chunk(b"tRNS", trns)
    z = idat if idat is not None else zlib.compress(image_data(w, h, colour, depth, pixel, interlace), 9)
    step = -(-len(z) // split)
    for i in range(0, len(z), step):
        out += chunk(b"IDAT", z[i:i + step])
    for c in after_idat:
        out += c
    return out + chunk(b"IEND", b"")


def to8(v, depth):
    if depth == 16:
        return v >> 8
    return v * 255 // ((1 << depth) - 1)


def expected(w, h, colour, depth, pixel, plte=None, trns_key=None, palette_alpha=()):
    out = bytearray()
    for y in range(h):
        for x in range(w):
            s = pixel(x, y)
            if colour == 3:
                r, g, b = plte[s[0]]
                a = palette_alpha[s[0]] if s[0] < len(palette_alpha) else 255
            elif colour in (0, 4):
                r = g = b = to8(s[0], depth)
                if colour == 4:
                    a = to8(s[1], depth)
                else:
                    a = 0 if trns_key is not None and s[0] == trns_key[0] else 255
            else:
                r, g, b = (to8(v, depth) for v in s[:3])
                if colour == 6:
                    a = to8(s[3], depth)
                else:
                    a = 0 if trns_key is not None and tuple(s[:3]) == tuple(trns_key) else 255
            out += bytes([b, g, r, a])
    return bytes(out)


# ------------------------------------------------------------ host fixtures

def grey(depth):
    m = (1 << depth) - 1
    return lambda x, y: ((x * 3 + y * 5) * (1 if depth < 16 else 4099) % (m + 1),)


def grey_alpha(depth):
    m = 1 << depth
    k = 1 if depth == 8 else 257
    return lambda x, y: ((x * 17 + y) * k % m, (y * 23 + x * 7) * k % m)


def rgb(depth):
    m = 1 << depth
    k = 1 if depth == 8 else 263
    return lambda x, y: ((x * 37 + y * 11) * k % m, (x * 5 + y * 29) * k % m, (x * y * 3) * k % m)


def rgba(depth):
    base = rgb(depth)
    m = 1 << depth
    k = 1 if depth == 8 else 257
    return lambda x, y: base(x, y) + ((0 if x < 3 else (x * 31 + y * 13) * k % m),)


def keyed(pattern, at):
    """A pattern whose pixels on every third diagonal equal the pixel `at`."""
    key = pattern(*at)
    return (lambda x, y: key if (x + y) % 3 == 0 else pattern(x, y)), key


def palette(n):
    return [((i * 41) % 256, (i * 97 + 13) % 256, (255 - i * 7) % 256) for i in range(n)]


def host_fixtures():
    files = {}

    def good(name, w, h, colour, depth, pixel, **kw):
        key = kw.pop("key", None)
        palette_alpha = kw.pop("palette_alpha", ())
        files[name + ".png"] = png(w, h, colour, depth, pixel, **kw)
        files[name + ".bgra"] = expected(w, h, colour, depth, pixel, kw.get("plte"), key, palette_alpha)

    for d in (1, 2, 4, 8, 16):
        good(f"grey{d}", 13, 7, 0, d, grey(d))
    for d in (2, 8, 16):
        pat, key = keyed(grey(d), (1, 1))
        good(f"grey{d}_trns", 9, 6, 0, d, pat, trns=struct.pack(">H", key[0]), key=key)
    for d in (8, 16):
        good(f"grey_alpha{d}", 10, 5, 4, d, grey_alpha(d))
        good(f"rgb{d}", 11, 6, 2, d, rgb(d))
        pat, key = keyed(rgb(d), (2, 1))
        good(f"rgb{d}_trns", 7, 7, 2, d, pat, trns=struct.pack(">HHH", *key), key=key)
        good(f"rgba{d}", 12, 9, 6, d, rgba(d))
    for d in (1, 2, 4, 8):
        n = 1 << d
        pl = palette(min(n, 200))
        good(f"palette{d}", 15, 5, 3, d, lambda x, y, n=len(pl): ((x * 7 + y * 3) % n,), plte=pl)
    pl = palette(20)
    alphas = [0, 64, 128, 255, 10]
    good("palette8_trns", 8, 8, 3, 8, lambda x, y: ((x + y * 8) % 20,), plte=pl, trns=bytes(alphas),
         palette_alpha=alphas)
    good("rgba8_adam7", 11, 9, 6, 8, rgba(8), interlace=1)
    good("grey1_adam7", 13, 11, 0, 1, grey(1), interlace=1)
    good("palette4_adam7", 9, 10, 3, 4, lambda x, y: ((x * 5 + y) % 16,), plte=palette(16), interlace=1)
    good("rgb8_split_idat", 16, 16, 2, 8, rgb(8), split=4)
    good("rgb8_with_suggested_palette", 6, 4, 2, 8, rgb(8), plte=palette(4))
    good("one_pixel", 1, 1, 6, 8, lambda x, y: (1, 2, 3, 4))
    good("max_width", 256, 2, 6, 8, lambda x, y: (x, y, x ^ y, 255 if x != y else 0))
    good("max_height", 2, 256, 0, 8, lambda x, y: ((x * 101 + y) & 0xFF,))
    # Ancillary chunks are ignored: an iCCP that would inflate to 32 MiB,
    # gAMA, sRGB, tEXt, zTXt and a private chunk, before and after IDAT.
    bomb = zlib.compress(bytes(32 << 20), 9)
    before = [chunk(b"gAMA", struct.pack(">I", 22727)), chunk(b"sRGB", b"\x00"),
              chunk(b"iCCP", b"bomb\x00\x00" + bomb), chunk(b"tEXt", b"Comment\x00minwine")]
    after = [chunk(b"zTXt", b"Note\x00\x00" + zlib.compress(b"x" * 1000)), chunk(b"prVt", b"\x01\x02")]
    good("rgba8_ancillary", 12, 9, 6, 8, rgba(8), before=before, after_idat=after)
    # An APNG: the default image (IDAT) is the image; frames are left out.
    actl = chunk(b"acTL", struct.pack(">II", 2, 0))
    fctl0 = chunk(b"fcTL", struct.pack(">IIIIIHHBB", 0, 8, 8, 0, 0, 1, 10, 0, 0))
    fctl1 = chunk(b"fcTL", struct.pack(">IIIIIHHBB", 1, 8, 8, 0, 0, 1, 10, 0, 0))
    fdat = chunk(b"fdAT", struct.pack(">I", 2) + zlib.compress(image_data(8, 8, 6, 8, lambda x, y: (9, 9, 9, 9), 0)))
    good("apng_default_image", 8, 8, 6, 8, rgba(8), before=[actl, fctl0], after_idat=[fctl1, fdat])

    base = png(12, 9, 6, 8, rgba(8))
    files["bad_truncated.png"] = base[: len(base) // 2]
    # The IDAT chunk's CRC changed (IHDR is 8 + 25 bytes; IDAT follows).
    i = base.index(b"IDAT")
    n = struct.unpack(">I", base[i - 4:i])[0]
    crc_at = i + 4 + n
    files["bad_crc.png"] = base[:crc_at] + bytes([base[crc_at] ^ 0xFF]) + base[crc_at + 1:]
    files["bad_wide.png"] = png(257, 1, 6, 8, lambda x, y: (0, 0, 0, 255))
    big = struct.pack(">IIBBBBB", 65536, 65536, 8, 6, 0, 0, 0)
    files["bad_huge.png"] = (SIGNATURE + chunk(b"IHDR", big) + chunk(b"IDAT", zlib.compress(b"\x00" * 64))
                             + chunk(b"IEND", b""))
    zero = struct.pack(">IIBBBBB", 0, 16, 8, 6, 0, 0, 0)
    files["bad_zero_width.png"] = SIGNATURE + chunk(b"IHDR", zero) + base[33:]
    files["bad_no_iend.png"] = base[: -12]
    files["bad_unknown_critical.png"] = base[:33] + chunk(b"XXXX", b"\x00") + base[33:]
    files["bad_palette_missing.png"] = png(4, 4, 3, 8, lambda x, y: (0,))
    files["bad_trns_too_long.png"] = png(4, 4, 3, 8, lambda x, y: (0,), plte=palette(2), trns=b"\x00\x00\x00")
    files["bad_idat_bomb.png"] = png(16, 16, 6, 8, None, idat=zlib.compress(bytes(8 << 20), 9))
    bad_depth = struct.pack(">IIBBBBB", 4, 4, 4, 2, 0, 0, 0)
    files["bad_depth.png"] = SIGNATURE + chunk(b"IHDR", bad_depth) + base[33:]
    files["bad_ihdr_not_first.png"] = SIGNATURE + chunk(b"gAMA", struct.pack(">I", 1)) + base[8:]
    return files


# ------------------------------------------------------------ guest resources

def dib_icon(size, bgra):
    """An RT_ICON DIB image: 32 bpp, one colour, opaque, a clear AND mask."""
    hdr = struct.pack("<IiiHHIIiiII", 40, size, 2 * size, 1, 32, 0, 0, 0, 0, 0, 0)
    mask_row = ((size + 31) // 32) * 4
    return hdr + bytes(bgra) * (size * size) + bytes(mask_row * size)


def rgba_png(w, h, pixel):
    return png(w, h, 6, 8, pixel)


def icon48(x, y):
    # Left third transparent, middle opaque red, right third half blue.
    if x < 16:
        return (255, 0, 255, 0)
    if x < 32:
        return (200, 40, 10, 255)
    return (0, 0, 255, 128)


def icon256(x, y):
    # Quadrants: green, blue / transparent, yellow.
    if y < 128:
        return (0, 160, 0, 255) if x < 128 else (0, 0, 200, 255)
    return (90, 90, 90, 0) if x < 128 else (230, 220, 0, 255)


def cursor32(x, y):
    return (0, 0, 0, 255) if 8 <= x < 24 and 8 <= y < 24 else (0, 0, 0, 0)


def group(entries):
    """GRPICONDIR: entries of (width, height, bits, bytes, id)."""
    out = struct.pack("<HHH", 0, 1, len(entries))
    for w, h, bits, size, rid in entries:
        out += struct.pack("<BBBBHHIH", w & 0xFF, h & 0xFF, 0, 0, 1, bits, size, rid)
    return out


MANIFEST = b"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>
"""


def guest_resources():
    whole = rgba_png(32, 32, icon48)
    truncated = whole[: len(whole) // 2]
    icons = {
        1: dib_icon(16, (230, 200, 0, 255)),   # cyan-ish B, G, R, A
        2: dib_icon(32, (0, 128, 255, 255)),   # orange
        3: rgba_png(48, 48, icon48),
        4: rgba_png(256, 256, icon256),
        5: rgba_png(24, 24, lambda x, y: (255, 0, 255, 255)),
        6: truncated,
        7: SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB", 1024, 1024, 8, 6, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(b"\x00" * 64)) + chunk(b"IEND", b""),
    }
    groups = {
        101: group([(16, 16, 32, len(icons[1]), 1), (32, 32, 32, len(icons[2]), 2),
                    (48, 48, 32, len(icons[3]), 3), (0, 0, 32, len(icons[4]), 4)]),
        102: group([(48, 48, 32, len(icons[3]), 3), (0, 0, 32, len(icons[4]), 4)]),
        103: group([(64, 64, 32, len(icons[5]), 5)]),
        104: group([(32, 32, 32, len(icons[6]), 6)]),
        105: group([(0, 0, 32, len(icons[7]), 7)]),
    }
    # A cursor: LOCALHEADER (hot spot 5, 7), then the PNG; its directory
    # entry (CURSORDIR) has the width and twice the height.
    cursor = struct.pack("<HH", 5, 7) + rgba_png(32, 32, cursor32)
    cursor_group = struct.pack("<HHH", 0, 2, 1) + struct.pack("<HHHHIH", 32, 64, 1, 32, len(cursor), 20)
    files = {f"icon{k}.bin": v for k, v in icons.items()}
    files.update({f"group{k}.bin": v for k, v in groups.items()})
    files["cursor20.bin"] = cursor
    files["cursorgroup201.bin"] = cursor_group
    files["manifest.xml"] = MANIFEST
    lines = ["// Generated by tools/icons/make_png_icons.py (D441); do not edit.",
             "// Numeric types: 1 RT_CURSOR, 3 RT_ICON, 12 RT_GROUP_CURSOR,",
             "// 14 RT_GROUP_ICON, 24 RT_MANIFEST."]
    lines += [f'{k} 3 "png_icons/icon{k}.bin"' for k in icons]
    lines += [f'{k} 14 "png_icons/group{k}.bin"' for k in groups]
    lines += ['20 1 "png_icons/cursor20.bin"', '201 12 "png_icons/cursorgroup201.bin"',
              '1 24 "png_icons/manifest.xml"']
    return files, "\n".join(lines) + "\n"


def write(dirpath, files):
    dirpath.mkdir(parents=True, exist_ok=True)
    for old in dirpath.iterdir():
        if old.name not in files:
            old.unlink()
    for name, data in sorted(files.items()):
        (dirpath / name).write_bytes(data)


def main():
    write(HOST, host_fixtures())
    files, rc = guest_resources()
    write(GUEST, files)
    RC.write_text(rc)
    print(f"wrote {HOST}, {GUEST} and {RC}")


if __name__ == "__main__":
    main()
