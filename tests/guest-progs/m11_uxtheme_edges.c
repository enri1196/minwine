// level: crt
// link: uxtheme gdi32 user32
//
// M11 (D1357): uxtheme.dll's buffered animation and system values at their
// edges.
//
// - handles: a buffer's handle that is stale, forged or nobody's.
// - blend: a blend function that is wholly transparent, one that is opaque,
//   and one of the buffer's own alpha.
// - sizes: target rectangles too large for a bitmap, and empty ones.
// - high: every structure and output above 2 GB in a 32-bit process, at the
//   end of its page, with nothing after it.
// - threads: four threads draw through buffers of their own, and two end one
//   buffer at once: one of them does.
// - full: 64 buffers are live, one more is refused, and an ended one makes
//   place.
// - leaks: failed and repeated calls leave no GDI object.
// - system: the system's values with a NULL theme and with one that is none.
//
// Native run r2 (52106714478, D1419) ran this without BufferedPaintInit, which
// Learn asks of a thread first, and Windows gave no buffer at all: of the
// buffers only what is said at a check is confirmed. The program calls it now
// where there is one; minwine has none and needs none. `minwine_own` marks what
// Windows answered otherwise without the rule being known.
//
// Self-checking (D49): "FAIL <what>" and an exit code of 1. An argument runs
// only that group; `many` is not of the others: it makes more buffers than a
// handle has numbers for, which takes some minutes.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <uxtheme.h>
#include <vssym32.h>

static int fails, oks;

static void check(const char *what, int ok) {
    if (ok) {
        oks++;
        return;
    }
    fails++;
    printf("FAIL %s\n", what);
}

// Windows answered otherwise in native run r2, and its rule is not known.
static void minwine_own(const char *what, int ok) {
    char line[160];
    snprintf(line, sizeof line, "%s (minwine's own)", what);
    check(line, ok);
}

// What a thread does before its first buffer (Learn), where it can.
static void begin_thread(void) {
    HRESULT(WINAPI * init)(void) = (void *)GetProcAddress(GetModuleHandleW(L"uxtheme.dll"), "BufferedPaintInit");
    if (init)
        check("BufferedPaintInit", init() == S_OK);
}

// `size` bytes that end at a page's end, with an unmapped page behind them,
// above 2 GB in a 32-bit program.
static void *at_end(size_t size) {
    size_t whole = (size + 0xFFF) & ~(size_t)0xFFF;
#ifdef _WIN64
    BYTE *p = VirtualAlloc(NULL, whole + 0x1000, MEM_RESERVE, PAGE_NOACCESS);
#else
    BYTE *p = NULL;
    for (ULONG_PTR at = 0x90000000; !p && at < 0xB0000000; at += 0x10000)
        p = VirtualAlloc((void *)at, whole + 0x1000, MEM_RESERVE, PAGE_NOACCESS);
#endif
    if (!p || !VirtualAlloc(p, whole, MEM_COMMIT, PAGE_READWRITE))
        ExitProcess(99);
    return p + whole - size;
}

#define W 16
#define H 8
#define OLD 0x000000FFu
#define NEW 0x00778899u

// A W x H target of 32-bit pixels.
typedef struct {
    HDC dc;
    HBITMAP bitmap;
    DWORD *px;
} Target;

static void fill(Target *t, DWORD v) {
    for (int i = 0; i < W * H; i++)
        t->px[i] = v;
}

static Target target(void) {
    BITMAPINFO bi = {{sizeof bi.bmiHeader, W, -H, 1, 32}};
    Target t = {CreateCompatibleDC(NULL)};
    t.bitmap = CreateDIBSection(t.dc, &bi, DIB_RGB_COLORS, (void **)&t.px, NULL, 0);
    SelectObject(t.dc, t.bitmap);
    fill(&t, OLD);
    return t;
}

static void done(Target *t) {
    DeleteDC(t->dc);
    DeleteObject(t->bitmap);
}

static const RECT whole = {0, 0, W, H};
static BP_ANIMATIONPARAMS at_once = {sizeof at_once, 0, BPAS_LINEAR, 0};

static HANIMATIONBUFFER begin(Target *t, const RECT *r, BP_BUFFERFORMAT f, BP_PAINTPARAMS *pp, HDC *to) {
    HDC from = (HDC)5;
    *to = NULL;
    HANIMATIONBUFFER a = BeginBufferedAnimation(NULL, t->dc, r, f, pp, &at_once, &from, to);
    if (a && (from || !*to))
        check("a buffer has one DC", 0);
    return a;
}

