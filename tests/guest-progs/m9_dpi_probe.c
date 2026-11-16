// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 25: an observation-only probe of DPI awareness, monitor topology,
// window geometry, resizing and display modes on native Windows. No verdict
// and no golden: every line is "observe <name> <value...>" and the program
// exits 0. Handles are printed as relations ("valid", "same", "null"); DPI
// awareness contexts as the values Windows returns (they are small tagged
// numbers, not addresses); rectangles as "l,t,r,b".
//
// Every user32, gdi32 and shcore function is resolved at run time, so the
// probe also runs where one is missing ("observe missing <name>").
//
// The parent (no arguments) copies itself into a temporary directory once
// per awareness variant, gives the copy an external manifest or none, and
// runs it as "child <variant>": the child prints its process and thread
// awareness, the setters' results in order, thread overrides and a window's
// context ("aw" family). Then, in the parent itself (no manifest), families,
// each in its own thread, at most 60 s (regprobe.h):
// - contexts: IsValid/GetAwarenessFrom/GetDpiFrom/AreEqual on every pseudo
//   context, garbage and the values Windows returns; thread overrides and a
//   new thread's context;
// - metrics: GetSystemMetrics and GetSystemMetricsForDpi at 72 to 480 dpi;
// - adjust: AdjustWindowRect(Ex)(ForDpi) for styles, extended styles,
//   menus and DPIs, bad arguments;
// - spi: SystemParametersInfoA/W(ForDpi): work area, non-client metrics,
//   icon title font, icon metrics;
// - monitors: EnumDisplayMonitors, GetMonitorInfoA/W, MonitorFromPoint,
//   MonitorFromRect, MonitorFromWindow, GetDpiForMonitor, the shcore scale
//   factors, EnumDisplayDevicesW;
// - modes: EnumDisplaySettings(A/W/ExW) and ChangeDisplaySettings(Ex)W
//   with CDS_TEST, bad modes, bad flags;
// - geometry: creation traces and rectangles per style, CW_USEDEFAULT,
//   SetWindowPos and MoveWindow traces, WM_NCCALCSIZE and WM_GETMINMAXINFO
//   overrides, minimize and maximize with GetWindowPlacement, IsIconic,
//   IsZoomed, SetWindowPlacement, ShowWindowAsync, coordinate mapping, the
//   desktop window, DeferWindowPos, WM_DPICHANGED sent by hand, a popup
//   covering the monitor;
// - modechange (last): a real ChangeDisplaySettingsW to 800x600 and back,
//   with the WM_DISPLAYCHANGE a window gets and the metrics in between.

#include "regprobe.h"
#include <shellscalingapi.h>

#pragma clang diagnostic ignored "-Wunused-function"

// ------------------------------------------------------------ run-time imports

static HMODULE user32_, gdi32_, shcore_;

static unsigned long long missing_fn(void) {
    return 0;
}
static const char *missing_seen[96];
static unsigned missing_count;
static FARPROC resolve(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (p)
        return p;
    for (unsigned i = 0; i < missing_count; i++)
        if (missing_seen[i] == n)
            return (FARPROC)(void *)missing_fn;
    if (missing_count < 96)
        missing_seen[missing_count++] = n;
    out("observe missing ");
    out(n);
    out("\n");
    return (FARPROC)(void *)missing_fn;
}
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define GF(name) ((__typeof__(&name))(void *)resolve(gdi32_, #name))
#define SF(name) ((__typeof__(&name))(void *)resolve(shcore_, #name))

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define ShowWindowAsync(...) UF(ShowWindowAsync)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define CallWindowProcW(...) UF(CallWindowProcW)(__VA_ARGS__)
#define GetClientRect(...) UF(GetClientRect)(__VA_ARGS__)
#define GetWindowRect(...) UF(GetWindowRect)(__VA_ARGS__)
#define GetUpdateRect(...) UF(GetUpdateRect)(__VA_ARGS__)
#define ValidateRect(...) UF(ValidateRect)(__VA_ARGS__)
#define SetWindowPos(...) UF(SetWindowPos)(__VA_ARGS__)
#define MoveWindow(...) UF(MoveWindow)(__VA_ARGS__)
#define IsIconic(...) UF(IsIconic)(__VA_ARGS__)
#define IsZoomed(...) UF(IsZoomed)(__VA_ARGS__)
#define GetWindowPlacement(...) UF(GetWindowPlacement)(__VA_ARGS__)
#define SetWindowPlacement(...) UF(SetWindowPlacement)(__VA_ARGS__)
#define SetWindowLongPtrW(...) UF(SetWindowLongPtrW)(__VA_ARGS__)
#define GetWindowLongPtrW(...) UF(GetWindowLongPtrW)(__VA_ARGS__)
#define ClientToScreen(...) UF(ClientToScreen)(__VA_ARGS__)
#define ScreenToClient(...) UF(ScreenToClient)(__VA_ARGS__)
#define MapWindowPoints(...) UF(MapWindowPoints)(__VA_ARGS__)
#define GetDesktopWindow(...) UF(GetDesktopWindow)(__VA_ARGS__)
#define BeginDeferWindowPos(...) UF(BeginDeferWindowPos)(__VA_ARGS__)
#define DeferWindowPos(...) UF(DeferWindowPos)(__VA_ARGS__)
#define EndDeferWindowPos(...) UF(EndDeferWindowPos)(__VA_ARGS__)
#define GetSystemMetrics(...) UF(GetSystemMetrics)(__VA_ARGS__)
#define GetSystemMetricsForDpi(...) UF(GetSystemMetricsForDpi)(__VA_ARGS__)
#define AdjustWindowRect(...) UF(AdjustWindowRect)(__VA_ARGS__)
#define AdjustWindowRectEx(...) UF(AdjustWindowRectEx)(__VA_ARGS__)
#define AdjustWindowRectExForDpi(...) UF(AdjustWindowRectExForDpi)(__VA_ARGS__)
#define SystemParametersInfoW(...) UF(SystemParametersInfoW)(__VA_ARGS__)
#define SystemParametersInfoA(...) UF(SystemParametersInfoA)(__VA_ARGS__)
#define SystemParametersInfoForDpi(...) UF(SystemParametersInfoForDpi)(__VA_ARGS__)
#define EnumDisplayMonitors(...) UF(EnumDisplayMonitors)(__VA_ARGS__)
#define GetMonitorInfoW(...) UF(GetMonitorInfoW)(__VA_ARGS__)
#define GetMonitorInfoA(...) UF(GetMonitorInfoA)(__VA_ARGS__)
#define MonitorFromPoint(...) UF(MonitorFromPoint)(__VA_ARGS__)
#define MonitorFromRect(...) UF(MonitorFromRect)(__VA_ARGS__)
#define MonitorFromWindow(...) UF(MonitorFromWindow)(__VA_ARGS__)
#define EnumDisplayDevicesW(...) UF(EnumDisplayDevicesW)(__VA_ARGS__)
#define EnumDisplaySettingsW(...) UF(EnumDisplaySettingsW)(__VA_ARGS__)
#define EnumDisplaySettingsA(...) UF(EnumDisplaySettingsA)(__VA_ARGS__)
#define EnumDisplaySettingsExW(...) UF(EnumDisplaySettingsExW)(__VA_ARGS__)
#define ChangeDisplaySettingsW(...) UF(ChangeDisplaySettingsW)(__VA_ARGS__)
#define ChangeDisplaySettingsExW(...) UF(ChangeDisplaySettingsExW)(__VA_ARGS__)
#define GetDC(...) UF(GetDC)(__VA_ARGS__)
#define ReleaseDC(...) UF(ReleaseDC)(__VA_ARGS__)
#define SetProcessDPIAware(...) UF(SetProcessDPIAware)(__VA_ARGS__)
#define IsProcessDPIAware(...) UF(IsProcessDPIAware)(__VA_ARGS__)
#define SetProcessDpiAwarenessContext(...) UF(SetProcessDpiAwarenessContext)(__VA_ARGS__)
#define GetThreadDpiAwarenessContext(...) UF(GetThreadDpiAwarenessContext)(__VA_ARGS__)
#define SetThreadDpiAwarenessContext(...) UF(SetThreadDpiAwarenessContext)(__VA_ARGS__)
#define GetWindowDpiAwarenessContext(...) UF(GetWindowDpiAwarenessContext)(__VA_ARGS__)
#define GetAwarenessFromDpiAwarenessContext(...) UF(GetAwarenessFromDpiAwarenessContext)(__VA_ARGS__)
#define GetDpiFromDpiAwarenessContext(...) UF(GetDpiFromDpiAwarenessContext)(__VA_ARGS__)
#define IsValidDpiAwarenessContext(...) UF(IsValidDpiAwarenessContext)(__VA_ARGS__)
#define AreDpiAwarenessContextsEqual(...) UF(AreDpiAwarenessContextsEqual)(__VA_ARGS__)
#define EnableNonClientDpiScaling(...) UF(EnableNonClientDpiScaling)(__VA_ARGS__)
#define GetDpiForWindow(...) UF(GetDpiForWindow)(__VA_ARGS__)
#define GetDpiForSystem(...) UF(GetDpiForSystem)(__VA_ARGS__)

#define GetDeviceCaps(...) GF(GetDeviceCaps)(__VA_ARGS__)

#define GetDpiForMonitor(...) SF(GetDpiForMonitor)(__VA_ARGS__)
#define GetProcessDpiAwareness(...) SF(GetProcessDpiAwareness)(__VA_ARGS__)
#define SetProcessDpiAwareness(...) SF(SetProcessDpiAwareness)(__VA_ARGS__)
#define GetScaleFactorForMonitor(...) SF(GetScaleFactorForMonitor)(__VA_ARGS__)
#define GetScaleFactorForDevice(...) SF(GetScaleFactorForDevice)(__VA_ARGS__)

// ------------------------------------------------------------ output

static char pfx[48]; // "<variant>." in a child, empty in the parent

static void phead(const char *a, const char *b) {
    out("observe ");
    out(pfx);
    out(a);
    if (b && *b) {
        out("-");
        out(b);
    }
    out(" ");
}

static void pobs(const char *a, const char *b, long long v) {
    phead(a, b);
    dec(v);
    out("\n");
}

static void pobs2(const char *a, const char *b, long long v, long long w) {
    phead(a, b);
    dec(v);
    out(" ");
    dec(w);
    out("\n");
}

static void pobs_hex(const char *a, const char *b, unsigned long long v) {
    phead(a, b);
    hex(v);
    out("\n");
}

static void pobs_s(const char *a, const char *b, const char *s) {
    phead(a, b);
    out(s);
    out("\n");
}

/// "<result> <error>" after SetLastError(0) and the call.
#define RE(a, b, expr)                                                                                                 \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        pobs2(a, b, r_, e_);                                                                                           \
    } while (0)

/// A context or pointer-sized value in hex, then the error.
#define REX(a, b, expr)                                                                                                \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        unsigned long long r_ = (unsigned long long)(expr);                                                            \
        DWORD e_ = GetLastError();                                                                                     \
        phead(a, b);                                                                                                   \
        hex(r_);                                                                                                       \
        out(" ");                                                                                                      \
        dec(e_);                                                                                                       \
        out("\n");                                                                                                     \
    } while (0)

static char nbuf[8][24];
static unsigned nnext;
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

/// A handle: "valid <error>" or "null <error>".
static void obs_h(const char *a, const char *b, const void *h, DWORD e) {
    phead(a, b);
    out(h ? "valid " : "null ");
    dec(e);
    out("\n");
}

static void put_rect(const RECT *r) {
    dec(r->left);
    out(",");
    dec(r->top);
    out(",");
    dec(r->right);
    out(",");
    dec(r->bottom);
}

static void obs_rect(const char *a, const char *b, const RECT *r) {
    phead(a, b);
    put_rect(r);
    out("\n");
}

