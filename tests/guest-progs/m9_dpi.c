// level: kernel32-only
// link: minwine_user32 minwine_gdi32 minwine_shcore
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 25 (D339 to D343): DPI awareness, metrics, monitors, display
// modes, window geometry, resizing and fullscreen, self-checking. Parts:
//
// - probe: it runs the native probe (m9_dpi_probe.exe, beside it) and
//   compares every line it prints with the line of the same name native
//   run r5 printed on Windows Server 2025 (build 10.0.26100.33674; run
//   43967288572; r3's lines and the thread's context inside window
//   procedures), embedded unedited from
//   docs/m9-evidence/task25-dpi-probe-r5-windows/m9_dpi_probe-stdout.txt.
//   Lines follow a stated rule instead of an exact match where the value
//   is not the program's own:
//   - DISPLAY: the value describes the runner's display (its 1024 x 768
//     monitor, its work area, its modes, its adapter, the cascade of
//     CW_USEDEFAULT windows in its session, a maximized window's size, the
//     topology of MonitorFrom*), or its mouse (SM_MOUSEHORIZONTALWHEELPRESENT:
//     the runner's mouse has no horizontal wheel, minwine answers 1 while
//     SDL has a mouse, D429): skipped here, checked by the live part;
//   - TRACE (every message trace): without the activation messages
//     (WM_ACTIVATEAPP, WM_NCACTIVATE, WM_ACTIVATE, WM_SETFOCUS, WM_KILLFOCUS
//     and the activating SetWindowPos with flags 3 and, in a trace that
//     has it, its WM_WINDOWPOSCHANGED with flags 0x1803), which are Task
//     26's;
//     without the shell's registered message (m:49xxx); with SWP_NOZORDER
//     of a state change's WM_WINDOWPOSCHANGED, which follows activation;
//     with WM_GETMINMAXINFO's display-dependent sizes (the maximized size,
//     the maximum track size) left out;
//   - NAMES: a maximize trace compared by its messages only (their
//     rectangles are the display's);
//   - COMPOSITOR: what happens after a maximize while messages are pumped:
//     on Wayland the compositor decides a maximized window's size and
//     minwine takes it (D341), Windows' work area size stays; skipped;
//   - DWM: the extra frame change Windows' desktop window manager makes
//     after a sizing-border popup is shown or a window's style changes;
//     skipped;
//   - ACTNC: a minimize's WM_NCPAINT, which Windows sends or not with its
//     activation state; dropped;
//   - ACTNAMES: a minimize whose SetWindowPos flags and WM_NCPAINT follow
//     whether Windows activated the window (probe r5 against r3):
//     compared by message names, without WM_NCPAINT;
//   - WM_SYNCPAINT, in every trace, is left out (the runner's other
//     windows decide it);
//   - EMPTY: GetUpdateRect of a window whose client is 0 pixels high
//     (Windows answers TRUE with an empty rectangle; minwine's update
//     region cannot hold one); skipped;
//   - SYSDPI: the system DPI, 96 on the runner: on a desktop at another
//     scale an aware thread's value is this session's system DPI, so the
//     line matches exactly or with 96 and the system context 0x6011 put
//     at this session's (at 96 both are the native line);
//   - SYSCTX: a system-aware context at 120 or 144 DPI, "other" natively,
//     is the system context ("system") where that is the system DPI.
// - On a desktop with several outputs the compositor must map new windows
//   on the primary one (COSMIC maps them on the output with the pointer):
//   minwine moves a window mapped elsewhere onto that monitor in its record
//   (D340), which adds a move to the traces.
// - live: checks of the display as this process sees it, which hold on any
//   display: metrics against monitors, monitors against MonitorFrom*,
//   window rectangles against AdjustWindowRectEx, the DPI views of an
//   unaware and a per-monitor-aware window, SetWindowPos and the
//   compositor's answer after messages are pumped, minimize, maximize and
//   restore, a popup covering its monitor (fullscreen), and an emulated
//   ChangeDisplaySettings mode with WM_DISPLAYCHANGE.
//
// Output: "FAIL <line> | want <r3 line>" or "FAIL live <check> ...",
// "<part> <family>: ok|fail", "m9 dpi: pass|fail"; the exit code is the
// failures (at most 255).
//
// `m9_dpi.exe watch <seconds>` instead shows an unaware, a system-aware and
// a per-monitor-aware window (`watch <seconds> u|s|p`: only that one) and
// prints the monitors, then every
// WM_DPICHANGED, WM_SIZE, WM_MOVE and WM_DISPLAYCHANGE with each window's
// DPI, client size and monitor, for the physical Wayland tests (scales,
// mixed outputs, hotplug); each window is red, green or blue with a black
// line every 10 client pixels, so a capture (tools/dpi/capture_check.py)
// shows its buffer's pixels.

#include "k32.h"
#include <shellscalingapi.h>

