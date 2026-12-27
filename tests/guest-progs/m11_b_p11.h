// Shared by the m11_b_p11_* programs (P11, D1312): off-screen 32-bit DIBs,
// drawings to record, and result lines.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define W 80
#define H 60

static int fails;

// What a program printed before a crash is not lost.
__attribute__((constructor)) static void unbuffered(void) { setvbuf(stdout, NULL, _IONBF, 0); }

typedef struct {
    HDC dc;
    DWORD *bits;
    HBITMAP bmp;
} Canvas;

static inline Canvas canvas(void) {
    Canvas c;
    BITMAPINFO bi = {{sizeof bi.bmiHeader, W, -H, 1, 32, BI_RGB}};
    c.dc = CreateCompatibleDC(NULL);
    c.bmp = CreateDIBSection(c.dc, &bi, DIB_RGB_COLORS, (void **)&c.bits, NULL, 0);
    SelectObject(c.dc, c.bmp);
    PatBlt(c.dc, 0, 0, W, H, WHITENESS);
    return c;
}

static inline void drop(Canvas *c) {
    DeleteDC(c->dc);
    DeleteObject(c->bmp);
}

static inline int drawn(const Canvas *c) {
    int n = 0;
    GdiFlush();
    for (int i = 0; i < W * H; i++)
        n += (c->bits[i] & 0xFFFFFF) != 0xFFFFFF;
    return n;
}

static inline int differ(const Canvas *a, const Canvas *b) {
    int n = 0;
    GdiFlush();
    for (int i = 0; i < W * H; i++)
        n += (a->bits[i] & 0xFFFFFF) != (b->bits[i] & 0xFFFFFF);
    return n;
}

/// Both surfaces as text, where they differ: `!`.
static inline void compare(const Canvas *a, const Canvas *b) {
    for (int y = 0; y < H; y++) {
        char row[2 * W + 3];
        for (int x = 0; x < W; x++) {
            DWORD v = a->bits[y * W + x] & 0xFFFFFF, w = b->bits[y * W + x] & 0xFFFFFF;
            row[x] = v == 0xFFFFFF ? '.' : v == 0 ? '#' : '+';
            row[W + 1 + x] = w == v ? row[x] : w == 0xFFFFFF ? '-' : '!';
        }
        row[W] = ' ';
        row[2 * W + 1] = 0;
        fprintf(stderr, "%2d %s\n", y, row);
    }
}

static inline void check(const char *name, BOOL ok) {
    printf("%s: %s\n", name, ok ? "ok" : "FAILED");
    fails += !ok;
}

/// One call's value and, when it is 0 or -1, its last error.
#define CALL(e)                                                        \
    do {                                                               \
        SetLastError(0xBEEF);                                          \
        long long v_ = (long long)(e);                                 \
        DWORD e_ = GetLastError();                                     \
        printf("%s = %lld", #e, v_);                                   \
        if (v_ == 0 || v_ == -1 || v_ == 0xFFFFFFFFLL)                 \
            printf(e_ == 0xBEEF ? " (no error)" : " (error %lu)", e_); \
        printf("\n");                                                  \
    } while (0)

/// The call fails: 0 and this last error.
#define FAILS(e, error)                                             \
    do {                                                            \
        SetLastError(0xBEEF);                                       \
        BOOL none_ = !(e);                                          \
        DWORD e_ = GetLastError();                                  \
        check(#e, none_ && e_ == (error));                          \
        if (!none_ || e_ != (error))                                \
            printf("  0: %d, error %lu\n", none_, e_);              \
    } while (0)

/// The display's whole surface in 0.01 mm: a frame in which one of its pixels
/// is one of the target's.
static inline RECT screen_frame(void) {
    HDC s = GetDC(NULL);
    RECT r = {0, 0, GetDeviceCaps(s, HORZSIZE) * 100, GetDeviceCaps(s, VERTSIZE) * 100};
    ReleaseDC(NULL, s);
    return r;
}

static inline RECT screen_rect(void) {
    HDC s = GetDC(NULL);
    RECT r = {0, 0, GetDeviceCaps(s, HORZRES), GetDeviceCaps(s, VERTRES)};
    ReleaseDC(NULL, s);
    return r;
}
