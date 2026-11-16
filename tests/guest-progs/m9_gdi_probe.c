// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 24: an observation-only probe of the GDI clear/blit subset and
// the paint lifecycle on native Windows. No verdict and no golden: every
// line is "observe <name> <value...>" and the program exits 0. Handles and
// addresses are printed as relations ("valid", "same", "null"); pixels as
// hex words (0xAARRGGBB as the bytes of a 32 bpp DIB read them), runs as
// "<pixel>*<count>".
//
// Every gdi32 and user32 function is resolved at run time, so the probe
// also runs where one is missing (it prints "observe missing <name>").
// Families, each in its own thread, at most 60 s (regprobe.h):
// - objects: stock objects, brushes, GetObject sizes and fields, DDBs
//   (CreateBitmap, CreateCompatibleBitmap), DIB sections of every header,
//   depth and compression, regions, memory DCs, GetDeviceCaps, SelectObject
//   and DeleteObject/DeleteDC lifetimes;
// - pixels: FillRect and PatBlt, BitBlt with every named ROP and a few
//   others, overlap, clipping, mirroring, StretchBlt;
// - formats: blits from and to 1, 4, 8, 16 (555 and 565), 24 and 32 bpp
//   DIBs and monochrome DDBs;
// - dibits: SetDIBitsToDevice, StretchDIBits and GetDIBits (SDL's format
//   query included);
// - window: a WS_POPUP window: GetClientRect, update regions
//   (InvalidateRect, ValidateRect, GetUpdateRect, GetUpdateRgn,
//   RedrawWindow, UpdateWindow), WM_ERASEBKGND and WM_PAINT with
//   BeginPaint/EndPaint, clipping to the update region, window DCs
//   (GetDC, GetWindowDC, ReleaseDC) and their pixels read back, hidden
//   windows, a DC used from another thread, destruction;
// - resize: SetWindowPos (Task 25's) with and without CS_HREDRAW|CS_VREDRAW;
// - limits: invalid DIB headers, overflowing sizes, 20,000 create/delete
//   rounds;
// - extra (run r3): stretches by one pixel with the other axis scaled,
//   StretchDIBits' groupings, bits in unreadable memory, GetDIBits'
//   description of other bitmaps, GetObject's copy into a small buffer,
//   SetDIBitsToDevice of a top-down DIB with a source offset.

#include "regprobe.h"

#pragma clang diagnostic ignored "-Wunused-function"

// ------------------------------------------------------------ run-time imports

static HMODULE user32_, gdi32_;