#define DISPLAY 1
#define TRACE 2
#define NAMES 3
#define COMPOSITOR 4
#define DWM 5
#define ACTNC 6
#define EMPTY 7
#define SYSDPI 8
#define SYSCTX 9
#define ACTNAMES 10

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    // Keys after a variant's "<name>." prefix.
    {"override-sm-cxscreen-", DISPLAY},
    {"sm-0 ", DISPLAY},
    {"sm-1 ", DISPLAY},
    {"sm-16 ", DISPLAY},
    {"sm-17 ", DISPLAY},
    {"sm-59 ", DISPLAY},
    {"sm-60 ", DISPLAY},
    {"sm-61 ", DISPLAY},
    {"sm-62 ", DISPLAY},
    {"sm-76 ", DISPLAY},
    {"sm-77 ", DISPLAY},
    {"sm-78 ", DISPLAY},
    {"sm-79 ", DISPLAY},
    {"sm-80 ", DISPLAY},
    {"sm-91 ", DISPLAY},
    {"sm-93 ", DISPLAY},
    {"smdpi-", DISPLAY},
    {"workarea", DISPLAY},
    {"enum-", DISPLAY},
    {"info-w-ex-", DISPLAY},
    {"info-a-ex-", DISPLAY},
    {"dpi-monitor-0 ", DISPLAY},
    {"dpi-monitor-1 ", DISPLAY},
    {"dpi-monitor-2 ", DISPLAY},
    {"scale-monitor-0 ", DISPLAY},
    {"scale-device-", DISPLAY},
    {"from-", DISPLAY},
    {"device-", DISPLAY},
    {"mode-list ", DISPLAY},
    {"change-", DISPLAY},
    {"cs-trace-default-", DISPLAY},
    {"cs-rects-default-", DISPLAY},
    {"cs-place-default-", DISPLAY},
    {"cs-trace-huge-overlapped ", DISPLAY},
    {"cs-rects-huge-overlapped ", DISPLAY},
    {"cs-place-huge-overlapped ", DISPLAY},
    {"spw-trace-huge ", DISPLAY},
    {"spw-rects-huge ", DISPLAY},
    {"spw-update-huge ", DISPLAY},
    {"cs-rects-maximize ", DISPLAY},
    {"sw-rects-maximize", DISPLAY},
    {"sw-rects-showmaximized ", DISPLAY},
    {"sw-rects-restore-to-max ", DISPLAY},
    {"swp-place-rects-max ", DISPLAY},
    {"spw-rects-maximized-move ", DISPLAY},
    {"desktop-rects ", DISPLAY},
    {"desktop-place ", DISPLAY},
    {"desktop-sm-virtual ", DISPLAY},
    {"spw-trace-fs-cover ", DISPLAY},
    {"spw-rects-fs-cover ", DISPLAY},
    {"spw-update-fs-cover ", DISPLAY},
    {"cs-trace-maximize ", NAMES},
    {"sw-trace-maximize ", NAMES},
    {"sw-trace-showmaximized ", NAMES},
    {"sw-trace-restore-to-max ", NAMES},
    {"swp-place-trace-max ", NAMES},
    {"spw-trace-maximized-move ", NAMES},
    {"minmax-maximize-trace ", NAMES},
    {"geometry-destroy ", TRACE},
    {"sw-pumped-maximize ", COMPOSITOR},
    {"sw-pumped-showmaximized ", COMPOSITOR},
    {"sw-pumped-restore-to-max ", COMPOSITOR},
    {"show-pumped-thick ", DWM},
    {"spw-pumped-fs-cover ", DWM},
    {"spw-trace-fs-back ", DWM},
    {"spw-pumped-fs-back ", DWM},
    {"sw-pumped-forceminimize ", ACTNAMES},
    {"cs-trace-minimize ", ACTNAMES},
    {"swp-place-trace-min ", ACTNC},
    // The system DPI (96 on the native runner): here the primary monitor's
    // at the process's start, so a session at another scale answers it
    // where native answered 96 (D339).
    // A 200-wide sizing window is clamped to the minimum tracking width,
    // which passes 200 at a system DPI of 168 and up.
    {"dpichanged-window ", DISPLAY},
    {"ctx-0x7811 ", SYSCTX},
    {"ctx-0x9011 ", SYSCTX},
    {"caps-logpixelsx-", SYSDPI},
    {"GetDpiForSystem-", SYSDPI},
    {"ctx-m2 ", SYSDPI},
    {"returned-m2 ", SYSDPI},
    {"set-returned-gives-m2 ", SYSDPI},
    {"desktop-dpi ", SYSDPI},
    {"new-thread-ctx ", SYSDPI},
    {"thread-ctx-", SYSDPI},
    {"override-caps-", SYSDPI},
    {"override-window-ctx-", SYSDPI},
    {"override-window-dpi-", SYSDPI},
    {"window-ctx ", SYSDPI},
    {"window-dpi ", SYSDPI},
    {"spw-update-negative ", EMPTY},
    {"spw-pumped-negative ", EMPTY},
    {0, 0},
};

/// Native run r5's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task25-dpi-probe-r5-windows/m9_dpi_probe-stdout.txt"
    , 0};

static int failures, family_failures;
static char family_name[64];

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

static int starts(const char *s, unsigned n, const char *p) {
    unsigned k = slen(p);
    return n >= k && same_n(s, k, p, k);
}