static void paint(HDC dc, DWORD rgb) {
    RECT all = {-W, -H, 2 * W, 2 * H};
    HBRUSH b = CreateSolidBrush(RGB(rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255));
    FillRect(dc, &all, b);
    DeleteObject(b);
}

// ------------------------------------------------------------ handles

static void handles(void) {
    Target t = target();
    HDC to;
    HANIMATIONBUFFER a = begin(&t, &whole, BPBF_TOPDOWNDIB, NULL, &to);
    check("a buffer", a != NULL);
    paint(to, NEW);
    ULONG_PTR v = (ULONG_PTR)a;
    check("the next number", EndBufferedAnimation((HANIMATIONBUFFER)(v + 0x100), TRUE) == E_INVALIDARG);
    check("the next place", EndBufferedAnimation((HANIMATIONBUFFER)(v + 1), TRUE) == E_INVALIDARG);
    check("no place", EndBufferedAnimation((HANIMATIONBUFFER)(v & ~(ULONG_PTR)0xFF), TRUE) == E_INVALIDARG);
    check("a place alone", EndBufferedAnimation((HANIMATIONBUFFER)(v & 0xFF), TRUE) == E_INVALIDARG);
    check("NULL", EndBufferedAnimation(NULL, TRUE) == E_INVALIDARG);
    check("-1", EndBufferedAnimation((HANIMATIONBUFFER)(LONG_PTR)-1, TRUE) == E_INVALIDARG);
    check("the target waits", t.px[0] == OLD);
    check("end", EndBufferedAnimation(a, TRUE) == S_OK);
    check("the target updated", t.px[0] == NEW && t.px[W * H - 1] == NEW);
    fill(&t, OLD);
    check("end again", EndBufferedAnimation(a, TRUE) == E_INVALIDARG && t.px[0] == OLD);
    HANIMATIONBUFFER b = begin(&t, &whole, BPBF_TOPDOWNDIB, NULL, &to);
    check("a stale handle ends no new buffer", b && b != a && EndBufferedAnimation(a, TRUE) == E_INVALIDARG);
    check("the new one", EndBufferedAnimation(b, FALSE) == S_OK && t.px[0] == OLD);
    done(&t);
}

// ------------------------------------------------------------ blend

static DWORD blended(BLENDFUNCTION f, DWORD under, DWORD over) {
    Target t = target();
    fill(&t, under);
    BP_PAINTPARAMS pp = {sizeof pp, 0, NULL, &f};
    HDC to;
    HANIMATIONBUFFER a = begin(&t, &whole, BPBF_TOPDOWNDIB, &pp, &to);
    paint(to, over);
    if (!a || EndBufferedAnimation(a, TRUE) != S_OK)
        check("blend: a buffer", 0);
    DWORD px = t.px[W + 1] & 0xFFFFFF;
    done(&t);
    return px;
}

static void blend(void) {
    check("transparent", blended((BLENDFUNCTION){AC_SRC_OVER, 0, 0, 0}, OLD, NEW) == OLD);
    check("opaque", blended((BLENDFUNCTION){AC_SRC_OVER, 0, 255, 0}, OLD, NEW) == NEW);
    DWORD half = blended((BLENDFUNCTION){AC_SRC_OVER, 0, 128, 0}, 0, 0xFFFFFF) & 0xFF;
    check("half", half >= 0x7F && half <= 0x81);
    // The buffer's pixels have an alpha of 0: black over black adds nothing.
    check("the buffer's alpha", blended((BLENDFUNCTION){AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}, OLD, 0) == OLD);
}

// ------------------------------------------------------------ sizes

