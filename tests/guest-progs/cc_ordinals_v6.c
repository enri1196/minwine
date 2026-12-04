// level: kernel32-only
// link: comctl32_ord user32 gdi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// comctl32's functions Notepad++ and SumatraPDF import by ordinal (D434),
// imported here by ordinal the same way (comctl32_ord.def): #17
// InitCommonControls, #344 TaskDialog, #345 TaskDialogIndirect, #381
// LoadIconWithScaleDown, #410 SetWindowSubclass, #411 GetWindowSubclass,
// #412 RemoveWindowSubclass and #413 DefSubclassProc. cc_ordinals.exe runs
// it under a Common-Controls 6 manifest, with a mode:
//
// - `oracle` (case cc_ordinals, goldens from Wine): InitCommonControls;
//   the subclass chain on message-only windows, or hidden ones where
//   minwine has none (order, ids and reference
//   data, updates, removal and addition during a message, nested messages,
//   the original procedure restored, an ANSI window, WM_NCDESTROY);
//   LoadIconWithScaleDown where Windows' documented choice and Wine's
//   agree (system icons, a .ico file, the errors);
// - `selfcheck` (case cc_selfcheck, self-checking): what Windows
//   documents and Wine 11.22 does otherwise: LoadIconWithScaleDown's
//   choice (a larger image scaled down rather than a closer smaller one
//   scaled up), and SetWindowSubclass failing for a destroyed window;
//   DllGetVersion's two forms, a property sheet page's copy, callback,
//   parent count and strings at the V1 and V4 sizes, and
//   ImageList_GetImageInfo's fields (named exports, by GetProcAddress);
// - `taskdialog` (case cc_taskdialog, self-checking, needs a display):
//   TaskDialogIndirect's notifications, buttons, radio buttons, check box,
//   cancellation, timer and results, and TaskDialog.
//
// The self-checking modes print "FAIL <name> got <value> want <value>" for
// a difference, then "cc <mode>: pass|fail", and exit with the number of
// failures. Their expected values follow Windows' documentation (D434).
// Every line prints relations, never handles or addresses.

#include "k32.h"
#include <commctrl.h>

static int failures;

static void expect(const char *name, long long got, long long want) {
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static void line(const char *name, long long v) {
    out(name);
    out(" ");
    dec(v);
    out("\n");
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

// ------------------------------------------------------------ the trace

static char trace[512];
static unsigned tn;

static void tput(const char *s) {
    while (*s && tn < sizeof trace - 1)
        trace[tn++] = *s++;
    trace[tn] = 0;
}

static void tdec(unsigned long long v) {
    char b[24];
    int n = 0;
    do {
        b[n++] = '0' + v % 10;
        v /= 10;
    } while (v);
    while (n)
        trace[tn < sizeof trace - 1 ? tn++ : tn] = b[--n];
    trace[tn] = 0;
}

static void tclear(void) {
    tn = 0;
    trace[0] = 0;
}

static void tshow(const char *name) {
    out(name);
    out(" \"");
    out(trace);
    out("\"\n");
}

// ------------------------------------------------------------ subclassing

#define M_PLAIN (WM_APP + 1)
#define M_REMOVE_SELF (WM_APP + 2)
#define M_REMOVE_BELOW (WM_APP + 3)
#define M_ADD (WM_APP + 4)
#define M_NESTED (WM_APP + 5)
#define M_INNER (WM_APP + 6)

static HWND win;
static int seen_text_ansi;

static LRESULT CALLBACK original(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m >= WM_APP && m <= WM_APP + 20) {
        tput("O");
        tdec(m - WM_APP);
        tput(" ");
        return 0x70;
    }
    if (m == WM_NCDESTROY)
        tput("O:ncdestroy ");
    return DefWindowProcW(h, m, wp, lp);
}

static LRESULT CALLBACK original_a(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_SETTEXT && lp) {
        const char *s = (const char *)lp;
        seen_text_ansi = s[0] == 'a' && s[1] == 'b' && s[2] == 'c' && s[3] == 0;
        return TRUE;
    }
    return DefWindowProcA(h, m, wp, lp);
}

static LRESULT CALLBACK sub_c(HWND h, UINT m, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref);

/// A and B: they trace "<name>(<id>,<ref>)<message>" and add to the result.
static LRESULT CALLBACK sub_a(HWND h, UINT m, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref) {
    if (m >= WM_APP && m <= WM_APP + 20) {
        tput("A(");
        tdec(id);
        tput(",");
        tdec(ref);
        tput(")");
        tdec(m - WM_APP);
        tput(" ");
        return DefSubclassProc(h, m, wp, lp) + 1;
    }
    if (m == WM_NCDESTROY)
        tput("A:ncdestroy ");
    return DefSubclassProc(h, m, wp, lp);
}