/// The key of a line: the text after "observe " up to the next space.
static unsigned key_at(const char *s, unsigned n, unsigned *start) {
    const char *o = "observe ";
    if (!starts(s, n, o)) {
        *start = 0;
        return 0;
    }
    unsigned i = 8;
    *start = i;
    unsigned k = i;
    while (k < n && s[k] != ' ')
        k++;
    return k - i;
}

/// The rule of a line; a child's "<variant>." prefix is skipped first.
static int rule_of(const char *line, unsigned n) {
    unsigned st;
    unsigned kn = key_at(line, n, &st);
    if (!kn)
        return 0;
    for (unsigned i = st; i < st + kn; i++)
        if (line[i] == '.') {
            st = i + 1;
            break;
        }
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
    // Every other trace line.
    for (unsigned i = st; i + 6 <= st + kn; i++)
        if (same_n(line + i, 6, "-trace", 6) || same_n(line + i, 7, "-pumped", 7))
            return TRACE;
    return 0;
}

static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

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

static int is_activation(const char *w, unsigned n) {
    return starts(w, n, "activateapp:") || starts(w, n, "ncactivate:") || starts(w, n, "activate:") ||
           same_n(w, n, "setfocus", 8) || same_n(w, n, "killfocus", 9) || starts(w, n, "m:49");
}

/// One trace item, normalized into `b`: SWP_NOZORDER dropped from a state
/// change's flags; WM_GETMINMAXINFO's display-dependent fields as "*";
/// under NAMES the message name only.
static unsigned norm_item(const char *w, unsigned n, int rule, char *b) {
    unsigned k = 0;
    if (rule == NAMES || rule == ACTNAMES) {
        while (k < n && w[k] != ':' && k < 63) {
            b[k] = w[k];
            k++;
        }
        return k;
    }
    if (starts(w, n, "swp:")) {
        unsigned long v = 0;
        for (unsigned i = 4; i < n; i++)
            v = v * 10 + (unsigned long)(w[i] - '0');
        if (v & 0x8000)
            v &= ~4ul;
        char t[24];
        int m = 0;
        do {
            t[m++] = (char)('0' + v % 10);
            v /= 10;
        } while (v);
        b[k++] = 's', b[k++] = 'w', b[k++] = 'p', b[k++] = ':';
        while (m)
            b[k++] = t[--m];
        return k;
    }
    // minmax:maxw,maxh,maxx,maxy and track:minw,minh,maxw,maxh: the
    // maximized size and the maximum track size are the display's.
    int mm = starts(w, n, "minmax:"), tr = starts(w, n, "track:");
    unsigned field = 0;
    for (unsigned i = 0; i < n && k < 63; i++) {
        if (w[i] == ',' || w[i] == ':')
            field++;
        int hide = (mm && (field == 1 || field == 2)) || (tr && (field == 3 || field == 4));
        if (hide && w[i] != ',' && w[i] != ':') {
            if (k == 0 || b[k - 1] != '*')
                b[k++] = '*';
            continue;
        }
        b[k++] = w[i];
    }
    return k;
}

/// Does trace `s` hold the activating SetWindowPos (flags 3)?
static int activates(const char *s, unsigned n) {
    for (unsigned i = 0; i + 6 <= n; i++)
        if (same_n(s + i, 6, "swp:3 ", 6) && (i == 0 || s[i - 1] == ' '))
            return 1;
    return 0;
}

/// The next item of a trace that counts under `rule`.
static int next_item(const char *s, unsigned n, unsigned *at, int rule, char *b, unsigned *bn) {
    const char *w;
    unsigned wn;
    int activating = activates(s, n);
    for (;;) {
        if (!word(s, n, at, &w, &wn))
            return 0;
        if (same_n(w, wn, "-", 1) || is_activation(w, wn))
            continue;
        if ((rule == ACTNC || rule == ACTNAMES) && same_n(w, wn, "ncpaint", 7))
            continue;
        // WM_SYNCPAINT: Windows sends it when the desktop repaints behind
        // another window, which depends on the runner's other windows (probe
        // r4's spw-pumped-nccalc1-size had one, r3 none).
        if (same_n(w, wn, "syncpaint", 9))
            continue;
        // The activating SetWindowPos's WM_WINDOWPOSCHANGED (flags
        // 0x1803), where Windows activated (probe r6's show-trace-dlgmodal
        // and sw-trace-showdefault have it where r5 has none).
        if (activating && starts(w, wn, "poschanged:")) {
            unsigned save = *at;
            const char *f;
            unsigned fn;
            if (word(s, n, at, &f, &fn) && same_n(f, fn, "swp:6147", 8))
                continue;
            *at = save;
        }
        // The activating SetWindowPos (flags 3).
        if (starts(w, wn, "poschanging:0,0,0,0")) {
            unsigned save = *at;
            const char *f;
            unsigned fn;
            if (word(s, n, at, &f, &fn) && same_n(f, fn, "swp:3", 5))
                continue;
            *at = save;
        }
        *bn = norm_item(w, wn, rule, b);
        return 1;
    }
}

