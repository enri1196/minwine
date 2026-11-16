#!/usr/bin/env python3
"""M9 Task 25: check a compositor screenshot of `m9_dpi.exe watch`'s windows.

The watch mode shows three windows: red (DPI unaware), green (system aware)
and blue (per monitor v2), each with a black line every 10 client pixels,
and prints each window's client size and its monitor's DPI ("watch ...
created/size/end" lines). For each colour this script finds the window's
client in an 8-bit PNG screenshot (the largest box of that colour), and
checks (D340):

- per monitor v2: the client is drawn 1:1, its box is the client's pixel
  size and the grid lines are exactly 10 pixels apart;
- unaware and system aware: the box is the client scaled by the monitor's
  DPI over the window's (96 or the system DPI), within 2 pixels.

Usage: capture_check.py SCREENSHOT.png WATCH.log [CROP_PREFIX]
Prints one line per check and "capture: pass" or "capture: fail"; exits 0
on pass. Standard library only, no image packages.
"""
import re
import struct
import sys
import zlib


def read_png(path):
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit("not a PNG")
    pos, idat, w, h, bpp = 8, b"", 0, 0, 3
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


def is_colour(px, k):
    """Mostly channel k (0 red, 1 green, 2 blue): the window's fill, or a
    grid line blended into it by the compositor's scaling."""
    c = px[k]
    others = [px[i] for i in range(3) if i != k]
    return c >= 96 and all(o <= 48 for o in others)


def box_of(w, h, bpp, rows, k):
    """The bounding box of the largest run of colour-k rows."""
    best = None
    for y in range(0, h):
        r = rows[y]
        xs = [x for x in range(0, w) if is_colour(r[x * bpp:x * bpp + 3], k)]
        if len(xs) < 20:
            continue
        x0, x1 = xs[0], xs[-1]
        if best is None:
            best = [x0, y, x1, y]
        else:
            best = [min(best[0], x0), min(best[1], y), max(best[2], x1), max(best[3], y)]
    return best


def main():
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    w, h, bpp, rows = read_png(sys.argv[1])
    log = open(sys.argv[2]).read()
    sysdpi = int(re.search(r"watch system-dpi (\d+)", log).group(1))
    last = {}
    for m in re.finditer(r"watch \d+ (unaware|system|pmv2) \S+ dpi=(\d+) client=(\d+)x(\d+) .* monitor-dpi=(\d+)", log):
        last[m.group(1)] = (int(m.group(2)), int(m.group(3)), int(m.group(4)), int(m.group(5)))
    ok = True
    for k, name in enumerate(["unaware", "system", "pmv2"]):
        if name not in last:
            print(f"{name}: no watch line")
            ok = False
            continue
        wdpi, cw, ch, mdpi = last[name]
        box = box_of(w, h, bpp, rows, k)
        if box is None:
            print(f"{name}: window not found")
            ok = False
            continue
        bw, bh = box[2] - box[0] + 1, box[3] - box[1] + 1
        if name == "pmv2":
            want = (cw, ch)
            good = abs(bw - cw) <= 1 and abs(bh - ch) <= 1
            # Grid lines 10 pixels apart along the middle row.
            y = (box[1] + box[3]) // 2
            r = rows[y]
            dark = [x for x in range(box[0], box[2] + 1) if max(r[x * bpp:x * bpp + 3]) < 48]
            gaps = sorted(set(b - a for a, b in zip(dark, dark[1:])))
            grid = gaps == [10] or (len(dark) < 2 and cw < 20)
            print(f"{name}: client {cw}x{ch} at monitor {mdpi} dpi, box {bw}x{bh} at {box[0]},{box[1]}, "
                  f"want {want[0]}x{want[1]}: {'ok' if good else 'FAIL'}; grid gaps {gaps}: {'ok' if grid else 'FAIL'}")
            ok = ok and good and grid
        else:
            base = 96 if name == "unaware" else sysdpi
            ew, eh = round(cw * mdpi / base), round(ch * mdpi / base)
            good = abs(bw - ew) <= 2 and abs(bh - eh) <= 2
            print(f"{name}: client {cw}x{ch} at {base} dpi on a {mdpi}-dpi monitor, box {bw}x{bh} at "
                  f"{box[0]},{box[1]}, want {ew}x{eh} within 2: {'ok' if good else 'FAIL'}")
            ok = ok and good
        if len(sys.argv) > 3:
            crop(rows, bpp, box, f"{sys.argv[3]}-{name}.png")
    print("capture: pass" if ok else "capture: fail")
    sys.exit(0 if ok else 1)


def crop(rows, bpp, box, path):
    x0, y0, x1, y1 = box
    out = b""
    for y in range(y0, y1 + 1):
        out += b"\x00" + bytes(rows[y][x0 * bpp:(x1 + 1) * bpp])
    ctype = 2 if bpp == 3 else 6
    hdr = struct.pack(">IIBBBBB", x1 - x0 + 1, y1 - y0 + 1, 8, ctype, 0, 0, 0)

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", hdr) + chunk(b"IDAT", zlib.compress(out)) + chunk(b"IEND", b""))


if __name__ == "__main__":
    main()
