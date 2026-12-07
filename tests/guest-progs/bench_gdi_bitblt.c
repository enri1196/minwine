// level: kernel32-only
// link: gdi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `gdi-bitblt` (D741): BitBlt SRCCOPY of a whole 640x480
// 32 bpp DIB section onto another of the same format, both selected into
// memory DCs (no display), the frame copy of a program drawing through a
// back buffer. Before each copy one source pixel changes; after it
// GetPixel checks that pixel of the destination. One operation is one
// copy.

#include "bench.h"

#define OPERATIONS 2000
#define W 640
#define H 480

static BITMAPINFO info;

static HBITMAP section(DWORD **bits) {
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = W;
    info.bmiHeader.biHeight = -H;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    HBITMAP b = CreateDIBSection(0, &info, DIB_RGB_COLORS, (void **)bits, 0, 0);
    if (!b || !*bits)
        bench_fail("CreateDIBSection");
    return b;
}

void entry(void) {
    DWORD *src, *dst;
    HBITMAP sb = section(&src), db = section(&dst);
    HDC sdc = CreateCompatibleDC(0), ddc = CreateCompatibleDC(0);
    if (!sdc || !ddc)
        bench_fail("CreateCompatibleDC");
    HGDIOBJ sold = SelectObject(sdc, sb), dold = SelectObject(ddc, db);
    if (!sold || !dold)
        bench_fail("SelectObject");
    for (DWORD i = 0; i < W * H; i++)
        src[i] = (i * 2654435761u) & 0xFFFFFF;
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (long long op = 0; op < OPERATIONS; op++) {
        DWORD k = (DWORD)(op * 7919) % (W * H);
        DWORD rgb = (DWORD)(op * 40503) & 0xFFFFFF;
        src[k] = rgb;
        if (!BitBlt(ddc, 0, 0, W, H, sdc, 0, 0, SRCCOPY))
            bench_fail("BitBlt");
        // COLORREF is 0x00BBGGRR; the DIB's pixel 0x00RRGGBB.
        COLORREF c = GetPixel(ddc, (int)(k % W), (int)(k / W));
        if (c != (((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)))
            bench_fail("pixel");
        checked++;
    }
    LONGLONG end = bench_now();
    SelectObject(sdc, sold);
    SelectObject(ddc, dold);
    if (!DeleteDC(sdc) || !DeleteDC(ddc) || !DeleteObject(sb) || !DeleteObject(db))
        bench_fail("cleanup");
    bench_report("gdi-bitblt", OPERATIONS, frequency, start, end, checked);
}
