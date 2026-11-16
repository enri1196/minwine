// level: kernel32-only
// link: minwine_user32 minwine_gdi32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 24 (D335 to D338): the GDI clear/blit subset and paint
// presentation, self-checking. Two parts:
//
// - probe: it runs the native probe (m9_gdi_probe.exe, beside it) and
//   compares every line it prints with the line of the same name native
//   run r3 printed on Windows Server 2025 (build 10.0.26100.33674; run
//   43918975088), embedded unedited from
//   docs/m9-evidence/task24-gdi-probe-r3-windows/m9_gdi_probe-stdout.txt.
//   Lines follow a stated rule instead of an exact match where minwine
//   differs on purpose or the value is not the program's own:
//   - SKIP: GetSysColor (not in the subset); colour matching into a
//     256-entry colour table and GetDIBits to 4 or 8 bpp (D335: nearest
//     entry, Windows' matching differs); the resize family (SetWindowPos
//     is Task 25's);
//   - CAPS: GetDeviceCaps lines without the display's size, millimetres
//     and refresh rate (the runner's display is 1024 x 768);
//   - TRACE: message traces without WM_SIZE, WM_SHOWWINDOW and
//     WM_WINDOWPOSCHANGED, which Task 25 owns;
//   - ERASEDC: a PAINTSTRUCT line without its erase-dc relation where the
//     erase DC came from ShowWindow: Windows' DC cache gave BeginPaint the
//     same handle in runs r1 to r3 and another one in r4 (run 43938676978);
//     minwine gives the same (D336).
// - canon: checks whose expected pixels this program computes itself, not
//   from any run: a checkerboard of FillRect squares; solid colours in 32,
//   24, 16 (5-6-5 and 5-5-5) bpp; DIB strides with padding; a window that
//   paints a checkerboard with BitBlt and StretchDIBits in WM_PAINT, read
//   back through its DC; 50 rounds of a window created, painted, read back
//   and destroyed, then 10,000 objects made and deleted.
//
// Output: "FAIL <line> | want <r3 line>" or "FAIL canon <check>", "<part>
// <family>: ok|fail", "m9 gdi: pass|fail"; the exit code is the failures
// (at most 255).
//
// `m9_gdi.exe hold <ms>` instead shows a 160 x 120 window with four
// coloured quadrants and a checkerboard for a compositor screenshot
// (tools/gdi/capture_check.py) and prints "hold: shown".

#include "k32.h"

#define SKIP 1
#define CAPS 2
#define TRACE 3
#define ERASEDC 4

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"syscolors ", SKIP},
    {"to-8 ", SKIP},
    {"getdibits-ret-9 ", SKIP},
    {"getdibits-9 ", SKIP},
    {"getdibits-header-9 ", SKIP},
    {"getdibits-ret-17 ", SKIP},
    {"getdibits-17 ", SKIP},
    {"getdibits-header-17 ", SKIP},
    {"resize-", SKIP},
    {"begin-resize", SKIP},
    {"caps-mem ", CAPS},
    {"caps-screen ", CAPS},
    {"create-trace ", TRACE},
    {"show-trace ", TRACE},
    {"hide-trace ", TRACE},
    {"reshow-trace ", TRACE},
    {"nobrush-trace ", TRACE},
    {"sysbrush-trace ", TRACE},
    {"destroy-trace ", TRACE},
    {"updatewindow-ps ", ERASEDC},
    {"sysbrush-ps ", ERASEDC},
    {0, 0},
};

/// Native run r3's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task24-gdi-probe-r3-windows/m9_gdi_probe-stdout.txt"
    , 0};