static LRESULT CALLBACK sub_b(HWND h, UINT m, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref) {
    if (m >= WM_APP && m <= WM_APP + 20) {
        tput("B(");
        tdec(id);
        tput(",");
        tdec(ref);
        tput(")");
        tdec(m - WM_APP);
        tput(" ");
        if (m == M_REMOVE_SELF) {
            tput(RemoveWindowSubclass(h, sub_b, id) ? "[rm-self] " : "[rm-self-failed] ");
            tput(GetWindowSubclass(h, sub_b, id, 0) ? "[still] " : "[gone] ");
        }
        if (m == M_REMOVE_BELOW)
            tput(RemoveWindowSubclass(h, sub_a, 1) ? "[rm-a] " : "[rm-a-failed] ");
        if (m == M_ADD)
            tput(SetWindowSubclass(h, sub_c, 5, 50) ? "[add-c] " : "[add-c-failed] ");
        if (m == M_NESTED)
            SendMessageW(h, M_INNER, 0, 0);
        return DefSubclassProc(h, m, wp, lp) + 0x10;
    }
    return DefSubclassProc(h, m, wp, lp);
}

static LRESULT CALLBACK sub_c(HWND h, UINT m, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref) {
    if (m >= WM_APP && m <= WM_APP + 20) {
        tput("C(");
        tdec(id);
        tput(",");
        tdec(ref);
        tput(")");
        tdec(m - WM_APP);
        tput(" ");
    }
    return DefSubclassProc(h, m, wp, lp);
}

/// D keeps itself to the end; E removes itself at WM_NCDESTROY.
static LRESULT CALLBACK sub_d(HWND h, UINT m, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref) {
    if (m == WM_NCDESTROY)
        tput("D:ncdestroy ");
    return DefSubclassProc(h, m, wp, lp);
}

static LRESULT CALLBACK sub_e(HWND h, UINT m, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref) {
    if (m == WM_NCDESTROY) {
        tput("E:ncdestroy ");
        tput(RemoveWindowSubclass(h, sub_e, id) ? "[rm-e] " : "[rm-e-failed] ");
    }
    return DefSubclassProc(h, m, wp, lp);
}

/// A message-only window; where CreateWindowEx refuses HWND_MESSAGE
/// (minwine has no message-only windows yet, D420), a hidden top-level one.
static HWND make_window(const WCHAR *class) {
    HWND h = CreateWindowExW(0, class, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, 0);
    return h ? h : CreateWindowExW(0, class, L"", WS_POPUP, 0, 0, 0, 0, 0, 0, 0, 0);
}

static HWND make_window_a(const char *class) {
    HWND h = CreateWindowExA(0, class, "", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, 0);
    return h ? h : CreateWindowExA(0, class, "", WS_POPUP, 0, 0, 0, 0, 0, 0, 0, 0);
}

static void send_traced(const char *name, UINT m) {
    tclear();
    LRESULT r = SendMessageW(win, m, 0, 0);
    tshow(name);
    out(name);
    out("-result ");
    hex((unsigned long long)r);
    out("\n");
}

static void subclass_tests(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = original;
    wc.lpszClassName = L"cc_ordinals_w";
    RegisterClassW(&wc);
    win = make_window(L"cc_ordinals_w");
    check("sub-window", win != 0);
    LONG_PTR proc0 = GetWindowLongPtrW(win, GWLP_WNDPROC);

    // Bad arguments.
    check("sub-set-null-window", SetWindowSubclass(0, sub_a, 1, 0));
    check("sub-set-null-proc", SetWindowSubclass(win, 0, 1, 0));
    DWORD_PTR ref = 0x55;
    check("sub-get-none", GetWindowSubclass(win, sub_a, 1, &ref));
    check("sub-remove-none", RemoveWindowSubclass(win, sub_a, 1));
    check("sub-def-unsubclassed-zero", DefSubclassProc(win, M_PLAIN, 0, 0) == 0);

    // A, then B: the newest is called first, each with its id and data.
    check("sub-set-a", SetWindowSubclass(win, sub_a, 1, 11));
    check("sub-proc-replaced", GetWindowLongPtrW(win, GWLP_WNDPROC) != proc0);
    check("sub-set-b", SetWindowSubclass(win, sub_b, 2, 22));
    send_traced("sub-chain", M_PLAIN);
    // The same callback with another id is another entry.
    check("sub-set-a3", SetWindowSubclass(win, sub_a, 3, 33));
    send_traced("sub-chain-a3", M_PLAIN);
    // Setting an installed one again changes its data, not its place.
    check("sub-reset-a", SetWindowSubclass(win, sub_a, 1, 99));
    ref = 0;
    check("sub-get-a", GetWindowSubclass(win, sub_a, 1, &ref));
    check("sub-get-a-data", ref == 99);
    check("sub-get-a-null-out", GetWindowSubclass(win, sub_a, 1, 0));
    check("sub-get-wrong-id", GetWindowSubclass(win, sub_a, 7, &ref));
    send_traced("sub-chain-reset", M_PLAIN);
    check("sub-remove-a3", RemoveWindowSubclass(win, sub_a, 3));
    check("sub-remove-a3-again", RemoveWindowSubclass(win, sub_a, 3));

    // B removes itself during a message: the message still goes on.
    send_traced("sub-remove-self", M_REMOVE_SELF);
    send_traced("sub-after-remove-self", M_PLAIN);
    // B removes A, below it, before passing the message on.
    check("sub-set-b-again", SetWindowSubclass(win, sub_b, 2, 22));
    send_traced("sub-remove-below", M_REMOVE_BELOW);
    send_traced("sub-after-remove-below", M_PLAIN);
    // B adds C during a message: C is not called for that message.
    send_traced("sub-add", M_ADD);
    send_traced("sub-after-add", M_PLAIN);
    // A message sent during a message goes through the whole chain.
    check("sub-remove-c", RemoveWindowSubclass(win, sub_c, 5));
    check("sub-set-a-again", SetWindowSubclass(win, sub_a, 1, 11));
    send_traced("sub-nested", M_NESTED);

    // All removed: the original procedure is back.
    check("sub-remove-a", RemoveWindowSubclass(win, sub_a, 1));
    check("sub-remove-b", RemoveWindowSubclass(win, sub_b, 2));
    check("sub-proc-restored", GetWindowLongPtrW(win, GWLP_WNDPROC) == proc0);
    send_traced("sub-unsubclassed", M_PLAIN);

    // WM_NCDESTROY: each callback gets it, then the original procedure.
    check("sub-set-d", SetWindowSubclass(win, sub_d, 1, 0));
    check("sub-set-e", SetWindowSubclass(win, sub_e, 1, 0));
    tclear();
    check("sub-destroy", DestroyWindow(win));
    tshow("sub-ncdestroy");
    check("sub-gone", IsWindow(win));

    // An ANSI window becomes Unicode while subclassed; its procedure still
    // gets ANSI text, and it is ANSI again once the chain is empty.
    WNDCLASSA wca = {0};
    wca.lpfnWndProc = original_a;
    wca.lpszClassName = "cc_ordinals_a";
    RegisterClassA(&wca);
    HWND a = make_window_a("cc_ordinals_a");
    check("sub-ansi-window", a != 0);
    check("sub-ansi-unicode-before", IsWindowUnicode(a));
    check("sub-ansi-set", SetWindowSubclass(a, sub_c, 1, 0));
    check("sub-ansi-unicode-during", IsWindowUnicode(a));
    seen_text_ansi = 0;
    SendMessageW(a, WM_SETTEXT, 0, (LPARAM)L"abc");
    check("sub-ansi-text-converted", seen_text_ansi);
    check("sub-ansi-remove", RemoveWindowSubclass(a, sub_c, 1));
    check("sub-ansi-unicode-after", IsWindowUnicode(a));
    DestroyWindow(a);
}