/// This session's system DPI (GetDpiForSystem in a system-aware thread).
static unsigned system_dpi;

/// `want` with the native system DPI replaced by this session's: each
/// token "96" (also after "=" or ",") and the system context 0x6011.
static unsigned sysdpi_of(const char *w, unsigned n, char *b, unsigned cap) {
    char d[12], h[16];
    unsigned dn = 0, hn = 0, v = system_dpi;
    char t[12];
    int m = 0;
    do {
        t[m++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (m)
        d[dn++] = t[--m];
    unsigned long c = ((unsigned long)system_dpi << 8) | 0x11;
    h[hn++] = '0', h[hn++] = 'x';
    int started = 0;
    for (int sh = 28; sh >= 0; sh -= 4) {
        unsigned x = (unsigned)(c >> sh) & 15;
        if (x || started || sh == 0) {
            h[hn++] = (char)(x < 10 ? '0' + x : 'a' + x - 10);
            started = 1;
        }
    }
    unsigned k = 0;
    for (unsigned i = 0; i < n && k + 16 < cap;) {
        int edge = i == 0 || w[i - 1] == ' ' || w[i - 1] == '=' || w[i - 1] == ',';
        if (edge && i + 2 <= n && w[i] == '9' && w[i + 1] == '6' &&
            (i + 2 == n || w[i + 2] == ' ' || w[i + 2] == ',')) {
            for (unsigned j = 0; j < dn; j++)
                b[k++] = d[j];
            i += 2;
        } else if (edge && i + 6 <= n && same_n(w + i, 6, "0x6011", 6) && (i + 6 == n || w[i + 6] == ' ')) {
            for (unsigned j = 0; j < hn; j++)
                b[k++] = h[j];
            i += 6;
        } else {
            b[k++] = w[i++];
        }
    }
    return k;
}

static int matches(const char *got, unsigned gn, const char *want, unsigned wn, int rule) {
    if (rule == 0)
        return same_n(got, gn, want, wn);
    if (rule == SYSCTX) {
        // A system-aware context at a DPI: "other" on the native runner
        // (system DPI 96), this session's system context when the DPI is
        // its system DPI.
        static char b[512];
        unsigned ks;
        unsigned kn = key_at(want, wn, &ks);
        unsigned long v = 0;
        for (unsigned i = ks + 6; i < ks + kn; i++)
            v = v * 16 + (unsigned long)(want[i] <= '9' ? want[i] - '0' : want[i] - 'a' + 10);
        if (v != (((unsigned long)system_dpi << 8) | 0x11) || wn < 10 || !same_n(want + wn - 10, 10, "name=other", 10))
            return same_n(got, gn, want, wn);
        unsigned k = 0;
        for (unsigned i = 0; i < wn - 5; i++)
            b[k++] = want[i];
        for (const char *t = "system"; *t; t++)
            b[k++] = *t;
        return same_n(got, gn, b, k);
    }
    if (rule == SYSDPI) {
        static char b[512];
        return same_n(got, gn, want, wn) || same_n(got, gn, b, sysdpi_of(want, wn, b, sizeof b));
    }
    unsigned gv, wv;
    const char *g = value_of(got, gn, &gv);
    const char *w = value_of(want, wn, &wv);
    unsigned ga = 0, wa = 0;
    for (;;) {
        char x[64], y[64];
        unsigned xn = 0, yn = 0;
        int hx = next_item(g, gv, &ga, rule, x, &xn);
        int hy = next_item(w, wv, &wa, rule, y, &yn);
        if (!hx || !hy)
            return hx == hy;
        if (!same_n(x, xn, y, yn))
            return 0;
    }
}

static void end_family(const char *part) {
    if (family_name[0]) {
        out(part);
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
    const WCHAR *probe = L"m9_dpi_probe.exe\"";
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
        if (xk > 6 && same_n(x + xs, 6, "begin-", 6)) {
            end_family("probe");
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            continue;
        }
        int rule = rule_of(x, xn);
        if (rule == DISPLAY || rule == COMPOSITOR || rule == DWM || rule == EMPTY)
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
    end_family("probe");
}

// ------------------------------------------------------------ live

static int live_failures;

static void dec_(long long v) {
    dec(v);
}

static void lcheck(const char *name, int ok, long long a, long long b) {
    if (!ok) {
        live_failures++;
        failures++;
        out("FAIL live ");
        out(name);
        out(" ");
        dec_(a);
        out(" ");
        dec_(b);
        out("\n");
    }
}

static HINSTANCE inst;
static volatile LONG displaychanges, dpichanges;

static LRESULT CALLBACK live_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_DISPLAYCHANGE)
        InterlockedIncrement(&displaychanges);
    if (m == 0x02E0)
        InterlockedIncrement(&dpichanges);
    return DefWindowProcW(h, m, wp, lp);
}

static void pump_for(DWORD ms) {
    DWORD start = GetTickCount();
    MSG msg;
    do {
        while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&msg);
        MsgWaitForMultipleObjects(0, 0, FALSE, 20, QS_ALLINPUT);
    } while (GetTickCount() - start < ms);
}