static int failures, family_failures;
static char family_name[64];
static const char *run_name;

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static int same_n(const char *a, unsigned an, const char *b, unsigned bn) {
    if (an != bn)
        return 0;
    for (unsigned i = 0; i < an; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// The key of a line: the text after "observe " up to the next space.
static unsigned key_at(const char *s, unsigned n, unsigned *start) {
    unsigned i = 0;
    const char *o = "observe ";
    while (o[i] && i < n && s[i] == o[i])
        i++;
    if (o[i]) {
        *start = 0;
        return 0;
    }
    *start = i;
    unsigned k = i;
    while (k < n && s[k] != ' ')
        k++;
    return k - i;
}

static int rule_of(const char *line, unsigned n) {
    unsigned st;
    if (!key_at(line, n, &st))
        return 0;
    for (int r = 0; RULES[r].prefix; r++) {
        const char *p = RULES[r].prefix;
        unsigned i = 0;
        while (p[i] && st + i < n && line[st + i] == p[i])
            i++;
        if (!p[i])
            return RULES[r].rule;
        if (p[i] == ' ' && !p[i + 1] && st + i == n)
            return RULES[r].rule;
    }
    return 0;
}

/// The value after the key.
static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

/// The next space-separated word of `s[0..n]` from `*at`.
static int word(const char *s, unsigned n, unsigned *at, const char **w, unsigned *wn) {
    while (*at < n && s[*at] == ' ')
        (*at)++;
    if (*at >= n)
        return 0;
    unsigned i = *at;
    while (*at < n && s[*at] != ' ')
        (*at)++;
    *w = s + i;
    *wn = *at - i;
    return 1;
}

/// A word the rule drops: a display-dependent capability ("4=", "6=", "8=",
/// "10=", "116=", "117=", "118="), a Task 25 message in a trace, or the
/// erase-dc relation.
static int dropped(int rule, const char *w, unsigned wn) {
    if (rule == ERASEDC)
        return wn >= 9 && same_n(w, 9, "erase-dc=", 9);
    if (rule == CAPS) {
        static const char *const d[] = {"4=", "6=", "8=", "10=", "116=", "117=", "118="};
        for (unsigned i = 0; i < sizeof d / sizeof d[0]; i++) {
            unsigned k = slen(d[i]);
            if (wn >= k && same_n(w, k, d[i], k))
                return 1;
        }
        return 0;
    }
    return same_n(w, wn, "size", 4) || same_n(w, wn, "showwindow", 10) || same_n(w, wn, "poschanged", 10);
}

static int matches(const char *got, unsigned gn, const char *want, unsigned wn, int rule) {
    if (rule == 0)
        return same_n(got, gn, want, wn);
    unsigned gv, wv;
    const char *g = value_of(got, gn, &gv);
    const char *w = value_of(want, wn, &wv);
    // CAPS, TRACE and ERASEDC: the same words in order, without the dropped ones;
    // "-" (an empty trace) is no word.
    unsigned ga = 0, wa = 0;
    for (;;) {
        const char *x = 0, *y = 0;
        unsigned xn = 0, yn = 0;
        int hx, hy;
        while ((hx = word(g, gv, &ga, &x, &xn)) && (dropped(rule, x, xn) || same_n(x, xn, "-", 1)))
            ;
        while ((hy = word(w, wv, &wa, &y, &yn)) && (dropped(rule, y, yn) || same_n(y, yn, "-", 1)))
            ;
        if (!hx || !hy)
            return hx == hy;
        if (!same_n(x, xn, y, yn))
            return 0;
    }
}

static void end_family(void) {
    if (family_name[0]) {
        out(run_name);
        out(" ");
        out(family_name);
        out(family_failures ? ": fail\n" : ": ok\n");
    }
    family_failures = 0;
    family_name[0] = 0;
}

static char got[1 << 21];
static unsigned got_n;

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    WCHAR *d = cmd;
    *d++ = '"';
    DWORD n = GetModuleFileNameW(0, d, MAX_PATH);
    while (n && d[n - 1] != '\\')
        n--;
    const WCHAR *probe = L"m9_gdi_probe.exe\"";
    for (unsigned i = 0; probe[i]; i++)
        d[n++] = probe[i];
    d[n] = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return 0xFFFFFFF0;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        CloseHandle(rd);
        CloseHandle(wr);
        return 0xFFFFFFF1;
    }
    CloseHandle(wr);
    got_n = 0;
    for (;;) {
        DWORD r = 0;
        if (!ReadFile(rd, got + got_n, sizeof got - got_n - 1, &r, 0) || r == 0)
            break;
        got_n += r;
        if (got_n >= sizeof got - 1)
            break;
    }
    CloseHandle(rd);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}

static int next_line(const char *s, unsigned n, unsigned *at, const char **line, unsigned *ln) {
    if (*at >= n)
        return 0;
    unsigned i = *at, j = i;
    while (j < n && s[j] != '\n')
        j++;
    unsigned e = j;
    if (e > i && s[e - 1] == '\r')
        e--;
    *line = s + i;
    *ln = e - i;
    *at = j + 1;
    return 1;
}

