#!/usr/bin/env python3
"""M9 Task 24: check a compositor screenshot for m9_gdi's hold window.

`m9_gdi.exe hold <ms>` shows a 160 x 120 client: red, green, blue and yellow
80 x 60 quadrants (top left, top right, bottom left, bottom right) and a
40 x 40 checkerboard of 5-pixel squares at (60, 40), white where
(column + row) is even. This script finds the red quadrant in an 8-bit PNG
screenshot, derives the output scale from its size, checks every quadrant
and checkerboard cell at its centre, and writes the window's crop as a PNG.

Usage: capture_check.py SCREENSHOT.png CROP.png
Prints one line per check and "capture: pass" or "capture: fail"; exits 0
on pass. Standard library only (zlib), no image packages.
"""
import struct
import sys
import zlib


def read_png(path):
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit("not a PNG")
    pos, idat, w = 8, b"", 0
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        pos += 12 + n
        if kind == b"IHDR":
            w, h, depth, ctype, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or ctype not in (2, 6) or interlace:
                raise SystemExit(f"unsupported PNG: depth {depth} type {ctype} interlace {interlace}")
            bpp = 3 if ctype == 2 else 4
        elif kind == b"IDAT":
            idat += body
    raw = zlib.decompress(idat)
    stride = w * bpp
    rows, prev = [], bytearray(stride)
    for y in range(h):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if f == 1:
                line[i] = (line[i] + a) & 255
            elif f == 2:
                line[i] = (line[i] + b) & 255
            elif f == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return w, h, bpp, rows


def write_png(path, w, h, pixel):
    raw = b"".join(b"\0" + bytes(c for x in range(w) for c in pixel(x, y)) for y in range(h))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    open(path, "wb").write(png)


def main():
    shot, crop = sys.argv[1], sys.argv[2]
    w, h, bpp, rows = read_png(shot)

    def rgb(x, y):
        r = rows[y]
        return tuple(r[x * bpp:x * bpp + 3])

    def near(c, want, tol=2):
        return all(abs(a - b) <= tol for a, b in zip(c, want))

    red, green, blue, yellow = (255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)
    # The red quadrant: the first red pixel whose run to the right and down
    # is the longest (the window's top-left).
    best = None
    for y in range(h):
        r = rows[y]
        x = 0
        while x < w:
            if near(rgb(x, y), red, 0):
                x0 = x
                while x < w and near(rgb(x, y), red, 0):
                    x += 1
                run = x - x0
                if run >= 40 and (best is None or run > best[2]):
                    best = (x0, y, run)
                    break
            x += 1
        if best:
            break
    if not best:
        print("window: not found")
        print("capture: fail")
        return 1
    x0, y0, run = best
    scale = run / 80.0
    # A run one pixel short is an anti-aliased or covered edge: the
    # nearest quarter step is the output's scale.
    scale = max(0.25, round(scale * 4) / 4)
    print(f"window: found at {x0},{y0}, scale {scale:g}")
    ok = True

    def at(cx, cy):
        return rgb(x0 + int(cx * scale), y0 + int(cy * scale))

    for name, (cx, cy), want in (
        ("red", (20, 15), red),
        ("green", (140, 15), green),
        ("blue", (20, 105), blue),
        ("yellow", (140, 105), yellow),
    ):
        c = at(cx, cy)
        good = near(c, want)
        ok &= good
        print(f"quadrant {name}: {'ok' if good else 'bad'} {c}")
    bad = 0
    for row in range(8):
        for col in range(8):
            want = (255, 255, 255) if (row + col) % 2 == 0 else (0, 0, 0)
            if not near(at(60 + col * 5 + 2.5, 40 + row * 5 + 2.5), want):
                bad += 1
    ok &= bad == 0
    print(f"checkerboard: {64 - bad} of 64 cells")
    cw, ch = int(160 * scale), int(120 * scale)
    if x0 + cw <= w and y0 + ch <= h:
        write_png(crop, cw, ch, lambda x, y: rgb(x0 + x, y0 + y))
        print(f"crop: {cw}x{ch}")
    print("capture: " + ("pass" if ok else "fail"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