static HMONITOR mons[16];
static RECT mrects[16];
static unsigned nmons;

static BOOL CALLBACK collect(HMONITOR m, HDC dc, LPRECT r, LPARAM lp) {
    (void)dc;
    (void)lp;
    if (nmons < 16) {
        mons[nmons] = m;
        mrects[nmons] = *r;
        nmons++;
    }
    return TRUE;
}

static int rect_eq(const RECT *a, const RECT *b) {
    return a->left == b->left && a->top == b->top && a->right == b->right && a->bottom == b->bottom;
}

/// Metrics against the monitors, the monitors against MonitorFrom*.
static void live_monitors(void) {
    nmons = 0;
    lcheck("enum", EnumDisplayMonitors(0, 0, collect, 0) && nmons > 0, nmons, 0);
    lcheck("sm-cmonitors", GetSystemMetrics(SM_CMONITORS) == (int)nmons, GetSystemMetrics(SM_CMONITORS), nmons);
    RECT u = mrects[0];
    int primaries = 0;
    for (unsigned i = 0; i < nmons; i++) {
        MONITORINFOEXW mi;
        mi.cbSize = sizeof mi;
        lcheck("info", GetMonitorInfoW(mons[i], (MONITORINFO *)&mi), i, GetLastError());
        lcheck("info-rect", rect_eq(&mi.rcMonitor, &mrects[i]), mi.rcMonitor.right, mrects[i].right);
        lcheck("info-work-inside",
              mi.rcWork.left >= mi.rcMonitor.left && mi.rcWork.right <= mi.rcMonitor.right &&
                  mi.rcWork.top >= mi.rcMonitor.top && mi.rcWork.bottom <= mi.rcMonitor.bottom,
              mi.rcWork.bottom, mi.rcMonitor.bottom);
        if (mi.dwFlags & MONITORINFOF_PRIMARY) {
            primaries++;
            lcheck("primary-origin", mi.rcMonitor.left == 0 && mi.rcMonitor.top == 0, mi.rcMonitor.left,
                  mi.rcMonitor.top);
            lcheck("sm-cxscreen", GetSystemMetrics(SM_CXSCREEN) == mi.rcMonitor.right, GetSystemMetrics(SM_CXSCREEN),
                  mi.rcMonitor.right);
            lcheck("sm-cyscreen", GetSystemMetrics(SM_CYSCREEN) == mi.rcMonitor.bottom, GetSystemMetrics(SM_CYSCREEN),
                  mi.rcMonitor.bottom);
            RECT wa;
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &wa, 0);
            lcheck("workarea", rect_eq(&wa, &mi.rcWork), wa.bottom, mi.rcWork.bottom);
        }
        POINT c = {(mrects[i].left + mrects[i].right) / 2, (mrects[i].top + mrects[i].bottom) / 2};
        lcheck("from-point", MonitorFromPoint(c, MONITOR_DEFAULTTONULL) == mons[i], i, 0);
        lcheck("from-rect", MonitorFromRect(&mrects[i], MONITOR_DEFAULTTONULL) == mons[i], i, 0);
        UINT x = 0, y = 0;
        lcheck("dpi-monitor", GetDpiForMonitor(mons[i], MDT_EFFECTIVE_DPI, &x, &y) == S_OK && x == y && x >= 96 / 2, x,
              y);
        if (mrects[i].left < u.left)
            u.left = mrects[i].left;
        if (mrects[i].top < u.top)
            u.top = mrects[i].top;
        if (mrects[i].right > u.right)
            u.right = mrects[i].right;
        if (mrects[i].bottom > u.bottom)
            u.bottom = mrects[i].bottom;
        // Monitors do not overlap.
        for (unsigned j = 0; j < i; j++) {
            const RECT *a = &mrects[i], *b = &mrects[j];
            int apart = a->right <= b->left || b->right <= a->left || a->bottom <= b->top || b->bottom <= a->top;
            lcheck("overlap", apart, i, j);
        }
    }
    lcheck("primary", primaries == 1, primaries, 1);
    lcheck("virtual",
          GetSystemMetrics(SM_XVIRTUALSCREEN) == u.left && GetSystemMetrics(SM_YVIRTUALSCREEN) == u.top &&
              GetSystemMetrics(SM_CXVIRTUALSCREEN) == u.right - u.left &&
              GetSystemMetrics(SM_CYVIRTUALSCREEN) == u.bottom - u.top,
          GetSystemMetrics(SM_CXVIRTUALSCREEN), u.right - u.left);
}

static HWND live_window(DWORD style, int x, int y, int w, int h) {
    return CreateWindowExW(0, L"M9DpiLive", L"m9 dpi", style, x, y, w, h, 0, 0, inst, 0);
}