/// Compare the probe's lines with the native ones.
static void compare(void) {
    run_name = "probe";
    unsigned nn = slen(NATIVE);
    unsigned at = 0, cursor = 0;
    const char *x;
    unsigned xn;
    while (next_line(NATIVE, nn, &at, &x, &xn)) {
        if (xn == 0)
            continue;
        unsigned xs;
        unsigned xk = key_at(x, xn, &xs);
        if (!xk)
            continue;
        int rule = rule_of(x, xn);
        if (xk > 6 && same_n(x + xs, 6, "begin-", 6)) {
            end_family();
            if (rule == SKIP)
                continue;
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            continue;
        }
        if (rule == SKIP)
            continue;
        const char *g = 0;
        unsigned gl = 0;
        for (int pass = 0; pass < 2 && !g; pass++) {
            unsigned p = pass ? 0 : cursor;
            unsigned stop = pass ? cursor : got_n;
            const char *l;
            unsigned ln;
            while (p < stop && next_line(got, got_n, &p, &l, &ln)) {
                unsigned ls;
                unsigned lk = key_at(l, ln, &ls);
                if (lk == xk && same_n(l + ls, lk, x + xs, xk)) {
                    g = l;
                    gl = ln;
                    cursor = p;
                    break;
                }
            }
        }
        if (!g || !matches(g, gl, x, xn, rule)) {
            failures++;
            family_failures++;
            out("FAIL probe ");
            if (g)
                out_n(g, gl);
            else
                out("(missing)");
            out(" | want ");
            out_n(x, xn);
            out("\n");
        }
    }
    end_family();
}

// ------------------------------------------------------------ canon

static int canon_failures;

/// GdiFlush where it exists (Windows batches GDI calls on DIB sections;
/// minwine does not batch and does not export it).
static void GdiFlush_(void) {
    static BOOL(WINAPI * f)(void);
    static int looked;
    if (!looked) {
        looked = 1;
        f = (BOOL(WINAPI *)(void))(void *)GetProcAddress(GetModuleHandleW(L"gdi32.dll"), "GdiFlush");
    }
    if (f)
        f();
}
#define GdiFlush GdiFlush_

static void canon_check(const char *name, int ok) {
    if (!ok) {
        canon_failures++;
        failures++;
        out("FAIL canon ");
        out(name);
        out("\n");
    }
}

/// A top-down DIB section of `bpp` (masks for BI_BITFIELDS) in its own DC.
typedef struct {
    HDC dc;
    HBITMAP bm, old;
    unsigned char *bits;
    int w, h, stride;
} Dib;

static int dib(Dib *d, int w, int h, int bpp, const DWORD *masks) {
    struct {
        BITMAPINFOHEADER h;
        DWORD m[3];
    } bi;
    for (unsigned i = 0; i < sizeof bi; i++)
        ((char *)&bi)[i] = 0;
    bi.h.biSize = sizeof bi.h;
    bi.h.biWidth = w;
    bi.h.biHeight = -h;
    bi.h.biPlanes = 1;
    bi.h.biBitCount = (WORD)bpp;
    bi.h.biCompression = masks ? BI_BITFIELDS : BI_RGB;
    if (masks)
        for (int i = 0; i < 3; i++)
            bi.m[i] = masks[i];
    void *bits = 0;
    d->bm = CreateDIBSection(0, (BITMAPINFO *)&bi, DIB_RGB_COLORS, &bits, 0, 0);
    d->dc = CreateCompatibleDC(0);
    if (!d->bm || !d->dc || !bits)
        return 0;
    d->old = (HBITMAP)SelectObject(d->dc, d->bm);
    d->bits = (unsigned char *)bits;
    d->w = w;
    d->h = h;
    d->stride = ((w * bpp + 31) / 32) * 4;
    return 1;
}

static void undib(Dib *d) {
    SelectObject(d->dc, d->old);
    DeleteDC(d->dc);
    DeleteObject(d->bm);
}