// ------------------------------------------------------------ icons

static unsigned char ico[32768];
static const WCHAR ICO_NAME[] = L"cc_ordinals_scale.ico";

/// An .ico file of square 32-bit images of `sizes`, each one colour (B, G,
/// R), opaque.
static unsigned make_ico(const int *sizes, const unsigned *colors, int n) {
    unsigned at = 6 + 16 * n;
    ico[0] = 0, ico[1] = 0, ico[2] = 1, ico[3] = 0, ico[4] = (unsigned char)n, ico[5] = 0;
    for (int i = 0; i < n; i++) {
        int s = sizes[i];
        unsigned mask_row = ((s + 31) / 32) * 4;
        unsigned len = 40 + s * s * 4 + mask_row * s;
        unsigned char *e = ico + 6 + 16 * i;
        e[0] = (unsigned char)s, e[1] = (unsigned char)s, e[2] = 0, e[3] = 0;
        e[4] = 1, e[5] = 0, e[6] = 32, e[7] = 0;
        for (int k = 0; k < 4; k++) {
            e[8 + k] = (unsigned char)(len >> (8 * k));
            e[12 + k] = (unsigned char)(at >> (8 * k));
        }
        unsigned char *b = ico + at;
        for (unsigned k = 0; k < len; k++)
            b[k] = 0;
        b[0] = 40;
        b[4] = (unsigned char)s;
        b[8] = (unsigned char)(2 * s);
        b[12] = 1;
        b[14] = 32;
        unsigned char *px = b + 40;
        for (int k = 0; k < s * s; k++) {
            px[4 * k] = (unsigned char)(colors[i] >> 16);
            px[4 * k + 1] = (unsigned char)(colors[i] >> 8);
            px[4 * k + 2] = (unsigned char)colors[i];
            px[4 * k + 3] = 0xFF;
        }
        at += len;
    }
    return at;
}