/// The frame AdjustWindowRectEx gives is the window less its client.
static void live_frames(void) {
    static const DWORD styles[] = {WS_OVERLAPPEDWINDOW, WS_POPUP, WS_POPUP | WS_BORDER, WS_CAPTION | WS_SYSMENU,
                                   WS_POPUP | WS_THICKFRAME};
    for (unsigned i = 0; i < sizeof styles / sizeof styles[0]; i++) {
        HWND h = live_window(styles[i] | WS_VISIBLE, 60, 60, 320, 240);
        pump_for(200);
        RECT wr, cr;
        GetWindowRect(h, &wr);
        GetClientRect(h, &cr);
        POINT o = {0, 0};
        ClientToScreen(h, &o);
        RECT a = {o.x, o.y, o.x + cr.right, o.y + cr.bottom};
        AdjustWindowRectEx(&a, styles[i], FALSE, 0);
        lcheck("frame", rect_eq(&a, &wr), a.right - a.left, wr.right - wr.left);
        lcheck("frame-size", wr.right - wr.left == 320 && wr.bottom - wr.top == 240, wr.right - wr.left,
              wr.bottom - wr.top);
        DestroyWindow(h);
    }
}

/// SetWindowPos, then the compositor's answer: the size stays.
static void live_resize(void) {
    HWND h = live_window(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80, 300, 200);
    pump_for(200);
    static const int sizes[][2] = {{400, 300}, {333, 257}, {641, 481}, {301, 199}, {500, 120}};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        SetWindowPos(h, 0, 0, 0, sizes[i][0], sizes[i][1], SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        pump_for(300);
        RECT wr;
        GetWindowRect(h, &wr);
        lcheck("resize-kept", wr.right - wr.left == sizes[i][0] && wr.bottom - wr.top == sizes[i][1],
              wr.right - wr.left, wr.bottom - wr.top);
    }
    // Minimize, maximize, restore.
    RECT before;
    GetWindowRect(h, &before);
    ShowWindow(h, SW_MINIMIZE);
    pump_for(300);
    lcheck("iconic", IsIconic(h), IsIconic(h), 1);
    ShowWindow(h, SW_RESTORE);
    pump_for(300);
    RECT after;
    GetWindowRect(h, &after);
    lcheck("restore-min", rect_eq(&before, &after) && !IsIconic(h), after.right - after.left,
          before.right - before.left);
    ShowWindow(h, SW_MAXIMIZE);
    pump_for(500);
    lcheck("zoomed", IsZoomed(h), IsZoomed(h), 1);
    HMONITOR m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi;
    mi.cbSize = sizeof mi;
    GetMonitorInfoW(m, &mi);
    RECT cr;
    GetClientRect(h, &cr);
    lcheck("maximized-fits", cr.right <= mi.rcWork.right - mi.rcWork.left && cr.bottom <= mi.rcWork.bottom - mi.rcWork.top &&
                                cr.right > (mi.rcWork.right - mi.rcWork.left) / 2,
          cr.right, mi.rcWork.right - mi.rcWork.left);
    ShowWindow(h, SW_RESTORE);
    pump_for(500);
    GetWindowRect(h, &after);
    lcheck("restore-max", rect_eq(&before, &after) && !IsZoomed(h), after.right - after.left,
          before.right - before.left);
    DestroyWindow(h);
}

/// Unaware and per-monitor-aware views of one window.
static void live_views(void) {
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HWND h = live_window(WS_POPUP | WS_VISIBLE, 100, 100, 400, 300);
    pump_for(200);
    UINT dpi = GetDpiForWindow(h);
    HMONITOR m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    UINT mx = 0, my = 0;
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mx, &my);
    lcheck("window-dpi", dpi == mx, dpi, mx);
    RECT pr;
    GetWindowRect(h, &pr);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    RECT ur;
    GetWindowRect(h, &ur);
    int ew = MulDiv(pr.right - pr.left, 96, (int)dpi);
    lcheck("unaware-view-width", ur.right - ur.left >= ew - 1 && ur.right - ur.left <= ew + 1, ur.right - ur.left, ew);
    lcheck("unaware-sm", GetSystemMetrics(SM_CXSCREEN) <= GetSystemMetricsForDpi(SM_CXSCREEN, 96) + 1 ||
                            dpi == 96,
          GetSystemMetrics(SM_CXSCREEN), 0);
    SetThreadDpiAwarenessContext(old);
    DestroyWindow(h);
    // An unaware window reports 96.
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    h = live_window(WS_POPUP, 100, 100, 50, 50);
    lcheck("unaware-window-dpi", GetDpiForWindow(h) == 96, GetDpiForWindow(h), 96);
    DestroyWindow(h);
    SetThreadDpiAwarenessContext(old);
}