static unsigned long long missing_fn(void) {
    return 0;
}
static const char *missing_seen[64];
static unsigned missing_count;
static FARPROC resolve(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (p)
        return p;
    for (unsigned i = 0; i < missing_count; i++)
        if (missing_seen[i] == n)
            return (FARPROC)(void *)missing_fn;
    if (missing_count < 64)
        missing_seen[missing_count++] = n;
    out("observe missing ");
    out(n);
    out("\n");
    return (FARPROC)(void *)missing_fn;
}
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define GF(name) ((__typeof__(&name))(void *)resolve(gdi32_, #name))

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define BeginPaint(...) UF(BeginPaint)(__VA_ARGS__)
#define EndPaint(...) UF(EndPaint)(__VA_ARGS__)
#define GetDC(...) UF(GetDC)(__VA_ARGS__)
#define GetWindowDC(...) UF(GetWindowDC)(__VA_ARGS__)
#define ReleaseDC(...) UF(ReleaseDC)(__VA_ARGS__)
#define InvalidateRect(...) UF(InvalidateRect)(__VA_ARGS__)
#define ValidateRect(...) UF(ValidateRect)(__VA_ARGS__)
#define UpdateWindow(...) UF(UpdateWindow)(__VA_ARGS__)
#define FillRect(...) UF(FillRect)(__VA_ARGS__)
#define GetClientRect(...) UF(GetClientRect)(__VA_ARGS__)
#define GetUpdateRect(...) UF(GetUpdateRect)(__VA_ARGS__)
#define GetUpdateRgn(...) UF(GetUpdateRgn)(__VA_ARGS__)
#define RedrawWindow(...) UF(RedrawWindow)(__VA_ARGS__)
#define SetWindowPos(...) UF(SetWindowPos)(__VA_ARGS__)
#define GetSysColor(...) UF(GetSysColor)(__VA_ARGS__)

#define BitBlt(...) GF(BitBlt)(__VA_ARGS__)
#define StretchBlt(...) GF(StretchBlt)(__VA_ARGS__)
#define PatBlt(...) GF(PatBlt)(__VA_ARGS__)
#define CreateCompatibleDC(...) GF(CreateCompatibleDC)(__VA_ARGS__)
#define CreateCompatibleBitmap(...) GF(CreateCompatibleBitmap)(__VA_ARGS__)
#define CreateBitmap(...) GF(CreateBitmap)(__VA_ARGS__)
#define CreateDIBSection(...) GF(CreateDIBSection)(__VA_ARGS__)
#define SelectObject(...) GF(SelectObject)(__VA_ARGS__)
#define DeleteObject(...) GF(DeleteObject)(__VA_ARGS__)
#define DeleteDC(...) GF(DeleteDC)(__VA_ARGS__)
#define GetStockObject(...) GF(GetStockObject)(__VA_ARGS__)
#define GetDeviceCaps(...) GF(GetDeviceCaps)(__VA_ARGS__)
#define SetDIBitsToDevice(...) GF(SetDIBitsToDevice)(__VA_ARGS__)
#define StretchDIBits(...) GF(StretchDIBits)(__VA_ARGS__)
#define CreateSolidBrush(...) GF(CreateSolidBrush)(__VA_ARGS__)
#define GetObjectW(...) GF(GetObjectW)(__VA_ARGS__)
#define GetObjectA(...) GF(GetObjectA)(__VA_ARGS__)
#define CreateRectRgn(...) GF(CreateRectRgn)(__VA_ARGS__)
#define GetDIBits(...) GF(GetDIBits)(__VA_ARGS__)
#define GdiFlush(...) GF(GdiFlush)(__VA_ARGS__)

// ------------------------------------------------------------ output

static void obs_s(const char *a, const char *b, const char *w) {
    head(a, b);
    out(w);
    out("\n");
}

static const char *yn(int v) {
    return v ? "yes" : "no";
}

static char nbuf[8][24];
static unsigned nnext;
/// `v` as decimal text, in one of eight rotating buffers.
static const char *num(long long v) {
    char *b = nbuf[nnext++ & 7];
    char t[24];
    int n = 0;
    unsigned long long u = v < 0 ? (unsigned long long)-v : (unsigned long long)v;
    do {
        t[n++] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    int k = 0;
    if (v < 0)
        b[k++] = '-';
    while (n)
        b[k++] = t[--n];
    b[k] = 0;
    return b;
}

static void put_word(unsigned v, int digits) {
    static const char d[] = "0123456789abcdef";
    char t[8];
    for (int i = 0; i < digits; i++)
        t[i] = d[(v >> (4 * (digits - 1 - i))) & 15];
    out_n(t, (DWORD)digits);
}

/// "<result> <error>" after SetLastError(0) and the call.
#define RE(a, b, expr)                                                                                                 \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        obs2(a, b, r_, e_);                                                                                            \
    } while (0)

/// A handle: "valid <error>" or "null <error>".
static void obs_h(const char *a, const char *b, const void *h, DWORD e) {
    head(a, b);
    out(h ? "valid " : "null ");
    dec(e);
    out("\n");
}

/// Pixels of a 32 bpp buffer, `w` by `h`, as runs of hex words.
static void obs_px(const char *a, const char *b, const DWORD *p, int w, int h) {
    head(a, b);
    dec(w);
    out("x");
    dec(h);
    unsigned n = (unsigned)(w * h);
    for (unsigned i = 0; i < n;) {
        unsigned j = i + 1;
        while (j < n && p[j] == p[i])
            j++;
        out(" ");
        put_word(p[i], 8);
        if (j - i > 1) {
            out("*");
            dec(j - i);
        }
        i = j;
    }
    out("\n");
}

/// Bytes as hex, with no 0x and no length limit.
static void obs_raw(const char *a, const char *b, const void *p, unsigned n) {
    head(a, b);
    put_hexbytes((const unsigned char *)p, n);
    if (!n)
        out("-");
    out("\n");
}

static void obs_rect(const char *a, const char *b, const RECT *r) {
    head(a, b);
    dec(r->left);
    out(",");
    dec(r->top);
    out(",");
    dec(r->right);
    out(",");
    dec(r->bottom);
    out("\n");
}

static void flush(void) {
    GdiFlush();
}

// ------------------------------------------------------------ surfaces

/// A 32 bpp DIB section selected into its own memory DC.
typedef struct {
    HDC dc;
    HBITMAP bm, old;
    DWORD *px;
    int w, h;
} Surf;

static BITMAPINFO *info32(BITMAPINFO *bi, int w, int h) {
    zero(bi, sizeof *bi);
    bi->bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi->bmiHeader.biWidth = w;
    bi->bmiHeader.biHeight = h;
    bi->bmiHeader.biPlanes = 1;
    bi->bmiHeader.biBitCount = 32;
    bi->bmiHeader.biCompression = BI_RGB;
    return bi;
}

static int surf(Surf *s, int w, int h) {
    BITMAPINFO bi;
    void *bits = 0;
    zero(s, sizeof *s);
    s->dc = CreateCompatibleDC(0);
    s->bm = CreateDIBSection(0, info32(&bi, w, -h), DIB_RGB_COLORS, &bits, 0, 0);
    if (!s->dc || !s->bm || !bits) {
        obs("surf-failed", "", GetLastError());
        return 0;
    }
    s->px = (DWORD *)bits;
    s->w = w;
    s->h = h;
    s->old = (HBITMAP)SelectObject(s->dc, s->bm);
    return 1;
}

static void unsurf(Surf *s) {
    if (s->dc) {
        SelectObject(s->dc, s->old);
        DeleteDC(s->dc);
    }
    if (s->bm)
        DeleteObject(s->bm);
    zero(s, sizeof *s);
}

/// A deterministic pattern with the given top byte.
static void pattern(Surf *s, DWORD top, unsigned seed) {
    flush();
    for (int i = 0; i < s->w * s->h; i++) {
        unsigned v = (unsigned)i + seed;
        s->px[i] = top | ((v * 37u & 0xff) << 16) | ((v * 91u & 0xff) << 8) | (v * 53u & 0xff);
    }
}

static void solid(Surf *s, DWORD v) {
    flush();
    for (int i = 0; i < s->w * s->h; i++)
        s->px[i] = v;
}

static void dump(const char *a, const char *b, Surf *s) {
    flush();
    obs_px(a, b, s->px, s->w, s->h);
}

static RECT rc(int l, int t, int r, int b) {
    RECT x = {l, t, r, b};
    return x;
}

// ------------------------------------------------------------ objects

static void obs_logbrush(const char *a, const char *b, HGDIOBJ o) {
    LOGBRUSH lb;
    fill(&lb, sizeof lb, 0xEE);
    SetLastError(0);
    int n = GetObjectW(o, sizeof lb, &lb);
    head(a, b);
    dec(n);
    out(" ");
    dec(GetLastError());
    if (n) {
        out(" style=");
        dec(lb.lbStyle);
        out(" color=");
        put_word(lb.lbColor, 8);
        out(" hatch=");
        dec((long long)lb.lbHatch);
    }
    out("\n");
}

static void obs_bitmap(const char *a, const char *b, HGDIOBJ o) {
    BITMAP bm;
    fill(&bm, sizeof bm, 0xEE);
    SetLastError(0);
    int n = GetObjectW(o, sizeof bm, &bm);
    head(a, b);
    dec(n);
    out(" ");
    dec(GetLastError());
    if (n) {
        out(" type=");
        dec(bm.bmType);
        out(" w=");
        dec(bm.bmWidth);
        out(" h=");
        dec(bm.bmHeight);
        out(" wb=");
        dec(bm.bmWidthBytes);
        out(" planes=");
        dec(bm.bmPlanes);
        out(" bpp=");
        dec(bm.bmBitsPixel);
        out(" bits=");
        out(bm.bmBits ? "set" : "null");
    }
    out("\n");
}

static void obs_dibsection(const char *a, const char *b, HGDIOBJ o, void *bits) {
    DIBSECTION ds;
    fill(&ds, sizeof ds, 0xEE);
    SetLastError(0);
    int n = GetObjectW(o, sizeof ds, &ds);
    head(a, b);
    dec(n);
    out(" ");
    dec(GetLastError());
    if (n >= (int)sizeof(BITMAP)) {
        out(" type=");
        dec(ds.dsBm.bmType);
        out(" w=");
        dec(ds.dsBm.bmWidth);
        out(" h=");
        dec(ds.dsBm.bmHeight);
        out(" wb=");
        dec(ds.dsBm.bmWidthBytes);
        out(" planes=");
        dec(ds.dsBm.bmPlanes);
        out(" bpp=");
        dec(ds.dsBm.bmBitsPixel);
        out(" bits=");
        out(!ds.dsBm.bmBits ? "null" : ds.dsBm.bmBits == bits ? "same" : "other");
    }
    if (n == (int)sizeof ds) {
        out(" hsize=");
        dec(ds.dsBmih.biSize);
        out(" hw=");
        dec(ds.dsBmih.biWidth);
        out(" hh=");
        dec(ds.dsBmih.biHeight);
        out(" hplanes=");
        dec(ds.dsBmih.biPlanes);
        out(" hbpp=");
        dec(ds.dsBmih.biBitCount);
        out(" comp=");
        dec(ds.dsBmih.biCompression);
        out(" image=");
        dec(ds.dsBmih.biSizeImage);
        out(" xppm=");
        dec(ds.dsBmih.biXPelsPerMeter);
        out(" used=");
        dec(ds.dsBmih.biClrUsed);
        out(" important=");
        dec(ds.dsBmih.biClrImportant);
        out(" masks=");
        put_word(ds.dsBitfields[0], 8);
        out(",");
        put_word(ds.dsBitfields[1], 8);
        out(",");
        put_word(ds.dsBitfields[2], 8);
        out(" section=");
        out(ds.dshSection ? "set" : "null");
        out(" offset=");
        dec(ds.dsOffset);
    }
    out("\n");
}

/// GetObjectW's answer for a buffer of `cb` bytes, and GetObjectA's.
static void obs_sizes(const char *a, HGDIOBJ o) {
    static unsigned char b[256];
    int cbs[] = {0, 4, 12, 16, 24, 32, 40, 84, 104, 200};
    head(a, "sizes");
    SetLastError(0);
    dec(GetObjectW(o, 0, 0));
    for (unsigned i = 1; i < sizeof cbs / sizeof cbs[0]; i++) {
        fill(b, sizeof b, 0xEE);
        out(" ");
        dec(GetObjectW(o, cbs[i], b));
    }
    out(" A=");
    dec(GetObjectA(o, 0, 0));
    out(" e=");
    dec(GetLastError());
    out("\n");
}

static void family_stock(void) {
    for (int i = 0; i <= 21; i++) {
        SetLastError(0);
        HGDIOBJ o = GetStockObject(i);
        DWORD e = GetLastError();
        obs_h("stock", num(i), o, e);
        if (!o)
            continue;
        obs("stock-same", num(i), GetStockObject(i) == o);
        SetLastError(0);
        obs2("stock-size", num(i), GetObjectW(o, 0, 0), GetLastError());
    }
    for (int i = 0; i <= 5; i++)
        obs_logbrush("stock-brush", num(i), GetStockObject(i));
    for (int i = 6; i <= 21; i++) {
        static unsigned char b[128];
        if (i == 9)
            continue;
        fill(b, sizeof b, 0xEE);
        int n = GetObjectW(GetStockObject(i), sizeof b, b);
        obs_raw("stock-bytes-w", num(i), b, n > 0 ? (unsigned)n : 0);
        fill(b, sizeof b, 0xEE);
        n = GetObjectA(GetStockObject(i), sizeof b, b);
        obs_raw("stock-bytes-a", num(i), b, n > 0 ? (unsigned)n : 0);
    }
    head("syscolors", "");
    for (int i = 0; i <= 31; i++) {
        put_word(GetSysColor(i), 8);
        out(" ");
    }
    out("\n");
    obs_logbrush("stock-brush", "18", GetStockObject(DC_BRUSH));
    RE("stock-delete", "white", DeleteObject(GetStockObject(WHITE_BRUSH)));
    obs_logbrush("stock-brush-after-delete", "0", GetStockObject(WHITE_BRUSH));
    RE("stock-negative", "", (long long)(GetStockObject(-1) != 0));

    DWORD colors[] = {0x00123456, 0x00FFFFFF, 0x01000005, 0x02336699, 0xFF102030, 0x10FFFFFF};
    for (unsigned i = 0; i < sizeof colors / sizeof colors[0]; i++) {
        SetLastError(0);
        HBRUSH br = CreateSolidBrush(colors[i]);
        obs_h("brush", num(i), br, GetLastError());
        obs_logbrush("brush-object", num(i), br);
        RE("brush-delete", num(i), DeleteObject(br));
        RE("brush-delete-again", num(i), DeleteObject(br));
        obs_logbrush("brush-deleted", num(i), br);
    }
    HBRUSH br = CreateSolidBrush(0x00ABCDEF);
    obs_sizes("brush", br);
    DeleteObject(br);
    RE("delete-null", "", DeleteObject(0));
    RE("delete-garbage", "", DeleteObject((HGDIOBJ)(ULONG_PTR)0x12345678));
}

/// CreateBitmap(w, h, planes, bpp) and its object.
static void bitmap_case(const char *b, int w, int h, int planes, int bpp, const void *bits) {
    SetLastError(0);
    HBITMAP bm = CreateBitmap(w, h, (UINT)planes, (UINT)bpp, bits);
    obs_h("bitmap", b, bm, GetLastError());
    if (bm) {
        obs_bitmap("bitmap-object", b, bm);
        RE("bitmap-delete", b, DeleteObject(bm));
    }
}

static void family_objects(void) {
    static const unsigned char bits16[64] = {0xF0, 0x0F, 0xAA, 0x55, 0x12, 0x34, 0x56, 0x78};
    bitmap_case("1bpp", 4, 4, 1, 1, bits16);
    bitmap_case("2bpp", 4, 4, 1, 2, 0);
    bitmap_case("4bpp", 4, 4, 1, 4, 0);
    bitmap_case("8bpp", 4, 4, 1, 8, 0);
    bitmap_case("16bpp", 3, 4, 1, 16, 0);
    bitmap_case("24bpp", 3, 4, 1, 24, 0);
    bitmap_case("32bpp", 3, 4, 1, 32, 0);
    bitmap_case("33bpp", 3, 4, 1, 33, 0);
    bitmap_case("0bpp", 3, 4, 1, 0, 0);
    bitmap_case("planes2", 4, 4, 2, 1, 0);
    bitmap_case("planes0", 4, 4, 0, 1, 0);
    bitmap_case("zero", 0, 0, 1, 32, 0);
    bitmap_case("zero-width", 0, 4, 1, 32, 0);
    bitmap_case("negative", -4, 4, 1, 32, 0);
    bitmap_case("huge", 0x7FFFFFFF, 0x7FFFFFFF, 1, 32, 0);
    bitmap_case("wide", 1 << 20, 1, 1, 32, 0);
    {
        HBITMAP z1 = CreateBitmap(0, 0, 1, 1, 0), z2 = CreateBitmap(0, 0, 1, 32, 0);
        obs("bitmap-zero-same", "", z1 && z1 == z2);
        DeleteObject(z1);
        DeleteObject(z2);
    }

    // Memory DCs and their default objects.
    SetLastError(0);
    HDC mem = CreateCompatibleDC(0);
    obs_h("memdc", "", mem, GetLastError());
    HDC screen = GetDC(0);
    obs_h("screendc", "", screen, GetLastError());
    HDC mem2 = CreateCompatibleDC(screen);
    obs_h("memdc-of-screen", "", mem2, GetLastError());
    SetLastError(0);
    obs_h("memdc-of-garbage", "", CreateCompatibleDC((HDC)(ULONG_PTR)0x1234), GetLastError());

    int caps[] = {DRIVERVERSION, TECHNOLOGY, HORZSIZE, VERTSIZE, HORZRES, VERTRES, BITSPIXEL, PLANES, NUMBRUSHES,
                  NUMPENS, NUMFONTS, NUMCOLORS, ASPECTX, ASPECTY, ASPECTXY, PDEVICESIZE, CLIPCAPS, SIZEPALETTE,
                  NUMRESERVED, COLORRES, PHYSICALWIDTH, PHYSICALHEIGHT, PHYSICALOFFSETX, VREFRESH,
                  DESKTOPHORZRES, DESKTOPVERTRES, BLTALIGNMENT, SHADEBLENDCAPS, RASTERCAPS, CURVECAPS,
                  LINECAPS, POLYGONALCAPS, TEXTCAPS, COLORMGMTCAPS, LOGPIXELSX, LOGPIXELSY, 1000};
    HDC capdcs[] = {mem, screen};
    const char *capnames[] = {"mem", "screen"};
    for (int d = 0; d < 2; d++) {
        head("caps", capnames[d]);
        for (unsigned i = 0; i < sizeof caps / sizeof caps[0]; i++) {
            dec(caps[i]);
            out("=");
            dec(GetDeviceCaps(capdcs[d], caps[i]));
            out(" ");
        }
        out("\n");
    }
    RE("caps-null", "", GetDeviceCaps(0, BITSPIXEL));
    RE("caps-garbage", "", GetDeviceCaps((HDC)(ULONG_PTR)0x1234, BITSPIXEL));

    // CreateCompatibleBitmap of a memory DC (its 1x1 monochrome bitmap)
    // and of the screen.
    SetLastError(0);
    HBITMAP cm = CreateCompatibleBitmap(mem, 5, 3);
    obs_h("compat-mem", "", cm, GetLastError());
    obs_bitmap("compat-mem-object", "", cm);
    SetLastError(0);
    HBITMAP cs = CreateCompatibleBitmap(screen, 5, 3);
    obs_h("compat-screen", "", cs, GetLastError());
    obs_bitmap("compat-screen-object", "", cs);
    obs_sizes("compat-screen", cs);
    SetLastError(0);
    HBITMAP c0 = CreateCompatibleBitmap(screen, 0, 0);
    obs_h("compat-zero", "", c0, GetLastError());
    obs_bitmap("compat-zero-object", "", c0);
    SetLastError(0);
    obs_h("compat-null-dc", "", CreateCompatibleBitmap(0, 4, 4), GetLastError());
    SetLastError(0);
    obs_h("compat-negative", "", CreateCompatibleBitmap(screen, -4, 4), GetLastError());

    // SelectObject: what a memory DC starts with and gives back.
    SetLastError(0);
    HGDIOBJ prev = SelectObject(mem, cs);
    obs_h("select-bitmap", "", prev, GetLastError());
    obs_bitmap("select-default-bitmap", "", prev);
    obs("select-default-bitmap-is-zero-bitmap", "", prev == c0);
    obs_bitmap("memdc-caps-after-select", "", cs);
    obs("memdc-bitspixel-after-select", "", GetDeviceCaps(mem, BITSPIXEL));
    SetLastError(0);
    obs_h("select-same-bitmap-other-dc", "", SelectObject(mem2, cs), GetLastError());
    RE("delete-selected-bitmap", "", DeleteObject(cs));
    obs_bitmap("delete-selected-bitmap-object", "", cs);
    SetLastError(0);
    HGDIOBJ back = SelectObject(mem, prev);
    obs("select-back-gives-bitmap", "", back == cs);
    obs_h("select-back-gives", "", back, GetLastError());
    RE("delete-unselected-bitmap", "", DeleteObject(cs));
    SetLastError(0);
    obs_h("select-deleted-bitmap", "", SelectObject(mem, cs), GetLastError());

    HBRUSH br = CreateSolidBrush(0x00102030);
    SetLastError(0);
    HGDIOBJ pb = SelectObject(mem, br);
    obs("select-brush-default-is-white", "", pb == GetStockObject(WHITE_BRUSH));
    RE("delete-selected-brush", "", DeleteObject(br));
    obs_logbrush("delete-selected-brush-object", "", br);
    obs("select-brush-back", "", SelectObject(mem, pb) == br);
    obs_logbrush("delete-selected-brush-after-deselect", "", br);
    SetLastError(0);
    obs_h("select-garbage", "", SelectObject(mem, (HGDIOBJ)(ULONG_PTR)0x1234), GetLastError());
    SetLastError(0);
    obs_h("select-into-null", "", SelectObject(0, GetStockObject(BLACK_BRUSH)), GetLastError());
    SetLastError(0);
    obs_h("select-mono-into-screen-mem", "", SelectObject(mem2, cm), GetLastError());

    // Regions.
    SetLastError(0);
    HRGN rg = CreateRectRgn(1, 2, 30, 40);
    obs_h("rgn", "", rg, GetLastError());
    obs_sizes("rgn", rg);
    SetLastError(0);
    obs("select-rgn", "", (long long)(ULONG_PTR)SelectObject(mem, rg));
    obs("select-rgn-error", "", GetLastError());
    RE("rgn-delete", "", DeleteObject(rg));
    SetLastError(0);
    HRGN rr = CreateRectRgn(30, 40, 1, 2);
    obs_h("rgn-reversed", "", rr, GetLastError());
    DeleteObject(rr);
    SetLastError(0);
    HRGN re = CreateRectRgn(5, 5, 5, 9);
    obs_h("rgn-empty", "", re, GetLastError());
    DeleteObject(re);
    SetLastError(0);
    HRGN rh = CreateRectRgn(-0x7FFFFFFF, -0x7FFFFFFF, 0x7FFFFFFF, 0x7FFFFFFF);
    obs_h("rgn-huge", "", rh, GetLastError());
    DeleteObject(rh);

    // DC lifetimes.
    RE("deletedc-mem2", "", DeleteDC(mem2));
    RE("deletedc-mem2-again", "", DeleteDC(mem2));
    obs_bitmap("mono-after-dc-deleted", "", cm);
    RE("delete-mono", "", DeleteObject(cm));
    RE("deletedc-mem", "", DeleteDC(mem));
    RE("deletedc-null", "", DeleteDC(0));
    RE("deletedc-bitmap", "", DeleteDC((HDC)c0));
    RE("delete-dc-with-deleteobject", "", DeleteObject(CreateCompatibleDC(0)));
    RE("releasedc-screen", "", ReleaseDC(0, screen));
    RE("releasedc-screen-again", "", ReleaseDC(0, screen));
    RE("delete-zero-bitmap", "", DeleteObject(c0));
}

/// A BITMAPINFO in `buf`: header of `hsize` bytes, then `extra` DWORDs.
static unsigned char hdr[sizeof(BITMAPV5HEADER) + 256 * 4];
static BITMAPINFO *mkinfo(DWORD hsize, LONG w, LONG h, WORD planes, WORD bpp, DWORD comp, DWORD used,
                          const DWORD *extra, unsigned nextra) {
    zero(hdr, sizeof hdr);
    BITMAPV5HEADER *v = (BITMAPV5HEADER *)hdr;
    v->bV5Size = hsize;
    v->bV5Width = w;
    v->bV5Height = h;
    v->bV5Planes = planes;
    v->bV5BitCount = bpp;
    v->bV5Compression = comp;
    v->bV5ClrUsed = used;
    if (hsize >= 52 && comp == BI_BITFIELDS && extra && nextra >= 3) {
        v->bV5RedMask = extra[0];
        v->bV5GreenMask = extra[1];
        v->bV5BlueMask = extra[2];
    }
    if (hsize > 0 && hsize <= sizeof(BITMAPV5HEADER))
        for (unsigned i = 0; i < nextra && i < 256; i++)
            ((DWORD *)(hdr + hsize))[i] = extra[i];
    return (BITMAPINFO *)hdr;
}

static void dib_case(const char *b, DWORD hsize, LONG w, LONG h, WORD planes, WORD bpp, DWORD comp, DWORD used,
                     const DWORD *extra, unsigned nextra, UINT usage, HDC dc) {
    void *bits = (void *)1;
    BITMAPINFO *bi = mkinfo(hsize, w, h, planes, bpp, comp, used, extra, nextra);
    SetLastError(0);
    HBITMAP bm = CreateDIBSection(dc, bi, usage, &bits, 0, 0);
    DWORD e = GetLastError();
    head("dib", b);
    out(bm ? "valid " : "null ");
    dec(e);
    out(bits == (void *)1 ? " untouched" : bits ? " bits" : " nobits");
    out("\n");
    if (!bm)
        return;
    obs_dibsection("dib-object", b, bm, bits);
    obs_sizes(b, bm);
    if (bits) {
        DIBSECTION ds;
        if (GetObjectW(bm, sizeof ds, &ds) == sizeof ds) {
            unsigned n = (unsigned)ds.dsBm.bmWidthBytes * (unsigned)ds.dsBm.bmHeight;
            unsigned nz = 0;
            for (unsigned i = 0; i < n && i < (1u << 20); i++)
                nz += ((unsigned char *)bits)[i] != 0;
            obs("dib-nonzero-bytes", b, nz);
        }
    }
    RE("dib-delete", b, DeleteObject(bm));
}

static void family_dibs(void) {
    static DWORD pal[256];
    for (int i = 0; i < 256; i++)
        pal[i] = (DWORD)(i * 0x010101);
    DWORD m565[] = {0xF800, 0x07E0, 0x001F}, m555[] = {0x7C00, 0x03E0, 0x001F}, m888[] = {0xFF0000, 0xFF00, 0xFF},
          mbgr[] = {0xFF, 0xFF00, 0xFF0000}, mgap[] = {0xF0F0, 0x0F00, 0x000F}, mzero[] = {0, 0, 0},
          moverlap[] = {0xFF00, 0xFF00, 0xFF};
    WORD idx[16] = {0, 1, 2, 3};
    HDC screen = GetDC(0);
    int depths[] = {1, 4, 8, 16, 24, 32};
    for (unsigned i = 0; i < 6; i++) {
        char k[16] = "rgb-";
        const char *n = num(depths[i]);
        unsigned j = 4;
        while (*n)
            k[j++] = *n++;
        k[j] = 0;
        dib_case(k, 40, 5, 3, 1, (WORD)depths[i], BI_RGB, 0, pal, depths[i] <= 8 ? 1u << depths[i] : 0, DIB_RGB_COLORS,
                 0);
        k[j] = 't';
        k[j + 1] = 'd';
        k[j + 2] = 0;
        dib_case(k, 40, 5, -3, 1, (WORD)depths[i], BI_RGB, 0, pal, depths[i] <= 8 ? 1u << depths[i] : 0,
                 DIB_RGB_COLORS, 0);
    }
    dib_case("bf16-565", 40, 5, 3, 1, 16, BI_BITFIELDS, 0, m565, 3, DIB_RGB_COLORS, 0);
    dib_case("bf16-555", 40, 5, 3, 1, 16, BI_BITFIELDS, 0, m555, 3, DIB_RGB_COLORS, 0);
    dib_case("bf16-gap", 40, 5, 3, 1, 16, BI_BITFIELDS, 0, mgap, 3, DIB_RGB_COLORS, 0);
    dib_case("bf16-zero", 40, 5, 3, 1, 16, BI_BITFIELDS, 0, mzero, 3, DIB_RGB_COLORS, 0);
    dib_case("bf32-888", 40, 5, 3, 1, 32, BI_BITFIELDS, 0, m888, 3, DIB_RGB_COLORS, 0);
    dib_case("bf32-bgr", 40, 5, 3, 1, 32, BI_BITFIELDS, 0, mbgr, 3, DIB_RGB_COLORS, 0);
    dib_case("bf32-overlap", 40, 5, 3, 1, 32, BI_BITFIELDS, 0, moverlap, 3, DIB_RGB_COLORS, 0);
    dib_case("bf24", 40, 5, 3, 1, 24, BI_BITFIELDS, 0, m888, 3, DIB_RGB_COLORS, 0);
    dib_case("bf8", 40, 5, 3, 1, 8, BI_BITFIELDS, 0, m888, 3, DIB_RGB_COLORS, 0);
    dib_case("v4-565", sizeof(BITMAPV4HEADER), 5, 3, 1, 16, BI_BITFIELDS, 0, m565, 3, DIB_RGB_COLORS, 0);
    dib_case("v5-32", sizeof(BITMAPV5HEADER), 5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("v5-bf32", sizeof(BITMAPV5HEADER), 5, 3, 1, 32, BI_BITFIELDS, 0, mbgr, 3, DIB_RGB_COLORS, 0);
    dib_case("hdr-12", 12, 5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("hdr-39", 39, 5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("hdr-41", 41, 5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("hdr-52", 52, 5, 3, 1, 16, BI_BITFIELDS, 0, m565, 3, DIB_RGB_COLORS, 0);
    dib_case("hdr-0", 0, 5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("planes0", 40, 5, 3, 0, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("planes2", 40, 5, 3, 2, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("bpp0", 40, 5, 3, 1, 0, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("bpp2", 40, 5, 3, 1, 2, BI_RGB, 0, pal, 4, DIB_RGB_COLORS, 0);
    dib_case("bpp48", 40, 5, 3, 1, 48, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("width0", 40, 0, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("height0", 40, 5, 0, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("width-negative", 40, -5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("used-300", 40, 5, 3, 1, 8, BI_RGB, 300, pal, 256, DIB_RGB_COLORS, 0);
    dib_case("used-2", 40, 5, 3, 1, 8, BI_RGB, 2, pal, 2, DIB_RGB_COLORS, 0);
    dib_case("used-32bpp", 40, 5, 3, 1, 32, BI_RGB, 7, pal, 7, DIB_RGB_COLORS, 0);
    dib_case("rle8", 40, 5, 3, 1, 8, BI_RLE8, 0, pal, 256, DIB_RGB_COLORS, 0);
    dib_case("jpeg", 40, 5, 3, 1, 0, BI_JPEG, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("comp-9", 40, 5, 3, 1, 32, 9, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("pal-colors-nodc", 40, 5, 3, 1, 8, BI_RGB, 4, (const DWORD *)idx, 2, DIB_PAL_COLORS, 0);
    dib_case("pal-colors-screen", 40, 5, 3, 1, 8, BI_RGB, 4, (const DWORD *)idx, 2, DIB_PAL_COLORS, screen);
    dib_case("usage-5", 40, 5, 3, 1, 32, BI_RGB, 0, 0, 0, 5, 0);
    dib_case("screen-dc", 40, 5, 3, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, screen);
    dib_case("huge", 40, 65536, 65536, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("overflow", 40, 0x7FFFFFFF, 2, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("overflow-height", 40, 2, -0x7FFFFFFF, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    dib_case("big-ok", 40, 4096, 4096, 1, 32, BI_RGB, 0, 0, 0, DIB_RGB_COLORS, 0);
    // A NULL BITMAPINFO and a NULL bits pointer.
    SetLastError(0);
    obs_h("dib-null-info", "", CreateDIBSection(0, 0, DIB_RGB_COLORS, 0, 0, 0), GetLastError());
    SetLastError(0);
    HBITMAP nb = CreateDIBSection(0, mkinfo(40, 4, 4, 1, 32, BI_RGB, 0, 0, 0), DIB_RGB_COLORS, 0, 0, 0);
    obs_h("dib-null-bits", "", nb, GetLastError());
    obs_dibsection("dib-null-bits-object", "", nb, 0);
    DeleteObject(nb);
    ReleaseDC(0, screen);
}

// ------------------------------------------------------------ pixels

static const DWORD ROPS[] = {SRCCOPY,    SRCPAINT,   SRCAND,     SRCINVERT,  SRCERASE,   NOTSRCCOPY, NOTSRCERASE,
                             MERGECOPY,  MERGEPAINT, PATCOPY,    PATPAINT,   PATINVERT,  DSTINVERT,  BLACKNESS,
                             WHITENESS,  0x00E20746, 0x00B8074A, 0x00CC1234, 0x40CC0020, 0x80CC0020, 0x00AA0029,
                             0x01CC0020, 0x00CC0000, 0x00690000};

static void family_pixels(void) {
    Surf d, s;
    if (!surf(&d, 8, 4) || !surf(&s, 8, 4))
        return;
    HBRUSH br = CreateSolidBrush(0x00336699);
    HBRUSH br2 = CreateSolidBrush(0x00C0FFEE);
    HGDIOBJ oldbr = SelectObject(d.dc, br);

    // FillRect.
    RECT r;
    solid(&d, 0xAA112233);
    r = rc(1, 1, 4, 3);
    RE("fill", "ret", FillRect(d.dc, &r, br2));
    dump("fill", "inner", &d);
    solid(&d, 0xAA112233);
    r = rc(-3, -2, 3, 2);
    FillRect(d.dc, &r, br2);
    dump("fill", "clipped", &d);
    solid(&d, 0xAA112233);
    r = rc(5, 3, 2, 1);
    RE("fill", "inverted-ret", FillRect(d.dc, &r, br2));
    dump("fill", "inverted", &d);
    solid(&d, 0xAA112233);
    r = rc(0, 0, 8, 4);
    RE("fill", "null-brush-ret", FillRect(d.dc, &r, (HBRUSH)GetStockObject(NULL_BRUSH)));
    dump("fill", "null-brush", &d);
    RE("fill", "color-index-ret", FillRect(d.dc, &r, (HBRUSH)(COLOR_WINDOW + 1)));
    dump("fill", "color-index", &d);
    RE("fill", "garbage-brush-ret", FillRect(d.dc, &r, (HBRUSH)(ULONG_PTR)0x123456));
    RE("fill", "null-dc-ret", FillRect(0, &r, br2));
    RE("fill", "black-brush-ret", FillRect(d.dc, &r, (HBRUSH)GetStockObject(BLACK_BRUSH)));
    dump("fill", "black-brush", &d);

    // PatBlt with the selected brush.
    DWORD props[] = {PATCOPY, PATINVERT, DSTINVERT, BLACKNESS, WHITENESS, 0x00AF0229, 0x000F0001, SRCCOPY, 0x00FA0089};
    for (unsigned i = 0; i < sizeof props / sizeof props[0]; i++) {
        pattern(&d, 0xAA000000, 3);
        const char *k = num(i);
        RE("patblt-ret", k, PatBlt(d.dc, 1, 1, 5, 2, props[i]));
        dump("patblt", k, &d);
    }
    pattern(&d, 0xAA000000, 3);
    RE("patblt-negative-ret", "", PatBlt(d.dc, 6, 3, -4, -2, PATCOPY));
    dump("patblt", "negative", &d);
    pattern(&d, 0xAA000000, 3);
    RE("patblt-outside-ret", "", PatBlt(d.dc, 6, 2, 10, 10, PATCOPY));
    dump("patblt", "outside", &d);
    RE("patblt-null-dc-ret", "", PatBlt(0, 0, 0, 1, 1, PATCOPY));

    // BitBlt with every ROP: destination pattern, source pattern, brush.
    for (unsigned i = 0; i < sizeof ROPS / sizeof ROPS[0]; i++) {
        pattern(&d, 0xAA000000, 3);
        pattern(&s, 0x55000000, 11);
        const char *k = num(i);
        RE("bitblt-ret", k, BitBlt(d.dc, 1, 0, 6, 3, s.dc, 2, 1, ROPS[i]));
        dump("bitblt", k, &d);
    }
    // Source edges, destination edges, overlap within one DC, no source.
    pattern(&d, 0xAA000000, 3);
    pattern(&s, 0x55000000, 11);
    RE("bitblt-src-outside-ret", "", BitBlt(d.dc, 0, 0, 8, 4, s.dc, 4, 2, SRCCOPY));
    dump("bitblt", "src-outside", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-src-negative-ret", "", BitBlt(d.dc, 0, 0, 8, 4, s.dc, -3, -1, SRCCOPY));
    dump("bitblt", "src-negative", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-dst-outside-ret", "", BitBlt(d.dc, 5, 2, 8, 4, s.dc, 0, 0, SRCCOPY));
    dump("bitblt", "dst-outside", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-dst-negative-ret", "", BitBlt(d.dc, -2, -1, 8, 4, s.dc, 0, 0, SRCCOPY));
    dump("bitblt", "dst-negative", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-negative-width-ret", "", BitBlt(d.dc, 6, 3, -4, -2, s.dc, 5, 3, SRCCOPY));
    dump("bitblt", "negative-width", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-overlap-right-ret", "", BitBlt(d.dc, 2, 1, 6, 3, d.dc, 0, 0, SRCCOPY));
    dump("bitblt", "overlap-right", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-overlap-left-ret", "", BitBlt(d.dc, 0, 0, 6, 3, d.dc, 2, 1, SRCCOPY));
    dump("bitblt", "overlap-left", &d);
    pattern(&d, 0xAA000000, 3);
    RE("bitblt-nosrc-srccopy-ret", "", BitBlt(d.dc, 0, 0, 2, 2, 0, 0, 0, SRCCOPY));
    RE("bitblt-nosrc-patcopy-ret", "", BitBlt(d.dc, 0, 0, 2, 2, 0, 0, 0, PATCOPY));
    dump("bitblt", "nosrc", &d);
    RE("bitblt-null-dst-ret", "", BitBlt(0, 0, 0, 2, 2, s.dc, 0, 0, SRCCOPY));
    RE("bitblt-zero-size-ret", "", BitBlt(d.dc, 0, 0, 0, 0, s.dc, 0, 0, SRCCOPY));

    // StretchBlt (the default BLACKONWHITE stretch mode).
    Surf big;
    if (surf(&big, 12, 8)) {
        struct {
            int dx, dy, dw, dh, sx, sy, sw, sh;
            DWORD rop;
        } st[] = {
            {1, 1, 7, 5, 0, 0, 3, 2, SRCCOPY},   {0, 0, 3, 2, 0, 0, 7, 5, SRCCOPY},    {9, 1, -7, 5, 0, 0, 3, 2, SRCCOPY},
            {1, 6, 7, -5, 0, 0, 3, 2, SRCCOPY},  {1, 1, 7, 5, 3, 0, -3, 2, SRCCOPY},   {0, 0, 12, 8, 0, 0, 8, 4, SRCCOPY},
            {0, 0, 5, 3, 0, 0, 8, 4, SRCCOPY},   {2, 2, 4, 3, 1, 1, 4, 3, SRCCOPY},    {1, 1, 7, 5, 0, 0, 3, 2, SRCINVERT},
            {0, 0, 12, 8, 6, 2, 4, 4, SRCCOPY},  {-4, -2, 12, 8, 0, 0, 8, 4, SRCCOPY}, {0, 0, 11, 7, 0, 0, 3, 3, SRCCOPY},
            {0, 0, 2, 1, 0, 0, 8, 4, SRCCOPY},   {1, 1, 0, 5, 0, 0, 3, 2, SRCCOPY},    {1, 1, 7, 5, 0, 0, 3, 2, PATCOPY},
        };
        HGDIOBJ ob = SelectObject(big.dc, br);
        for (unsigned i = 0; i < sizeof st / sizeof st[0]; i++) {
            pattern(&big, 0xAA000000, 3);
            pattern(&s, 0x55000000, 11);
            const char *k = num(i);
            RE("stretch-ret", k,
               StretchBlt(big.dc, st[i].dx, st[i].dy, st[i].dw, st[i].dh, s.dc, st[i].sx, st[i].sy, st[i].sw, st[i].sh,
                          st[i].rop));
            dump("stretch", k, &big);
        }
        SelectObject(big.dc, ob);
        // Which source pixels each destination pixel takes (BLACKONWHITE
        // ANDs them): source pixel i is ~(1 << i), so a result names them.
        Surf row;
        if (surf(&row, 12, 12)) {
            for (int dir = 0; dir < 2; dir++)
                for (int n = 1; n <= 11; n++) {
                    for (int i = 0; i < 12 * 12; i++)
                        row.px[i] = 0;
                    for (int i = 0; i < (dir ? 4 : 8); i++)
                        s.px[dir ? i * 8 : i] = 0x00FFFFFF & ~(1u << i);
                    flush();
                    if (dir)
                        StretchBlt(row.dc, 0, 0, 1, n, s.dc, 0, 0, 1, 4, SRCCOPY);
                    else
                        StretchBlt(row.dc, 0, 0, n, 1, s.dc, 0, 0, 8, 1, SRCCOPY);
                    flush();
                    head(dir ? "stretch-col" : "stretch-row", num(n));
                    for (int i = 0; i < n; i++) {
                        put_word(row.px[dir ? i * 12 : i] ^ 0x00FFFFFF, 6);
                        out(" ");
                    }
                    out("\n");
                    // Mirrored destination.
                    for (int i = 0; i < 12 * 12; i++)
                        row.px[i] = 0;
                    if (dir)
                        StretchBlt(row.dc, 0, n, 1, -n, s.dc, 0, 0, 1, 4, SRCCOPY);
                    else
                        StretchBlt(row.dc, n, 0, -n, 1, s.dc, 0, 0, 8, 1, SRCCOPY);
                    flush();
                    head(dir ? "stretch-col-mirror" : "stretch-row-mirror", num(n));
                    for (int i = 0; i < n; i++) {
                        put_word(row.px[dir ? i * 12 : i] ^ 0x00FFFFFF, 6);
                        out(" ");
                    }
                    out("\n");
                }
            unsurf(&row);
        }
        unsurf(&big);
    }
    SelectObject(d.dc, oldbr);
    DeleteObject(br);
    DeleteObject(br2);
    unsurf(&d);
    unsurf(&s);
}

// ------------------------------------------------------------ formats

/// A DIB section of depth `bpp` (masks for BI_BITFIELDS), `w` by `h`
/// top-down, in its own memory DC; its bits filled with `fillbyte(i)`.
typedef struct {
    HDC dc;
    HBITMAP bm, old;
    unsigned char *bits;
    int stride, h;
} Fmt;

static int fmt(Fmt *f, int w, int h, WORD bpp, const DWORD *masks, const DWORD *pal, unsigned npal) {
    zero(f, sizeof *f);
    BITMAPINFO *bi = mkinfo(40, w, -h, 1, bpp, masks ? BI_BITFIELDS : BI_RGB, 0, masks ? masks : pal,
                            masks ? 3 : npal);
    void *bits = 0;
    f->bm = CreateDIBSection(0, bi, DIB_RGB_COLORS, &bits, 0, 0);
    if (!f->bm)
        return 0;
    f->dc = CreateCompatibleDC(0);
    f->old = (HBITMAP)SelectObject(f->dc, f->bm);
    f->bits = (unsigned char *)bits;
    f->stride = ((w * bpp + 31) / 32) * 4;
    f->h = h;
    return 1;
}

static void unfmt(Fmt *f) {
    SelectObject(f->dc, f->old);
    DeleteDC(f->dc);
    DeleteObject(f->bm);
}

static void fmt_fill(Fmt *f, unsigned seed) {
    flush();
    for (int i = 0; i < f->stride * f->h; i++)
        f->bits[i] = (unsigned char)((unsigned)i * 29u + seed);
}

static void family_formats(void) {
    static DWORD pal[256];
    for (int i = 0; i < 256; i++)
        pal[i] = (DWORD)(((i * 7) & 0xff) << 16 | ((i * 13) & 0xff) << 8 | ((i * 31) & 0xff));
    DWORD pal2[2] = {0x000000FF, 0x0000FF00};
    DWORD m565[] = {0xF800, 0x07E0, 0x001F}, m555[] = {0x7C00, 0x03E0, 0x001F}, m888[] = {0xFF0000, 0xFF00, 0xFF},
          mbgr[] = {0xFF, 0xFF00, 0xFF0000};
    struct {
        const char *name;
        WORD bpp;
        const DWORD *masks;
        const DWORD *pal;
        unsigned npal;
    } F[] = {
        {"1", 1, 0, pal2, 2},   {"4", 4, 0, pal, 16},       {"8", 8, 0, pal, 256},          {"16", 16, 0, 0, 0},
        {"565", 16, m565, 0, 0}, {"555bf", 16, m555, 0, 0}, {"24", 24, 0, 0, 0},            {"32", 32, 0, 0, 0},
        {"32bf", 32, m888, 0, 0}, {"32bgr", 32, mbgr, 0, 0}, {"1bw", 1, 0, 0, 0},
    };
    Surf d;
    if (!surf(&d, 6, 3))
        return;
    HBRUSH br = CreateSolidBrush(0x00336699);
    for (unsigned i = 0; i < sizeof F / sizeof F[0]; i++) {
        static DWORD bw[2] = {0x00000000, 0x00FFFFFF};
        Fmt f;
        const DWORD *p = F[i].pal;
        unsigned np = F[i].npal;
        if (F[i].bpp == 1 && !p) {
            p = bw;
            np = 2;
        }
        if (!fmt(&f, 6, 3, F[i].bpp, F[i].masks, p, np)) {
            obs("format-failed", F[i].name, GetLastError());
            continue;
        }
        // From this format to 32 bpp.
        fmt_fill(&f, 7);
        solid(&d, 0xAA112233);
        RE("from-ret", F[i].name, BitBlt(d.dc, 0, 0, 6, 3, f.dc, 0, 0, SRCCOPY));
        dump("from", F[i].name, &d);
        // From 32 bpp to this format.
        pattern(&d, 0x55000000, 5);
        d.px[0] = 0x00FFFFFF;
        d.px[1] = 0x00000000;
        d.px[2] = 0x000000FF;
        d.px[3] = 0x0000FF00;
        d.px[4] = 0x00FE0001;
        d.px[5] = 0x00808080;
        fmt_fill(&f, 1);
        RE("to-ret", F[i].name, BitBlt(f.dc, 0, 0, 6, 3, d.dc, 0, 0, SRCCOPY));
        flush();
        obs_raw("to", F[i].name, f.bits, (unsigned)(f.stride * f.h));
        // A brush into this format.
        fmt_fill(&f, 1);
        RECT r = rc(1, 0, 5, 2);
        FillRect(f.dc, &r, br);
        flush();
        obs_raw("brush-to", F[i].name, f.bits, (unsigned)(f.stride * f.h));
        unfmt(&f);
    }

    // A monochrome DDB: from it, to it (white is the default background).
    static const unsigned char mono[8] = {0xA5, 0, 0x3C, 0, 0xF0, 0};
    HBITMAP mb = CreateBitmap(6, 3, 1, 1, mono);
    HDC mdc = CreateCompatibleDC(0);
    HGDIOBJ om = SelectObject(mdc, mb);
    solid(&d, 0xAA112233);
    RE("mono-from-ret", "", BitBlt(d.dc, 0, 0, 6, 3, mdc, 0, 0, SRCCOPY));
    dump("mono-from", "", &d);
    pattern(&d, 0, 9);
    d.px[0] = 0x00FFFFFF;
    d.px[1] = 0x00FFFFFE;
    d.px[2] = 0x00000000;
    d.px[7] = 0x00FFFFFF;
    RE("mono-to-ret", "", BitBlt(mdc, 0, 0, 6, 3, d.dc, 0, 0, SRCCOPY));
    {
        static unsigned char back[64];
        BITMAPINFO bi;
        info32(&bi, 6, -3);
        zero(back, sizeof back);
        SelectObject(mdc, om);
        RE("mono-to-getdibits", "", GetDIBits(d.dc, mb, 0, 3, back, &bi, DIB_RGB_COLORS));
        obs_px("mono-to", "", (DWORD *)back, 6, 3);
        SelectObject(mdc, mb);
    }
    RECT r = rc(0, 0, 6, 3);
    FillRect(mdc, &r, br);
    SelectObject(mdc, om);
    {
        static unsigned char back[64];
        BITMAPINFO bi;
        info32(&bi, 6, -3);
        GetDIBits(d.dc, mb, 0, 3, back, &bi, DIB_RGB_COLORS);
        obs_px("mono-brush", "", (DWORD *)back, 6, 3);
        static const DWORD whites[] = {0x00FFFFFF, 0x00808080, 0x00C0C0C0, 0x007F7F7F, 0x00000000};
        for (unsigned i = 0; i < 5; i++) {
            HBRUSH b2 = CreateSolidBrush(whites[i]);
            SelectObject(mdc, mb);
            FillRect(mdc, &r, b2);
            SelectObject(mdc, om);
            GetDIBits(d.dc, mb, 0, 3, back, &bi, DIB_RGB_COLORS);
            obs_px("mono-brush-gray", num(i), (DWORD *)back, 1, 1);
            DeleteObject(b2);
        }
    }
    {
        // Solid brushes in an 8x8 monochrome bitmap.
        static const DWORD cols[] = {0x00808080, 0x00C0C0C0, 0x00404040, 0x00336699, 0x000000FF, 0x00FF0000,
                                     0x0000FF00, 0x00F0F0F0, 0x00101010, 0x007F7F7F, 0x00FEFEFE, 0x00010101};
        HBITMAP m8 = CreateBitmap(8, 8, 1, 1, 0);
        HDC m8dc = CreateCompatibleDC(0);
        for (unsigned i = 0; i < sizeof cols / sizeof cols[0]; i++) {
            HGDIOBJ o8 = SelectObject(m8dc, m8);
            HBRUSH b2 = CreateSolidBrush(cols[i]);
            RECT r8 = rc(0, 0, 8, 8);
            FillRect(m8dc, &r8, b2);
            DeleteObject(b2);
            SelectObject(m8dc, o8);
            static unsigned char back[256];
            BITMAPINFO bi;
            info32(&bi, 8, -8);
            GetDIBits(d.dc, m8, 0, 8, back, &bi, DIB_RGB_COLORS);
            head("mono-dither", num(i));
            for (int k = 0; k < 64; k++)
                out(((DWORD *)back)[k] ? "1" : "0");
            out("\n");
        }
        DeleteDC(m8dc);
        DeleteObject(m8);
    }
    DeleteDC(mdc);
    DeleteObject(mb);
    // A DDB compatible with the screen.
    HDC screen = GetDC(0);
    HBITMAP sb = CreateCompatibleBitmap(screen, 6, 3);
    HDC sdc = CreateCompatibleDC(screen);
    HGDIOBJ os = SelectObject(sdc, sb);
    pattern(&d, 0x55000000, 5);
    BitBlt(sdc, 0, 0, 6, 3, d.dc, 0, 0, SRCCOPY);
    solid(&d, 0xAA112233);
    BitBlt(d.dc, 0, 0, 6, 3, sdc, 0, 0, SRCCOPY);
    dump("screen-ddb-roundtrip", "", &d);
    SelectObject(sdc, os);
    DeleteDC(sdc);
    DeleteObject(sb);
    ReleaseDC(0, screen);
    DeleteObject(br);
    unsurf(&d);
}

// ------------------------------------------------------------ DIB transfers

static unsigned char dbits[4096];
static unsigned char dinfo[sizeof(BITMAPINFOHEADER) + 256 * 4];

static BITMAPINFO *packed(LONG w, LONG h, WORD bpp, DWORD comp, const DWORD *extra, unsigned n) {
    zero(dinfo, sizeof dinfo);
    BITMAPINFOHEADER *b = (BITMAPINFOHEADER *)dinfo;
    b->biSize = sizeof *b;
    b->biWidth = w;
    b->biHeight = h;
    b->biPlanes = 1;
    b->biBitCount = bpp;
    b->biCompression = comp;
    for (unsigned i = 0; i < n; i++)
        ((DWORD *)(dinfo + sizeof *b))[i] = extra[i];
    for (unsigned i = 0; i < sizeof dbits; i++)
        dbits[i] = (unsigned char)(i * 17u + 3u);
    return (BITMAPINFO *)dinfo;
}

static void family_dibits(void) {
    Surf d;
    if (!surf(&d, 8, 6))
        return;
    static DWORD pal[256];
    for (int i = 0; i < 256; i++)
        pal[i] = (DWORD)(((i * 7) & 0xff) << 16 | ((i * 13) & 0xff) << 8 | ((i * 31) & 0xff));
    DWORD m565[] = {0xF800, 0x07E0, 0x001F};

    // SetDIBitsToDevice(x, y, w, h, xs, ys, start, lines).
    struct {
        LONG bw, bh;
        WORD bpp;
        int x, y, w, h, xs, ys, start, lines;
    } sd[] = {
        {4, 3, 32, 1, 1, 4, 3, 0, 0, 0, 3},    {4, -3, 32, 1, 1, 4, 3, 0, 0, 0, 3},  {4, 3, 32, 1, 1, 4, 3, 0, 0, 1, 1},
        {4, 3, 32, 1, 1, 4, 3, 0, 0, 1, 2},    {4, 3, 32, 0, 0, 3, 2, 1, 1, 0, 3},   {4, 3, 32, 0, 0, 4, 3, 0, 0, 0, 5},
        {4, -3, 32, 0, 0, 4, 3, 0, 0, 1, 1},   {4, 3, 24, 1, 1, 4, 3, 0, 0, 0, 3},   {4, 3, 8, 1, 1, 4, 3, 0, 0, 0, 3},
        {4, 3, 16, 1, 1, 4, 3, 0, 0, 0, 3},    {4, 3, 32, -2, -1, 4, 3, 0, 0, 0, 3}, {4, 3, 32, 6, 4, 4, 3, 0, 0, 0, 3},
        {4, 3, 32, 0, 0, 6, 5, 0, 0, 0, 3},    {4, 3, 1, 1, 1, 4, 3, 0, 0, 0, 3},    {4, 3, 32, 1, 1, 4, 3, 0, 0, 3, 3},
        {4, 3, 32, 1, 1, 4, 3, 0, 0, 0, 0},
    };
    for (unsigned i = 0; i < sizeof sd / sizeof sd[0]; i++) {
        BITMAPINFO *bi = packed(sd[i].bw, sd[i].bh, sd[i].bpp, BI_RGB, pal, sd[i].bpp <= 8 ? 1u << sd[i].bpp : 0);
        solid(&d, 0xAA112233);
        const char *k = num(i);
        RE("setdibits-ret", k,
           SetDIBitsToDevice(d.dc, sd[i].x, sd[i].y, (DWORD)sd[i].w, (DWORD)sd[i].h, sd[i].xs, sd[i].ys,
                             (UINT)sd[i].start, (UINT)sd[i].lines, dbits, bi, DIB_RGB_COLORS));
        dump("setdibits", k, &d);
    }
    {
        BITMAPINFO *bi = packed(4, 3, 16, BI_BITFIELDS, m565, 3);
        solid(&d, 0xAA112233);
        RE("setdibits-565-ret", "", SetDIBitsToDevice(d.dc, 1, 1, 4, 3, 0, 0, 0, 3, dbits, bi, DIB_RGB_COLORS));
        dump("setdibits-565", "", &d);
        RE("setdibits-null-bits", "", SetDIBitsToDevice(d.dc, 1, 1, 4, 3, 0, 0, 0, 3, 0, bi, DIB_RGB_COLORS));
        RE("setdibits-null-info", "", SetDIBitsToDevice(d.dc, 1, 1, 4, 3, 0, 0, 0, 3, dbits, 0, DIB_RGB_COLORS));
        bi->bmiHeader.biSize = 39;
        RE("setdibits-bad-header", "", SetDIBitsToDevice(d.dc, 1, 1, 4, 3, 0, 0, 0, 3, dbits, bi, DIB_RGB_COLORS));
        RE("setdibits-null-dc", "",
           SetDIBitsToDevice(0, 1, 1, 4, 3, 0, 0, 0, 3, dbits, packed(4, 3, 32, BI_RGB, 0, 0), DIB_RGB_COLORS));
    }

    // StretchDIBits(x, y, w, h, xs, ys, ws, hs).
    struct {
        LONG bw, bh;
        WORD bpp;
        int x, y, w, h, xs, ys, ws, hs;
        DWORD rop;
    } sx[] = {
        {4, 3, 32, 1, 1, 4, 3, 0, 0, 4, 3, SRCCOPY},  {4, -3, 32, 1, 1, 4, 3, 0, 0, 4, 3, SRCCOPY},
        {4, 3, 32, 0, 0, 8, 6, 0, 0, 4, 3, SRCCOPY},  {4, 3, 32, 0, 0, 3, 2, 0, 0, 4, 3, SRCCOPY},
        {4, 3, 32, 5, 1, -4, 3, 0, 0, 4, 3, SRCCOPY}, {4, 3, 32, 1, 4, 4, -3, 0, 0, 4, 3, SRCCOPY},
        {4, 3, 32, 1, 1, 2, 2, 1, 1, 2, 2, SRCCOPY},  {4, 3, 32, 1, 1, 4, 3, 0, 0, 4, 3, SRCINVERT},
        {4, 3, 24, 1, 1, 4, 3, 0, 0, 4, 3, SRCCOPY},  {4, 3, 8, 0, 0, 8, 6, 0, 0, 4, 3, SRCCOPY},
        {4, 3, 1, 0, 0, 8, 6, 0, 0, 4, 3, SRCCOPY},   {4, 3, 32, 1, 1, 4, 3, 2, 1, 4, 3, SRCCOPY},
        {4, 3, 32, 1, 1, 4, 3, 0, 0, 0, 3, SRCCOPY},  {4, -3, 32, 0, 0, 8, 6, 1, 0, 2, 2, SRCCOPY},
        {4, 3, 32, 1, 1, 4, 3, 0, 0, 4, 3, PATCOPY},  {4, 3, 16, 1, 1, 4, 3, 0, 0, 4, 3, SRCCOPY},
    };
    for (unsigned i = 0; i < sizeof sx / sizeof sx[0]; i++) {
        BITMAPINFO *bi = packed(sx[i].bw, sx[i].bh, sx[i].bpp, BI_RGB, pal, sx[i].bpp <= 8 ? 1u << sx[i].bpp : 0);
        solid(&d, 0xAA112233);
        const char *k = num(i);
        RE("stretchdib-ret", k,
           StretchDIBits(d.dc, sx[i].x, sx[i].y, sx[i].w, sx[i].h, sx[i].xs, sx[i].ys, sx[i].ws, sx[i].hs, dbits, bi,
                         DIB_RGB_COLORS, sx[i].rop));
        dump("stretchdib", k, &d);
    }
    RE("stretchdib-null-bits", "",
       StretchDIBits(d.dc, 0, 0, 4, 3, 0, 0, 4, 3, 0, packed(4, 3, 32, BI_RGB, 0, 0), DIB_RGB_COLORS, SRCCOPY));
    RE("stretchdib-null-info", "", StretchDIBits(d.dc, 0, 0, 4, 3, 0, 0, 4, 3, dbits, 0, DIB_RGB_COLORS, SRCCOPY));
    RE("stretchdib-usage-7", "",
       StretchDIBits(d.dc, 0, 0, 4, 3, 0, 0, 4, 3, dbits, packed(4, 3, 32, BI_RGB, 0, 0), 7, SRCCOPY));

    // GetDIBits: SDL's format query on the screen, then pixel reads.
    HDC screen = GetDC(0);
    HBITMAP one = CreateCompatibleBitmap(screen, 1, 1);
    static unsigned char q[sizeof(BITMAPINFOHEADER) + 256 * 4];
    zero(q, sizeof q);
    BITMAPINFOHEADER *qh = (BITMAPINFOHEADER *)q;
    qh->biSize = sizeof *qh;
    RE("getdibits-query-ret", "", GetDIBits(screen, one, 0, 0, 0, (BITMAPINFO *)q, DIB_RGB_COLORS));
    obs_raw("getdibits-query-header", "", q, sizeof *qh + 16);
    RE("getdibits-query2-ret", "", GetDIBits(screen, one, 0, 0, 0, (BITMAPINFO *)q, DIB_RGB_COLORS));
    obs_raw("getdibits-query2-header", "", q, sizeof *qh + 16);
    zero(q, sizeof q);
    qh->biSize = sizeof *qh;
    qh->biBitCount = 32;
    RE("getdibits-query32-ret", "", GetDIBits(screen, one, 0, 0, 0, (BITMAPINFO *)q, DIB_RGB_COLORS));
    obs_raw("getdibits-query32-header", "", q, sizeof *qh + 16);
    DeleteObject(one);

    pattern(&d, 0x55000000, 13);
    struct {
        LONG h;
        WORD bpp;
        UINT start, lines;
    } gd[] = {{6, 32, 0, 6}, {-6, 32, 0, 6}, {6, 32, 1, 2}, {-6, 32, 1, 2}, {6, 24, 0, 6},
              {6, 16, 0, 6}, {6, 32, 0, 9}, {6, 32, 7, 2},  {6, 1, 0, 6},   {6, 8, 0, 6},
              {6, 32, 6, 1}, {6, 32, 5, 5}, {6, 32, 0, 0},  {-6, 32, 5, 5}, {-6, 32, 7, 2},
              {3, 32, 0, 6}, {-3, 32, 0, 6}, {6, 4, 0, 6}};
    for (unsigned i = 0; i < sizeof gd / sizeof gd[0]; i++) {
        zero(q, sizeof q);
        qh->biSize = sizeof *qh;
        qh->biWidth = 8;
        qh->biHeight = gd[i].h;
        qh->biPlanes = 1;
        qh->biBitCount = gd[i].bpp;
        fill(dbits, 512, 0xEE);
        const char *k = num(i);
        RE("getdibits-ret", k, GetDIBits(d.dc, d.bm, gd[i].start, gd[i].lines, dbits, (BITMAPINFO *)q, DIB_RGB_COLORS));
        obs_raw("getdibits", k, dbits, 8 * 6 * 4 + 8);
        obs_raw("getdibits-header", k, q, sizeof *qh + (gd[i].bpp <= 8 ? 8 : 0));
    }
    {
        // The bitmap not selected in any DC; a garbage handle; a bad header.
        HBITMAP nb = CreateCompatibleBitmap(screen, 4, 2);
        zero(q, sizeof q);
        qh->biSize = sizeof *qh;
        qh->biWidth = 4;
        qh->biHeight = 2;
        qh->biPlanes = 1;
        qh->biBitCount = 32;
        RE("getdibits-unselected-ret", "", GetDIBits(screen, nb, 0, 2, dbits, (BITMAPINFO *)q, DIB_RGB_COLORS));
        obs_raw("getdibits-unselected", "", dbits, 32);
        RE("getdibits-garbage", "", GetDIBits(screen, (HBITMAP)(ULONG_PTR)0x1234, 0, 2, dbits, (BITMAPINFO *)q, 0));
        qh->biSize = 39;
        RE("getdibits-bad-header", "", GetDIBits(screen, nb, 0, 2, dbits, (BITMAPINFO *)q, DIB_RGB_COLORS));
        qh->biSize = sizeof *qh;
        RE("getdibits-null-dc", "", GetDIBits(0, nb, 0, 2, dbits, (BITMAPINFO *)q, DIB_RGB_COLORS));
        DeleteObject(nb);
    }
    ReleaseDC(0, screen);
    unsurf(&d);
}

// ------------------------------------------------------------ window

#define WW 16
#define WH 12

static HINSTANCE inst;
static int paint_mode;       // 0 DefWindowProc, 1 fill, 2 begin/end only, 3 ignore
static HBRUSH paint_brush;   // what mode 1 fills the whole client with
static PAINTSTRUCT last_ps;  // the last BeginPaint's
static HDC last_erase_dc;

static CRITICAL_SECTION tlock;
static char tbuf[4096];
static unsigned tlen;

static void tr(const char *s) {
    EnterCriticalSection(&tlock);
    while (*s && tlen < sizeof tbuf - 2)
        tbuf[tlen++] = *s++;
    tbuf[tlen++] = ' ';
    LeaveCriticalSection(&tlock);
}

static void obs_trace(const char *a, const char *b) {
    head(a, b);
    EnterCriticalSection(&tlock);
    if (!tlen)
        out("-");
    out_n(tbuf, tlen);
    tlen = 0;
    LeaveCriticalSection(&tlock);
    out("\n");
}

static void tr_msg(UINT m) {
    switch (m) {
    case WM_PAINT:
        tr("paint");
        break;
    case WM_ERASEBKGND:
        tr("erase");
        break;
    case WM_NCPAINT:
        tr("ncpaint");
        break;
    case WM_SIZE:
        tr("size");
        break;
    case WM_SHOWWINDOW:
        tr("showwindow");
        break;
    case WM_WINDOWPOSCHANGED:
        tr("poschanged");
        break;
    case WM_SYNCPAINT:
        tr("syncpaint");
        break;
    default:
        break;
    }
}

static LRESULT CALLBACK wproc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    tr_msg(m);
    if (m == WM_ERASEBKGND) {
        last_erase_dc = (HDC)wp;
        LRESULT r = DefWindowProcW(h, m, wp, lp);
        tr(r ? "erased" : "not-erased");
        return r;
    }
    if (m == WM_PAINT) {
        if (paint_mode == 0)
            return DefWindowProcW(h, m, wp, lp);
        if (paint_mode == 3)
            return 0;
        zero(&last_ps, sizeof last_ps);
        HDC dc = BeginPaint(h, &last_ps);
        tr(dc ? "begin" : "begin-null");
        if (dc && paint_mode == 1) {
            RECT r = rc(0, 0, WW, WH);
            FillRect(dc, &r, paint_brush);
        }
        EndPaint(h, &last_ps);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

/// Dispatch what is queued, at most 200 messages (a WM_PAINT nobody
/// validates comes back forever).
static void pump(void) {
    MSG msg;
    for (int i = 0; i < 200 && PeekMessageW(&msg, 0, 0, 0, PM_REMOVE); i++)
        DispatchMessageW(&msg);
}

/// Is a WM_PAINT waiting (without taking it)?
static int paint_pending(HWND h) {
    MSG msg;
    return PeekMessageW(&msg, h, WM_PAINT, WM_PAINT, PM_NOREMOVE) != 0;
}

static void obs_update(const char *a, const char *b, HWND h) {
    RECT r;
    fill(&r, sizeof r, 0xEE);
    SetLastError(0);
    BOOL ret = GetUpdateRect(h, &r, FALSE);
    DWORD e = GetLastError();
    HRGN rg = CreateRectRgn(0, 0, 0, 0);
    SetLastError(0);
    int type = GetUpdateRgn(h, rg, FALSE);
    DWORD e2 = GetLastError();
    DeleteObject(rg);
    head(a, b);
    dec(ret);
    out(" ");
    dec(e);
    out(" ");
    dec(r.left);
    out(",");
    dec(r.top);
    out(",");
    dec(r.right);
    out(",");
    dec(r.bottom);
    out(" rgn=");
    dec(type);
    out(" ");
    dec(e2);
    out(" pending=");
    out(yn(paint_pending(h)));
    out("\n");
}

static void obs_ps(const char *a, const char *b) {
    head(a, b);
    out(last_ps.hdc ? "dc " : "nodc ");
    out("erase=");
    dec(last_ps.fErase);
    out(" ");
    dec(last_ps.rcPaint.left);
    out(",");
    dec(last_ps.rcPaint.top);
    out(",");
    dec(last_ps.rcPaint.right);
    out(",");
    dec(last_ps.rcPaint.bottom);
    out(" erase-dc=");
    out(!last_erase_dc ? "none" : last_erase_dc == last_ps.hdc ? "same" : "other");
    out("\n");
}

/// The client's pixels through GetDC and BitBlt into a DIB.
static void readback(const char *a, const char *b, HWND h) {
    Surf s;
    if (!surf(&s, WW, WH))
        return;
    solid(&s, 0xEEEEEEEE);
    HDC dc = GetDC(h);
    SetLastError(0);
    BOOL ok = BitBlt(s.dc, 0, 0, WW, WH, dc, 0, 0, SRCCOPY);
    DWORD e = GetLastError();
    ReleaseDC(h, dc);
    if (!ok)
        obs2("readback-failed", b, ok, e);
    dump(a, b, &s);
    unsurf(&s);
}

static HWND mkwin(const WCHAR *cls, DWORD style) {
    return CreateWindowExW(0, cls, L"m9 gdi", style, 40, 40, WW, WH, 0, 0, inst, 0);
}

static HDC other_dc;
static HWND other_hwnd;
static DWORD WINAPI other_thread(void *p) {
    (void)p;
    other_dc = GetDC(other_hwnd);
    HBRUSH b = CreateSolidBrush(0x0000C000);
    RECT r = rc(0, 0, 4, 4);
    FillRect(other_dc, &r, b);
    DeleteObject(b);
    return 0;
}

static void family_window(void) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wproc;
    wc.hInstance = inst;
    wc.hbrBackground = CreateSolidBrush(0x00336699);
    wc.lpszClassName = L"M9GdiBrush";
    obs("register-brush", "", RegisterClassExW(&wc) != 0);
    wc.hbrBackground = 0;
    wc.lpszClassName = L"M9GdiNoBrush";
    obs("register-nobrush", "", RegisterClassExW(&wc) != 0);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"M9GdiSysBrush";
    obs("register-sysbrush", "", RegisterClassExW(&wc) != 0);
    paint_brush = CreateSolidBrush(0x00102030);

    // A hidden window: no paint, its update region still kept.
    paint_mode = 1;
    HWND h = mkwin(L"M9GdiBrush", WS_POPUP);
    obs("created", "", h != 0);
    obs_trace("create-trace", "");
    RECT cr;
    fill(&cr, sizeof cr, 0xEE);
    RE("client-ret", "", GetClientRect(h, &cr));
    obs_rect("client", "", &cr);
    RE("client-invalid", "", GetClientRect((HWND)(ULONG_PTR)0x1234, &cr));
    obs_update("update-hidden-new", "", h);
    RECT r = rc(2, 2, 6, 6);
    RE("invalidate-hidden-ret", "", InvalidateRect(h, &r, TRUE));
    obs_update("update-hidden-invalidated", "", h);
    pump();
    obs_trace("hidden-pump-trace", "");
    RE("validate-null-ret", "", ValidateRect(h, 0));
    obs_update("update-hidden-validated", "", h);

    // Shown: the whole window becomes invalid.
    ShowWindow(h, SW_SHOWNA);
    obs_trace("show-trace", "");
    obs_update("update-shown", "", h);
    RE("updatewindow-ret", "", UpdateWindow(h));
    obs_trace("updatewindow-trace", "");
    obs_ps("updatewindow-ps", "");
    obs_update("update-after-paint", "", h);
    readback("pixels-after-paint", "", h);
    RE("updatewindow-valid-ret", "", UpdateWindow(h));
    obs_trace("updatewindow-valid-trace", "");

    // Update regions.
    r = rc(2, 3, 6, 7);
    RE("invalidate-ret", "", InvalidateRect(h, &r, TRUE));
    obs_update("update-one", "", h);
    r = rc(10, 8, 14, 11);
    InvalidateRect(h, &r, FALSE);
    obs_update("update-two", "", h);
    r = rc(2, 3, 6, 7);
    RE("validate-ret", "", ValidateRect(h, &r));
    obs_update("update-validated-one", "", h);
    r = rc(-5, -5, 3, 3);
    InvalidateRect(h, &r, FALSE);
    obs_update("update-clipped", "", h);
    r = rc(20, 20, 30, 30);
    ValidateRect(h, 0);
    RE("invalidate-outside-ret", "", InvalidateRect(h, &r, FALSE));
    obs_update("update-outside", "", h);
    r = rc(6, 6, 2, 2);
    RE("invalidate-inverted-ret", "", InvalidateRect(h, &r, FALSE));
    obs_update("update-inverted", "", h);
    RE("invalidate-whole-ret", "", InvalidateRect(h, 0, FALSE));
    obs_update("update-whole", "", h);
    ValidateRect(h, 0);
    RE("invalidate-invalid-hwnd", "", InvalidateRect((HWND)(ULONG_PTR)0x1234, 0, FALSE));
    RE("validate-invalid-hwnd", "", ValidateRect((HWND)(ULONG_PTR)0x1234, 0));
    RE("getupdaterect-invalid-hwnd", "", GetUpdateRect((HWND)(ULONG_PTR)0x1234, &r, FALSE));
    RE("getupdaterect-null-rect", "", GetUpdateRect(h, 0, FALSE));
    InvalidateRect(h, 0, FALSE);
    RE("getupdaterect-null-rect-invalid", "", GetUpdateRect(h, 0, FALSE));
    ValidateRect(h, 0);
    {
        HRGN rg = CreateRectRgn(0, 0, 0, 0);
        RE("getupdatergn-invalid-hwnd", "", GetUpdateRgn((HWND)(ULONG_PTR)0x1234, rg, FALSE));
        RE("getupdatergn-garbage-rgn", "", GetUpdateRgn(h, (HRGN)(ULONG_PTR)0x1234, FALSE));
        DeleteObject(rg);
    }

    // Paint clipped to the update region, and the erase.
    readback("pixels-before-clip", "", h);
    r = rc(4, 2, 8, 6);
    InvalidateRect(h, &r, TRUE);
    last_erase_dc = 0;
    paint_mode = 2;
    pump();
    obs_trace("clip-erase-trace", "");
    obs_ps("clip-erase-ps", "");
    readback("pixels-after-erase", "", h);
    paint_mode = 1;
    DeleteObject(paint_brush);
    paint_brush = CreateSolidBrush(0x00A0B0C0);
    r = rc(9, 5, 13, 10);
    InvalidateRect(h, &r, FALSE);
    last_erase_dc = 0;
    pump();
    obs_trace("clip-fill-trace", "");
    obs_ps("clip-fill-ps", "");
    readback("pixels-after-clipped-fill", "", h);

    // GetUpdateRect with bErase, then BeginPaint's fErase.
    paint_mode = 2;
    r = rc(0, 0, 3, 3);
    InvalidateRect(h, &r, TRUE);
    RE("getupdaterect-erase-ret", "", GetUpdateRect(h, &r, TRUE));
    obs_trace("getupdaterect-erase-trace", "");
    last_erase_dc = 0;
    pump();
    obs_trace("after-getupdaterect-erase-trace", "");
    obs_ps("after-getupdaterect-erase-ps", "");

    // BeginPaint outside WM_PAINT with nothing invalid.
    zero(&last_ps, sizeof last_ps);
    HDC bp = BeginPaint(h, &last_ps);
    obs_trace("beginpaint-valid-trace", "");
    obs_ps("beginpaint-valid-ps", "");
    RE("endpaint-ret", "", EndPaint(h, &last_ps));
    RE("endpaint-again", "", EndPaint(h, &last_ps));
    (void)bp;
    PAINTSTRUCT junk;
    zero(&junk, sizeof junk);
    RE("beginpaint-invalid-hwnd", "", (long long)(BeginPaint((HWND)(ULONG_PTR)0x1234, &junk) != 0));
    RE("endpaint-zero-ps", "", EndPaint(h, &junk));

    // A WM_PAINT nobody validates comes back; DefWindowProc validates.
    paint_mode = 3;
    InvalidateRect(h, 0, FALSE);
    pump();
    obs("ignored-paint-pending", "", paint_pending(h));
    paint_mode = 0;
    pump();
    obs("defproc-paint-pending", "", paint_pending(h));
    obs_trace("ignored-trace", "");

    // RedrawWindow.
    paint_mode = 1;
    struct {
        const char *name;
        UINT flags;
        int rect;
    } rw[] = {
        {"invalidate", RDW_INVALIDATE, 0},
        {"invalidate-erase", RDW_INVALIDATE | RDW_ERASE, 1},
        {"invalidate-updatenow", RDW_INVALIDATE | RDW_UPDATENOW, 1},
        {"invalidate-erase-erasenow", RDW_INVALIDATE | RDW_ERASE | RDW_ERASENOW, 1},
        {"validate", RDW_VALIDATE, 0},
        {"internalpaint", RDW_INTERNALPAINT, 0},
        {"invalidate-frame", RDW_INVALIDATE | RDW_FRAME, 0},
        {"none", 0, 0},
        {"invalidate-validate", RDW_INVALIDATE | RDW_VALIDATE, 1},
        {"invalidate-noerase", RDW_INVALIDATE | RDW_NOERASE | RDW_UPDATENOW, 1},
    };
    for (unsigned i = 0; i < sizeof rw / sizeof rw[0]; i++) {
        pump();
        ValidateRect(h, 0);
        obs_trace("redraw-before", rw[i].name);
        r = rc(3, 3, 9, 7);
        RE("redraw-ret", rw[i].name, RedrawWindow(h, rw[i].rect ? &r : 0, 0, rw[i].flags));
        obs_trace("redraw-trace", rw[i].name);
        obs_update("redraw-update", rw[i].name, h);
        pump();
        obs_trace("redraw-pumped", rw[i].name);
    }
    {
        HRGN rg = CreateRectRgn(1, 1, 5, 4);
        RE("redraw-rgn-ret", "", RedrawWindow(h, 0, rg, RDW_INVALIDATE));
        obs_update("redraw-rgn-update", "", h);
        DeleteObject(rg);
        ValidateRect(h, 0);
        RE("redraw-invalid-hwnd", "", RedrawWindow((HWND)(ULONG_PTR)0x1234, 0, 0, RDW_INVALIDATE));
        RE("redraw-bad-flags", "", RedrawWindow(h, 0, 0, 0x80000000));
    }

    // Window DCs.
    HDC d1 = GetDC(h), d2 = GetDC(h);
    obs("getdc-valid", "", d1 != 0);
    obs("getdc-twice-same", "", d1 == d2);
    obs("getdc-bitspixel", "", GetDeviceCaps(d1, BITSPIXEL));
    obs("getdc-technology", "", GetDeviceCaps(d1, TECHNOLOGY));
    RE("releasedc-1", "", ReleaseDC(h, d1));
    RE("releasedc-2", "", ReleaseDC(h, d2));
    RE("releasedc-again", "", ReleaseDC(h, d1));
    HDC mem = CreateCompatibleDC(0);
    RE("releasedc-memdc", "", ReleaseDC(h, mem));
    DeleteDC(mem);
    SetLastError(0);
    obs_h("getdc-invalid-hwnd", "", GetDC((HWND)(ULONG_PTR)0x1234), GetLastError());
    HDC wd = GetWindowDC(h);
    obs("getwindowdc-valid", "", wd != 0);
    {
        HBRUSH b = CreateSolidBrush(0x00FF00FF);
        RECT z = rc(0, 0, 2, 2);
        FillRect(wd, &z, b);
        DeleteObject(b);
    }
    RE("releasedc-windowdc", "", ReleaseDC(h, wd));
    readback("pixels-windowdc", "", h);
    HDC gd = GetDC(h);
    {
        HBRUSH b = CreateSolidBrush(0x00445566);
        RECT z = rc(12, 0, 20, 20);
        RE("getdc-fill-ret", "", FillRect(gd, &z, b));
        DeleteObject(b);
        RE("getdc-patblt-ret", "", PatBlt(gd, 0, 10, 3, 5, BLACKNESS));
    }
    RE("deletedc-getdc", "", DeleteDC(gd));
    RE("releasedc-after-deletedc", "", ReleaseDC(h, gd));
    readback("pixels-getdc", "", h);
    obs_update("update-after-getdc-drawing", "", h);
    // From another thread.
    other_hwnd = h;
    HANDLE th = CreateThread(0, 0, other_thread, 0, 0, 0);
    WaitForSingleObject(th, 10000);
    CloseHandle(th);
    RE("releasedc-other-thread-dc", "", ReleaseDC(h, other_dc));
    readback("pixels-other-thread", "", h);
    // BitBlt from window to window and from a DIB to the window.
    {
        HDC w1 = GetDC(h);
        RE("window-to-window-ret", "", BitBlt(w1, 8, 0, 4, 4, w1, 0, 0, SRCCOPY));
        Surf s;
        if (surf(&s, 4, 4)) {
            pattern(&s, 0x55000000, 21);
            RE("dib-to-window-ret", "", BitBlt(w1, 0, 8, 4, 4, s.dc, 0, 0, SRCCOPY));
            RE("stretch-to-window-ret", "", StretchBlt(w1, 4, 8, 8, 4, s.dc, 0, 0, 4, 4, SRCCOPY));
            unsurf(&s);
        }
        BITMAPINFO *bi = packed(2, 2, 32, BI_RGB, 0, 0);
        RE("stretchdib-to-window-ret", "",
           StretchDIBits(w1, 12, 8, 4, 4, 0, 0, 2, 2, dbits, bi, DIB_RGB_COLORS, SRCCOPY));
        RE("setdibits-to-window-ret", "", SetDIBitsToDevice(w1, 14, 4, 2, 2, 0, 0, 0, 2, dbits, bi, DIB_RGB_COLORS));
        ReleaseDC(h, w1);
    }
    readback("pixels-blits", "", h);

    // Hidden again: nothing generated until shown.
    ShowWindow(h, SW_HIDE);
    obs_trace("hide-trace", "");
    InvalidateRect(h, 0, TRUE);
    obs_update("update-hidden-again", "", h);
    ShowWindow(h, SW_SHOWNA);
    obs_trace("reshow-trace", "");
    obs_update("update-reshown", "", h);
    pump();
    obs_trace("reshow-pumped", "");

    // No class brush: DefWindowProc does not erase, fErase stays set.
    HWND n = mkwin(L"M9GdiNoBrush", WS_POPUP | WS_VISIBLE);
    paint_mode = 2;
    last_erase_dc = 0;
    pump();
    obs_trace("nobrush-trace", "");
    obs_ps("nobrush-ps", "");
    HWND sy = mkwin(L"M9GdiSysBrush", WS_POPUP | WS_VISIBLE);
    pump();
    obs_trace("sysbrush-trace", "");
    obs_ps("sysbrush-ps", "");
    DestroyWindow(sy);
    DestroyWindow(n);

    // Destruction with a DC out.
    HDC kept = GetDC(h);
    RE("destroy-ret", "", DestroyWindow(h));
    obs_trace("destroy-trace", "");
    {
        HBRUSH b = CreateSolidBrush(0x00445566);
        RECT z = rc(0, 0, 4, 4);
        RE("fill-destroyed-window-dc", "", FillRect(kept, &z, b));
        DeleteObject(b);
    }
    RE("releasedc-destroyed", "", ReleaseDC(h, kept));
    RE("releasedc-destroyed-null", "", ReleaseDC(0, kept));
    RE("invalidate-destroyed", "", InvalidateRect(h, 0, FALSE));
    obs_update("update-destroyed", "", h);
    RE("redraw-null-hwnd", "", RedrawWindow(0, 0, 0, RDW_INVALIDATE));
    RE("invalidate-null-hwnd", "", InvalidateRect(0, 0, FALSE));
    DeleteObject(paint_brush);
}

// ------------------------------------------------------------ resize (SetWindowPos is Task 25's)

static void family_resize(void) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wproc;
    wc.hInstance = inst;
    wc.hbrBackground = CreateSolidBrush(0x00336699);
    wc.lpszClassName = L"M9GdiRedraw";
    wc.style = CS_HREDRAW | CS_VREDRAW;
    RegisterClassExW(&wc);
    paint_mode = 2;
    const WCHAR *cls[] = {L"M9GdiBrush", L"M9GdiRedraw"};
    const char *names[] = {"plain", "redraw"};
    for (int i = 0; i < 2; i++) {
        HWND h = mkwin(cls[i], WS_POPUP | WS_VISIBLE);
        pump();
        ValidateRect(h, 0);
        tlen = 0;
        RE("resize-grow-ret", names[i], SetWindowPos(h, 0, 0, 0, WW + 6, WH + 4, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE));
        obs_trace("resize-grow-trace", names[i]);
        obs_update("resize-grow-update", names[i], h);
        pump();
        obs_trace("resize-grow-pumped", names[i]);
        RE("resize-shrink-ret", names[i], SetWindowPos(h, 0, 0, 0, WW - 4, WH - 2, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE));
        obs_trace("resize-shrink-trace", names[i]);
        obs_update("resize-shrink-update", names[i], h);
        pump();
        DestroyWindow(h);
        obs_trace("resize-destroy", names[i]);
    }
}

// ------------------------------------------------------------ limits

static void family_limits(void) {
    // 20,000 rounds of a DC, a DIB section, a DDB, a brush and a region:
    // a leak would hit the per-process GDI object limit (10,000).
    int ok = 1, at = -1;
    for (int i = 0; i < 20000 && ok; i++) {
        BITMAPINFO bi;
        void *bits;
        HDC dc = CreateCompatibleDC(0);
        HBITMAP dib = CreateDIBSection(0, info32(&bi, 8, 8), DIB_RGB_COLORS, &bits, 0, 0);
        HBITMAP ddb = CreateBitmap(8, 8, 1, 32, 0);
        HBRUSH b = CreateSolidBrush((COLORREF)i);
        HRGN rg = CreateRectRgn(0, 0, i % 50, 3);
        ok = dc && dib && ddb && b && rg;
        if (!ok)
            at = i;
        if (dc && dib) {
            HGDIOBJ o = SelectObject(dc, dib);
            SelectObject(dc, b);
            PatBlt(dc, 0, 0, 8, 8, PATCOPY);
            SelectObject(dc, o);
        }
        DeleteDC(dc);
        DeleteObject(dib);
        DeleteObject(ddb);
        DeleteObject(b);
        DeleteObject(rg);
    }
    obs("limits-rounds-ok", "", ok);
    obs("limits-failed-at", "", at);
    // Window DCs: GetDC/ReleaseDC 20,000 times.
    HWND h = mkwin(L"M9GdiBrush", WS_POPUP);
    ok = 1;
    for (int i = 0; i < 20000 && ok; i++) {
        HDC dc = GetDC(h);
        ok = dc && ReleaseDC(h, dc);
    }
    obs("limits-getdc-ok", "", ok);
    // DCs and brushes left out: how many before failing (stops at 12,000).
    static HGDIOBJ held[12000];
    int n = 0;
    while (n < 12000 && (held[n] = CreateSolidBrush((COLORREF)n)) != 0)
        n++;
    SetLastError(0);
    obs("limits-brushes-held", "", n);
    for (int i = 0; i < n; i++)
        DeleteObject(held[i]);
    DestroyWindow(h);
}

// ------------------------------------------------------------ extra (run r3)

/// Destination pixel i's source set, decoded as in family_pixels.
static void obs_groups(const char *a, const char *b, Surf *row, int n, int col) {
    flush();
    head(a, b);
    for (int i = 0; i < n; i++) {
        put_word(row->px[col ? i * row->w : i] ^ 0x00FFFFFF, 6);
        out(" ");
    }
    out("\n");
}

static void family_extra(void) {
    Surf s, row;
    if (!surf(&s, 8, 4) || !surf(&row, 12, 12))
        return;
    // Stretches by one pixel with the other axis scaled.
    struct {
        const char *name;
        int dw, dh, sw, sh, col;
    } t[] = {
        {"8x1-7x2", 7, 2, 8, 1, 0}, {"8x2-7x1", 7, 1, 8, 2, 0}, {"8x1-9x2", 9, 2, 8, 1, 0}, {"8x4-7x3", 7, 3, 8, 4, 0},
        {"8x4-9x5", 9, 5, 8, 4, 0}, {"1x4-2x3", 2, 3, 1, 4, 1}, {"1x4-2x5", 2, 5, 1, 4, 1}, {"8x4-7x4", 7, 4, 8, 4, 0},
    };
    for (unsigned k = 0; k < sizeof t / sizeof t[0]; k++) {
        solid(&s, 0x00FFFFFF);
        for (int i = 0; i < 8; i++)
            s.px[i] = 0x00FFFFFF & ~(1u << i);
        for (int i = 0; i < 4; i++)
            s.px[i * 8] = 0x00FFFFFF & ~(1u << i);
        solid(&row, 0);
        StretchBlt(row.dc, 0, 0, t[k].dw, t[k].dh, s.dc, 0, 0, t[k].sw, t[k].sh, SRCCOPY);
        obs_groups("stretch2d", t[k].name, &row, t[k].col ? t[k].dh : t[k].dw, t[k].col);
    }
    // StretchDIBits' groupings: a 8x1 and a 1x4 packed DIB (top-down).
    static DWORD pk[8];
    for (int dir = 0; dir < 2; dir++)
        for (int n = 1; n <= 11; n++)
            for (int mirror = 0; mirror < 2; mirror++) {
                BITMAPINFO bi;
                info32(&bi, dir ? 1 : 8, dir ? -4 : -1);
                for (int i = 0; i < 8; i++)
                    pk[i] = 0x00FFFFFF & ~(1u << i);
                solid(&row, 0);
                if (dir)
                    StretchDIBits(row.dc, 0, mirror ? n : 0, 1, mirror ? -n : n, 0, 0, 1, 4, pk, &bi, DIB_RGB_COLORS, SRCCOPY);
                else
                    StretchDIBits(row.dc, mirror ? n : 0, 0, mirror ? -n : n, 1, 0, 0, 8, 1, pk, &bi, DIB_RGB_COLORS, SRCCOPY);
                char k[32] = "dib-row-";
                if (dir)
                    k[4] = 'c', k[5] = 'o', k[6] = 'l';
                const char *nn = num(n);
                unsigned j = 8;
                if (mirror) {
                    const char *m = "mirror-";
                    while (*m)
                        k[j++] = *m++;
                }
                while (*nn)
                    k[j++] = *nn++;
                k[j] = 0;
                head("stretchdib-groups", k);
                flush();
                for (int i = 0; i < n; i++) {
                    put_word(row.px[dir ? i * 12 : i] ^ 0x00FFFFFF, 6);
                    out(" ");
                }
                out("\n");
            }
    // Bits in memory that cannot be read.
    BYTE *noacc = (BYTE *)VirtualAlloc(0, 65536, MEM_RESERVE | MEM_COMMIT, PAGE_NOACCESS);
    BITMAPINFO bi;
    info32(&bi, 4, 3);
    __try {
        RE("noaccess-stretchdib", "", StretchDIBits(row.dc, 0, 0, 4, 3, 0, 0, 4, 3, noacc, &bi, DIB_RGB_COLORS, SRCCOPY));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("noaccess-stretchdib-exception", "", GetExceptionCode());
    }
    __try {
        RE("noaccess-setdibits", "", SetDIBitsToDevice(row.dc, 0, 0, 4, 3, 0, 0, 0, 3, noacc, &bi, DIB_RGB_COLORS));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("noaccess-setdibits-exception", "", GetExceptionCode());
    }
    __try {
        RE("noaccess-getdibits", "", GetDIBits(row.dc, row.bm, 0, 3, noacc, &bi, DIB_RGB_COLORS));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("noaccess-getdibits-exception", "", GetExceptionCode());
    }
    __try {
        RE("noaccess-info", "", StretchDIBits(row.dc, 0, 0, 4, 3, 0, 0, 4, 3, dbits, (BITMAPINFO *)noacc, DIB_RGB_COLORS, SRCCOPY));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("noaccess-info-exception", "", GetExceptionCode());
    }
    VirtualFree(noacc, 0, MEM_RELEASE);
    // GetDIBits describing a 4x3 DDB and a 32 bpp DIB section.
    {
        static unsigned char q[sizeof(BITMAPINFOHEADER) + 64];
        HDC screen = GetDC(0);
        HBITMAP b43 = CreateCompatibleBitmap(screen, 4, 3);
        zero(q, sizeof q);
        ((BITMAPINFOHEADER *)q)->biSize = sizeof(BITMAPINFOHEADER);
        RE("getdibits-describe-ddb", "", GetDIBits(screen, b43, 0, 0, 0, (BITMAPINFO *)q, DIB_RGB_COLORS));
        obs_raw("getdibits-describe-ddb-header", "", q, sizeof(BITMAPINFOHEADER));
        zero(q, sizeof q);
        ((BITMAPINFOHEADER *)q)->biSize = sizeof(BITMAPINFOHEADER);
        RE("getdibits-describe-dib", "", GetDIBits(screen, s.bm, 0, 0, 0, (BITMAPINFO *)q, DIB_RGB_COLORS));
        obs_raw("getdibits-describe-dib-header", "", q, sizeof(BITMAPINFOHEADER));
        DeleteObject(b43);
        ReleaseDC(0, screen);
    }
    // GetObject into a 4-byte buffer.
    {
        static unsigned char b[32];
        HBRUSH br = CreateSolidBrush(0x00123456);
        fill(b, sizeof b, 0xEE);
        RE("getobject-brush-4", "", GetObjectW(br, 4, b));
        obs_raw("getobject-brush-4-bytes", "", b, 20);
        DeleteObject(br);
    }
    // What SelectObject gives back for a bitmap DeleteObject doomed.
    {
        HDC mem = CreateCompatibleDC(0);
        HBITMAP a = CreateBitmap(4, 4, 1, 32, 0), b = CreateBitmap(4, 4, 1, 32, 0);
        HGDIOBJ stock = SelectObject(mem, a);
        DeleteObject(a);
        HGDIOBJ r = SelectObject(mem, b);
        obs_s("select-doomed-gives", "", r == a ? "doomed" : r == stock ? "stock" : r == b ? "new" : r ? "other" : "null");
        SelectObject(mem, stock);
        DeleteObject(b);
        DeleteDC(mem);
    }
    // SetDIBitsToDevice of a top-down DIB with a source offset.
    {
        BITMAPINFO *bi2 = packed(4, -3, 32, BI_RGB, 0, 0);
        solid(&row, 0xAA112233);
        RE("setdibits-td-offset-ret", "", SetDIBitsToDevice(row.dc, 1, 1, 3, 2, 1, 1, 0, 3, dbits, bi2, DIB_RGB_COLORS));
        dump("setdibits-td-offset", "", &row);
        solid(&row, 0xAA112233);
        RE("setdibits-td-start-ret", "", SetDIBitsToDevice(row.dc, 1, 1, 4, 3, 0, 0, 1, 2, dbits, bi2, DIB_RGB_COLORS));
        dump("setdibits-td-start", "", &row);
    }
    unsurf(&s);
    unsurf(&row);
}

// ------------------------------------------------------------ main

static const char *guard_name;
static void (*guard_fn)(void);
static void guarded(void) {
    __try {
        guard_fn();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", guard_name, GetExceptionCode());
    }
}
static int fam(const char *name, void (*f)(void)) {
    guard_name = name;
    guard_fn = f;
    return family(name, guarded);
}

void entry(void) {
    InitializeCriticalSection(&tlock);
    user32_ = LoadLibraryW(L"user32.dll");
    gdi32_ = LoadLibraryW(L"gdi32.dll");
    inst = GetModuleHandleW(0);
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    obs_s("gdi32", "", gdi32_ ? "loaded" : "absent");
    if (fam("stock", family_stock) && fam("objects", family_objects) && fam("dibs", family_dibs) &&
        fam("pixels", family_pixels) && fam("formats", family_formats) && fam("dibits", family_dibits) &&
        fam("window", family_window) && fam("resize", family_resize) && fam("limits", family_limits) &&
        fam("extra", family_extra))
        out("observe done\n");
    ExitProcess(0);
}