static int write_ico(unsigned n) {
    HANDLE f = CreateFileW(ICO_NAME, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    DWORD w = 0;
    BOOL ok = WriteFile(f, ico, n, &w, 0);
    CloseHandle(f);
    return ok && w == n;
}

static unsigned pixels[256 * 256];

/// The icon's colour bitmap size, and its centre pixel's dominant channel:
/// 'R', 'G', 'B' or '?'.
static void icon_facts(HICON h, int *w, int *hh, char *dominant) {
    *w = *hh = 0;
    *dominant = '?';
    ICONINFO ii;
    if (!GetIconInfo(h, &ii))
        return;
    HBITMAP bmp = ii.hbmColor ? ii.hbmColor : ii.hbmMask;
    BITMAP bm = {0};
    GetObjectW(bmp, sizeof bm, &bm);
    *w = bm.bmWidth;
    *hh = ii.hbmColor ? bm.bmHeight : bm.bmHeight / 2;
    if (ii.hbmColor && bm.bmWidth <= 256 && bm.bmHeight <= 256) {
        BITMAPINFO bi = {0};
        bi.bmiHeader.biSize = sizeof bi.bmiHeader;
        bi.bmiHeader.biWidth = bm.bmWidth;
        bi.bmiHeader.biHeight = -bm.bmHeight;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        HDC dc = GetDC(0);
        if (GetDIBits(dc, ii.hbmColor, 0, bm.bmHeight, pixels, &bi, DIB_RGB_COLORS)) {
            unsigned p = pixels[(bm.bmHeight / 2) * bm.bmWidth + bm.bmWidth / 2];
            unsigned b = p & 0xFF, g = (p >> 8) & 0xFF, r = (p >> 16) & 0xFF;
            *dominant = r > g && r > b ? 'R' : g > r && g > b ? 'G' : b > r && b > g ? 'B' : '?';
        }
        ReleaseDC(0, dc);
    }
    if (ii.hbmColor)
        DeleteObject(ii.hbmColor);
    if (ii.hbmMask)
        DeleteObject(ii.hbmMask);
}

/// `name hr=<hex> icon=yes|no size=<w>x<h> colour=<c>`.
static void show_icon(const char *name, HRESULT hr, HICON h) {
    out(name);
    out(" hr=");
    hex((unsigned)hr);
    out(h ? " icon=yes" : " icon=no");
    if (h) {
        int w, hh;
        char c;
        icon_facts(h, &w, &hh, &c);
        out(" size=");
        dec(w);
        out("x");
        dec(hh);
        char cs[2] = {c, 0};
        out(" colour=");
        out(cs);
    }
    out("\n");
}

static void icon_tests(void) {
    HICON h = (HICON)1;
    HRESULT hr = LoadIconWithScaleDown(0, MAKEINTRESOURCEW(32512), 20, 20, &h);
    out("icon-system-20 hr=");
    hex((unsigned)hr);
    out("\n");
    if (h) {
        int w, hh;
        char c;
        icon_facts(h, &w, &hh, &c);
        line("icon-system-20-width", w);
        line("icon-system-20-height", hh);
        check("icon-system-20-destroy", DestroyIcon(h));
    }
    h = (HICON)1;
    hr = LoadIconWithScaleDown(0, MAKEINTRESOURCEW(32512), 48, 48, &h);
    if (h) {
        int w, hh;
        char c;
        icon_facts(h, &w, &hh, &c);
        line("icon-system-48-width", w);
        line("icon-system-48-height", hh);
        DestroyIcon(h);
    }
    check("icon-system-48-ok", hr == S_OK && h != 0);
    // A module without the resource, a file that does not exist: the
    // error as an HRESULT and no icon.
    h = (HICON)1;
    hr = LoadIconWithScaleDown(GetModuleHandleW(0), MAKEINTRESOURCEW(1), 16, 16, &h);
    out("icon-module-missing hr=");
    hex((unsigned)hr);
    out("\n");
    check("icon-module-missing-null", h == 0);
    h = (HICON)1;
    hr = LoadIconWithScaleDown(0, L"cc_ordinals_missing.ico", 16, 16, &h);
    out("icon-file-missing hr=");
    hex((unsigned)hr);
    out("\n");
    check("icon-file-missing-null", h == 0);

    // A file with a red 16 and a blue 48: the closest size and the next
    // larger one agree, so LoadImage's choice and the scaled-down one do.
    static const int sizes[] = {16, 48};
    static const unsigned colors[] = {0x0000FF, 0xFF0000};
    check("icon-file-written", write_ico(make_ico(sizes, colors, 2)));
    static const int asks[] = {16, 48, 40, 64};
    static const char *names[] = {"icon-file-16", "icon-file-48", "icon-file-40", "icon-file-64"};
    for (int i = 0; i < 4; i++) {
        h = 0;
        hr = LoadIconWithScaleDown(0, ICO_NAME, asks[i], asks[i], &h);
        show_icon(names[i], hr, h);
        if (h)
            DestroyIcon(h);
    }
    DeleteFileW(ICO_NAME);
}

static int mode_oracle(void) {
    InitCommonControls();
    out("init-common-controls returned\n");
    subclass_tests();
    icon_tests();
    return 0;
}

// ------------------------------------------------------------ selfcheck

/// `a` then `b`, in a buffer of its own.
static const char *cat(const char *a, const char *b) {
    static char buf[4][80];
    static int next;
    char *d = buf[next++ % 4];
    int k = 0;
    while (*a && k < 40)
        d[k++] = *a++;
    while (*b && k < 79)
        d[k++] = *b++;
    d[k] = 0;
    return d;
}

static void scaled(const char *name, int ask, int want_size, char want_colour) {
    HICON h = 0;
    HRESULT hr = LoadIconWithScaleDown(0, ICO_NAME, ask, ask, &h);
    expect(name, hr, S_OK);
    if (!h)
        return;
    int w, hh;
    char c;
    icon_facts(h, &w, &hh, &c);
    expect(cat(name, "-width"), w, want_size);
    expect(cat(name, "-colour"), c, want_colour);
    DestroyIcon(h);
}

// ------------------------------------------------------------ selfcheck: the version, pages and image info

/// A named export of comctl32, typed from its <commctrl.h> prototype.
#define CF(name) ((__typeof__(&name))(void *)GetProcAddress(GetModuleHandleW(L"comctl32.dll"), #name))

static void fill(void *p, unsigned char b, unsigned n) {
    volatile unsigned char *d = p;
    for (unsigned i = 0; i < n; i++)
        d[i] = b;
}

/// shlwapi.h's DLLVERSIONINFO2 (DLLVERSIONINFO and two fields).
typedef struct {
    DWORD cbSize, dwMajorVersion, dwMinorVersion, dwBuildNumber, dwPlatformID;
    DWORD dwFlags;
    ULONGLONG ullVersion;
} dllversion2_t;
typedef HRESULT(CALLBACK *dllgetversion_fn)(dllversion2_t *);

/// DllGetVersion under the Common-Controls 6 manifest: 6.16, build 10586,
/// DLLVER_PLATFORM_NT for the 20-byte form, as native runs show
/// (task51-version-r1 and r2, `comctl-v6-version`). The 32-byte form's
/// dwFlags 0 and ullVersion MAKEDLLVERULL(6, 16, 10586, 0), and the
/// 20-byte form's bytes past cbSize left alone, follow the SDK and the
/// documentation: not natively observed.
static void version_checks(void) {
    dllgetversion_fn f = (dllgetversion_fn)(void *)GetProcAddress(GetModuleHandleW(L"comctl32.dll"), "DllGetVersion");
    expect("dllver-export", f != 0, 1);
    if (!f)
        return;
    dllversion2_t v;
    fill(&v, 0xAA, sizeof v);
    v.cbSize = 20;
    expect("dllver-hr", f(&v), S_OK);
    expect("dllver-size", v.cbSize, 20);
    expect("dllver-major", v.dwMajorVersion, 6);
    expect("dllver-minor", v.dwMinorVersion, 16);
    expect("dllver-build", v.dwBuildNumber, 10586);
    expect("dllver-platform", v.dwPlatformID, 2);
    expect("dllver-past-size", v.dwFlags, 0xAAAAAAAA);
    fill(&v, 0xAA, sizeof v);
    v.cbSize = sizeof v;
    expect("dllver2-size-of", sizeof v, 32);
    expect("dllver2-hr", f(&v), S_OK);
    expect("dllver2-major", v.dwMajorVersion, 6);
    expect("dllver2-minor", v.dwMinorVersion, 16);
    expect("dllver2-build", v.dwBuildNumber, 10586);
    expect("dllver2-platform", v.dwPlatformID, 2);
    expect("dllver2-flags", v.dwFlags, 0);
    expect("dllver2-ullversion", (long long)v.ullVersion, (6LL << 48) | (16LL << 32) | (10586LL << 16));
}

/// What the page callback saw: its calls, the last message, and the
/// page's size, lParam and strings.
static int psp_calls, psp_msg, psp_size, psp_title, psp_header, psp_subtitle;
static LPARAM psp_lparam;

static UINT CALLBACK psp_cb(HWND h, UINT msg, LPPROPSHEETPAGEW p) {
    (void)h;
    psp_calls++;
    psp_msg = (int)msg;
    psp_size = (int)p->dwSize;
    psp_lparam = p->lParam;
    psp_title = p->pszTitle && wsame(p->pszTitle, L"Page");
    psp_header = p->dwSize >= PROPSHEETPAGEW_V2_SIZE && p->pszHeaderTitle && wsame(p->pszHeaderTitle, L"Head");
    psp_subtitle =
        p->dwSize >= PROPSHEETPAGEW_V2_SIZE && p->pszHeaderSubTitle && wsame(p->pszHeaderSubTitle, L"Sub");
    return 1;
}

/// One page of `size` bytes with a title, header strings (from V2), a
/// callback and a parent count: PSPCB_ADDREF and the count up at
/// creation, PSPCB_RELEASE and the count down at destruction (Learn's
/// PROPSHEETPAGE and PropSheetPageProc); the strings are the page's own
/// copies (D372), so the caller's buffers may change between the two. Not
/// natively observed beyond r3's `cc-psp-*` results.
static void page_checks(const char *name, UINT size) {
    static const struct {
        DLGTEMPLATE t;
        WORD menu, cls, title;
    } tpl = {{WS_CHILD, 0, 0, 0, 0, 100, 50}, 0, 0, 0};
    WCHAR title[] = L"Page", head[] = L"Head", sub[] = L"Sub";
    UINT ref = 0;
    // Room for the V4 form (hbmHeader after hActCtx), which this SDK
    // configuration's PROPSHEETPAGEW (V3, 96 bytes) leaves out.
    struct {
        PROPSHEETPAGEW p;
        HBITMAP header_bitmap;
    } room;
    fill(&room, 0, sizeof room);
    PROPSHEETPAGEW *pg = &room.p;
    pg->dwSize = size;
    pg->dwFlags = PSP_DLGINDIRECT | PSP_USETITLE | PSP_USEREFPARENT | PSP_USECALLBACK | PSP_USEHEADERTITLE |
                 PSP_USEHEADERSUBTITLE;
    pg->pResource = &tpl.t;
    pg->pszTitle = title;
    pg->lParam = 0x5150;
    pg->pfnCallback = psp_cb;
    pg->pcRefParent = &ref;
    pg->pszHeaderTitle = head;
    pg->pszHeaderSubTitle = sub;
    int headers = size >= PROPSHEETPAGEW_V2_SIZE;
    psp_calls = 0;
    HPROPSHEETPAGE hp = CF(CreatePropertySheetPageW)(pg);
    expect(cat(name, "-create"), hp != 0, 1);
    if (!hp)
        return;
    expect(cat(name, "-create-ref"), ref, 1);
    expect(cat(name, "-create-calls"), psp_calls, 1);
    expect(cat(name, "-create-msg"), psp_msg, PSPCB_ADDREF);
    expect(cat(name, "-create-size"), psp_size, size);
    expect(cat(name, "-create-lparam"), psp_lparam, 0x5150);
    expect(cat(name, "-create-title"), psp_title, 1);
    expect(cat(name, "-create-header"), psp_header, headers);
    expect(cat(name, "-create-subtitle"), psp_subtitle, headers);
    title[0] = head[0] = sub[0] = L'X';
    psp_calls = 0;
    expect(cat(name, "-destroy"), CF(DestroyPropertySheetPage)(hp), 1);
    expect(cat(name, "-destroy-ref"), ref, 0);
    expect(cat(name, "-destroy-calls"), psp_calls, 1);
    expect(cat(name, "-destroy-msg"), psp_msg, PSPCB_RELEASE);
    expect(cat(name, "-destroy-lparam"), psp_lparam, 0x5150);
    expect(cat(name, "-destroy-title"), psp_title, 1);
    expect(cat(name, "-destroy-header"), psp_header, headers);
    expect(cat(name, "-destroy-subtitle"), psp_subtitle, headers);
}

/// ImageList_GetImageInfo under version 6: the second of two 16x16
/// images below the first (r3's version 6 pass, `cc-il-imageinfo-rect
/// 0,16,16,32`), the list's bitmap, and its monochrome mask, NULL for a
/// list without one (Learn's IMAGEINFO: not natively observed).
static void imageinfo_checks(void) {
    HBITMAP img = CreateBitmap(32, 16, 1, 32, 0), msk = CreateBitmap(32, 16, 1, 1, 0);
    for (int masked = 1; masked >= 0; masked--) {
        const char *name = masked ? "il-masked" : "il-plain";
        HIMAGELIST il = CF(ImageList_Create)(16, 16, ILC_COLOR32 | (masked ? ILC_MASK : 0), 4, 4);
        expect(cat(name, "-create"), il != 0, 1);
        if (!il)
            continue;
        expect(cat(name, "-add"), CF(ImageList_Add)(il, img, masked ? msk : 0), 0);
        IMAGEINFO ii;
        fill(&ii, 0xAA, sizeof ii);
        expect(cat(name, "-info"), CF(ImageList_GetImageInfo)(il, 1, &ii), 1);
        expect(cat(name, "-info-left"), ii.rcImage.left, 0);
        expect(cat(name, "-info-top"), ii.rcImage.top, 16);
        expect(cat(name, "-info-right"), ii.rcImage.right, 16);
        expect(cat(name, "-info-bottom"), ii.rcImage.bottom, 32);
        BITMAP bm;
        fill(&bm, 0, sizeof bm);
        expect(cat(name, "-info-image"), GetObjectW(ii.hbmImage, sizeof bm, &bm) != 0, 1);
        if (masked) {
            fill(&bm, 0, sizeof bm);
            expect(cat(name, "-info-mask"), GetObjectW(ii.hbmMask, sizeof bm, &bm) != 0, 1);
            expect(cat(name, "-info-mask-bits"), bm.bmBitsPixel, 1);
        } else {
            expect(cat(name, "-info-mask"), ii.hbmMask == 0, 1);
        }
        expect(cat(name, "-info-bad"), CF(ImageList_GetImageInfo)(il, 9, &ii), 0);
        CF(ImageList_Destroy)(il);
    }
    DeleteObject(img);
    DeleteObject(msk);
}

static int mode_selfcheck(void) {
    version_checks();
    page_checks("psp-v1", PROPSHEETPAGEW_V1_SIZE);
    page_checks("psp-v4", 104);
    imageinfo_checks();

    // A red 24 and a blue 48.
    static const int sizes[] = {24, 48};
    static const unsigned colors[] = {0x0000FF, 0xFF0000};
    expect("selfcheck-file-written", write_ico(make_ico(sizes, colors, 2)), 1);
    // 32 asked: LoadImage's closest image is the 24; Windows' documented
    // choice is the larger 48, scaled down.
    scaled("scaledown-32", 32, 32, 'B');
    scaled("scaledown-24", 24, 24, 'R');
    scaled("scaledown-20", 20, 20, 'R');
    scaled("scaledown-25", 25, 25, 'B');
    // Nothing larger: the largest, scaled up.
    scaled("scaledown-96", 96, 96, 'B');
    DeleteFileW(ICO_NAME);

    // A window that no longer exists cannot be subclassed.
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = original;
    wc.lpszClassName = L"cc_ordinals_s";
    RegisterClassW(&wc);
    HWND w = make_window(L"cc_ordinals_s");
    expect("subclass-window-created", w != 0, 1);
    DestroyWindow(w);
    expect("subclass-destroyed-window", SetWindowSubclass(w, sub_a, 1, 0), FALSE);

    out(failures ? "cc selfcheck: fail\n" : "cc selfcheck: pass\n");
    return failures;
}

// ------------------------------------------------------------ taskdialog (self-checking)

static int step;
static struct {
    UINT n;
    WPARAM wp;
} events[64];
static int nev, bad_data, bad_hwnd, visible_at_created, alive_at_created;
static HWND first_hwnd;
static WCHAR caption[128];

static HRESULT CALLBACK td_cb(HWND h, UINT n, WPARAM wp, LPARAM lp, LONG_PTR ref) {
    if (nev < 64) {
        events[nev].n = n;
        events[nev].wp = wp;
        nev++;
    }
    if (ref != 77)
        bad_data++;
    if (!first_hwnd)
        first_hwnd = h;
    else if (h != first_hwnd)
        bad_hwnd++;
    if (n == TDN_CREATED) {
        alive_at_created = IsWindow(h);
        visible_at_created = IsWindowVisible(h);
        GetWindowTextW(h, caption, 128);
        switch (step) {
        case 1:
            SendMessageW(h, TDM_CLICK_BUTTON, IDCANCEL, 0);
            break;
        case 2:
            SendMessageW(h, TDM_CLICK_BUTTON, 100, 0);
            SendMessageW(h, TDM_CLICK_BUTTON, 101, 0);
            break;
        case 3:
            SendMessageW(h, TDM_CLICK_RADIO_BUTTON, 202, 0);
            SendMessageW(h, TDM_CLICK_VERIFICATION, FALSE, 0);
            SendMessageW(h, TDM_CLICK_BUTTON, IDOK, 0);
            break;
        case 8:
            PostMessageW(h, WM_CLOSE, 0, 0);
            break;
        case 9:
            break;
        default:
            SendMessageW(h, TDM_CLICK_BUTTON, IDOK, 0);
        }
    }
    if (n == TDN_TIMER && step == 9)
        SendMessageW(h, TDM_CLICK_BUTTON, IDOK, 0);
    if (n == TDN_BUTTON_CLICKED && step == 2 && wp == 100)
        return S_FALSE;
    return S_OK;
}

static void td_run(int s, TASKDIALOGCONFIG *c, int *b, int *r, BOOL *v, HRESULT *hr) {
    step = s;
    nev = bad_data = bad_hwnd = visible_at_created = alive_at_created = 0;
    first_hwnd = 0;
    caption[0] = 0;
    *b = *r = -1;
    *v = -1;
    c->cbSize = sizeof *c;
    c->pfCallback = td_cb;
    c->lpCallbackData = 77;
    *hr = TaskDialogIndirect(c, b, r, v);
}

/// The notifications, as "n" or "n:wp" for clicks.
static void events_text(char *buf) {
    unsigned k = 0;
    for (int i = 0; i < nev && k < 100; i++) {
        if (i)
            buf[k++] = ' ';
        UINT n = events[i].n;
        buf[k++] = n < 10 ? '0' + (char)n : 'X';
        if (n == TDN_BUTTON_CLICKED || n == TDN_RADIO_BUTTON_CLICKED || n == TDN_VERIFICATION_CLICKED) {
            buf[k++] = ':';
            char d[12];
            int m = 0;
            unsigned long long v = events[i].wp;
            do {
                d[m++] = '0' + v % 10;
                v /= 10;
            } while (v);
            while (m)
                buf[k++] = d[--m];
        }
    }
    buf[k] = 0;
}

static void expect_events(const char *name, const char *want) {
    char got[128];
    events_text(got);
    if (!same(got, want)) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got \"");
        out(got);
        out("\" want \"");
        out(want);
        out("\"\n");
    }
}