static RECT rc(int l, int t, int r, int b) {
    RECT x = {l, t, r, b};
    return x;
}

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static int streq(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static void cp(void *d, const void *s, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((volatile char *)d)[i] = ((const char *)s)[i];
}

static WCHAR *wput_a(WCHAR *d, const char *s) {
    while (*s)
        *d++ = (WCHAR)(unsigned char)*s++;
    *d = 0;
    return d;
}

static void out_w(const WCHAR *s) {
    char t[2];
    for (; *s; s++) {
        t[0] = *s < 128 && *s > 32 ? (char)*s : '?';
        out_n(t, 1);
    }
}

// ------------------------------------------------------------ trace

static CRITICAL_SECTION tlock;
static char tbuf[16384];
static unsigned tlen;

static void tr(const char *s) {
    EnterCriticalSection(&tlock);
    while (*s && tlen < sizeof tbuf - 2)
        tbuf[tlen++] = *s++;
    tbuf[tlen++] = ' ';
    LeaveCriticalSection(&tlock);
}

/// "name:a,b,c" with up to four numbers.
static void trv(const char *name, int n, long long a, long long b, long long c, long long d) {
    char t[128];
    unsigned k = 0;
    while (*name && k < 40)
        t[k++] = *name++;
    long long v[4] = {a, b, c, d};
    for (int i = 0; i < n; i++) {
        t[k++] = i ? ',' : ':';
        const char *s = num(v[i]);
        while (*s)
            t[k++] = *s++;
    }
    t[k] = 0;
    tr(t);
}

static void obs_trace(const char *a, const char *b) {
    phead(a, b);
    EnterCriticalSection(&tlock);
    if (!tlen)
        out("-");
    out_n(tbuf, tlen);
    tlen = 0;
    LeaveCriticalSection(&tlock);
    out("\n");
}

static void clear_trace(void) {
    EnterCriticalSection(&tlock);
    tlen = 0;
    LeaveCriticalSection(&tlock);
}

// ------------------------------------------------------------ window procedure

static HINSTANCE inst;
static int nccalc_mode;  // 0 default, 1 client = window, 2 inset by 10
static int minmax_mode;  // 0 default, 1 clamp 150x100 .. 300x200
static int trace_on = 1;

static void tr_msg(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    (void)h;
    if (!trace_on)
        return;
    switch (m) {
    case WM_NCCREATE:
        tr("nccreate");
        break;
    case WM_CREATE:
        tr("create");
        break;
    case WM_DESTROY:
        tr("destroy");
        break;
    case WM_NCDESTROY:
        tr("ncdestroy");
        break;
    case WM_GETMINMAXINFO: {
        MINMAXINFO *mm = (MINMAXINFO *)lp;
        trv("minmax", 4, mm->ptMaxSize.x, mm->ptMaxSize.y, mm->ptMaxPosition.x, mm->ptMaxPosition.y);
        trv("track", 4, mm->ptMinTrackSize.x, mm->ptMinTrackSize.y, mm->ptMaxTrackSize.x, mm->ptMaxTrackSize.y);
        break;
    }
    case WM_NCCALCSIZE: {
        RECT *r = (RECT *)lp;
        trv("nccalc", 4, (long long)wp, r->left, r->top, r->right);
        trv("nccalc-b", 1, r->bottom, 0, 0, 0);
        break;
    }
    case WM_WINDOWPOSCHANGING:
    case WM_WINDOWPOSCHANGED: {
        WINDOWPOS *p = (WINDOWPOS *)lp;
        trv(m == WM_WINDOWPOSCHANGING ? "poschanging" : "poschanged", 4, p->x, p->y, p->cx, p->cy);
        trv("swp", 1, (long long)p->flags, 0, 0, 0);
        break;
    }
    case WM_MOVE:
        trv("move", 2, (short)LOWORD(lp), (short)HIWORD(lp), 0, 0);
        break;
    case WM_SIZE:
        trv("size", 3, (long long)wp, LOWORD(lp), HIWORD(lp), 0);
        break;
    case WM_SHOWWINDOW:
        trv("showwindow", 2, (long long)wp, lp, 0, 0);
        break;
    case WM_PAINT:
        tr("paint");
        break;
    case WM_ERASEBKGND:
        tr("erase");
        break;
    case WM_NCPAINT:
        tr("ncpaint");
        break;
    case WM_SYNCPAINT:
        tr("syncpaint");
        break;
    case WM_ACTIVATE:
        trv("activate", 1, (long long)LOWORD(wp), 0, 0, 0);
        break;
    case WM_ACTIVATEAPP:
        trv("activateapp", 1, (long long)wp, 0, 0, 0);
        break;
    case WM_NCACTIVATE:
        trv("ncactivate", 1, (long long)wp, 0, 0, 0);
        break;
    case WM_SETFOCUS:
        tr("setfocus");
        break;
    case WM_KILLFOCUS:
        tr("killfocus");
        break;
    case WM_QUERYOPEN:
        tr("queryopen");
        break;
    case WM_SYSCOMMAND:
        trv("syscommand", 1, (long long)(wp & 0xFFF0), 0, 0, 0);
        break;
    case WM_DISPLAYCHANGE:
        trv("displaychange", 3, (long long)wp, LOWORD(lp), HIWORD(lp), 0);
        break;
    case WM_SETTINGCHANGE:
        trv("settingchange", 1, (long long)wp, 0, 0, 0);
        break;
    case 0x02E0: { // WM_DPICHANGED
        RECT *r = (RECT *)lp;
        trv("dpichanged", 2, LOWORD(wp), HIWORD(wp), 0, 0);
        if (r)
            trv("dpichanged-rect", 4, r->left, r->top, r->right, r->bottom);
        break;
    }
    case 0x02E4: // WM_GETDPISCALEDSIZE
        trv("getdpiscaledsize", 1, (long long)wp, 0, 0, 0);
        break;
    case WM_STYLECHANGING:
    case WM_STYLECHANGED:
        trv(m == WM_STYLECHANGING ? "stylechanging" : "stylechanged", 1, (long long)wp, 0, 0, 0);
        break;
    case WM_CHILDACTIVATE:
        tr("childactivate");
        break;
    case WM_GETICON:
    case WM_GETOBJECT:
    case 0x0281: // WM_IME_SETCONTEXT
    case 0x0282: // WM_IME_NOTIFY
    case 0x031F: // WM_DWMNCRENDERINGCHANGED
    case 0x0090: // UAH
    case 0x0091:
    case 0x0092:
    case 0x0093:
    case 0x0094:
    case 0x0095:
    case 0x00AE:
    case 0x00AF:
    case WM_NCHITTEST:
    case WM_SETCURSOR:
    case WM_MOUSEMOVE:
    case WM_NCMOUSEMOVE:
    case WM_NCMOUSELEAVE:
    case WM_MOUSELEAVE:
    case WM_TIMER:
        break;
    default:
        trv("m", 1, (long long)m, 0, 0, 0);
        break;
    }
}

static LRESULT CALLBACK wproc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    tr_msg(h, m, wp, lp);
    if (m == WM_NCCALCSIZE && nccalc_mode == 1)
        return 0;
    if (m == WM_NCCALCSIZE && nccalc_mode == 2) {
        RECT *r = (RECT *)lp;
        r->left += 10;
        r->top += 10;
        r->right -= 10;
        r->bottom -= 10;
        return 0;
    }
    if (m == WM_GETMINMAXINFO && minmax_mode == 1) {
        MINMAXINFO *mm = (MINMAXINFO *)lp;
        mm->ptMinTrackSize.x = 150;
        mm->ptMinTrackSize.y = 100;
        mm->ptMaxTrackSize.x = 300;
        mm->ptMaxTrackSize.y = 200;
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void pump(void) {
    MSG msg;
    for (int i = 0; i < 400 && PeekMessageW(&msg, 0, 0, 0, PM_REMOVE); i++)
        DispatchMessageW(&msg);
}

static const WCHAR *CLS = L"M9Dpi";

static void register_class(void) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wproc;
    wc.hInstance = inst;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = CLS;
    RegisterClassExW(&wc);
}

static HWND mkw(DWORD ex, DWORD style, int x, int y, int w, int h) {
    return CreateWindowExW(ex, CLS, L"m9 dpi", style, x, y, w, h, 0, 0, inst, 0);
}

static void obs_rects(const char *a, const char *b, HWND h) {
    RECT w, c;
    fill(&w, sizeof w, 0xEE);
    fill(&c, sizeof c, 0xEE);
    SetLastError(0);
    BOOL ok1 = GetWindowRect(h, &w);
    BOOL ok2 = GetClientRect(h, &c);
    DWORD e = GetLastError();
    phead(a, b);
    dec(ok1);
    out(" ");
    dec(ok2);
    out(" ");
    dec(e);
    out(" window=");
    put_rect(&w);
    out(" client=");
    put_rect(&c);
    out("\n");
}

static void obs_place(const char *a, const char *b, HWND h) {
    WINDOWPLACEMENT p;
    zero(&p, sizeof p);
    p.length = sizeof p;
    SetLastError(0);
    BOOL ok = GetWindowPlacement(h, &p);
    DWORD e = GetLastError();
    phead(a, b);
    dec(ok);
    out(" ");
    dec(e);
    out(" flags=");
    dec(p.flags);
    out(" show=");
    dec(p.showCmd);
    out(" min=");
    dec(p.ptMinPosition.x);
    out(",");
    dec(p.ptMinPosition.y);
    out(" max=");
    dec(p.ptMaxPosition.x);
    out(",");
    dec(p.ptMaxPosition.y);
    out(" normal=");
    put_rect(&p.rcNormalPosition);
    out(" iconic=");
    dec(IsIconic(h));
    out(" zoomed=");
    dec(IsZoomed(h));
    out("\n");
}

// ------------------------------------------------------------ awareness children

static WCHAR self_path[MAX_PATH], dir[MAX_PATH], exe_path[MAX_PATH], man_path[MAX_PATH], cmd[MAX_PATH * 2];

#define XMLDECL "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
#define WS(x)                                                                                                          \
    XMLDECL "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"                       \
            "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>\r\n" x                          \
            "</windowsSettings></application>\r\n</assembly>\r\n"
#define DPIAWARE(v) "<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">" v "</dpiAware>\r\n"
#define DPIAWARENESS(v)                                                                                                \
    "<dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">" v "</dpiAwareness>\r\n"
#define GDISCALING(v) "<gdiScaling xmlns=\"http://schemas.microsoft.com/SMI/2017/WindowsSettings\">" v "</gdiScaling>\r\n"

typedef struct {
    const char *name;
    const char *manifest; // 0: none
} variant;

static const variant variants[] = {
    {"none", 0},
    {"m-true", WS(DPIAWARE("true"))},
    {"m-false", WS(DPIAWARE("false"))},
    {"m-truepm", WS(DPIAWARE("true/pm"))},
    {"m-pm", WS(DPIAWARE("per monitor"))},
    {"m-pmv2", WS(DPIAWARENESS("PerMonitorV2"))},
    {"m-permonitor", WS(DPIAWARENESS("PerMonitor"))},
    {"m-system", WS(DPIAWARENESS("System"))},
    {"m-unaware", WS(DPIAWARENESS("Unaware"))},
    {"m-system-unaware", WS(DPIAWARENESS("system, unaware") DPIAWARE("true"))},
    {"m-pmv2-pm", WS(DPIAWARENESS("PerMonitorV2,PerMonitor") DPIAWARE("True/PM"))},
    {"m-bogus-pmv2", WS(DPIAWARENESS("bogus, PerMonitorV2"))},
    {"m-bad", WS(DPIAWARENESS("bogus"))},
    {"m-gdiscaling", WS(DPIAWARENESS("unaware") GDISCALING("true"))},
    {"m-true-unawarectx", WS(DPIAWARE("true") DPIAWARENESS("unaware"))},
    {"a-ctx-pmv2", 0},
    {"a-ctx-pm", 0},
    {"a-ctx-system", 0},
    {"a-ctx-unaware", 0},
    {"a-ctx-gdiscaled", 0},
    {"a-ctx-bad", 0},
    {"a-shcore-2", 0},
    {"a-shcore-1", 0},
    {"a-shcore-0", 0},
    {"a-shcore-bad", 0},
    {"a-setdpiaware", 0},
    {"a-window-first", 0},
    {"am-pmv2-then-system", WS(DPIAWARENESS("PerMonitorV2"))},
    {"am-true-then-setdpiaware", WS(DPIAWARE("true"))},
};

static int same_ctx(DPI_AWARENESS_CONTEXT a, DPI_AWARENESS_CONTEXT b) {
    return AreDpiAwarenessContextsEqual(a, b);
}

static const char *ctx_name(DPI_AWARENESS_CONTEXT c) {
    if (!c)
        return "null";
    if (same_ctx(c, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2))
        return "pmv2";
    if (same_ctx(c, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE))
        return "pm";
    if (same_ctx(c, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE))
        return "system";
    if (same_ctx(c, DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED))
        return "gdiscaled";
    if (same_ctx(c, DPI_AWARENESS_CONTEXT_UNAWARE))
        return "unaware";
    return "other";
}

/// A context: its value, name, awareness and DPI.
static void obs_ctx(const char *a, const char *b, DPI_AWARENESS_CONTEXT c) {
    phead(a, b);
    hex((unsigned long long)c);
    out(" ");
    out(ctx_name(c));
    out(" aw=");
    dec(GetAwarenessFromDpiAwarenessContext(c));
    out(" dpi=");
    dec(GetDpiFromDpiAwarenessContext(c));
    out("\n");
}

static void child_state(const char *when) {
    obs_ctx("thread-ctx", when, GetThreadDpiAwarenessContext());
    RE("IsProcessDPIAware", when, IsProcessDPIAware());
    PROCESS_DPI_AWARENESS pa = (PROCESS_DPI_AWARENESS)77;
    HRESULT hr = GetProcessDpiAwareness(0, &pa);
    phead("GetProcessDpiAwareness", when);
    hex((unsigned)hr);
    out(" ");
    dec(pa);
    out("\n");
    RE("GetDpiForSystem", when, GetDpiForSystem());
    HDC dc = GetDC(0);
    RE("caps-logpixelsx", when, GetDeviceCaps(dc, LOGPIXELSX));
    ReleaseDC(0, dc);
}

static DWORD WINAPI new_thread_ctx(void *p) {
    (void)p;
    obs_ctx("new-thread-ctx", "", GetThreadDpiAwarenessContext());
    return 0;
}

// The thread's context inside a window procedure, per way of calling it:
// creation, SendMessage, DispatchMessage, CallWindowProc (M9 Task 25, r4).
static const char *ctx_seen[4];

static LRESULT CALLBACK ctx_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    int k = m == WM_CREATE ? 0 : m == WM_APP ? 1 : m == WM_APP + 1 ? 2 : m == WM_APP + 2 ? 3 : -1;
    if (k >= 0) {
        ctx_seen[k] = ctx_name(GetThreadDpiAwarenessContext());
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void proc_ctx(const char *n, DPI_AWARENESS_CONTEXT window, DPI_AWARENESS_CONTEXT thread) {
    static int registered;
    if (!registered) {
        WNDCLASSEXW wc;
        zero(&wc, sizeof wc);
        wc.cbSize = sizeof wc;
        wc.lpfnWndProc = ctx_proc;
        wc.hInstance = inst;
        wc.lpszClassName = L"M9DpiCtx";
        RegisterClassExW(&wc);
        registered = 1;
    }
    for (int i = 0; i < 4; i++)
        ctx_seen[i] = "none";
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(window);
    HWND w = CreateWindowExW(0, L"M9DpiCtx", L"ctx", WS_OVERLAPPEDWINDOW, 10, 10, 200, 100, 0, 0, inst, 0);
    SetThreadDpiAwarenessContext(thread);
    SendMessageW(w, WM_APP, 0, 0);
    PostMessageW(w, WM_APP + 1, 0, 0);
    pump();
    CallWindowProcW(ctx_proc, w, WM_APP + 2, 0, 0);
    static const char *how[4] = {"create", "send", "dispatch", "callwindowproc"};
    for (int i = 0; i < 4; i++) {
        phead("proc-ctx", n);
        out(how[i]);
        out(" ");
        out(ctx_seen[i]);
        out("\n");
    }
    phead("proc-ctx-after", n);
    out(ctx_name(GetThreadDpiAwarenessContext()));
    out("\n");
    DestroyWindow(w);
    SetThreadDpiAwarenessContext(old);
}

static void child_windows(void) {
    register_class();
    trace_on = 0;
    HWND h = mkw(0, WS_OVERLAPPEDWINDOW, 10, 10, 200, 100);
    obs_ctx("window-ctx", "", GetWindowDpiAwarenessContext(h));
    {
        RECT sug = rc(20, 30, 400, 330);
        RE("dpichanged-ret", "", SendMessageW(h, 0x02E0, MAKEWPARAM(144, 144), (LPARAM)&sug));
        RECT w;
        GetWindowRect(h, &w);
        obs_rect("dpichanged-window", "", &w);
        SIZE sz = {10, 20};
        RE("getdpiscaledsize-ret", "", SendMessageW(h, 0x02E4, 144, (LPARAM)&sz));
        pobs2("getdpiscaledsize-size", "", sz.cx, sz.cy);
        RE("GetDpiForSystem-thread-unaware", "", (SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE), GetDpiForSystem()));
        RE("GetDpiForSystem-thread-pmv2", "",
           (SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2), GetDpiForSystem()));
        SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(h));
    }
    RE("window-dpi", "", GetDpiForWindow(h));
    obs_ctx("desktop-ctx", "", GetWindowDpiAwarenessContext(GetDesktopWindow()));
    RE("desktop-dpi", "", GetDpiForWindow(GetDesktopWindow()));
    static const struct {
        const char *n;
        DPI_AWARENESS_CONTEXT c;
    } o[] = {{"unaware", DPI_AWARENESS_CONTEXT_UNAWARE},
             {"system", DPI_AWARENESS_CONTEXT_SYSTEM_AWARE},
             {"pm", DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE},
             {"pmv2", DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
             {"gdiscaled", DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED},
             {"bad", (DPI_AWARENESS_CONTEXT)(LONG_PTR)-77}};
    for (unsigned i = 0; i < sizeof o / sizeof o[0]; i++) {
        SetLastError(0);
        DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(o[i].c);
        DWORD e = GetLastError();
        phead("set-thread", o[i].n);
        out(ctx_name(old));
        out(" ");
        dec(e);
        out("\n");
        obs_ctx("thread-ctx-after", o[i].n, GetThreadDpiAwarenessContext());
        HWND w = mkw(0, WS_OVERLAPPEDWINDOW, 10, 10, 200, 100);
        obs_ctx("override-window-ctx", o[i].n, GetWindowDpiAwarenessContext(w));
        RE("override-window-dpi", o[i].n, GetDpiForWindow(w));
        HDC dc = GetDC(0);
        RE("override-caps", o[i].n, GetDeviceCaps(dc, LOGPIXELSX));
        ReleaseDC(0, dc);
        RE("override-sm-cxscreen", o[i].n, GetSystemMetrics(SM_CXSCREEN));
        DestroyWindow(w);
        if (old)
            SetThreadDpiAwarenessContext(old);
    }
    proc_ctx("pmv2-window-unaware-thread", DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_UNAWARE);
    proc_ctx("unaware-window-system-thread", DPI_AWARENESS_CONTEXT_UNAWARE, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HANDLE t = CreateThread(0, 0, new_thread_ctx, 0, 0, 0);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    DestroyWindow(h);
}

static int child(const WCHAR *arg) {
    char name[48];
    unsigned k = 0;
    while (arg[k] && arg[k] != ' ' && k < 40) {
        name[k] = (char)arg[k];
        k++;
    }
    name[k] = 0;
    unsigned p = 0;
    for (unsigned i = 0; i < k; i++)
        pfx[p++] = name[i];
    pfx[p++] = '.';
    pfx[p] = 0;
    child_state("initial");
#define IS(s) streq(name, s)
    DPI_AWARENESS_CONTEXT c = 0;
    if (IS("a-ctx-pmv2") || IS("am-pmv2-then-system"))
        c = IS("a-ctx-pmv2") ? DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 : DPI_AWARENESS_CONTEXT_SYSTEM_AWARE;
    else if (IS("a-ctx-pm"))
        c = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE;
    else if (IS("a-ctx-system"))
        c = DPI_AWARENESS_CONTEXT_SYSTEM_AWARE;
    else if (IS("a-ctx-unaware"))
        c = DPI_AWARENESS_CONTEXT_UNAWARE;
    else if (IS("a-ctx-gdiscaled"))
        c = DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED;
    else if (IS("a-ctx-bad"))
        c = (DPI_AWARENESS_CONTEXT)(LONG_PTR)-77;
    if (c) {
        RE("set-process-ctx", "first", SetProcessDpiAwarenessContext(c));
        child_state("after-first");
        RE("set-process-ctx", "again", SetProcessDpiAwarenessContext(c));
        RE("set-process-ctx", "other", SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE));
        phead("set-shcore", "after");
        hex((unsigned)SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE));
        out("\n");
        RE("set-dpiaware", "after", SetProcessDPIAware());
        child_state("after-all");
    }
    int sh = IS("a-shcore-2") ? 2 : IS("a-shcore-1") ? 1 : IS("a-shcore-0") ? 0 : IS("a-shcore-bad") ? 3 : -1;
    if (sh >= 0) {
        phead("set-shcore", "first");
        hex((unsigned)SetProcessDpiAwareness((PROCESS_DPI_AWARENESS)sh));
        out("\n");
        child_state("after-first");
        phead("set-shcore", "again");
        hex((unsigned)SetProcessDpiAwareness((PROCESS_DPI_AWARENESS)sh));
        out("\n");
        RE("set-process-ctx", "after", SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
        child_state("after-all");
    }
    if (IS("a-setdpiaware") || IS("am-true-then-setdpiaware")) {
        RE("set-dpiaware", "first", SetProcessDPIAware());
        child_state("after-first");
        RE("set-dpiaware", "again", SetProcessDPIAware());
        RE("set-process-ctx", "after", SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
        phead("set-shcore", "after");
        hex((unsigned)SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE));
        out("\n");
        child_state("after-all");
    }
    if (IS("a-window-first")) {
        register_class();
        trace_on = 0;
        HWND h = mkw(0, WS_OVERLAPPEDWINDOW, 10, 10, 200, 100);
        RE("set-process-ctx", "after-window", SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
        child_state("after-window");
        DestroyWindow(h);
    }
    {
        PROCESS_DPI_AWARENESS pa = (PROCESS_DPI_AWARENESS)77;
        phead("GetProcessDpiAwareness", "self-handle");
        hex((unsigned)GetProcessDpiAwareness(GetCurrentProcess(), &pa));
        out(" ");
        dec(pa);
        out("\n");
        __try {
            HRESULT hr = GetProcessDpiAwareness(0, 0);
            phead("GetProcessDpiAwareness", "null-out");
            hex((unsigned)hr);
            out("\n");
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            pobs_hex("GetProcessDpiAwareness-null-out-exception", "", GetExceptionCode());
        }
        pa = (PROCESS_DPI_AWARENESS)77;
        phead("GetProcessDpiAwareness", "bad-handle");
        hex((unsigned)GetProcessDpiAwareness((HANDLE)(LONG_PTR)0x1234, &pa));
        out(" ");
        dec(pa);
        out("\n");
    }
    child_windows();
    pobs("child-done", "", 1);
    return 0;
}

static int write_file(const WCHAR *path, const void *p, unsigned n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return (int)GetLastError();
    DWORD w = 0;
    BOOL ok = WriteFile(f, p, n, &w, 0);
    CloseHandle(f);
    return ok && w == n ? 0 : (int)GetLastError();
}

static char pipe_buf[4096];

static void run_child(const char *name) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0)) {
        pobs2("variant-pipe", name, 0, GetLastError());
        return;
    }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    WCHAR *p = wput(cmd, L"\"");
    p = wput(p, exe_path);
    p = wput(p, L"\" child ");
    wput_a(p, name);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    SetLastError(0);
    BOOL ok = CreateProcessW(exe_path, cmd, 0, 0, TRUE, 0, 0, dir, &si, &pi);
    DWORD e = GetLastError();
    CloseHandle(wr);
    pobs2("variant-start", name, ok, ok ? 0 : e);
    if (!ok) {
        CloseHandle(rd);
        return;
    }
    DWORD start = GetTickCount();
    for (;;) {
        DWORD w = WaitForSingleObject(pi.hProcess, 20);
        DWORD avail = 0;
        while (PeekNamedPipe(rd, 0, 0, 0, &avail, 0) && avail) {
            DWORD got = 0;
            if (!ReadFile(rd, pipe_buf, avail < sizeof pipe_buf ? avail : sizeof pipe_buf, &got, 0) || !got)
                break;
            out_n(pipe_buf, got);
        }
        if (w == WAIT_OBJECT_0)
            break;
        if (GetTickCount() - start > 20000) {
            TerminateProcess(pi.hProcess, 0xDEAD);
            pobs("variant-timeout", name, 1);
            break;
        }
    }
    DWORD avail = 0, got = 0;
    while (PeekNamedPipe(rd, 0, 0, 0, &avail, 0) && avail && ReadFile(rd, pipe_buf, sizeof pipe_buf, &got, 0) && got)
        out_n(pipe_buf, got);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    pobs_hex("variant-exit", name, code);
    CloseHandle(rd);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