static DWORD px32(Dib *d, int x, int y) {
    unsigned char *p = d->bits + y * d->stride + x * 4;
    return (DWORD)p[0] | (DWORD)p[1] << 8 | (DWORD)p[2] << 16 | (DWORD)p[3] << 24;
}

/// COLORREF to a 32 bpp pixel: 0x00RRGGBB.
static DWORD rgb_of(COLORREF c) {
    return (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
}

static const COLORREF CA = 0x00204080, CB = 0x00F0E0D0;

/// The checkerboard: squares of `sq` pixels, A where (x/sq + y/sq) is even.
static DWORD checker(int x, int y, int sq) {
    return ((x / sq + y / sq) & 1) ? rgb_of(CB) : rgb_of(CA);
}

static void canon_checkerboard(void) {
    Dib d;
    if (!dib(&d, 16, 12, 32, 0)) {
        canon_check("checker-dib", 0);
        return;
    }
    HBRUSH a = CreateSolidBrush(CA), b = CreateSolidBrush(CB);
    for (int y = 0; y < 12; y += 4)
        for (int x = 0; x < 16; x += 4) {
            RECT r = {x, y, x + 4, y + 4};
            canon_check("checker-fill", FillRect(d.dc, &r, ((x / 4 + y / 4) & 1) ? b : a) != 0);
        }
    GdiFlush();
    int ok = 1;
    for (int y = 0; y < 12; y++)
        for (int x = 0; x < 16; x++)
            ok &= px32(&d, x, y) == checker(x, y, 4);
    canon_check("checker-pixels", ok);
    DeleteObject(a);
    DeleteObject(b);
    undib(&d);
}

static void canon_colors(void) {
    static const COLORREF c[] = {0x00000000, 0x00FFFFFF, 0x000000FF, 0x0000FF00, 0x00FF0000, 0x00336699, 0x00808080,
                                 0x00010203};
    static const DWORD m565[] = {0xF800, 0x07E0, 0x001F}, m555[] = {0x7C00, 0x03E0, 0x001F};
    for (unsigned i = 0; i < sizeof c / sizeof c[0]; i++) {
        unsigned r = c[i] & 0xFF, g = c[i] >> 8 & 0xFF, b = c[i] >> 16 & 0xFF;
        HBRUSH br = CreateSolidBrush(c[i]);
        RECT all = {0, 0, 3, 2};
        Dib d;
        if (dib(&d, 3, 2, 32, 0)) {
            FillRect(d.dc, &all, br);
            GdiFlush();
            canon_check("color-32", px32(&d, 2, 1) == (r << 16 | g << 8 | b));
            undib(&d);
        }
        if (dib(&d, 3, 2, 24, 0)) {
            FillRect(d.dc, &all, br);
            GdiFlush();
            unsigned char *p = d.bits + d.stride + 6;
            canon_check("color-24", p[0] == b && p[1] == g && p[2] == r);
            undib(&d);
        }
        if (dib(&d, 3, 2, 16, m565)) {
            FillRect(d.dc, &all, br);
            GdiFlush();
            unsigned v = d.bits[d.stride + 4] | d.bits[d.stride + 5] << 8;
            canon_check("color-565", v == ((r >> 3) << 11 | (g >> 2) << 5 | b >> 3));
            undib(&d);
        }
        if (dib(&d, 3, 2, 16, 0)) {
            FillRect(d.dc, &all, br);
            GdiFlush();
            unsigned v = d.bits[d.stride + 4] | d.bits[d.stride + 5] << 8;
            canon_check("color-555", v == ((r >> 3) << 10 | (g >> 3) << 5 | b >> 3));
            undib(&d);
        }
        if (dib(&d, 3, 2, 16, m555)) {
            FillRect(d.dc, &all, br);
            GdiFlush();
            unsigned v = d.bits[4] | d.bits[5] << 8;
            canon_check("color-555bf", v == ((r >> 3) << 10 | (g >> 3) << 5 | b >> 3));
            undib(&d);
        }
        DeleteObject(br);
    }
}

static void canon_strides(void) {
    // A packed 24 bpp DIB 5 x 3 (rows of 16 bytes, one padding byte of 0xEE).
    static unsigned char src[48];
    for (int y = 0; y < 3; y++)
        for (int i = 0; i < 16; i++)
            src[y * 16 + i] = i < 15 ? (unsigned char)(y * 50 + i * 7 + 1) : 0xEE;
    BITMAPINFOHEADER bh;
    for (unsigned i = 0; i < sizeof bh; i++)
        ((char *)&bh)[i] = 0;
    bh.biSize = sizeof bh;
    bh.biWidth = 5;
    bh.biHeight = 3;
    bh.biPlanes = 1;
    bh.biBitCount = 24;
    Dib d;
    if (!dib(&d, 5, 3, 32, 0))
        return;
    canon_check("stride-setdibits", SetDIBitsToDevice(d.dc, 0, 0, 5, 3, 0, 0, 0, 3, src, (BITMAPINFO *)&bh, DIB_RGB_COLORS) == 3);
    GdiFlush();
    int ok = 1;
    for (int y = 0; y < 3; y++)
        for (int x = 0; x < 5; x++) {
            // Bottom-up: buffer row 2 - y is image row y.
            const unsigned char *s = src + (2 - y) * 16 + x * 3;
            ok &= px32(&d, x, y) == ((DWORD)s[2] << 16 | (DWORD)s[1] << 8 | s[0]);
        }
    canon_check("stride-pixels", ok);
    undib(&d);
    // A 24 bpp destination keeps its padding bytes.
    if (dib(&d, 5, 3, 24, 0)) {
        for (int i = 0; i < d.stride * 3; i++)
            d.bits[i] = 0x5A;
        HBRUSH br = CreateSolidBrush(0x00102030);
        RECT r = {0, 0, 5, 3};
        FillRect(d.dc, &r, br);
        GdiFlush();
        canon_check("stride-padding", d.bits[15] == 0x5A && d.bits[31] == 0x5A && d.bits[47] == 0x5A && d.bits[12] == 0x10 && d.bits[14] == 0x30);
        DeleteObject(br);
        undib(&d);
    }
}

// The window: WM_PAINT copies a checkerboard with BitBlt and a 2x
// StretchDIBits of a small pattern.
#define WW 48
#define WH 32
static Dib board;
static DWORD pattern[8 * 4];
static int painted;

static DWORD pat(int x, int y) {
    return (DWORD)((x * 40 + y * 13) & 0xFF) << 16 | (DWORD)((y * 70 + 5) & 0xFF) << 8 | (DWORD)((x * 17 + y * 31) & 0xFF);
}

static LRESULT CALLBACK wproc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(h, &ps);
        BitBlt(dc, 0, 0, WW, 16, board.dc, 0, 0, SRCCOPY);
        struct {
            BITMAPINFOHEADER h;
        } bi;
        for (unsigned i = 0; i < sizeof bi; i++)
            ((char *)&bi)[i] = 0;
        bi.h.biSize = sizeof bi.h;
        bi.h.biWidth = 8;
        bi.h.biHeight = -4;
        bi.h.biPlanes = 1;
        bi.h.biBitCount = 32;
        StretchDIBits(dc, 0, 16, 16, 8, 0, 0, 8, 4, pattern, (BITMAPINFO *)&bi, DIB_RGB_COLORS, SRCCOPY);
        EndPaint(h, &ps);
        painted++;
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static int window_round(HINSTANCE inst) {
    HWND h = CreateWindowExW(0, L"M9GdiCanon", L"m9 gdi", WS_POPUP | WS_VISIBLE, 50, 50, WW, WH, 0, 0, inst, 0);
    if (!h)
        return 0;
    UpdateWindow(h);
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
        DispatchMessageW(&msg);
    Dib back;
    int ok = dib(&back, WW, WH, 32, 0);
    if (ok) {
        HDC dc = GetDC(h);
        ok = BitBlt(back.dc, 0, 0, WW, WH, dc, 0, 0, SRCCOPY) != 0;
        ReleaseDC(h, dc);
        GdiFlush();
        for (int y = 0; y < 16 && ok; y++)
            for (int x = 0; x < WW; x++)
                ok &= (px32(&back, x, y) & 0xFFFFFF) == checker(x, y, 8);
        for (int y = 16; y < 24 && ok; y++)
            for (int x = 0; x < 16; x++)
                ok &= (px32(&back, x, y) & 0xFFFFFF) == pat(x / 2, (y - 16) / 2);
        undib(&back);
    }
    DestroyWindow(h);
    return ok;
}

static void canon_window(HINSTANCE inst) {
    WNDCLASSEXW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wproc;
    wc.hInstance = inst;
    wc.lpszClassName = L"M9GdiCanon";
    canon_check("window-class", RegisterClassExW(&wc) != 0);
    if (!dib(&board, WW, 16, 32, 0))
        return;
    for (int y = 0; y < 16; y++)
        for (int x = 0; x < WW; x++) {
            DWORD v = checker(x, y, 8);
            unsigned char *p = board.bits + y * board.stride + x * 4;
            p[0] = (unsigned char)v;
            p[1] = (unsigned char)(v >> 8);
            p[2] = (unsigned char)(v >> 16);
            p[3] = 0;
        }
    for (int y = 0; y < 4; y++)
        for (int x = 0; x < 8; x++)
            pattern[y * 8 + x] = pat(x, y);
    canon_check("window-pixels", window_round(inst));
    canon_check("window-painted", painted >= 1);
    int ok = 1;
    for (int i = 0; i < 50 && ok; i++)
        ok = window_round(inst);
    canon_check("window-rounds", ok);
    // Nothing was kept: 10,000 objects still come and go.
    ok = 1;
    for (int i = 0; i < 10000 && ok; i++) {
        HBRUSH b = CreateSolidBrush((COLORREF)i);
        HDC dc = CreateCompatibleDC(0);
        ok = b && dc && DeleteObject(b) && DeleteDC(dc);
    }
    canon_check("objects-reclaimed", ok);
    undib(&board);
}

// ------------------------------------------------------------ hold

static LRESULT CALLBACK hold_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(h, &ps);
        static const COLORREF q[4] = {0x000000FF, 0x0000FF00, 0x00FF0000, 0x0000FFFF};
        for (int i = 0; i < 4; i++) {
            HBRUSH b = CreateSolidBrush(q[i]);
            RECT r = {(i & 1) * 80, (i >> 1) * 60, (i & 1) * 80 + 80, (i >> 1) * 60 + 60};
            FillRect(dc, &r, b);
            DeleteObject(b);
        }
        // A 40 x 40 checkerboard of 5-pixel squares in the middle.
        HBRUSH w = CreateSolidBrush(0x00FFFFFF), k = CreateSolidBrush(0x00000000);
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 8; x++) {
                RECT r = {60 + x * 5, 40 + y * 5, 65 + x * 5, 45 + y * 5};
                FillRect(dc, &r, ((x + y) & 1) ? k : w);
            }
        DeleteObject(w);
        DeleteObject(k);
        EndPaint(h, &ps);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void hold(HINSTANCE inst, DWORD ms) {
    WNDCLASSEXW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = hold_proc;
    wc.hInstance = inst;
    wc.lpszClassName = L"M9GdiHold";
    RegisterClassExW(&wc);
    HWND h = CreateWindowExW(0, L"M9GdiHold", L"m9 gdi hold", WS_POPUP | WS_VISIBLE, 100, 100, 160, 120, 0, 0, inst, 0);
    UpdateWindow(h);
    DWORD start = GetTickCount();
    int said = 0;
    while (GetTickCount() - start < ms) {
        MSG msg;
        while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&msg);
        if (!said && GetTickCount() - start > 500) {
            out("hold: shown\n");
            said = 1;
        }
        MsgWaitForMultipleObjects(0, 0, FALSE, 50, QS_ALLINPUT);
    }
    DestroyWindow(h);
}

static int has_word(const WCHAR *cl, const char *w) {
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j])
            return (int)i + (int)j;
    }
    return 0;
}

void entry(void) {
    HINSTANCE inst = GetModuleHandleW(0);
    const WCHAR *cl = GetCommandLineW();
    int at = has_word(cl, " hold ");
    if (at) {
        DWORD ms = 0;
        while (cl[at] >= '0' && cl[at] <= '9')
            ms = ms * 10 + (DWORD)(cl[at++] - '0');
        hold(inst, ms ? ms : 10000);
        ExitProcess(0);
    }
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare();
    canon_checkerboard();
    canon_colors();
    canon_strides();
    canon_window(inst);
    out(canon_failures ? "canon all: fail\n" : "canon all: ok\n");
    out(failures ? "m9 gdi: fail\n" : "m9 gdi: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