/// A popup covering its monitor (fullscreen), and an emulated mode.
static void live_fullscreen(void) {
    HMONITOR m = MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY);
    MONITORINFO mi;
    mi.cbSize = sizeof mi;
    GetMonitorInfoW(m, &mi);
    int mw = mi.rcMonitor.right - mi.rcMonitor.left, mh = mi.rcMonitor.bottom - mi.rcMonitor.top;
    HWND h = live_window(WS_POPUP | WS_VISIBLE, mi.rcMonitor.left, mi.rcMonitor.top, mw, mh);
    pump_for(500);
    RECT cr;
    GetClientRect(h, &cr);
    lcheck("fullscreen-client", cr.right == mw && cr.bottom == mh, cr.right, mw);
    SetWindowPos(h, 0, 100, 100, 320, 240, SWP_NOZORDER | SWP_NOACTIVATE);
    pump_for(500);
    GetClientRect(h, &cr);
    lcheck("fullscreen-left", cr.right == 320 && cr.bottom == 240, cr.right, cr.bottom);
    DestroyWindow(h);

    // ChangeDisplaySettings: the process sees an 800 x 600 primary monitor.
    DEVMODEW dm;
    for (unsigned i = 0; i < sizeof dm; i++)
        ((char *)&dm)[i] = 0;
    dm.dmSize = sizeof dm;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    dm.dmPelsWidth = 800;
    dm.dmPelsHeight = 600;
    HWND w = live_window(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 200, 150);
    pump_for(200);
    displaychanges = 0;
    LONG r = ChangeDisplaySettingsW(&dm, CDS_FULLSCREEN);
    if (r == DISP_CHANGE_BADMODE) {
        // An output smaller than 800 x 600 has no such mode.
        out("live mode: no 800x600 mode\n");
    } else {
        lcheck("cds", r == DISP_CHANGE_SUCCESSFUL, r, 0);
        lcheck("cds-displaychange", displaychanges >= 1, displaychanges, 1);
        lcheck("cds-sm", GetSystemMetrics(SM_CXSCREEN) == 800 && GetSystemMetrics(SM_CYSCREEN) == 600,
              GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        DEVMODEW cur;
        for (unsigned i = 0; i < sizeof cur; i++)
            ((char *)&cur)[i] = 0;
        cur.dmSize = sizeof cur;
        EnumDisplaySettingsW(0, ENUM_CURRENT_SETTINGS, &cur);
        lcheck("cds-current", cur.dmPelsWidth == 800 && cur.dmPelsHeight == 600, cur.dmPelsWidth, cur.dmPelsHeight);
        HWND f = live_window(WS_POPUP | WS_VISIBLE, 0, 0, 800, 600);
        pump_for(500);
        GetClientRect(f, &cr);
        lcheck("cds-fullscreen-client", cr.right == 800 && cr.bottom == 600, cr.right, cr.bottom);
        DestroyWindow(f);
        displaychanges = 0;
        lcheck("cds-back", ChangeDisplaySettingsW(0, 0) == DISP_CHANGE_SUCCESSFUL, 0, 0);
        // Windows may deliver the restore's WM_DISPLAYCHANGE after the call
        // returns (fixture runs r1 and r2: none yet at the return).
        pump_for(500);
        lcheck("cds-back-displaychange", displaychanges >= 1, displaychanges, 1);
        lcheck("cds-back-sm", GetSystemMetrics(SM_CXSCREEN) == mw, GetSystemMetrics(SM_CXSCREEN), mw);
    }
    DestroyWindow(w);
}

static void live(void) {
    WNDCLASSEXW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = live_proc;
    wc.hInstance = inst;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"M9DpiLive";
    RegisterClassExW(&wc);
    live_monitors();
    out(live_failures ? "live monitors: fail\n" : "live monitors: ok\n");
    int f = live_failures;
    live_frames();
    out(live_failures > f ? "live frames: fail\n" : "live frames: ok\n");
    f = live_failures;
    live_resize();
    out(live_failures > f ? "live resize: fail\n" : "live resize: ok\n");
    f = live_failures;
    live_views();
    out(live_failures > f ? "live views: fail\n" : "live views: ok\n");
    f = live_failures;
    live_fullscreen();
    out(live_failures > f ? "live fullscreen: fail\n" : "live fullscreen: ok\n");
}

// ------------------------------------------------------------ watch

static HWND watched[3];
static const char *watched_name[3] = {"unaware", "system", "pmv2"};
// The window CreateWindowExW is making (its messages come before it returns).
static int creating;

static int watched_index(HWND h) {
    return h == watched[0] ? 0 : h == watched[1] ? 1 : h == watched[2] ? 2 : creating;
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

static void report(HWND h, const char *why) {
    int i = watched_index(h);
    // In the window's own context, as its window procedure sees it.
    DPI_AWARENESS_CONTEXT was = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(h));
    RECT wr, cr;
    GetWindowRect(h, &wr);
    GetClientRect(h, &cr);
    HMONITOR m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    MONITORINFOEXW mi;
    mi.cbSize = sizeof mi;
    GetMonitorInfoW(m, (MONITORINFO *)&mi);
    UINT mx = 0, my = 0;
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mx, &my);
    out("watch ");
    dec(GetTickCount() & 0xFFFFFF);
    out(" ");
    out(watched_name[i]);
    out(" ");
    out(why);
    out(" dpi=");
    dec(GetDpiForWindow(h));
    out(" client=");
    dec(cr.right);
    out("x");
    dec(cr.bottom);
    out(" window=");
    put_rect(&wr);
    out(" monitor=");
    put_rect(&mi.rcMonitor);
    out(" monitor-dpi=");
    dec(mx);
    out("\n");
    SetThreadDpiAwarenessContext(was);
}