static void family_aw(void) {
    for (unsigned i = 0; i < sizeof variants / sizeof variants[0]; i++) {
        const variant *v = &variants[i];
        WCHAR *p = wput(exe_path, dir);
        p = wput(p, L"\\v-");
        p = wput_a(p, v->name);
        wput(p, L".exe");
        wput(wput(man_path, exe_path), L".manifest");
        if (!CopyFileW(self_path, exe_path, FALSE)) {
            pobs2("variant-copy", v->name, 0, GetLastError());
            continue;
        }
        if (v->manifest) {
            int r = write_file(man_path, v->manifest, slen(v->manifest));
            if (r) {
                pobs("variant-manifest-error", v->name, r);
                continue;
            }
        }
        run_child(v->name);
    }
}

// ------------------------------------------------------------ contexts

static void family_contexts(void) {
    child_state("parent");
    static const struct {
        const char *n;
        LONG_PTR v;
    } c[] = {{"m1", -1}, {"m2", -2}, {"m3", -3}, {"m4", -4}, {"m5", -5}, {"m6", -6}, {"zero", 0},
             {"one", 1}, {"0x10", 0x10}, {"0x11", 0x11}, {"0x12", 0x12}, {"0x22", 0x22},
             {"0x6010", 0x6010}, {"0x9011", 0x9011}, {"0x7811", 0x7811}, {"0x40006010", 0x40006010},
             {"garbage", 0x12345678}};
    for (unsigned i = 0; i < sizeof c / sizeof c[0]; i++) {
        DPI_AWARENESS_CONTEXT x = (DPI_AWARENESS_CONTEXT)c[i].v;
        SetLastError(0);
        BOOL valid = IsValidDpiAwarenessContext(x);
        DWORD e1 = GetLastError();
        SetLastError(0);
        int aw = GetAwarenessFromDpiAwarenessContext(x);
        DWORD e2 = GetLastError();
        SetLastError(0);
        UINT dpi = GetDpiFromDpiAwarenessContext(x);
        DWORD e3 = GetLastError();
        phead("ctx", c[i].n);
        out("valid=");
        dec(valid);
        out(",");
        dec(e1);
        out(" aw=");
        dec(aw);
        out(",");
        dec(e2);
        out(" dpi=");
        dec(dpi);
        out(",");
        dec(e3);
        out(" name=");
        out(ctx_name(x));
        out("\n");
    }
    for (unsigned i = 0; i < 6; i++)
        for (unsigned j = 0; j < 6; j++) {
            char nm[24];
            const char *a = c[i].n, *b = c[j].n;
            unsigned k = 0;
            while (*a)
                nm[k++] = *a++;
            nm[k++] = '-';
            while (*b)
                nm[k++] = *b++;
            nm[k] = 0;
            RE("equal", nm,
               AreDpiAwarenessContextsEqual((DPI_AWARENESS_CONTEXT)c[i].v, (DPI_AWARENESS_CONTEXT)c[j].v));
        }
    // The values the thread functions return, set and read back.
    for (unsigned i = 0; i < 5; i++) {
        DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext((DPI_AWARENESS_CONTEXT)c[i].v);
        DPI_AWARENESS_CONTEXT now = GetThreadDpiAwarenessContext();
        obs_ctx("returned", c[i].n, now);
        RE("returned-equal-pseudo", c[i].n, AreDpiAwarenessContextsEqual(now, (DPI_AWARENESS_CONTEXT)c[i].v));
        RE("returned-valid", c[i].n, IsValidDpiAwarenessContext(now));
        DPI_AWARENESS_CONTEXT back = SetThreadDpiAwarenessContext(now);
        obs_ctx("set-returned-gives", c[i].n, back);
        SetThreadDpiAwarenessContext(old);
    }
    RE("EnableNonClientDpiScaling", "null", EnableNonClientDpiScaling(0));
    RE("EnableNonClientDpiScaling", "bad", EnableNonClientDpiScaling((HWND)(LONG_PTR)0x1234));
}