static void common_checks(const char *name) {
    expect(cat(name, "-callback-data"), bad_data, 0);
    expect(cat(name, "-one-window"), bad_hwnd, 0);
    expect(cat(name, "-alive-at-created"), alive_at_created, 1);
    expect(cat(name, "-hidden-at-created"), visible_at_created, 0);
    expect(cat(name, "-destroyed-after"), IsWindow(first_hwnd), 0);
}

static TASKDIALOG_BUTTON radios[] = {{200, L"First"}, {201, L"Second"}, {202, L"Third"}};
static TASKDIALOG_BUTTON custom[] = {{100, L"Alpha"}, {101, L"Beta"}};

static VOID CALLBACK close_simple(HWND h, UINT m, UINT_PTR id, DWORD t) {
    HWND d = FindWindowW(0, L"cc_ordinals simple");
    if (d)
        SendMessageW(d, TDM_CLICK_BUTTON, IDOK, 0);
}

static int mode_taskdialog(void) {
    TASKDIALOGCONFIG c;
    int b, r;
    BOOL v;
    HRESULT hr;
    char *z;

    // Bad arguments: E_INVALIDARG, the outputs untouched.
    b = -1;
    expect("td-null", TaskDialogIndirect(0, &b, 0, 0), E_INVALIDARG);
    z = (char *)&c;
    for (unsigned i = 0; i < sizeof c; i++)
        z[i] = 0;
    c.cbSize = 12;
    expect("td-bad-size", TaskDialogIndirect(&c, &b, 0, 0), E_INVALIDARG);
    expect("td-bad-size-button", b, -1);
    expect("td-config-size", sizeof c, 160);

#define RESET()                                                                                                    \
    do {                                                                                                           \
        z = (char *)&c;                                                                                            \
        for (unsigned i = 0; i < sizeof c; i++)                                                                    \
            z[i] = 0;                                                                                              \
        c.pszWindowTitle = L"cc_ordinals";                                                                         \
        c.pszMainInstruction = L"Main instruction";                                                                \
        c.pszContent = L"Content";                                                                                 \
    } while (0)

    // 1. OK and Cancel, Cancel clicked: constructed, created, the click,
    // destroyed; the caption is the title.
    RESET();
    c.dwCommonButtons = TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON;
    td_run(1, &c, &b, &r, &v, &hr);
    expect("td-cancel-hr", hr, S_OK);
    expect_events("td-cancel-events", "7 0 2:2 5");
    expect("td-cancel-button", b, IDCANCEL);
    expect("td-cancel-radio", r, 0);
    expect("td-cancel-verification", v, 0);
    expect("td-cancel-caption", wsame(caption, L"cc_ordinals"), 1);
    common_checks("td-cancel");

    // 2. Custom buttons: S_FALSE keeps the dialog open.
    RESET();
    c.cButtons = 2;
    c.pButtons = custom;
    c.dwCommonButtons = TDCBF_CLOSE_BUTTON;
    td_run(2, &c, &b, &r, &v, &hr);
    expect("td-custom-hr", hr, S_OK);
    expect_events("td-custom-events", "7 0 2:100 2:101 5");
    expect("td-custom-button", b, 101);
    common_checks("td-custom");

    // 3. Radio buttons and the check box changed, then OK.
    RESET();
    c.dwCommonButtons = TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON;
    c.cRadioButtons = 3;
    c.pRadioButtons = radios;
    c.nDefaultRadioButton = 201;
    c.pszVerificationText = L"Verify";
    c.dwFlags = TDF_VERIFICATION_FLAG_CHECKED;
    td_run(3, &c, &b, &r, &v, &hr);
    expect_events("td-radio-events", "7 0 6:202 8:0 2:1 5");
    expect("td-radio-button", b, IDOK);
    expect("td-radio-radio", r, 202);
    expect("td-radio-verification", v, 0);

    // 4. The defaults kept: nDefaultRadioButton, the check box checked.
    td_run(4, &c, &b, &r, &v, &hr);
    expect("td-defaults-radio", r, 201);
    expect("td-defaults-verification", v, 1);

    // 5. TDF_NO_DEFAULT_RADIO_BUTTON: no implicit default (an explicit
    // nDefaultRadioButton stays selected, as Wine 11.22 has it).
    c.dwFlags = TDF_NO_DEFAULT_RADIO_BUTTON;
    c.nDefaultRadioButton = 0;
    td_run(5, &c, &b, &r, &v, &hr);
    expect("td-no-default-radio", r, 0);
    expect("td-no-default-verification", v, 0);
    c.nDefaultRadioButton = 202;
    td_run(5, &c, &b, &r, &v, &hr);
    expect("td-no-default-explicit-radio", r, 202);

    // 6. An nDefaultRadioButton that is no radio button: the first.
    c.dwFlags = 0;
    c.nDefaultRadioButton = 5;
    td_run(6, &c, &b, &r, &v, &hr);
    expect("td-bad-default-radio", r, 200);

    // 7. No buttons at all: an OK button. No title: the program's name.
    RESET();
    c.pszWindowTitle = 0;
    td_run(7, &c, &b, &r, &v, &hr);
    expect("td-no-buttons-hr", hr, S_OK);
    expect("td-no-buttons-button", b, IDOK);
    expect("td-no-title-caption", wsame(caption, L"cc_ordinals_v6.exe"), 1);

    // 8. TDF_ALLOW_DIALOG_CANCELLATION: WM_CLOSE is the IDCANCEL click.
    RESET();
    c.dwCommonButtons = TDCBF_OK_BUTTON;
    c.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
    td_run(8, &c, &b, &r, &v, &hr);
    expect_events("td-allow-cancel-events", "7 0 2:2 5");
    expect("td-allow-cancel-button", b, IDCANCEL);

    // 9. TDF_CALLBACK_TIMER: TDN_TIMER with the time since creation.
    RESET();
    c.dwCommonButtons = TDCBF_OK_BUTTON;
    c.dwFlags = TDF_CALLBACK_TIMER;
    td_run(9, &c, &b, &r, &v, &hr);
    expect_events("td-timer-events", "7 0 4 2:1 5");
    expect("td-timer-elapsed-bounded", events[2].wp < 10000, 1);
    expect("td-timer-button", b, IDOK);

    // TaskDialog: the simple form, closed from a thread timer.
    b = -1;
    UINT_PTR t = SetTimer(0, 0, 50, close_simple);
    hr = TaskDialog(0, 0, L"cc_ordinals simple", L"Main", L"Content", TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON,
                    TD_INFORMATION_ICON, &b);
    KillTimer(0, t);
    expect("td-simple-hr", hr, S_OK);
    expect("td-simple-button", b, IDOK);

    out(failures ? "cc taskdialog: fail\n" : "cc taskdialog: pass\n");
    return failures;
}

static const WCHAR *arg(void) {
    const WCHAR *c = GetCommandLineW();
    if (*c == L'"') {
        c++;
        while (*c && *c != L'"')
            c++;
        if (*c)
            c++;
    } else {
        while (*c && *c != L' ')
            c++;
    }
    while (*c == L' ')
        c++;
    return c;
}

void entry(void) {
    const WCHAR *m = arg();
    int r;
    if (wsame(m, L"selfcheck"))
        r = mode_selfcheck();
    else if (wsame(m, L"taskdialog"))
        r = mode_taskdialog();
    else
        r = mode_oracle();
    ExitProcess(r);
}
