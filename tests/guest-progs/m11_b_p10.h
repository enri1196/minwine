// Shared by the m11_b_p10_* programs (P10, D1310): a 24 by 24 off-screen
// 32-bit DIB, printed as text, and result lines.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define W 24
#define H 24

static HDC dc;
static DWORD *bits;
static HBITMAP dib;
static int fails;

static inline HDC new_dc(DWORD **out, HBITMAP *bmp) {
    BITMAPINFO bi = {{sizeof bi.bmiHeader, W, -H, 1, 32, BI_RGB}};
    HDC h = CreateCompatibleDC(NULL);
    *bmp = CreateDIBSection(h, &bi, DIB_RGB_COLORS, (void **)out, NULL, 0);
    SelectObject(h, *bmp);
    PatBlt(h, 0, 0, W, H, WHITENESS);
    return h;
}

static inline void start(void) {
    dc = new_dc(&bits, &dib);
}

static inline void clear(void) {
    PatBlt(dc, 0, 0, W, H, WHITENESS);
}

static inline int dark(void) {
    int n = 0;
    GdiFlush();
    for (int i = 0; i < W * H; i++)
        n += (bits[i] & 0xFFFFFF) != 0xFFFFFF;
    return n;
}

static inline BOOL at(int x, int y) {
    GdiFlush();
    return (bits[y * W + x] & 0xFFFFFF) != 0xFFFFFF;
}

/// The surface: `#` for black, `.` for white, `+` for anything else.
static inline void show(const char *name) {
    GdiFlush();
    printf("%s:\n", name);
    for (int y = 0; y < H; y++) {
        char row[W + 1];
        BOOL any = FALSE;
        for (int x = 0; x < W; x++) {
            DWORD v = bits[y * W + x] & 0xFFFFFF;
            row[x] = v == 0xFFFFFF ? '.' : v == 0 ? '#' : '+';
            any |= row[x] != '.';
        }
        row[W] = 0;
        if (any)
            printf("  %2d %s\n", y, row);
    }
}

/// A region's type, bounds and rectangles.
static inline void region(const char *name, HRGN r) {
    static union {
        RGNDATA d;
        BYTE b[4096];
    } u;
    RECT b = {-1, -1, -1, -1};
    int kind = GetRgnBox(r, &b);
    DWORD n = GetRegionData(r, 0, NULL);
    printf("%s: type %d box %ld,%ld,%ld,%ld", name, kind, b.left, b.top, b.right, b.bottom);
    if (n && n <= sizeof u && GetRegionData(r, sizeof u, &u.d)) {
        printf(" rects %lu:", u.d.rdh.nCount);
        const RECT *p = (const RECT *)u.d.Buffer;
        for (DWORD i = 0; i < u.d.rdh.nCount && i < 40; i++)
            printf(" [%ld,%ld,%ld,%ld]", p[i].left, p[i].top, p[i].right, p[i].bottom);
    }
    printf("\n");
}

/// Which quarters of the surface an Arc from three o'clock to twelve is in:
/// 1 upper left, 2 upper right, 4 lower left, 8 lower right.
static inline int quarters(int l, int t, int r, int b) {
    int x = (l + r) / 2, y = (t + b) / 2, in = 0;
    clear();
    Arc(dc, l, t, r, b, r + 40, y, x, t < b ? t - 40 : t + 40);
    for (int j = 0; j < H; j++)
        for (int i = 0; i < W; i++)
            if (at(i, j) && i != 11 && i != 12 && j != 11 && j != 12)
                in |= 1 << ((j > 12) * 2 + (i > 12));
    return in;
}

static inline void check(const char *name, BOOL ok) {
    printf("%s: %s\n", name, ok ? "ok" : "FAILED");
    fails += !ok;
}

/// One call's value and, when it is 0, its last error.
#define CALL(e)                                                        \
    do {                                                               \
        SetLastError(0xBEEF);                                          \
        long long v_ = (long long)(e);                                 \
        DWORD e_ = GetLastError();                                     \
        printf("%s = %lld", #e, v_);                                   \
        if (v_ == 0 || v_ == -1)                                       \
            printf(e_ == 0xBEEF ? " (no error)" : " (error %lu)", e_); \
        printf("\n");                                                  \
    } while (0)