// ------------------------------------------------------------ metrics

static const int dpis[] = {96, 120, 144, 168, 192, 72, 0, 480, 97, 108, 115, 128, 132, 156, 180, 216, 240, 264, 288, 336, 384};
static const char *dpi_names[] = {"96",  "120", "144", "168", "192", "72",  "0",   "480", "97",  "108", "115",
                                  "128", "132", "156", "180", "216", "240", "264", "288", "336", "384"};

static void family_metrics(void) {
    for (int i = 0; i < 100; i++)
        RE("sm", num(i), GetSystemMetrics(i));
    static const int hi[] = {0x1000, 0x1001, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004, -1, 100, 200};
    for (unsigned i = 0; i < sizeof hi / sizeof hi[0]; i++)
        RE("sm", num(hi[i]), GetSystemMetrics(hi[i]));
    for (unsigned d = 0; d < sizeof dpis / sizeof dpis[0]; d++) {
        phead("smdpi", dpi_names[d]);
        for (int i = 0; i < 100; i++) {
            SetLastError(0);
            int v = GetSystemMetricsForDpi(i, (UINT)dpis[d]);
            DWORD e = GetLastError();
            dec(v);
            if (e) {
                out("e");
                dec(e);
            }
            out(" ");
        }
        out("\n");
    }
}

// ------------------------------------------------------------ adjust

static const struct {
    const char *n;
    DWORD style, ex;
    BOOL menu;
} shapes[] = {
    {"overlapped", WS_OVERLAPPED, 0, 0},
    {"overlappedwindow", WS_OVERLAPPEDWINDOW, 0, 0},
    {"overlappedwindow-menu", WS_OVERLAPPEDWINDOW, 0, 1},
    {"caption", WS_CAPTION, 0, 0},
    {"caption-sysmenu", WS_CAPTION | WS_SYSMENU, 0, 0},
    {"popup", WS_POPUP, 0, 0},
    {"popup-menu", WS_POPUP, 0, 1},
    {"popup-border", WS_POPUP | WS_BORDER, 0, 0},
    {"popup-dlgframe", WS_POPUP | WS_DLGFRAME, 0, 0},
    {"popup-thick", WS_POPUP | WS_THICKFRAME, 0, 0},
    {"popup-caption-thick", WS_POPUP | WS_CAPTION | WS_THICKFRAME, 0, 0},
    {"child-border", WS_CHILD | WS_BORDER, 0, 0},
    {"overlapped-vscroll", WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, 0, 0},
    {"tool", WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW, 0},
    {"clientedge", WS_OVERLAPPEDWINDOW, WS_EX_CLIENTEDGE, 0},
    {"windowedge", WS_POPUP, WS_EX_WINDOWEDGE, 0},
    {"staticedge", WS_POPUP, WS_EX_STATICEDGE, 0},
    {"dlgmodal", WS_POPUP, WS_EX_DLGMODALFRAME, 0},
    {"dlgmodal-caption", WS_POPUP | WS_CAPTION, WS_EX_DLGMODALFRAME, 0},
    {"popup-clientedge", WS_POPUP, WS_EX_CLIENTEDGE, 0},
    {"overlappedwindow-ex-all", WS_OVERLAPPEDWINDOW, WS_EX_CLIENTEDGE | WS_EX_WINDOWEDGE | WS_EX_STATICEDGE, 0},
    {"layered", WS_POPUP, WS_EX_LAYERED | WS_EX_TOPMOST, 0},
};

static void family_adjust(void) {
    for (unsigned i = 0; i < sizeof shapes / sizeof shapes[0]; i++) {
        RECT r = rc(0, 0, 100, 100);
        SetLastError(0);
        BOOL ok = AdjustWindowRectEx(&r, shapes[i].style, shapes[i].menu, shapes[i].ex);
        phead("adjust-ex", shapes[i].n);
        dec(ok);
        out(" ");
        dec(GetLastError());
        out(" ");
        put_rect(&r);
        out("\n");
        for (unsigned d = 0; d < sizeof dpis / sizeof dpis[0]; d++) {
            char nm[64];
            const char *a = shapes[i].n, *b = dpi_names[d];
            unsigned k = 0;
            while (*a)
                nm[k++] = *a++;
            nm[k++] = '@';
            while (*b)
                nm[k++] = *b++;
            nm[k] = 0;
            r = rc(0, 0, 100, 100);
            SetLastError(0);
            ok = AdjustWindowRectExForDpi(&r, shapes[i].style, shapes[i].menu, shapes[i].ex, (UINT)dpis[d]);
            phead("adjust-dpi", nm);
            dec(ok);
            out(" ");
            dec(GetLastError());
            out(" ");
            put_rect(&r);
            out("\n");
        }
    }
    RECT r = rc(10, 20, 110, 220);
    RE("adjust-plain-ret", "", AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE));
    obs_rect("adjust-plain", "", &r);
    r = rc(10, 20, 110, 220);
    RE("adjust-plain-menu-ret", "", AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, TRUE));
    obs_rect("adjust-plain-menu", "", &r);
    r = rc(110, 220, 10, 20);
    RE("adjust-reversed-ret", "", AdjustWindowRectEx(&r, WS_OVERLAPPEDWINDOW, FALSE, 0));
    obs_rect("adjust-reversed", "", &r);
    __try {
        RE("adjust-null", "", AdjustWindowRectEx(0, WS_OVERLAPPEDWINDOW, FALSE, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        pobs_hex("adjust-null-exception", "", GetExceptionCode());
    }
    __try {
        RE("adjust-dpi-null", "", AdjustWindowRectExForDpi(0, WS_OVERLAPPEDWINDOW, FALSE, 0, 96));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        pobs_hex("adjust-dpi-null-exception", "", GetExceptionCode());
    }
    r = rc(0, 0, 100, 100);
    RE("adjust-badstyle-ret", "", AdjustWindowRectEx(&r, 0xFFFFFFFF, FALSE, 0xFFFFFFFF));
    obs_rect("adjust-badstyle", "", &r);
}

// ------------------------------------------------------------ spi

static void obs_lf(const LOGFONTW *f) {
    out(" h=");
    dec(f->lfHeight);
    out(" w=");
    dec(f->lfWeight);
    out(" cs=");
    dec(f->lfCharSet);
    out(" q=");
    dec(f->lfQuality);
    out(" face=");
    out_w(f->lfFaceName);
}

static void obs_ncm(const char *a, const char *b, BOOL ok, DWORD e, const NONCLIENTMETRICSW *m) {
    phead(a, b);
    dec(ok);
    out(" ");
    dec(e);
    if (ok) {
        out(" cb=");
        dec(m->cbSize);
        out(" border=");
        dec(m->iBorderWidth);
        out(" scroll=");
        dec(m->iScrollWidth);
        out(",");
        dec(m->iScrollHeight);
        out(" caption=");
        dec(m->iCaptionWidth);
        out(",");
        dec(m->iCaptionHeight);
        out(" sm=");
        dec(m->iSmCaptionWidth);
        out(",");
        dec(m->iSmCaptionHeight);
        out(" menu=");
        dec(m->iMenuWidth);
        out(",");
        dec(m->iMenuHeight);
        out(" padded=");
        dec(m->iPaddedBorderWidth);
        out(" captionfont");
        obs_lf(&m->lfCaptionFont);
        out(" smfont");
        obs_lf(&m->lfSmCaptionFont);
        out(" menufont");
        obs_lf(&m->lfMenuFont);
        out(" statusfont");
        obs_lf(&m->lfStatusFont);
        out(" msgfont");
        obs_lf(&m->lfMessageFont);
    }
    out("\n");
}

static NONCLIENTMETRICSW ncm;
static NONCLIENTMETRICSA ncma;
static ICONMETRICSW icm;

static void family_spi(void) {
    RECT r;
    fill(&r, sizeof r, 0xEE);
    RE("workarea-ret", "", SystemParametersInfoW(SPI_GETWORKAREA, 0, &r, 0));
    obs_rect("workarea", "", &r);
    fill(&r, sizeof r, 0xEE);
    RE("workarea-a-ret", "", SystemParametersInfoA(SPI_GETWORKAREA, 0, &r, 0));
    obs_rect("workarea-a", "", &r);
    RE("workarea-null", "", SystemParametersInfoW(SPI_GETWORKAREA, 0, 0, 0));
    static const struct {
        const char *n;
        UINT cb;
    } sizes[] = {{"full", sizeof(NONCLIENTMETRICSW)},
                 {"pre-vista", sizeof(NONCLIENTMETRICSW) - 4},
                 {"small", 40},
                 {"zero", 0},
                 {"big", sizeof(NONCLIENTMETRICSW) + 4}};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        zero(&ncm, sizeof ncm);
        ncm.cbSize = sizes[i].cb;
        SetLastError(0);
        BOOL ok = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizes[i].cb, &ncm, 0);
        obs_ncm("ncm", sizes[i].n, ok, GetLastError(), &ncm);
        zero(&ncm, sizeof ncm);
        ncm.cbSize = sizes[i].cb;
        SetLastError(0);
        ok = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, 0, &ncm, 0);
        obs_ncm("ncm-uiparam0", sizes[i].n, ok, GetLastError(), &ncm);
    }
    zero(&ncma, sizeof ncma);
    ncma.cbSize = sizeof ncma;
    SetLastError(0);
    BOOL oka = SystemParametersInfoA(SPI_GETNONCLIENTMETRICS, sizeof ncma, &ncma, 0);
    phead("ncm-a", "");
    dec(oka);
    out(" ");
    dec(GetLastError());
    out(" caption=");
    dec(ncma.iCaptionHeight);
    out(" captionfont h=");
    dec(ncma.lfCaptionFont.lfHeight);
    out(" face=");
    out(ncma.lfCaptionFont.lfFaceName);
    out("\n");
    for (unsigned d = 0; d < sizeof dpis / sizeof dpis[0]; d++) {
        zero(&ncm, sizeof ncm);
        ncm.cbSize = sizeof ncm;
        SetLastError(0);
        BOOL ok = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, sizeof ncm, &ncm, 0, (UINT)dpis[d]);
        obs_ncm("ncm-dpi", dpi_names[d], ok, GetLastError(), &ncm);
        LOGFONTW lf;
        zero(&lf, sizeof lf);
        SetLastError(0);
        ok = SystemParametersInfoForDpi(SPI_GETICONTITLELOGFONT, sizeof lf, &lf, 0, (UINT)dpis[d]);
        phead("icontitle-dpi", dpi_names[d]);
        dec(ok);
        out(" ");
        dec(GetLastError());
        obs_lf(&lf);
        out("\n");
        zero(&icm, sizeof icm);
        icm.cbSize = sizeof icm;
        SetLastError(0);
        ok = SystemParametersInfoForDpi(SPI_GETICONMETRICS, sizeof icm, &icm, 0, (UINT)dpis[d]);
        phead("iconmetrics-dpi", dpi_names[d]);
        dec(ok);
        out(" ");
        dec(GetLastError());
        out(" spacing=");
        dec(icm.iHorzSpacing);
        out(",");
        dec(icm.iVertSpacing);
        out(" wrap=");
        dec(icm.iTitleWrap);
        obs_lf(&icm.lfFont);
        out("\n");
    }
    fill(&r, sizeof r, 0xEE);
    RE("workarea-fordpi", "", SystemParametersInfoForDpi(SPI_GETWORKAREA, 0, &r, 0, 96));
    zero(&ncm, sizeof ncm);
    ncm.cbSize = sizeof ncm;
    RE("ncm-fordpi-flags", "", SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, sizeof ncm, &ncm, 1, 96));
    LOGFONTW lf;
    zero(&lf, sizeof lf);
    SetLastError(0);
    BOOL ok = SystemParametersInfoW(SPI_GETICONTITLELOGFONT, sizeof lf, &lf, 0);
    phead("icontitle", "");
    dec(ok);
    out(" ");
    dec(GetLastError());
    obs_lf(&lf);
    out("\n");
}