static void watch_monitors(void) {
    nmons = 0;
    EnumDisplayMonitors(0, 0, collect, 0);
    for (unsigned i = 0; i < nmons; i++) {
        MONITORINFOEXW mi;
        mi.cbSize = sizeof mi;
        GetMonitorInfoW(mons[i], (MONITORINFO *)&mi);
        UINT mx = 0, my = 0;
        GetDpiForMonitor(mons[i], MDT_EFFECTIVE_DPI, &mx, &my);
        out("watch monitor ");
        dec(i);
        out(" ");
        put_rect(&mi.rcMonitor);
        out(" work=");
        put_rect(&mi.rcWork);
        out(" dpi=");
        dec(mx);
        out(mi.dwFlags & 1 ? " primary\n" : "\n");
    }
}

static LRESULT CALLBACK watch_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    switch (m) {
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(h, &ps);
        RECT cr;
        GetClientRect(h, &cr);
        // Red (unaware), green (system aware), blue (per monitor v2), with
        // a black line every 10 client pixels.
        int i = watched_index(h);
        static const COLORREF colours[3] = {RGB(255, 0, 0), RGB(0, 255, 0), RGB(0, 0, 255)};
        HBRUSH fill = CreateSolidBrush(colours[i]), black = (HBRUSH)GetStockObject(BLACK_BRUSH);
        FillRect(dc, &cr, fill);
        DeleteObject(fill);
        for (int x = 0; x < cr.right; x += 10) {
            RECT l = {x, 0, x + 1, cr.bottom};
            FillRect(dc, &l, black);
        }
        for (int y = 0; y < cr.bottom; y += 10) {
            RECT l = {0, y, cr.right, y + 1};
            FillRect(dc, &l, black);
        }
        EndPaint(h, &ps);
        return 0;
    }
    case 0x02E0: {
        RECT *r = (RECT *)lp;
        out("watch dpichanged ");
        dec(LOWORD(wp));
        out(" suggested=");
        put_rect(r);
        out("\n");
        SetWindowPos(h, 0, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER | SWP_NOACTIVATE);
        report(h, "after-dpichanged");
        return 0;
    }
    case WM_SIZE:
        report(h, "size");
        break;
    case WM_MOVE:
        report(h, "move");
        break;
    case WM_DISPLAYCHANGE:
        report(h, "displaychange");
        // The monitors again, once (by the last window made).
        if (watched_index(h) == creating)
            watch_monitors();
        break;
    case WM_CLOSE:
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void watch(DWORD seconds, int only) {
    WNDCLASSEXW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = watch_proc;
    wc.hInstance = inst;
    wc.lpszClassName = L"M9DpiWatch";
    RegisterClassExW(&wc);
    static const DPI_AWARENESS_CONTEXT ctx[3] = {DPI_AWARENESS_CONTEXT_UNAWARE, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
                                                 DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    static const WCHAR *titles[3] = {L"m9 dpi unaware", L"m9 dpi system", L"m9 dpi pmv2"};
    watch_monitors();
    // The system DPI as an aware thread gets it (an unaware one gets 96).
    DPI_AWARENESS_CONTEXT was = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    out("watch system-dpi ");
    dec(GetDpiForSystem());
    out("\n");
    SetThreadDpiAwarenessContext(was);
    for (int i = 0; i < 3; i++) {
        if (only >= 0 && i != only)
            continue;
        creating = i;
        DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(ctx[i]);
        watched[i] = CreateWindowExW(0, L"M9DpiWatch", titles[i], WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60 + 40 * i,
                                     60 + 40 * i, 420, 320, 0, 0, inst, 0);
        report(watched[i], "created");
        SetThreadDpiAwarenessContext(old);
    }
    DWORD start = GetTickCount();
    MSG msg;
    while (GetTickCount() - start < seconds * 1000) {
        while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE)) {
            if (msg.message == WM_QUIT)
                goto done;
            DispatchMessageW(&msg);
        }
        MsgWaitForMultipleObjects(0, 0, FALSE, 100, QS_ALLINPUT);
    }
done:
    for (int i = 0; i < 3; i++) {
        if (!watched[i])
            continue;
        report(watched[i], "end");
        DestroyWindow(watched[i]);
    }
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
    inst = GetModuleHandleW(0);
    const WCHAR *cl = GetCommandLineW();
    int at = has_word(cl, " watch ");
    if (at) {
        DWORD s = 0;
        while (cl[at] >= '0' && cl[at] <= '9')
            s = s * 10 + (DWORD)(cl[at++] - '0');
        // An optional letter shows one window only: u(naware), s(ystem
        // aware) or p(er monitor v2), so the compositor cannot stack them.
        while (cl[at] == ' ')
            at++;
        int only = cl[at] == 'u' ? 0 : cl[at] == 's' ? 1 : cl[at] == 'p' ? 2 : -1;
        watch(s ? s : 60, only);
        ExitProcess(0);
    }
    DPI_AWARENESS_CONTEXT was = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    system_dpi = GetDpiForSystem();
    SetThreadDpiAwarenessContext(was);
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare();
    live();
    out(failures ? "m9 dpi: fail\n" : "m9 dpi: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
