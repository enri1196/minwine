#!/usr/bin/env python3
"""M9 Task 25: check a compositor screenshot of `m9_dpi.exe watch`'s windows.

The watch mode shows three windows (or one, `watch <seconds> u|s|p`): red
(DPI unaware), green (system aware) and blue (per monitor v2), each with a
black line every 10 client pixels, and prints each window's client size in
its own context and its monitor's DPI ("watch ... created/size/end"
lines). COSMIC's screenshot is in logical units (one image pixel per
logical unit whatever each output's scale: at DP-1 125% beside a 2400-unit
DP-2 it is 5472 pixels wide), so for each colour this script finds the
window's client in the 8-bit PNG (the largest connected region of that colour) and
checks, in logical units (D340):

- its size: an unaware client's 96-DPI size is logical units (the
  compositor scales its logical buffer); a system-aware client is in
  pixels at the system DPI, cw * 96 / system DPI; a per-monitor-aware
  client is in the monitor's pixels, cw * 96 / monitor DPI; less EDGE,
  within 2;
- its grid: the lines' mean spacing is 10 client pixels in the same units
  (10, 10 * 96 / system DPI, 10 * 96 / monitor DPI), within 0.25; at an
  integer spacing (100%) every gap is exact. A per-monitor window whose
  buffer were logical units scaled by the compositor would show 10 here.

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


# The coloured box is the client less two units each way: its first row
# and column are grid lines, and COSMIC draws a 1-unit window outline over
# the client's outer edge (seen at 100%: the outline covers columns 0 and
# 403 and row 280 of a 404x281 client).
EDGE = 2


def is_colour(px, k):
    """Mostly channel k (0 red, 1 green, 2 blue): the window's fill, or a
    grid line blended into it by the compositor's scaling."""
    c = px[k]
    others = [px[i] for i in range(3) if i != k]
    return c >= 96 and all(o <= 48 for o in others)


def box_of(w, h, bpp, rows, k):
    """The bounding box of the largest connected region of colour k: runs
    of the colour in each row (gaps of up to 3 pixels, the grid lines,
    joined), at least 20 long, linked to the overlapping runs of the next
    4 rows (a grid line's rows have none). Other things of the colour on the screen (an image of an earlier
    capture, an icon) are separate regions."""
    parent, boxes, area = [], [], []

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    prev = []
    for y in range(h):
        r = rows[y]
        runs, x = [], 0
        while x < w:
            if not is_colour(r[x * bpp:x * bpp + 3], k):
                x += 1
                continue
            x0 = x1 = x
            while x < w:
                if is_colour(r[x * bpp:x * bpp + 3], k):
                    x1 = x
                    x += 1
                elif x - x1 <= 3:
                    x += 1
                else:
                    break
            if x1 - x0 + 1 >= 20:
                runs.append((x0, x1))
        cur = []
        for x0, x1 in runs:
            i = len(parent)
            parent.append(i)
            boxes.append([x0, y, x1, y])
            area.append(x1 - x0 + 1)
            for j, (p0, p1) in [r for row in prev for r in row]:
                if p0 <= x1 and x0 <= p1:
                    a, b = find(i), find(j)
                    if a != b:
                        parent[a] = b
                        bb, ab = boxes[b], boxes[a]
                        boxes[b] = [min(bb[0], ab[0]), min(bb[1], ab[1]), max(bb[2], ab[2]), max(bb[3], ab[3])]
                        area[b] += area[a]
            cur.append((i, (x0, x1)))
        prev = (prev + [cur])[-4:]
    roots = {find(i) for i in range(len(parent))}
    if not roots:
        return None
    best = max(roots, key=lambda i: area[i])
    return boxes[best]


def grid_spacing(rows, bpp, box, k):
    """The grid lines (runs of pixels not mostly colour k) across a row
    near the middle that is not itself a line: their gaps and mean gap."""
    mid = (box[1] + box[3]) // 2
    y = max(range(mid - 6, mid + 7),
            key=lambda yy: sum(is_colour(rows[yy][x * bpp:x * bpp + 3], k) for x in range(box[0], box[2] + 1)))
    r = rows[y]
    # A line is darker than 80% of the fill (the capture may dim the fill;
    # scaled down, a line spreads over two lighter pixels).
    fill = sorted(r[x * bpp + k] for x in range(box[0], box[2] + 1))
    dark = fill[len(fill) * 3 // 4] * 0.8
    starts, prev_line = [], False
    # Not the box's outer columns, which the window outline may darken.
    for x in range(box[0] + 1, box[2]):
        line = r[x * bpp + k] < dark
        if line and not prev_line:
            starts.append(x)
        prev_line = line
    gaps = [b - a for a, b in zip(starts, starts[1:])]
    mean = (starts[-1] - starts[0]) / (len(starts) - 1) if len(starts) > 1 else 0.0
    return gaps, mean


def main():
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    w, h, bpp, rows = read_png(sys.argv[1])
    log = open(sys.argv[2]).read()
    sysdpi = int(re.search(r"watch system-dpi (\d+)", log).group(1))
    last = {}
    for m in re.finditer(r"watch \d+ (unaware|system|pmv2) \S+ dpi=(\d+) client=(\d+)x(\d+) .* monitor-dpi=(\d+)", log):
        last[m.group(1)] = (int(m.group(2)), int(m.group(3)), int(m.group(4)), int(m.group(5)))
    ok = bool(last)
    if not last:
        print("no watch lines")
    for k, name in enumerate(["unaware", "system", "pmv2"]):
        if name not in last:
            # `watch <seconds> u|s|p` shows one window only.
            continue
        wdpi, cw, ch, mdpi = last[name]
        box = box_of(w, h, bpp, rows, k)
        if box is None:
            print(f"{name}: window not found")
            ok = False
            continue
        bw, bh = box[2] - box[0] + 1, box[3] - box[1] + 1
        per = {"unaware": 96, "system": sysdpi, "pmv2": mdpi}[name]
        f = 96 / per
        ew, eh = round(cw * f) - EDGE, round(ch * f) - EDGE
        size_ok = abs(bw - ew) <= 2 and abs(bh - eh) <= 2
        gaps, mean = grid_spacing(rows, bpp, box, k)
        want_gap = 10 * f
        grid_ok = len(gaps) > 3 and abs(mean - want_gap) <= 0.25
        if want_gap == int(want_gap):
            grid_ok = grid_ok and set(gaps) == {int(want_gap)}
        print(f"{name}: client {cw}x{ch} at {wdpi} dpi (units 96/{per}) on a {mdpi}-dpi monitor, "
              f"box {bw}x{bh} at {box[0]},{box[1]}, want {ew}x{eh} within 2: {'ok' if size_ok else 'FAIL'}; "
              f"grid mean {mean:.2f} gaps {sorted(set(gaps))}, want {want_gap:.2f}: {'ok' if grid_ok else 'FAIL'}")
        ok = ok and size_ok and grid_ok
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