// ------------------------------------------------------------ monitors

static HMONITOR mons[16];
static RECT mon_rects[16];
static unsigned nmons;

static BOOL CALLBACK enum_cb(HMONITOR m, HDC dc, LPRECT r, LPARAM lp) {
    if (nmons < 16) {
        mons[nmons] = m;
        mon_rects[nmons] = *r;
        nmons++;
    }
    phead("enum-cb", (const char *)lp);
    out(m ? "valid " : "null ");
    out(dc ? "dc " : "nodc ");
    put_rect(r);
    out("\n");
    return TRUE;
}

static BOOL CALLBACK enum_stop(HMONITOR m, HDC dc, LPRECT r, LPARAM lp) {
    (void)m;
    (void)dc;
    (void)r;
    (void)lp;
    return FALSE;
}

static void obs_mon(const char *a, const char *b, HMONITOR m) {
    phead(a, b);
    if (!m) {
        out("null ");
        dec(GetLastError());
        out("\n");
        return;
    }
    int idx = -1;
    for (unsigned i = 0; i < nmons; i++)
        if (mons[i] == m)
            idx = (int)i;
    out("mon");
    dec(idx);
    out("\n");
}

static void family_monitors(void) {
    nmons = 0;
    RE("enum-ret", "all", EnumDisplayMonitors(0, 0, enum_cb, (LPARAM) "all"));
    pobs("enum-count", "", nmons);
    unsigned n = nmons;
    RECT clip = rc(10, 10, 20, 20);
    RE("enum-ret", "clip", EnumDisplayMonitors(0, &clip, enum_cb, (LPARAM) "clip"));
    HDC dc = GetDC(0);
    RE("enum-ret", "hdc", EnumDisplayMonitors(dc, 0, enum_cb, (LPARAM) "hdc"));
    ReleaseDC(0, dc);
    RECT far_r = rc(-100000, -100000, -99990, -99990);
    RE("enum-ret", "far", EnumDisplayMonitors(0, &far_r, enum_cb, (LPARAM) "far"));
    RE("enum-ret", "stop", EnumDisplayMonitors(0, 0, enum_stop, 0));
    // A NULL callback is called from the kernel and ends the process with
    // 0xC000041D (run r1), so it is not probed.
    nmons = n;
    for (unsigned i = 0; i < nmons && i < 4; i++) {
        MONITORINFOEXW mi;
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        SetLastError(0);
        BOOL ok = GetMonitorInfoW(mons[i], (MONITORINFO *)&mi);
        phead("info-w-ex", num(i));
        dec(ok);
        out(" ");
        dec(GetLastError());
        out(" mon=");
        put_rect(&mi.rcMonitor);
        out(" work=");
        put_rect(&mi.rcWork);
        out(" flags=");
        dec(mi.dwFlags);
        out(" dev=");
        out_w(mi.szDevice);
        out("\n");
        MONITORINFOEXA ma;
        zero(&ma, sizeof ma);
        ma.cbSize = sizeof ma;
        SetLastError(0);
        ok = GetMonitorInfoA(mons[i], (MONITORINFO *)&ma);
        phead("info-a-ex", num(i));
        dec(ok);
        out(" ");
        dec(GetLastError());
        out(" dev=");
        out(ma.szDevice);
        out("\n");
        UINT x = 7, y = 7;
        for (int t = 0; t < 4; t++) {
            x = y = 7;
            HRESULT hr = GetDpiForMonitor(mons[i], (MONITOR_DPI_TYPE)t, &x, &y);
            phead("dpi-monitor", num(t));
            hex((unsigned)hr);
            out(" ");
            dec(x);
            out(" ");
            dec(y);
            out("\n");
        }
        DEVICE_SCALE_FACTOR f = (DEVICE_SCALE_FACTOR)7;
        HRESULT hr = GetScaleFactorForMonitor(mons[i], &f);
        phead("scale-monitor", num(i));
        hex((unsigned)hr);
        out(" ");
        dec(f);
        out("\n");
    }
    if (nmons) {
        static const struct {
            const char *n;
            DWORD cb;
        } sz[] = {{"40", sizeof(MONITORINFO)}, {"0", 0}, {"39", 39}, {"41", 41}, {"exw", sizeof(MONITORINFOEXW)},
                  {"exa", sizeof(MONITORINFOEXA)}, {"big", 200}};
        static unsigned char mib[256];
        for (unsigned i = 0; i < sizeof sz / sizeof sz[0]; i++) {
            fill(mib, sizeof mib, 0xCC);
            *(DWORD *)mib = sz[i].cb;
            RE("info-w-cb", sz[i].n, GetMonitorInfoW(mons[0], (MONITORINFO *)mib));
            fill(mib, sizeof mib, 0xCC);
            *(DWORD *)mib = sz[i].cb;
            RE("info-a-cb", sz[i].n, GetMonitorInfoA(mons[0], (MONITORINFO *)mib));
        }
        MONITORINFO mi;
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        RE("info-bad-monitor", "", GetMonitorInfoW((HMONITOR)(LONG_PTR)0x1234, &mi));
        RE("info-null-monitor", "", GetMonitorInfoW(0, &mi));
        __try {
            RE("info-null-info", "", GetMonitorInfoW(mons[0], 0));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            pobs_hex("info-null-info-exception", "", GetExceptionCode());
        }
        UINT x = 7, y = 7;
        phead("dpi-monitor", "bad");
        hex((unsigned)GetDpiForMonitor((HMONITOR)(LONG_PTR)0x1234, MDT_EFFECTIVE_DPI, &x, &y));
        out(" ");
        dec(x);
        out("\n");
        __try {
            HRESULT hr = GetDpiForMonitor(mons[0], MDT_EFFECTIVE_DPI, 0, 0);
            phead("dpi-monitor", "null-out");
            hex((unsigned)hr);
            out("\n");
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            pobs_hex("dpi-monitor-null-out-exception", "", GetExceptionCode());
        }
        DEVICE_SCALE_FACTOR f = (DEVICE_SCALE_FACTOR)7;
        phead("scale-monitor", "bad");
        hex((unsigned)GetScaleFactorForMonitor((HMONITOR)(LONG_PTR)0x1234, &f));
        out(" ");
        dec(f);
        out("\n");
        __try {
            HRESULT hr = GetScaleFactorForMonitor(mons[0], 0);
            phead("scale-monitor", "null-out");
            hex((unsigned)hr);
            out("\n");
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            pobs_hex("scale-monitor-null-out-exception", "", GetExceptionCode());
        }
    }
    // DEVICE_PRIMARY, DEVICE_IMMERSIVE and 2; 3 faults (run r2).
    for (int d = 0; d < 3; d++)
        RE("scale-device", num(d), GetScaleFactorForDevice((DISPLAY_DEVICE_TYPE)d));
    static const struct {
        const char *n;
        int x, y;
    } pts[] = {{"origin", 0, 0}, {"inside", 100, 100}, {"far-left", -5000, 10}, {"far-right", 50000, 10},
               {"far-below", 10, 50000}, {"far-diag", -5000, -5000}, {"edge-right", 0, 0}};
    for (unsigned i = 0; i < sizeof pts / sizeof pts[0]; i++)
        for (DWORD f = 0; f < 4; f++) {
            POINT p = {pts[i].x, pts[i].y};
            if (i == 6 && nmons)
                p.x = mon_rects[0].right, p.y = mon_rects[0].top;
            char nm[48];
            const char *a = pts[i].n;
            unsigned k = 0;
            while (*a)
                nm[k++] = *a++;
            nm[k++] = '-';
            nm[k++] = (char)('0' + f);
            nm[k] = 0;
            SetLastError(0);
            obs_mon("from-point", nm, MonitorFromPoint(p, f));
        }
    static const struct {
        const char *n;
        RECT r;
    } rs[] = {{"inside", {10, 10, 50, 50}}, {"empty", {10, 10, 10, 10}}, {"reversed", {50, 50, 10, 10}},
              {"far", {50000, 50000, 50010, 50010}}, {"huge", {-100000, -100000, 100000, 100000}},
              {"far-left", {-5000, 10, -4000, 20}}};
    for (unsigned i = 0; i < sizeof rs / sizeof rs[0]; i++)
        for (DWORD f = 0; f < 4; f++) {
            char nm[48];
            const char *a = rs[i].n;
            unsigned k = 0;
            while (*a)
                nm[k++] = *a++;
            nm[k++] = '-';
            nm[k++] = (char)('0' + f);
            nm[k] = 0;
            SetLastError(0);
            obs_mon("from-rect", nm, MonitorFromRect(&rs[i].r, f));
        }
    __try {
        SetLastError(0);
        obs_mon("from-rect", "null", MonitorFromRect(0, MONITOR_DEFAULTTONEAREST));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        pobs_hex("from-rect-null-exception", "", GetExceptionCode());
    }
    register_class();
    trace_on = 0;
    HWND h = mkw(0, WS_OVERLAPPEDWINDOW, 100, 100, 300, 200);
    HWND far_w = mkw(0, WS_POPUP, -5000, -5000, 100, 100);
    for (DWORD f = 0; f < 4; f++) {
        SetLastError(0);
        obs_mon("from-window", num(f), MonitorFromWindow(h, f));
        SetLastError(0);
        obs_mon("from-window-far", num(f), MonitorFromWindow(far_w, f));
        SetLastError(0);
        obs_mon("from-window-null", num(f), MonitorFromWindow(0, f));
        SetLastError(0);
        obs_mon("from-window-bad", num(f), MonitorFromWindow((HWND)(LONG_PTR)0x1234, f));
        SetLastError(0);
        obs_mon("from-window-desktop", num(f), MonitorFromWindow(GetDesktopWindow(), f));
    }
    ShowWindow(h, SW_MINIMIZE);
    SetLastError(0);
    obs_mon("from-window-minimized", "", MonitorFromWindow(h, MONITOR_DEFAULTTONULL));
    DestroyWindow(h);
    DestroyWindow(far_w);
    for (DWORD i = 0; i < 4; i++) {
        DISPLAY_DEVICEW dd;
        zero(&dd, sizeof dd);
        dd.cb = sizeof dd;
        SetLastError(0);
        BOOL ok = EnumDisplayDevicesW(0, i, &dd, 0);
        phead("device", num(i));
        dec(ok);
        out(" ");
        dec(GetLastError());
        if (ok) {
            out(" name=");
            out_w(dd.DeviceName);
            out(" flags=");
            hex(dd.StateFlags);
            out(" string=");
            out_w(dd.DeviceString);
        }
        out("\n");
        if (ok) {
            DISPLAY_DEVICEW md;
            zero(&md, sizeof md);
            md.cb = sizeof md;
            SetLastError(0);
            BOOL ok2 = EnumDisplayDevicesW(dd.DeviceName, 0, &md, 0);
            phead("device-monitor", num(i));
            dec(ok2);
            out(" ");
            dec(GetLastError());
            if (ok2) {
                out(" name=");
                out_w(md.DeviceName);
                out(" flags=");
                hex(md.StateFlags);
            }
            out("\n");
        }
    }
    DISPLAY_DEVICEW dd;
    zero(&dd, sizeof dd);
    dd.cb = 10;
    RE("device-small-cb", "", EnumDisplayDevicesW(0, 0, &dd, 0));
    zero(&dd, sizeof dd);
    dd.cb = sizeof dd;
    RE("device-bogus-name", "", EnumDisplayDevicesW(L"\\\\.\\DISPLAY77", 0, &dd, 0));
    zero(&dd, sizeof dd);
    dd.cb = sizeof dd;
    RE("device-flags", "", EnumDisplayDevicesW(0, 0, &dd, 1));
}