static void sizes(void) {
    static const RECT bad[] = {
        {0, 0, 0, H},          {0, 0, W, 0},           {W, 0, 0, H},          {0, H, W, 0},
        {INT_MIN, 0, INT_MAX, H}, {0, INT_MIN, W, INT_MAX}, {0, -5, W, INT_MAX}, {INT_MIN, INT_MIN, INT_MAX, INT_MAX},
        {0, 0, INT_MAX, INT_MAX}, {-2, 0, INT_MAX, H},
    };
    static const char *names[] = {"compatible", "DIB", "top-down DIB", "top-down 1-bit DIB"};
    Target t = target();
    for (int f = 0; f < 4; f++) {
        int given = 0;
        for (int i = 0; i < (int)(sizeof bad / sizeof *bad); i++) {
            HDC from = (HDC)5, to = (HDC)6;
            HANIMATIONBUFFER a =
                BeginBufferedAnimation(NULL, t.dc, &bad[i], (BP_BUFFERFORMAT)f, NULL, &at_once, &from, &to);
            if (a) {
                BITMAP b = {0};
                GetObjectW(GetCurrentObject(to, OBJ_BITMAP), sizeof b, &b);
                printf("rectangle %d: a buffer of %ld x %ld\n", i, b.bmWidth, b.bmHeight);
                EndBufferedAnimation(a, FALSE);
            }
            // Windows wrote the outputs of a call that failed.
            given += a || (from == (HDC)5 && to == (HDC)6);
        }
        check(names[f], given == 0);
    }
    // At the ends of the coordinates, but small.
    static const RECT far_away[] = {{INT_MIN, INT_MIN, INT_MIN + 4, INT_MIN + 4}, {INT_MAX - 4, INT_MAX - 4, INT_MAX, INT_MAX}};
    for (int i = 0; i < 2; i++) {
        HDC to;
        HANIMATIONBUFFER a = begin(&t, &far_away[i], BPBF_TOPDOWNDIB, NULL, &to);
        check("far away", a && EndBufferedAnimation(a, TRUE) == S_OK && t.px[0] == OLD);
    }
    check("an unknown format", !BeginBufferedAnimation(NULL, t.dc, &whole, (BP_BUFFERFORMAT)4, NULL, &at_once, NULL, NULL));
    check("no rectangle", !BeginBufferedAnimation(NULL, t.dc, NULL, BPBF_DIB, NULL, &at_once, NULL, NULL));
    check("no parameters", !BeginBufferedAnimation(NULL, t.dc, &whole, BPBF_DIB, NULL, NULL, NULL, NULL));
    check("no DC", !BeginBufferedAnimation(NULL, NULL, &whole, BPBF_DIB, NULL, &at_once, NULL, NULL));
    HANIMATIONBUFFER a = BeginBufferedAnimation(NULL, t.dc, &whole, BPBF_DIB, NULL, &at_once, NULL, NULL);
    check("no outputs", a && EndBufferedAnimation(a, FALSE) == S_OK);
    done(&t);
}

// ------------------------------------------------------------ high

static void high(void) {
    Target t = target();
    RECT *r = at_end(sizeof *r), *ex = at_end(sizeof *ex);
    BP_ANIMATIONPARAMS *ap = at_end(sizeof *ap);
    BP_PAINTPARAMS *pp = at_end(sizeof *pp);
    BLENDFUNCTION *f = at_end(sizeof *f);
    HDC *from = at_end(sizeof *from), *to = at_end(sizeof *to);
    *r = whole;
    *ex = (RECT){0, 0, 2, 2};
    *ap = at_once;
    *f = (BLENDFUNCTION){AC_SRC_OVER, 0, 255, 0};
    *pp = (BP_PAINTPARAMS){sizeof *pp, 0, ex, f};
    *from = (HDC)5, *to = NULL;
    HANIMATIONBUFFER a = BeginBufferedAnimation(NULL, t.dc, r, BPBF_TOPDOWNDIB, pp, ap, from, to);
    check("a buffer", a && !*from && *to);
    paint(*to, NEW);
    check("end", EndBufferedAnimation(a, TRUE) == S_OK);
    check("the excluded rectangle stays", t.px[0] == OLD && t.px[W + 1] == OLD && t.px[2] == NEW && t.px[2 * W] == NEW);
    // One byte off, as a program may pack it.
    BYTE *odd = at_end(sizeof(BLENDFUNCTION) + 1);
    memcpy(odd, f, sizeof *f);
    pp->pBlendFunction = (BLENDFUNCTION *)odd, pp->prcExclude = NULL;
    fill(&t, OLD);
    a = BeginBufferedAnimation(NULL, t.dc, r, BPBF_TOPDOWNDIB, pp, ap, from, to);
    paint(*to, NEW);
    check("an odd address", a && EndBufferedAnimation(a, TRUE) == S_OK && t.px[0] == NEW);
    WCHAR *list = at_end(4);
    list[0] = 'B', list[1] = 0;
    SetLastError(1);
    check("a class list", !OpenThemeData(NULL, list) && GetLastError() == HRESULT_FROM_WIN32(ERROR_NOT_FOUND));
    done(&t);
}

