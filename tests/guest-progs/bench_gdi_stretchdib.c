// level: kernel32-only
// link: gdi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `gdi-stretchdib-8bpp` (D741): StretchDIBits SRCCOPY of
// a whole 320x200 top-down 8 bpp DIB with a 256-colour table onto a
// 640x400 32 bpp DIB section selected into a memory DC (no display): the
// palette conversion and doubling of a game drawing a 320x200 indexed
// screen. Before each call one source pixel changes; after it GetPixel
// checks the top-left destination pixel of its 2x2 block. One operation is
// one call.

#include "bench.h"

#define OPERATIONS 2000
#define SW 320
#define SH 200
#define DW 640
#define DH 400

static struct {
    BITMAPINFOHEADER header;
    RGBQUAD colors[256];
} source;
static BITMAPINFO target;
static BYTE pixels[SW * SH];

void entry(void) {
    source.header.biSize = sizeof(BITMAPINFOHEADER);
    source.header.biWidth = SW;
    source.header.biHeight = -SH;
    source.header.biPlanes = 1;
    source.header.biBitCount = 8;
    source.header.biCompression = BI_RGB;
    source.header.biClrUsed = 256;
    for (DWORD i = 0; i < 256; i++) {
        DWORD v = (i * 2654435761u) >> 8;
        source.colors[i].rgbRed = (BYTE)v;
        source.colors[i].rgbGreen = (BYTE)(v >> 8);
        source.colors[i].rgbBlue = (BYTE)(v >> 16);
    }
    for (DWORD i = 0; i < SW * SH; i++)
        pixels[i] = (BYTE)(i * 7 + i / SW);
    target.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    target.bmiHeader.biWidth = DW;
    target.bmiHeader.biHeight = -DH;
    target.bmiHeader.biPlanes = 1;
    target.bmiHeader.biBitCount = 32;
    target.bmiHeader.biCompression = BI_RGB;
    void *bits = 0;
    HBITMAP db = CreateDIBSection(0, &target, DIB_RGB_COLORS, &bits, 0, 0);
    if (!db || !bits)
        bench_fail("CreateDIBSection");
    HDC dc = CreateCompatibleDC(0);
    if (!dc)
        bench_fail("CreateCompatibleDC");
    HGDIOBJ old = SelectObject(dc, db);
    if (!old)
        bench_fail("SelectObject");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (long long op = 0; op < OPERATIONS; op++) {
        DWORD k = (DWORD)(op * 7919) % (SW * SH);
        BYTE index = (BYTE)(op * 37);
        pixels[k] = index;
        if (StretchDIBits(dc, 0, 0, DW, DH, 0, 0, SW, SH, pixels, (BITMAPINFO *)&source, DIB_RGB_COLORS, SRCCOPY) !=
            SH)
            bench_fail("StretchDIBits");
        COLORREF c = GetPixel(dc, (int)(k % SW) * 2, (int)(k / SW) * 2);
        RGBQUAD q = source.colors[index];
        if (c != RGB(q.rgbRed, q.rgbGreen, q.rgbBlue))
            bench_fail("pixel");
        checked++;
    }
    LONGLONG end = bench_now();
    SelectObject(dc, old);
    if (!DeleteDC(dc) || !DeleteObject(db))
        bench_fail("cleanup");
    bench_report("gdi-stretchdib-8bpp", OPERATIONS, frequency, start, end, checked);
}