// ------------------------------------------------------------ modes

static DEVMODEW dm, cur, m;
static DEVMODEA dma;

static void obs_dm(const char *a, const char *b, BOOL ok, DWORD e) {
    phead(a, b);
    dec(ok);
    out(" ");
    dec(e);
    if (ok) {
        out(" size=");
        dec(dm.dmSize);
        out(" extra=");
        dec(dm.dmDriverExtra);
        out(" fields=");
        hex(dm.dmFields);
        out(" ");
        dec(dm.dmPelsWidth);
        out("x");
        dec(dm.dmPelsHeight);
        out("x");
        dec(dm.dmBitsPerPel);
        out("@");
        dec(dm.dmDisplayFrequency);
        out(" pos=");
        dec(dm.dmPosition.x);
        out(",");
        dec(dm.dmPosition.y);
        out(" orient=");
        dec(dm.dmDisplayOrientation);
        out(" fixed=");
        dec(dm.dmDisplayFixedOutput);
        out(" dflags=");
        dec(dm.dmDisplayFlags);
        out(" name=");
        out_w(dm.dmDeviceName);
    }
    out("\n");
}

static void enum_w(const char *a, const char *b, const WCHAR *dev, DWORD mode, DWORD flags, int ex) {
    zero(&dm, sizeof dm);
    dm.dmSize = sizeof dm;
    SetLastError(0);
    BOOL ok = ex ? EnumDisplaySettingsExW(dev, mode, &dm, flags) : EnumDisplaySettingsW(dev, mode, &dm);
    obs_dm(a, b, ok, GetLastError());
}

static void family_modes(void) {
    enum_w("enum-w", "current", 0, ENUM_CURRENT_SETTINGS, 0, 0);
    enum_w("enum-w", "registry", 0, ENUM_REGISTRY_SETTINGS, 0, 0);
    enum_w("enum-ex", "current", 0, ENUM_CURRENT_SETTINGS, 0, 1);
    enum_w("enum-ex", "current-raw", 0, ENUM_CURRENT_SETTINGS, EDS_RAWMODE, 1);
    enum_w("enum-ex", "current-rotated", 0, ENUM_CURRENT_SETTINGS, EDS_ROTATEDMODE, 1);
    enum_w("enum-ex", "badflags", 0, ENUM_CURRENT_SETTINGS, 0x100, 1);
    enum_w("enum-w", "display1", L"\\\\.\\DISPLAY1", ENUM_CURRENT_SETTINGS, 0, 0);
    enum_w("enum-w", "bogus", L"\\\\.\\DISPLAY77", ENUM_CURRENT_SETTINGS, 0, 0);
    enum_w("enum-w", "lower", L"\\\\.\\display1", ENUM_CURRENT_SETTINGS, 0, 0);
    zero(&dm, sizeof dm);
    dm.dmSize = 0;
    SetLastError(0);
    BOOL ok0 = EnumDisplaySettingsW(0, ENUM_CURRENT_SETTINGS, &dm);
    obs_dm("enum-w", "size0", ok0, GetLastError());
    zero(&dm, sizeof dm);
    dm.dmSize = sizeof dm;
    dm.dmDriverExtra = 100;
    SetLastError(0);
    ok0 = EnumDisplaySettingsW(0, ENUM_CURRENT_SETTINGS, &dm);
    obs_dm("enum-w", "extra100", ok0, GetLastError());
    // The mode list: count, how many distinct sizes, first and last.
    unsigned count = 0;
    DWORD lw = 0, lh = 0, lb = 0, lf = 0;
    unsigned sizes = 0, bpp32 = 0, bpp8 = 0, bpp16 = 0, has640 = 0, has800 = 0, has1024 = 0;
    for (DWORD i = 0; i < 4000; i++) {
        zero(&dm, sizeof dm);
        dm.dmSize = sizeof dm;
        if (!EnumDisplaySettingsW(0, i, &dm))
            break;
        if (i == 0)
            obs_dm("enum-w", "index0", 1, 0);
        count++;
        if (dm.dmPelsWidth != lw || dm.dmPelsHeight != lh)
            sizes++;
        lw = dm.dmPelsWidth;
        lh = dm.dmPelsHeight;
        lb = dm.dmBitsPerPel;
        lf = dm.dmDisplayFrequency;
        bpp32 += lb == 32;
        bpp16 += lb == 16;
        bpp8 += lb == 8;
        has640 |= lw == 640 && lh == 480;
        has800 |= lw == 800 && lh == 600;
        has1024 |= lw == 1024 && lh == 768;
    }
    phead("mode-list", "");
    out("count=");
    dec(count);
    out(" sizes=");
    dec(sizes);
    out(" bpp32=");
    dec(bpp32);
    out(" bpp16=");
    dec(bpp16);
    out(" bpp8=");
    dec(bpp8);
    out(" 640=");
    dec(has640);
    out(" 800=");
    dec(has800);
    out(" 1024=");
    dec(has1024);
    out(" last=");
    dec(lw);
    out("x");
    dec(lh);
    out("x");
    dec(lb);
    out("@");
    dec(lf);
    out("\n");
    zero(&dm, sizeof dm);
    dm.dmSize = sizeof dm;
    RE("enum-w-past-end", "", EnumDisplaySettingsW(0, count, &dm));
    zero(&dma, sizeof dma);
    dma.dmSize = sizeof dma;
    SetLastError(0);
    BOOL oka = EnumDisplaySettingsA(0, ENUM_CURRENT_SETTINGS, &dma);
    phead("enum-a", "current");
    dec(oka);
    out(" ");
    dec(GetLastError());
    out(" size=");
    dec(dma.dmSize);
    out(" fields=");
    hex(dma.dmFields);
    out(" ");
    dec(dma.dmPelsWidth);
    out("x");
    dec(dma.dmPelsHeight);
    out("x");
    dec(dma.dmBitsPerPel);
    out(" name=");
    out((const char *)dma.dmDeviceName);
    out("\n");
    // ChangeDisplaySettings without changing anything.
    RE("cds", "null-0", ChangeDisplaySettingsW(0, 0));
    zero(&dm, sizeof dm);
    dm.dmSize = sizeof dm;
    EnumDisplaySettingsW(0, ENUM_CURRENT_SETTINGS, &dm);
    cp(&cur, &dm, sizeof dm);
    RE("cds", "current-test", ChangeDisplaySettingsW(&cur, CDS_TEST));
    RE("cds", "current-0", ChangeDisplaySettingsW(&cur, 0));
    RE("cds", "current-fullscreen", ChangeDisplaySettingsW(&cur, CDS_FULLSCREEN));
    cp(&m, &cur, sizeof m);
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    m.dmPelsWidth = 640;
    m.dmPelsHeight = 480;
    RE("cds", "640-test", ChangeDisplaySettingsW(&m, CDS_TEST));
    m.dmPelsWidth = 800;
    m.dmPelsHeight = 600;
    RE("cds", "800-test", ChangeDisplaySettingsW(&m, CDS_TEST));
    m.dmPelsWidth = 12345;
    m.dmPelsHeight = 678;
    RE("cds", "bogus-test", ChangeDisplaySettingsW(&m, CDS_TEST));
    RE("cds", "bogus-fullscreen", ChangeDisplaySettingsW(&m, CDS_FULLSCREEN));
    cp(&m, &cur, sizeof m);
    m.dmFields = DM_BITSPERPEL;
    m.dmBitsPerPel = 8;
    RE("cds", "bpp8-test", ChangeDisplaySettingsW(&m, CDS_TEST));
    m.dmBitsPerPel = 16;
    RE("cds", "bpp16-test", ChangeDisplaySettingsW(&m, CDS_TEST));
    cp(&m, &cur, sizeof m);
    m.dmFields = DM_DISPLAYFREQUENCY;
    m.dmDisplayFrequency = 7;
    RE("cds", "freq7-test", ChangeDisplaySettingsW(&m, CDS_TEST));
    cp(&m, &cur, sizeof m);
    RE("cds", "badflags", ChangeDisplaySettingsW(&m, 0x00000100));
    RE("cds", "allflags", ChangeDisplaySettingsW(&m, 0x7FFFFFFF));
    m.dmSize = 10;
    RE("cds", "size10", ChangeDisplaySettingsW(&m, CDS_TEST));
    cp(&m, &cur, sizeof m);
    m.dmFields = 0;
    RE("cds", "nofields", ChangeDisplaySettingsW(&m, CDS_TEST));
    RE("cds", "null-test", ChangeDisplaySettingsW(0, CDS_TEST));
    RE("cds", "null-reset", ChangeDisplaySettingsW(0, CDS_RESET));
    RE("cdsex", "display1-test", ChangeDisplaySettingsExW(L"\\\\.\\DISPLAY1", &cur, 0, CDS_TEST, 0));
    RE("cdsex", "bogus-test", ChangeDisplaySettingsExW(L"\\\\.\\DISPLAY77", &cur, 0, CDS_TEST, 0));
    RE("cdsex", "hwnd", ChangeDisplaySettingsExW(0, &cur, (HWND)1, CDS_TEST, 0));
    RE("cdsex", "lparam", ChangeDisplaySettingsExW(0, &cur, 0, CDS_TEST, (void *)1));
    RE("cdsex", "null-0", ChangeDisplaySettingsExW(0, 0, 0, 0, 0));
}

// ------------------------------------------------------------ geometry

static const struct {
    const char *n;
    DWORD style, ex;
} gshapes[] = {
    {"overlapped", WS_OVERLAPPEDWINDOW, 0},
    {"popup", WS_POPUP, 0},
    {"caption", WS_CAPTION | WS_SYSMENU, 0},
    {"border", WS_POPUP | WS_BORDER, 0},
    {"thick", WS_POPUP | WS_THICKFRAME, 0},
    {"dlgframe", WS_POPUP | WS_DLGFRAME, 0},
    {"tool", WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW},
    {"clientedge", WS_OVERLAPPEDWINDOW, WS_EX_CLIENTEDGE},
    {"dlgmodal", WS_POPUP | WS_CAPTION, WS_EX_DLGMODALFRAME},
};