// ------------------------------------------------------------ threads

static LONG wrong, twice, never;
static volatile LONG ready;
static HANIMATIONBUFFER volatile shared;
static volatile LONG round_no, ended;

static DWORD WINAPI drawer(void *arg) {
    begin_thread();
    Target t = target();
    DWORD mine = 0x00102030u * (DWORD)(ULONG_PTR)arg;
    for (int i = 0; i < 1500; i++) {
        RECT r = {i % 5, i % 3, i % 5 + 6, i % 3 + 4};
        RECT ex = {r.left, r.top, r.left + 1, r.top + 1};
        BP_PAINTPARAMS pp = {sizeof pp, 0, i & 1 ? &ex : NULL, NULL};
        HDC to;
        fill(&t, OLD);
        HANIMATIONBUFFER a = begin(&t, &r, (BP_BUFFERFORMAT)(i % 3), &pp, &to);
        paint(to, mine);
        int ok = a && EndBufferedAnimation(a, TRUE) == S_OK;
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++) {
                int in = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                if ((i & 1) && x == r.left && y == r.top)
                    in = 0;
                ok &= (t.px[y * W + x] & 0xFFFFFF) == (in ? mine : OLD);
            }
        if (!ok)
            InterlockedIncrement(&wrong);
    }
    done(&t);
    return 0;
}

#define ROUNDS 1500

static DWORD WINAPI ender(void *arg) {
    begin_thread();
    for (LONG n = 1; n <= ROUNDS; n++) {
        while (round_no < n)
            YieldProcessor();
        if (EndBufferedAnimation(shared, TRUE) == S_OK)
            InterlockedIncrement(&ended);
        InterlockedIncrement(&ready);
    }
    return 0;
}