static HWND async_target;
static DWORD WINAPI async_thread(void *p) {
    RE("async-ret", (const char *)p, ShowWindowAsync(async_target, SW_MINIMIZE));
    return 0;
}

static void spw(const char *n, HWND h, HWND after, int x, int y, int cx, int cy, UINT f) {
    clear_trace();
    RE("spw-ret", n, SetWindowPos(h, after, x, y, cx, cy, f));
    obs_trace("spw-trace", n);
    obs_rects("spw-rects", n, h);
    RECT u;
    BOOL any = GetUpdateRect(h, &u, FALSE);
    phead("spw-update", n);
    dec(any);
    out(" ");
    put_rect(&u);
    out("\n");
    pump();
    obs_trace("spw-pumped", n);
}

static void family_geometry(void) {
    register_class();
    trace_on = 1;
    for (unsigned i = 0; i < sizeof gshapes / sizeof gshapes[0]; i++) {
        clear_trace();
        HWND h = mkw(gshapes[i].ex, gshapes[i].style, 100, 80, 300, 200);
        obs_trace("create-trace", gshapes[i].n);
        obs_rects("create-rects", gshapes[i].n, h);
        RECT r;
        GetClientRect(h, &r);
        AdjustWindowRectEx(&r, gshapes[i].style, FALSE, gshapes[i].ex);
        obs_rect("create-adjusted-client", gshapes[i].n, &r);
        RE("show-ret", gshapes[i].n, ShowWindow(h, SW_SHOWNORMAL));
        obs_trace("show-trace", gshapes[i].n);
        obs_rects("show-rects", gshapes[i].n, h);
        pump();
        obs_trace("show-pumped", gshapes[i].n);
        RE("hide-ret", gshapes[i].n, ShowWindow(h, SW_HIDE));
        obs_trace("hide-trace", gshapes[i].n);
        DestroyWindow(h);
        obs_trace("destroy-trace", gshapes[i].n);
    }
    // Creation sizes.
    static const struct {
        const char *n;
        DWORD style;
        int x, y, w, h;
    } cs[] = {
        {"default-overlapped", WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT},
        {"default-pos-only", WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, 0, 300, 200},
        {"default-size-only", WS_OVERLAPPEDWINDOW, 50, 60, CW_USEDEFAULT, 0},
        {"default-popup", WS_POPUP, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT},
        {"negative-size", WS_POPUP, 10, 10, -50, -40},
        {"zero-size", WS_POPUP, 10, 10, 0, 0},
        {"zero-size-overlapped", WS_OVERLAPPEDWINDOW, 10, 10, 0, 0},
        {"huge", WS_POPUP, 10, 10, 40000, 40000},
        {"huge-overlapped", WS_OVERLAPPEDWINDOW, 10, 10, 40000, 40000},
        {"offscreen", WS_POPUP, -30000, -30000, 100, 100},
        {"tiny-overlapped", WS_OVERLAPPEDWINDOW, 10, 10, 20, 20},
        {"visible", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 300, 200},
        {"maximize", WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE, 10, 10, 300, 200},
        {"minimize", WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MINIMIZE, 10, 10, 300, 200},
    };
    for (unsigned i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        clear_trace();
        SetLastError(0);
        HWND h = mkw(0, cs[i].style, cs[i].x, cs[i].y, cs[i].w, cs[i].h);
        DWORD e = GetLastError();
        phead("cs-created", cs[i].n);
        out(h ? "valid " : "null ");
        dec(e);
        out("\n");
        obs_trace("cs-trace", cs[i].n);
        if (h) {
            obs_rects("cs-rects", cs[i].n, h);
            obs_place("cs-place", cs[i].n, h);
            DestroyWindow(h);
        }
    }
    // SetWindowPos.
    clear_trace();
    HWND h = mkw(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 300, 200);
    pump();
    ValidateRect(h, 0);
    spw("move", h, 0, 150, 120, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("size", h, 0, 0, 0, 320, 240, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("both", h, 0, 160, 130, 330, 250, SWP_NOZORDER | SWP_NOACTIVATE);
    spw("same", h, 0, 160, 130, 330, 250, SWP_NOZORDER | SWP_NOACTIVATE);
    spw("nothing", h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("nosendchanging", h, 0, 170, 140, 340, 260, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
    spw("framechanged", h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    spw("noredraw", h, 0, 0, 0, 360, 280, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
    ValidateRect(h, 0);
    spw("nocopybits", h, 0, 0, 0, 350, 270, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
    spw("hide", h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW);
    spw("hidden-move", h, 0, 180, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("show", h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    spw("negative", h, 0, 0, 0, -10, -20, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("zero", h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("huge", h, 0, 0, 0, 50000, 50000, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("restore", h, 0, 100, 80, 300, 200, SWP_NOZORDER | SWP_NOACTIVATE);
    spw("badflags", h, 0, 0, 0, 0, 0, 0x80000000 | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
    spw("topmost", h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    spw("notopmost", h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    spw("zorder-top", h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    spw("activate", h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
    RE("spw-invalid", "", SetWindowPos((HWND)(LONG_PTR)0x1234, 0, 0, 0, 10, 10, SWP_NOZORDER));
    RE("spw-null", "", SetWindowPos(0, 0, 0, 0, 10, 10, SWP_NOZORDER));
    clear_trace();
    RE("move-ret", "repaint", MoveWindow(h, 10, 20, 330, 250, TRUE));
    obs_trace("move-trace", "repaint");
    obs_rects("move-rects", "repaint", h);
    pump();
    clear_trace();
    RE("move-ret", "norepaint", MoveWindow(h, 30, 40, 310, 230, FALSE));
    obs_trace("move-trace", "norepaint");
    obs_rects("move-rects", "norepaint", h);
    pump();
    RE("move-invalid", "", MoveWindow((HWND)(LONG_PTR)0x1234, 0, 0, 10, 10, TRUE));
    // Coordinates.
    POINT p = {5, 7};
    RE("c2s-ret", "", ClientToScreen(h, &p));
    pobs2("c2s", "", p.x, p.y);
    RE("s2c-ret", "", ScreenToClient(h, &p));
    pobs2("s2c", "", p.x, p.y);
    RE("c2s-invalid", "", ClientToScreen((HWND)(LONG_PTR)0x1234, &p));
    RE("c2s-desktop", "", ClientToScreen(GetDesktopWindow(), &p));
    pobs2("c2s-desktop-pt", "", p.x, p.y);
    POINT pts[2] = {{1, 2}, {3, 4}};
    SetLastError(0);
    int mw = MapWindowPoints(h, 0, pts, 2);
    phead("map-to-screen", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out(" ");
    dec(pts[0].x);
    out(",");
    dec(pts[0].y);
    out(" ");
    dec(pts[1].x);
    out(",");
    dec(pts[1].y);
    out("\n");
    SetLastError(0);
    mw = MapWindowPoints(0, h, pts, 2);
    phead("map-from-screen", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out(" ");
    dec(pts[0].x);
    out(",");
    dec(pts[0].y);
    out("\n");
    SetLastError(0);
    mw = MapWindowPoints(h, h, pts, 2);
    phead("map-self", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out("\n");
    HWND h2 = mkw(0, WS_POPUP | WS_VISIBLE, 400, 300, 100, 100);
    SetLastError(0);
    mw = MapWindowPoints(h, h2, pts, 2);
    phead("map-other", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out(" ");
    dec(pts[0].x);
    out(",");
    dec(pts[0].y);
    out("\n");
    SetLastError(0);
    mw = MapWindowPoints(GetDesktopWindow(), h, pts, 2);
    phead("map-desktop", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out("\n");
    SetLastError(0);
    mw = MapWindowPoints((HWND)(LONG_PTR)0x1234, 0, pts, 2);
    phead("map-invalid", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out("\n");
    SetLastError(0);
    mw = MapWindowPoints(h, 0, pts, 0);
    phead("map-zero", "");
    hex((unsigned)mw);
    out(" ");
    dec(GetLastError());
    out("\n");
    // DeferWindowPos.
    clear_trace();
    SetLastError(0);
    HDWP d = BeginDeferWindowPos(2);
    obs_h("defer-begin", "", d, GetLastError());
    SetLastError(0);
    d = DeferWindowPos(d, h, 0, 50, 60, 280, 190, SWP_NOZORDER | SWP_NOACTIVATE);
    obs_h("defer-1", "", d, GetLastError());
    SetLastError(0);
    d = DeferWindowPos(d, h2, 0, 500, 400, 120, 110, SWP_NOZORDER | SWP_NOACTIVATE);
    obs_h("defer-2", "", d, GetLastError());
    obs_trace("defer-before-end", "");
    RE("defer-end", "", EndDeferWindowPos(d));
    obs_trace("defer-trace", "");
    obs_rects("defer-rects-1", "", h);
    obs_rects("defer-rects-2", "", h2);
    SetLastError(0);
    d = BeginDeferWindowPos(-1);
    obs_h("defer-begin-neg", "", d, GetLastError());
    SetLastError(0);
    d = BeginDeferWindowPos(0);
    obs_h("defer-begin-0", "", d, GetLastError());
    SetLastError(0);
    HDWP d2 = DeferWindowPos(d, (HWND)(LONG_PTR)0x1234, 0, 0, 0, 10, 10, SWP_NOZORDER);
    obs_h("defer-invalid-hwnd", "", d2, GetLastError());
    RE("defer-end-null", "", EndDeferWindowPos(0));
    SetLastError(0);
    d = BeginDeferWindowPos(1);
    d = DeferWindowPos(d, h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    d = DeferWindowPos(d, h, 0, 70, 70, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    clear_trace();
    RE("defer-twice-end", "", EndDeferWindowPos(d));
    obs_trace("defer-twice-trace", "");
    obs_rects("defer-twice-rects", "", h);
    DestroyWindow(h2);
    // Minimize and maximize.
    SetWindowPos(h, 0, 100, 80, 300, 200, SWP_NOZORDER | SWP_NOACTIVATE);
    pump();
    static const struct {
        const char *n;
        int cmd;
    } sw[] = {{"minimize", SW_MINIMIZE},
              {"restore-from-min", SW_RESTORE},
              {"maximize", SW_MAXIMIZE},
              {"maximize-again", SW_MAXIMIZE},
              {"restore-from-max", SW_RESTORE},
              {"showminnoactive", SW_SHOWMINNOACTIVE},
              {"shownormal-from-min", SW_SHOWNORMAL},
              {"showmaximized", SW_SHOWMAXIMIZED},
              {"minimize-from-max", SW_MINIMIZE},
              {"restore-to-max", SW_RESTORE},
              {"restore-again", SW_RESTORE},
              {"showminimized", SW_SHOWMINIMIZED},
              {"shownoactivate", SW_SHOWNOACTIVATE},
              {"forceminimize", SW_FORCEMINIMIZE},
              {"show-from-forcemin", SW_SHOW},
              {"showdefault", SW_SHOWDEFAULT},
              {"showna", SW_SHOWNA},
              {"restore-normal", SW_RESTORE},
              {"bad", 77}};
    for (unsigned i = 0; i < sizeof sw / sizeof sw[0]; i++) {
        clear_trace();
        RE("sw-ret", sw[i].n, ShowWindow(h, sw[i].cmd));
        obs_trace("sw-trace", sw[i].n);
        obs_rects("sw-rects", sw[i].n, h);
        obs_place("sw-place", sw[i].n, h);
        pump();
        obs_trace("sw-pumped", sw[i].n);
    }
    // While maximized, a SetWindowPos.
    ShowWindow(h, SW_MAXIMIZE);
    pump();
    spw("maximized-move", h, 0, 20, 30, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    obs_place("maximized-move-place", "", h);
    ShowWindow(h, SW_RESTORE);
    pump();
    obs_place("after-maximized-move-restore", "", h);
    // While minimized, a SetWindowPos.
    ShowWindow(h, SW_MINIMIZE);
    pump();
    spw("minimized-size", h, 0, 0, 0, 400, 300, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    obs_place("minimized-size-place", "", h);
    ShowWindow(h, SW_RESTORE);
    pump();
    obs_place("after-minimized-size-restore", "", h);
    // SetWindowPlacement.
    WINDOWPLACEMENT wp;
    zero(&wp, sizeof wp);
    wp.length = sizeof wp;
    GetWindowPlacement(h, &wp);
    WINDOWPLACEMENT w2;
    cp(&w2, &wp, sizeof wp);
    w2.showCmd = SW_SHOWMAXIMIZED;
    w2.rcNormalPosition = rc(60, 70, 460, 370);
    clear_trace();
    RE("swp-place-ret", "max", SetWindowPlacement(h, &w2));
    obs_trace("swp-place-trace", "max");
    obs_place("swp-place", "max", h);
    obs_rects("swp-place-rects", "max", h);
    w2.showCmd = SW_SHOWNORMAL;
    clear_trace();
    RE("swp-place-ret", "normal", SetWindowPlacement(h, &w2));
    obs_trace("swp-place-trace", "normal");
    obs_place("swp-place", "normal", h);
    obs_rects("swp-place-rects", "normal", h);
    w2.showCmd = SW_SHOWMINIMIZED;
    w2.flags = WPF_SETMINPOSITION;
    w2.ptMinPosition.x = 33;
    w2.ptMinPosition.y = 44;
    clear_trace();
    RE("swp-place-ret", "min", SetWindowPlacement(h, &w2));
    obs_trace("swp-place-trace", "min");
    obs_place("swp-place", "min", h);
    obs_rects("swp-place-rects", "min", h);
    w2.length = 0;
    RE("swp-place-len0", "", SetWindowPlacement(h, &w2));
    w2.length = sizeof w2;
    w2.showCmd = SW_RESTORE;
    w2.flags = 0;
    RE("swp-place-restore", "", SetWindowPlacement(h, &w2));
    zero(&wp, sizeof wp);
    RE("gwp-len0", "", GetWindowPlacement(h, &wp));
    pobs("gwp-len0-length", "", wp.length);
    RE("gwp-invalid", "", GetWindowPlacement((HWND)(LONG_PTR)0x1234, &wp));
    obs_place("after-placement", "", h);
    // ShowWindowAsync from another thread.
    pump();
    clear_trace();
    async_target = h;
    HANDLE t = CreateThread(0, 0, async_thread, (void *)"other", 0, 0);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    obs_trace("async-before-pump", "");
    obs_place("async-before-pump", "", h);
    pump();
    obs_trace("async-pumped", "");
    obs_place("async-pumped", "", h);
    clear_trace();
    RE("async-ret", "same-thread", ShowWindowAsync(h, SW_RESTORE));
    obs_trace("async-same-trace", "");
    obs_place("async-same", "", h);
    pump();
    obs_trace("async-same-pumped", "");
    RE("async-invalid", "", ShowWindowAsync((HWND)(LONG_PTR)0x1234, SW_SHOW));
    RE("isiconic-invalid", "", IsIconic((HWND)(LONG_PTR)0x1234));
    RE("iszoomed-invalid", "", IsZoomed((HWND)(LONG_PTR)0x1234));
    // WM_DPICHANGED and WM_GETDPISCALEDSIZE sent by hand: what DefWindowProc does.
    RECT sug = rc(200, 150, 650, 500);
    clear_trace();
    RE("dpichanged-ret", "", SendMessageW(h, 0x02E0, MAKEWPARAM(144, 144), (LPARAM)&sug));
    obs_trace("dpichanged-trace", "");
    obs_rects("dpichanged-rects", "", h);
    SIZE sz = {10, 20};
    RE("getdpiscaledsize-ret", "", SendMessageW(h, 0x02E4, 144, (LPARAM)&sz));
    pobs2("getdpiscaledsize-size", "", sz.cx, sz.cy);
    // A popup covering the monitor (borderless "fullscreen").
    HMONITOR mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi;
    zero(&mi, sizeof mi);
    mi.cbSize = sizeof mi;
    GetMonitorInfoW(mon, &mi);
    clear_trace();
    RE("fs-style-ret", "", SetWindowLongPtrW(h, GWL_STYLE, WS_POPUP | WS_VISIBLE) == (LONG_PTR)0 ? 0 : 1);
    obs_trace("fs-style-trace", "");
    spw("fs-cover", h, HWND_TOP, mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right - mi.rcMonitor.left,
        mi.rcMonitor.bottom - mi.rcMonitor.top, SWP_FRAMECHANGED | SWP_NOACTIVATE);
    phead("fs-covers-monitor", "");
    RECT wr;
    GetWindowRect(h, &wr);
    dec(wr.left == mi.rcMonitor.left && wr.top == mi.rcMonitor.top && wr.right == mi.rcMonitor.right &&
        wr.bottom == mi.rcMonitor.bottom);
    out("\n");
    SetWindowLongPtrW(h, GWL_STYLE, WS_OVERLAPPEDWINDOW | WS_VISIBLE);
    spw("fs-back", h, 0, 100, 80, 300, 200, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE);
    clear_trace();
    DestroyWindow(h);
    obs_trace("geometry-destroy", "");
    // WM_NCCALCSIZE overrides.
    for (int mode = 1; mode <= 2; mode++) {
        nccalc_mode = mode;
        clear_trace();
        HWND n = mkw(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 300, 200);
        obs_trace("nccalc-create-trace", num(mode));
        obs_rects("nccalc-rects", num(mode), n);
        POINT q = {0, 0};
        ClientToScreen(n, &q);
        pobs2("nccalc-client-origin", num(mode), q.x, q.y);
        spw(mode == 1 ? "nccalc1-size" : "nccalc2-size", n, 0, 0, 0, 320, 240,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        nccalc_mode = 0;
        spw(mode == 1 ? "nccalc1-frame" : "nccalc2-frame", n, 0, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        DestroyWindow(n);
    }
    // WM_GETMINMAXINFO clamping.
    minmax_mode = 1;
    clear_trace();
    HWND c = mkw(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 1000, 800);
    obs_trace("minmax-create-trace", "");
    obs_rects("minmax-create-rects", "", c);
    spw("minmax-big", c, 0, 0, 0, 1000, 800, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    spw("minmax-small", c, 0, 0, 0, 10, 10, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    clear_trace();
    ShowWindow(c, SW_MAXIMIZE);
    obs_trace("minmax-maximize-trace", "");
    obs_rects("minmax-maximize-rects", "", c);
    DestroyWindow(c);
    minmax_mode = 0;
    HWND popup = mkw(0, WS_POPUP | WS_VISIBLE, 100, 80, 1000, 800);
    minmax_mode = 1;
    spw("minmax-popup-big", popup, 0, 0, 0, 1000, 800, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    minmax_mode = 0;
    DestroyWindow(popup);
    // The desktop window.
    HWND dt = GetDesktopWindow();
    phead("desktop", "");
    out(dt ? "valid" : "null");
    out(" same=");
    dec(dt == GetDesktopWindow());
    out("\n");
    obs_rects("desktop-rects", "", dt);
    RE("desktop-dpi", "", GetDpiForWindow(dt));
    RE("desktop-iconic", "", IsIconic(dt));
    RE("desktop-zoomed", "", IsZoomed(dt));
    obs_place("desktop-place", "", dt);
    RE("desktop-spw", "", SetWindowPos(dt, 0, 0, 0, 10, 10, SWP_NOZORDER));
    RE("desktop-show", "", ShowWindow(dt, SW_HIDE));
    RE("desktop-style", "", (long long)GetWindowLongPtrW(dt, GWL_STYLE));
    RE("desktop-sm-virtual",
       "", GetSystemMetrics(SM_XVIRTUALSCREEN) == 0 && GetSystemMetrics(SM_CXVIRTUALSCREEN) > 0);
}

// ------------------------------------------------------------ modechange (last)

static void family_modechange(void) {
    register_class();
    trace_on = 1;
    HWND h = mkw(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 300, 200);
    pump();
    zero(&dm, sizeof dm);
    dm.dmSize = sizeof dm;
    EnumDisplaySettingsW(0, ENUM_CURRENT_SETTINGS, &dm);
    cp(&cur, &dm, sizeof dm);
    cp(&m, &cur, sizeof m);
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    m.dmPelsWidth = 800;
    m.dmPelsHeight = 600;
    clear_trace();
    RE("change-ret", "800", ChangeDisplaySettingsW(&m, CDS_FULLSCREEN));
    obs_trace("change-trace", "800");
    pump();
    obs_trace("change-pumped", "800");
    RE("change-sm-cx", "800", GetSystemMetrics(SM_CXSCREEN));
    RE("change-sm-cy", "800", GetSystemMetrics(SM_CYSCREEN));
    enum_w("change-current", "800", 0, ENUM_CURRENT_SETTINGS, 0, 0);
    enum_w("change-registry", "800", 0, ENUM_REGISTRY_SETTINGS, 0, 0);
    HMONITOR mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi;
    zero(&mi, sizeof mi);
    mi.cbSize = sizeof mi;
    GetMonitorInfoW(mon, &mi);
    obs_rect("change-monitor", "800", &mi.rcMonitor);
    obs_rect("change-work", "800", &mi.rcWork);
    obs_rects("change-window", "800", h);
    HDC dc = GetDC(0);
    RE("change-caps-horzres", "800", GetDeviceCaps(dc, HORZRES));
    ReleaseDC(0, dc);
    clear_trace();
    RE("change-ret", "back", ChangeDisplaySettingsW(0, 0));
    obs_trace("change-trace", "back");
    pump();
    obs_trace("change-pumped", "back");
    RE("change-sm-cx", "back", GetSystemMetrics(SM_CXSCREEN));
    enum_w("change-current", "back", 0, ENUM_CURRENT_SETTINGS, 0, 0);
    obs_rects("change-window", "back", h);
    DestroyWindow(h);
}

// ------------------------------------------------------------ main

static const char *guard_name;
static void (*guard_fn)(void);
static void guarded(void) {
    __try {
        guard_fn();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        pobs_hex("family-exception", guard_name, GetExceptionCode());
    }
}
static int fam(const char *name, void (*f)(void)) {
    guard_name = name;
    guard_fn = f;
    return family(name, guarded);
}

static void cleanup(void) {
    WIN32_FIND_DATAW fd;
    WCHAR pat[MAX_PATH];
    wput(wput(pat, dir), L"\\*");
    HANDLE f = FindFirstFileW(pat, &fd);
    if (f != INVALID_HANDLE_VALUE) {
        do {
            if (fd.cFileName[0] == '.')
                continue;
            WCHAR p[MAX_PATH];
            wput(wput(wput(p, dir), L"\\"), fd.cFileName);
            DeleteFileW(p);
        } while (FindNextFileW(f, &fd));
        FindClose(f);
    }
    RemoveDirectoryW(dir);
}

void entry(void) {
    InitializeCriticalSection(&tlock);
    user32_ = LoadLibraryW(L"user32.dll");
    gdi32_ = LoadLibraryW(L"gdi32.dll");
    shcore_ = LoadLibraryW(L"shcore.dll");
    inst = GetModuleHandleW(0);
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        if (cl[i] == ' ' && cl[i + 1] == 'c' && cl[i + 2] == 'h' && cl[i + 3] == 'i' && cl[i + 4] == 'l' &&
            cl[i + 5] == 'd' && cl[i + 6] == ' ')
            ExitProcess((UINT)child(cl + i + 7));
    }
    pobs_s("user32", "", user32_ ? "loaded" : "absent");
    pobs_s("gdi32", "", gdi32_ ? "loaded" : "absent");
    pobs_s("shcore", "", shcore_ ? "loaded" : "absent");
    GetModuleFileNameW(0, self_path, MAX_PATH);
    WCHAR *p = dir + GetTempPathW(MAX_PATH - 40, dir);
    p = wput(p, L"mwdpi-");
    WCHAR t[16];
    unsigned k = 0;
    for (DWORD v = GetCurrentProcessId(); v; v /= 10)
        t[k++] = (WCHAR)('0' + v % 10);
    while (k)
        *p++ = t[--k];
    *p = 0;
    CreateDirectoryW(dir, 0);
    int go = fam("aw", family_aw);
    go = go && fam("contexts", family_contexts);
    go = go && fam("metrics", family_metrics);
    go = go && fam("adjust", family_adjust);
    go = go && fam("spi", family_spi);
    go = go && fam("monitors", family_monitors);
    go = go && fam("modes", family_modes);
    go = go && fam("geometry", family_geometry);
    go = go && fam("modechange", family_modechange);
    cleanup();
    if (go)
        out("observe done\n");
    ExitProcess(0);
}