static void threads(void) {
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(NULL, 0, drawer, (void *)(ULONG_PTR)(i + 1), 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    for (int i = 0; i < 4; i++)
        CloseHandle(t[i]);
    check("four threads draw what is theirs", wrong == 0);

    Target tg = target();
    for (int i = 0; i < 2; i++)
        t[i] = CreateThread(NULL, 0, ender, NULL, 0, NULL);
    for (LONG n = 1; n <= ROUNDS; n++) {
        HDC to;
        shared = begin(&tg, &whole, BPBF_TOPDOWNDIB, NULL, &to);
        ended = ready = 0;
        InterlockedExchange(&round_no, n);
        while (ready < 2)
            YieldProcessor();
        twice += ended > 1;
        never += ended < 1;
    }
    WaitForMultipleObjects(2, t, TRUE, INFINITE);
    CloseHandle(t[0]);
    CloseHandle(t[1]);
    check("one of two threads ends a buffer", twice == 0 && never == 0);
    done(&tg);
}

// ------------------------------------------------------------ full

static void full(void) {
    Target t = target();
    HANIMATIONBUFFER a[65];
    HDC to;
    int live = 0;
    for (int i = 0; i < 65; i++)
        live += (a[i] = begin(&t, &whole, BPBF_DIB, NULL, &to)) != NULL;
    check("64 are live", live == 64 && !a[64]);
    check("one ended", EndBufferedAnimation(a[17], FALSE) == S_OK);
    HANIMATIONBUFFER b = begin(&t, &whole, BPBF_DIB, NULL, &to);
    check("its place is free", b && b != a[17]);
    a[17] = b;
    int ok = 1;
    for (int i = 0; i < 64; i++)
        ok &= EndBufferedAnimation(a[i], FALSE) == S_OK;
    check("all ended", ok);
    done(&t);
}

// ------------------------------------------------------------ leaks

// The table place of a new GDI object.
static int gdi_place(void) {
    HBRUSH b = CreateSolidBrush(1);
    int place = (int)((ULONG_PTR)b & 0xFFFF);
    DeleteObject(b);
    return place;
}

static void leaks(void) {
    Target t = target();
    RECT tall = {0, 0, W, INT_MAX};
    BLENDFUNCTION f = {AC_SRC_OVER, 0, 128, 0};
    RECT ex = {0, 0, 1, 1};
    BP_PAINTPARAMS pp = {sizeof pp, 0, &ex, &f};
    int bad = 0, place = gdi_place();
    for (int i = 0; i < 400; i++) {
        HDC to;
        HANIMATIONBUFFER a = begin(&t, &whole, (BP_BUFFERFORMAT)(i & 3), &pp, &to);
        bad += !a || EndBufferedAnimation(a, i & 4) != S_OK;
        bad += begin(&t, &tall, (BP_BUFFERFORMAT)(i & 3), NULL, &to) != NULL;
        HBRUSH b = GetThemeSysColorBrush(NULL, COLOR_WINDOW);
        bad += !b || !DeleteObject(b);
    }
    check("repeated calls", bad == 0);
    check("no GDI object left", gdi_place() < place + 100);
    // The target's clip and state are as before.
    fill(&t, OLD);
    paint(t.dc, NEW);
    check("the target has no clip left", t.px[0] == NEW && SaveDC(t.dc) == 1);
    done(&t);
}

// ------------------------------------------------------------ system

static void system_values(void) {
    HTHEME none = (HTHEME)(ULONG_PTR)0xFFFF0001u;
    SetLastError(7);
    // One of these four was otherwise on Windows; the run does not say which.
    minwine_own("a colour with NULL", GetThemeSysColor(NULL, COLOR_WINDOW) == GetSysColor(COLOR_WINDOW));
    minwine_own("a size with NULL", GetThemeSysSize(NULL, SM_CXVSCROLL) == GetSystemMetrics(SM_CXVSCROLL));
    minwine_own("a setting with NULL", !GetThemeSysBool(NULL, 1));
    minwine_own("no error with NULL", GetLastError() == 7);
    check("a colour", GetThemeSysColor(none, COLOR_WINDOW) == 0 && GetLastError() == (DWORD)E_HANDLE);
    SetLastError(7);
    check("a brush", !GetThemeSysColorBrush(none, COLOR_WINDOW) && GetLastError() == (DWORD)E_HANDLE);
    SetLastError(7);
    check("a size", GetThemeSysSize(none, SM_CXVSCROLL) == 0 && GetLastError() == (DWORD)E_HANDLE);
    SetLastError(7);
    check("a setting", !GetThemeSysBool(none, TMT_FLATMENUS) && GetLastError() == (DWORD)E_HANDLE);
    SetLastError(7);
    check("no class list", !OpenThemeData(NULL, NULL) && GetLastError() == (DWORD)E_POINTER);
    SetThemeAppProperties(0x80000005u);
    check("the properties", GetThemeAppProperties() == 0x80000005u);
    // The same for these three.
    minwine_own("a theme for no window", SetWindowTheme((HWND)(LONG_PTR)-5, L"a", NULL) == E_HANDLE);
    minwine_own("a texture for no window",
                EnableThemeDialogTexture(NULL, ETDT_ENABLE) == HRESULT_FROM_WIN32(ERROR_INVALID_WINDOW_HANDLE));
    minwine_own("a parent's background for no window", DrawThemeParentBackground(NULL, NULL, NULL) == S_OK);
}

// ------------------------------------------------------------ many

static void many(void) {
    Target t = target();
    RECT one = {0, 0, 1, 1};
    DWORD start = GetTickCount();
    for (int i = 0; i < 0x1000100; i++) {
        HANIMATIONBUFFER a = BeginBufferedAnimation(NULL, t.dc, &one, BPBF_TOPDOWNDIB, NULL, &at_once, NULL, NULL);
        HRESULT hr = a ? EndBufferedAnimation(a, FALSE) : E_FAIL;
        if (hr != S_OK) {
            printf("buffer %d: handle %s, %#lx\n", i, a ? "given" : "NULL", hr);
            check("many buffers", 0);
            return;
        }
        if ((i & 0xFFFFF) == 0xFFFF)
            printf("%d after %lu ms\n", i, GetTickCount() - start);
    }
    check("many buffers", 1);
    done(&t);
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } groups[] = {{"handles", handles}, {"blend", blend}, {"sizes", sizes}, {"high", high}, {"threads", threads}, {"full", full}, {"leaks", leaks}, {"system", system_values}};
    setvbuf(stdout, NULL, _IONBF, 0);
    begin_thread();
    if (argc > 1 && strcmp(argv[1], "many") == 0)
        many();
    for (int i = 0; i < (int)(sizeof groups / sizeof *groups); i++)
        if (argc < 2 || strcmp(argv[1], groups[i].name) == 0)
            groups[i].run();
    printf("m11 uxtheme edges: %d ok, %d failures\n", oks, fails);
    return fails != 0;
}
