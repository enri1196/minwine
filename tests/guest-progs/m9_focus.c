// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 26 (D365 to D402): focus, activation, capture, window relations
// and properties, the clipboard, cursors and icons, menus, the built-in
// controls, dialogs and MessageBox, comctl32, drag and drop and the
// desktop functions, self-checking. Parts:
//
// - probe: it runs the native probe (m9_focus_probe.exe, beside it) and
//   compares every line it prints with the line of the same name native run
//   r3 printed on Windows Server 2025 (run 44389690549), embedded unedited
//   from docs/m9-evidence/task26-focus-probe-r3-windows/m9_focus_probe-stdout.txt.
//   Every trace leaves out what is the shell's, the desktop window
//   manager's or the theme's: WM_GETICON, the shell's registered message
//   0xC0C3, WM_DWMNCRENDERINGCHANGED and what follows it, the theme's
//   undocumented menu messages 0x90 to 0x94, the IME notifications other
//   than IMN_CLOSESTATUSWINDOW and IMN_OPENSTATUSWINDOW (D394), the
//   QueryInterface calls the shell's drag helper makes (D399), and a
//   partner's ",x" or ",top" (an unnamed window). Another process's thread
//   in WM_ACTIVATEAPP is 0 here (D367: "thread" in r3's lines). Lines
//   follow a stated rule instead of an exact match where the value is not
//   minwine's to match:
//   - SKIP: the differences the decisions keep: font metrics (dialog
//     units and rectangles, DrawText's sizes, a menu window's size; D385,
//     D397), OEM best fit (D387), WindowFromPoint where the runner covered
//     the probe (D379), the owner chain's WM_WINDOWPOSCHANGING (D379), the
//     comctl32 version a run-time context gets and its classes (D372,
//     D398), the console's drop target under r3's cursor (D399), global
//     atoms (post-M9, D378), the icon and cursor details D380 keeps, a
//     child's selection on Wayland (D368), the list box's creation WM_SIZE
//     (D396), TranslateMessage's WM_CHAR (Task 27), MDI (no task),
//     GetThreadLocale (post-M9), and the clipboard's sequence at the start,
//     which is the desktop's (nonzero when another client holds a
//     selection; also on Windows when the runner's clipboard is not empty);
//   - ATOM: a class atom: string atoms (from 0xC000) are equal;
//   - HANDLEV: a cursor or icon handle: compared as set or not;
//   - FG: the "fg=" field of a state line: r3's foreground window was its
//     console;
//   - FGNC: WM_NCACTIVATE's wParam and the activation's
//     WM_WINDOWPOSCHANGED(0x1803), which follow whether the process was the
//     foreground (r3: its console) (D397);
//   - NOACT: the activation messages left out, where r3's process, not the
//     foreground, saw none (destroying the active window, a refused
//     SetForegroundWindow);
//   - NOZ: SWP_NOZORDER of WM_WINDOWPOSCHANGED left out (a WS_EX_NOACTIVATE
//     or disabled window's show: Windows adds it, why is not known);
//   - CFMT: a registered clipboard format: any from 0xC000;
//   - EITHER: either comctl32 version's image layout (the probe's version 6
//     pass gets version 5, D372);
//   - PREFIX: the modal dialog's trace up to its hide (the dialog
//     manager's part; its end is D379's owner chain);
//   - PERWIN: a trace of two threads' windows, each window's messages in
//     their order: how the threads interleave varies between native runs
//     (thr-setforeground-a-trace in r3 and in the fixture's native run).
// - NOISE: on a live desktop the compositor can take the focus or give it
//   to another of the process's windows while a trace runs (another
//   client, a locked screen). A trace whose difference is only activation
//   messages, or that shows the process losing or regaining the native
//   focus (WM_ACTIVATEAPP with thread 0) where r3 did not, and the state
//   lines after it in its family, are counted as noise, not failures.
//   A trace showing a window still minimized where r3's was restored is
//   noise too: on Wayland only the compositor brings a minimized window
//   back, and a locked or idle session does not.
//   More than 20 noise lines fail the run: the desktop kept the focus.
// - identity: the app id minwine derives for this exe (D375, D400).
//
// Output: "FAIL probe <line> | want <r3 line>", "NOISE <key>",
// "probe <family>: ok|noise|fail", "m9 focus: pass|fail"; the exit code is
// the failures (at most 255).
//
// `m9_focus.exe interactive <seconds>`, `m9_focus.exe guided <seconds>` and
// `m9_focus.exe clipboard <seconds>` are the physical desktop's hands-on
// modes (see their functions; `guided` needs no keyboard or mouse messages,
// which minwine does not deliver before Tasks 27 and 28).

#include "k32.h"

#define SKIP 1
#define ATOM 2
#define HANDLEV 3
#define FG 4
#define FGNC 5
#define NOACT 6
#define NOZ 7
#define CFMT 8
#define EITHER 9
#define PREFIX 10
#define PERWIN 11

// A key ending in '-' is a prefix; any other is the whole key.
static const struct {
    const char *key;
    int rule;
} RULES[] = {
    {"dlg-client", SKIP},
    {"dlg-base-units", SKIP},
    {"dlg-mapdialogrect-", SKIP},
    {"dlg-item-", SKIP},
    {"help-drawtext-calc-", SKIP},
    {"help-drawtextex-calc-", SKIP},
    {"menu-window-rect", SKIP},
    {"help-chartooem-bytes", SKIP},
    {"help-oemtochar-bytes", SKIP},
    {"own-wfp-", SKIP},
    {"own-owner-to-top-trace", SKIP},
    {"own-minimize-owner-trace", SKIP},
    {"own-restore-owner-trace", SKIP},
    {"own-hide-owner-trace", SKIP},
    {"dlg-isdialogmessage-escape-trace", SKIP},
    {"box-owner-trace-", SKIP},
    {"cc-v6", SKIP},
    {"cc-v6-version", SKIP},
    {"cc-v6-button-class", SKIP},
    {"cc-init", SKIP},
    {"cc-class-", SKIP},
    {"cc-trackmouseevent-query", SKIP},
    {"dd-dodragdrop-drop", SKIP},
    {"dd-dodragdrop-trace-drop", SKIP},
    {"dd-dodragdrop-trace-three-then-cancel", SKIP},
    {"ctl-classinfo-mdiclient", SKIP},
    {"thread-locale", SKIP},
    {"prop-get-by-atom", SKIP},
    {"prop-set-atom", SKIP},
    {"prop-get-atom-by-name", SKIP},
    {"prop-remove-atom", SKIP},
    {"prop-enum-count", SKIP},
    {"cur-get-start", SKIP},
    {"icon-from-resource-bad-version", SKIP},
    {"icon-wm-seticon-big", SKIP},
    {"icon-wm-seticon-big-again", SKIP},
    {"icon-class-set-cursor-as-icon", SKIP},
    {"cb-child-get-unicode", SKIP},
    {"ctl-create-listbox-trace", SKIP},
    {"ctl-tab-outside-dialog-trace", SKIP},
    {"cb-seq-start", SKIP},
    {"cur-class-set-garbage", HANDLEV},
    {"icon-class-set-garbage", HANDLEV},
    {"cb-other-get-delayed-probe-trace", CFMT},
    {"cc-il-imageinfo-rect", EITHER},
    {"dlg-modal-trace", PREFIX},
    {"ctl-classinfo-", ATOM},
    {"own-classinfo", ATOM},
    {"own-classinfo-cbsize0", ATOM},
    {"state-", FG},
    {"cap-activate-other-trace", FGNC},
    {"own-activate-popup-trace", FGNC},
    {"dlg-modeless-create-trace", FGNC},
    {"thr-setforeground-other-trace", NOACT},
    {"thr-", PERWIN},
    {"menu-destroy-window-trace", NOACT},
    {"ctl-destroy-parent-trace", NOACT},
    {"act-show-noactivate-style-trace", NOZ},
    {"act-show-disabled-trace", NOZ},
    {0, 0},
};

#define NOISE_MAX 20

/// Native run r3's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task26-focus-probe-r3-windows/m9_focus_probe-stdout.txt"
    , 0};

static int failures, noise, family_failures, family_noise;
static char family_name[64];

// ------------------------------------------------------------ text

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

static int ends(const char *s, unsigned n, const char *p) {
    unsigned k = slen(p);
    return n >= k && same_n(s + n - k, k, p, k);
}

static int contains(const char *s, unsigned n, const char *p) {
    unsigned k = slen(p);
    for (unsigned i = 0; i + k <= n; i++)
        if (same_n(s + i, k, p, k))
            return 1;
    return 0;
}

/// The key of a line: the text after "observe " up to the next space.
static unsigned key_at(const char *s, unsigned n, unsigned *start) {
    if (!starts(s, n, "observe ")) {
        *start = 0;
        return 0;
    }
    unsigned k = 8;
    *start = 8;
    while (k < n && s[k] != ' ')
        k++;
    return k - 8;
}

static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

static int rule_of(const char *k, unsigned kn) {
    for (int r = 0; RULES[r].key; r++) {
        const char *p = RULES[r].key;
        unsigned pn = slen(p);
        if (p[pn - 1] == '-' ? starts(k, kn, p) : same_n(k, kn, p, pn))
            return RULES[r].rule;
    }
    return 0;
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

// ------------------------------------------------------------ traces

#define MAX_ITEMS 400
#define ITEM 64

typedef struct {
    char item[MAX_ITEMS][ITEM];
    unsigned len[MAX_ITEMS];
    unsigned n;
} Items;

static Items ga, wa, gs, ws;

/// The message of an item ("A.ncact:0,B" gives "ncact:0,B").
static const char *msg_of(const char *t, unsigned n, unsigned *mn) {
    for (unsigned i = 0; i < n; i++)
        if (t[i] == '.') {
            *mn = n - i - 1;
            return t + i + 1;
        }
    *mn = n;
    return t;
}

static int is_hex(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
}

static int activation_msg(const char *m, unsigned n) {
    return starts(m, n, "ncact") || starts(m, n, "act:") || starts(m, n, "actapp:") || starts(m, n, "setfocus:") ||
           starts(m, n, "killfocus:") || same_n(m, n, "posing:0x3", 10) || same_n(m, n, "posed:0x1803", 12);
}

/// Trace `v` normalized under `rule`.
static void norm(const char *v, unsigned vn, int rule, Items *out) {
    out->n = 0;
    unsigned at = 0;
    const char *w;
    unsigned wn;
    while (word(v, vn, &at, &w, &wn)) {
        if (same_n(w, wn, "-", 1))
            continue;
        char b[ITEM];
        unsigned k = 0;
        if (ends(w, wn, ",top"))
            wn -= 4;
        else if (ends(w, wn, ",x"))
            wn -= 2;
        for (unsigned i = 0; i < wn && k < ITEM - 1; i++)
            b[k++] = w[i];
        unsigned mn;
        const char *m = msg_of(b, k, &mn);
        unsigned who = (unsigned)(m - b);
        if ((same_n(b, who, "ds.", 3) || same_n(b, who, "do.", 3)) && same_n(m, mn, "qi-other", 8))
            continue;
        if (starts(m, mn, "geticon") || starts(m, mn, "0xc0c3") || starts(m, mn, "dwmnc"))
            continue;
        if (mn >= 4 && m[0] == '0' && m[1] == 'x' && m[2] == '9' && m[3] >= '0' && m[3] <= '4' &&
            (mn == 4 || m[4] == ':'))
            continue;
        if (starts(m, mn, "imenotify:") && !same_n(m, mn, "imenotify:1", 11) && !same_n(m, mn, "imenotify:2", 11))
            continue;
        // Another process's thread (D367).
        if (starts(m, mn, "actapp:") && ends(m, mn, ",thread")) {
            k -= 6;
            b[k++] = '0';
            mn = k - who;
        }
        if (rule == CFMT) {
            for (unsigned i = 0; i + 6 <= k; i++)
                if (b[i] == ':' && b[i + 1] == '0' && b[i + 2] == 'x' && b[i + 3] == 'c' && is_hex(b[i + 4]) &&
                    is_hex(b[i + 5]) && i + 6 < k && is_hex(b[i + 6]))
                    b[i + 4] = b[i + 5] = b[i + 6] = 'f';
        }
        if (rule == FGNC || rule == PREFIX) {
            if (same_n(m, mn, "posed:0x1803", 12))
                continue;
            if (starts(m, mn, "ncact:")) {
                unsigned j = who + 5, d = j + 1;
                while (d < k && b[d] >= '0' && b[d] <= '9')
                    d++;
                unsigned t = j;
                for (unsigned i = d; i < k; i++)
                    b[t++] = b[i];
                k = t;
                mn = k - who;
            }
        }
        if (rule == NOZ && starts(m, mn, "posed:0x")) {
            unsigned long long f = 0;
            for (unsigned i = who + 8; i < k; i++)
                f = f * 16 + (unsigned long long)(b[i] <= '9' ? b[i] - '0' : b[i] - 'a' + 10);
            f &= ~4ull;
            k = who + 8;
            char h[20];
            int hn = 0;
            do {
                h[hn++] = "0123456789abcdef"[f & 15];
                f >>= 4;
            } while (f);
            while (hn)
                b[k++] = h[--hn];
            mn = k - who;
        }
        if (rule == NOACT && activation_msg(m, mn))
            continue;
        if (out->n < MAX_ITEMS) {
            for (unsigned i = 0; i < k; i++)
                out->item[out->n][i] = b[i];
            out->len[out->n] = k;
            out->n++;
        }
    }
}

static int same_items(const Items *a, const Items *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (!same_n(a->item[i], a->len[i], b->item[i], b->len[i]))
            return 0;
    return 1;
}

/// The items without the activation messages and the focus's IME ones.
static void strip(const Items *in, Items *out) {
    out->n = 0;
    for (unsigned i = 0; i < in->n; i++) {
        unsigned mn;
        const char *m = msg_of(in->item[i], in->len[i], &mn);
        if (activation_msg(m, mn) || same_n(m, mn, "imectx:0", 8) || same_n(m, mn, "imectx:1", 8) ||
            same_n(m, mn, "imenotify:1", 11) || same_n(m, mn, "imenotify:2", 11))
            continue;
        for (unsigned j = 0; j < in->len[i]; j++)
            out->item[out->n][j] = in->item[i][j];
        out->len[out->n] = in->len[i];
        out->n++;
    }
}

/// Does `a` show the process losing or regaining the native focus
/// (WM_ACTIVATEAPP with thread 0, D367)?
static int foreign(const Items *a) {
    for (unsigned i = 0; i < a->n; i++)
        if (ends(a->item[i], a->len[i], ".actapp:0,0") || ends(a->item[i], a->len[i], ".actapp:1,0"))
            return 1;
    return 0;
}

/// Window `who`'s items of `a`, in order, are `b`'s.
static int same_window(const Items *a, const Items *b, const char *who, unsigned wn) {
    unsigned i = 0, j = 0;
    for (;;) {
        while (i < a->n && !(a->len[i] > wn && same_n(a->item[i], wn, who, wn) && a->item[i][wn] == '.'))
            i++;
        while (j < b->n && !(b->len[j] > wn && same_n(b->item[j], wn, who, wn) && b->item[j][wn] == '.'))
            j++;
        if (i >= a->n || j >= b->n)
            return i >= a->n && j >= b->n;
        if (!same_n(a->item[i], a->len[i], b->item[j], b->len[j]))
            return 0;
        i++, j++;
    }
}

/// Every window's items in their order, the windows' interleaving free.
static int same_per_window(const Items *a, const Items *b) {
    if (a->n != b->n)
        return 0;
    for (unsigned k = 0; k < b->n; k++) {
        unsigned wn = 0;
        while (wn < b->len[k] && b->item[k][wn] != '.')
            wn++;
        if (!same_window(a, b, b->item[k], wn))
            return 0;
    }
    return 1;
}

/// Does `a` show a window still minimized (WM_NCACTIVATE or WM_ACTIVATE
/// with the minimized flag)? On Wayland a minimized window comes back only
/// when the compositor grants an activation, which a locked or idle
/// session refuses.
static int minimized_item(const Items *a) {
    for (unsigned i = 0; i < a->n; i++)
        if (ends(a->item[i], a->len[i], ".ncact:2097152") || contains(a->item[i], a->len[i], ".act:0,32,"))
            return 1;
    return 0;
}

/// 0 equal, 1 different, 2 noise; after noise in the family, every
/// difference is noise (the state has moved on).
static int compare_trace(const char *g, unsigned gn, const char *w, unsigned wn, int rule) {
    norm(g, gn, rule, &ga);
    norm(w, wn, rule, &wa);
    unsigned n = wa.n;
    // DWM: what follows WM_DWMNCRENDERINGCHANGED in r3's trace.
    for (unsigned i = 0; i + 6 < wn; i++)
        if (same_n(w + i, 7, ".dwmnc:", 7)) {
            unsigned s = i;
            while (s && w[s - 1] != ' ')
                s--;
            norm(w, s, rule, &ws);
            n = ws.n;
            break;
        }
    if (rule == PREFIX) {
        unsigned cut = 0;
        while (cut < wa.n && !ends(wa.item[cut], wa.len[cut], ".posing:0x97"))
            cut++;
        unsigned gcut = 0;
        while (gcut < ga.n && !ends(ga.item[gcut], ga.len[gcut], ".posing:0x97"))
            gcut++;
        if (cut != gcut)
            return 1;
        n = cut;
    }
    if (n == wa.n && ga.n == wa.n && same_items(&ga, &wa, n))
        return 0;
    if (rule == PERWIN && n == wa.n && same_per_window(&ga, &wa))
        return 0;
    if (n < wa.n && ga.n >= n && same_items(&ga, &wa, n))
        return 0;
    if (foreign(&ga) && !foreign(&wa))
        return 2;
    if (minimized_item(&ga) && !minimized_item(&wa))
        return 2;
    strip(&ga, &gs);
    strip(&wa, &ws);
    if (gs.n < ga.n && ga.n != wa.n && gs.n == ws.n && same_items(&gs, &ws, gs.n))
        return 2;
    return family_noise ? 2 : 1;
}

// ------------------------------------------------------------ values

static unsigned long long number(const char *s, unsigned n) {
    unsigned long long v = 0;
    if (n > 2 && s[0] == '0' && s[1] == 'x') {
        for (unsigned i = 2; i < n; i++)
            v = v * 16 + (unsigned long long)(s[i] <= '9' ? s[i] - '0' : s[i] - 'a' + 10);
        return v;
    }
    for (unsigned i = 0; i < n; i++)
        v = v * 10 + (unsigned long long)(s[i] - '0');
    return v;
}

/// The value after its first word: equal.
static int rest_equal(const char *g, unsigned gn, const char *w, unsigned wn) {
    unsigned a = 0, b = 0;
    while (a < gn && g[a] != ' ')
        a++;
    while (b < wn && w[b] != ' ')
        b++;
    return same_n(g + a, gn - a, w + b, wn - b);
}

static unsigned first_len(const char *s, unsigned n) {
    unsigned a = 0;
    while (a < n && s[a] != ' ')
        a++;
    return a;
}

/// 0 equal, 1 different, 2 noise.
static int compare_value(const char *key, unsigned kn, const char *g, unsigned gn, const char *w, unsigned wn,
                         int rule) {
    int ok;
    if (rule == FG) {
        static char x[512], y[512];
        unsigned xn = 0, yn = 0;
        for (unsigned i = 0; i < gn && xn < sizeof x; i++) {
            if (starts(g + i, gn - i, "fg=")) {
                while (i < gn && g[i] != ' ')
                    i++;
                if (i >= gn)
                    break;
            }
            x[xn++] = g[i];
        }
        for (unsigned i = 0; i < wn && yn < sizeof y; i++) {
            if (starts(w + i, wn - i, "fg=")) {
                while (i < wn && w[i] != ' ')
                    i++;
                if (i >= wn)
                    break;
            }
            y[yn++] = w[i];
        }
        ok = same_n(x, xn, y, yn);
    } else if (rule == ATOM) {
        unsigned a = first_len(g, gn), b = first_len(w, wn);
        ok = rest_equal(g, gn, w, wn) &&
             (same_n(g, a, w, b) || (number(g, a) >= 0xC000 && number(w, b) >= 0xC000));
    } else if (rule == HANDLEV) {
        unsigned a = first_len(g, gn), b = first_len(w, wn);
        ok = rest_equal(g, gn, w, wn) && (number(g, a) != 0) == (number(w, b) != 0);
    } else if (rule == EITHER) {
        ok = same_n(g, gn, "0,16,16,32", 10) || same_n(g, gn, "16,0,32,16", 10);
    } else {
        ok = same_n(g, gn, w, wn);
    }
    if (ok)
        return 0;
    // A state after the desktop took the focus: the process has no active
    // window, or its family already showed noise.
    if (family_noise || (starts(key, kn, "state-") && contains(g, gn, "active=0 focus=0") && !contains(w, wn, "active=0")))
        return 2;
    return 1;
}

// ------------------------------------------------------------ the probe

static char got[1 << 21];
static unsigned got_n;

static WCHAR *wcpy(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

/// The directory of this exe (with its backslash) into `d`; its length.
static DWORD exe_dir(WCHAR *d) {
    DWORD n = GetModuleFileNameW(0, d, MAX_PATH);
    while (n && d[n - 1] != '\\')
        n--;
    d[n] = 0;
    return n;
}

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    cmd[0] = '"';
    DWORD n = exe_dir(cmd + 1);
    wcpy(cmd + 1 + n, L"m9_focus_probe.exe\"");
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

/// A value line's failure waits for the next line of its family: the
/// probe prints a call's result before its trace, and when that trace is
/// noise the result is too.
static char pending[1024];
static unsigned pending_n;

static void flush_pending(int as_noise) {
    if (!pending_n)
        return;
    if (as_noise) {
        noise++;
        family_noise = 1;
        unsigned ks;
        unsigned kn = key_at(pending + 11, pending_n - 11, &ks);
        out("NOISE ");
        out_n(pending + 11 + ks, kn);
        out("\n");
    } else {
        failures++;
        family_failures++;
        out_n(pending, pending_n);
    }
    pending_n = 0;
}

static void pend(const char *s, unsigned n) {
    while (n-- && pending_n < sizeof pending - 1)
        pending[pending_n++] = *s++;
}

static void end_family(void) {
    flush_pending(0);
    if (family_name[0]) {
        out("probe ");
        out(family_name);
        out(family_failures ? ": fail\n" : family_noise ? ": noise\n" : ": ok\n");
    }
    family_failures = 0;
    family_noise = 0;
    family_name[0] = 0;
}

/// Compare the probe's lines with the native ones.
static void compare(void) {
    unsigned nn = slen(NATIVE);
    unsigned at = 0, cursor = 0;
    const char *x;
    unsigned xn;
    while (next_line(NATIVE, nn, &at, &x, &xn)) {
        unsigned xs;
        unsigned xk = key_at(x, xn, &xs);
        if (!xk)
            continue;
        if (xk > 6 && same_n(x + xs, 6, "begin-", 6)) {
            end_family();
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            continue;
        }
        int rule = rule_of(x + xs, xk);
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
        int verdict = 1;
        if (g) {
            unsigned gv, wv;
            const char *gval = value_of(g, gl, &gv);
            const char *wval = value_of(x, xn, &wv);
            if (contains(x + xs, xk, "-trace"))
                verdict = compare_trace(gval, gv, wval, wv, rule);
            else
                verdict = compare_value(x + xs, xk, gval, gv, wval, wv, rule);
        }
        int is_trace = contains(x + xs, xk, "-trace");
        flush_pending(verdict == 2 && is_trace);
        if (verdict == 0)
            continue;
        if (verdict == 2) {
            noise++;
            family_noise = 1;
            out("NOISE ");
            out_n(x + xs, xk);
            out("\n");
            continue;
        }
        // "FAIL probe " is 11 bytes: flush_pending reads the key after it.
        pend("FAIL probe ", 11);
        if (g)
            pend(g, gl);
        else
            pend("(missing)", 9);
        pend(" | want ", 8);
        pend(x, xn);
        pend("\n", 1);
        if (is_trace)
            flush_pending(0);
    }
    end_family();
}

// ------------------------------------------------------------ identity

/// The app id minwine derives for this exe (D375): "minwine." and the file
/// stem in lower case, other characters '_'.
static void identity(void) {
    WCHAR path[MAX_PATH];
    DWORD n = GetModuleFileNameW(0, path, MAX_PATH), s = n;
    while (s && path[s - 1] != '\\')
        s--;
    DWORD e = n;
    for (DWORD i = s; i < n; i++)
        if (path[i] == '.')
            e = i;
    char b[300];
    unsigned k = 0;
    for (const char *p = "observe identity derived-app-id=minwine."; *p; p++)
        b[k++] = *p;
    for (DWORD i = s; i < e && k < sizeof b - 2; i++) {
        WCHAR c = path[i];
        if (c >= 'A' && c <= 'Z')
            c = (WCHAR)(c - 'A' + 'a');
        int keep = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == '_';
        b[k++] = keep ? (char)c : '_';
    }
    b[k++] = '\n';
    out_n(b, k);
}

// ------------------------------------------------------------ hands-on modes

static HINSTANCE inst;
static HWND wa_, wb_;
static HMENU popup_;

static void say(const char *what, HWND h, unsigned long long a, unsigned long long b) {
    out(what);
    out(h == wa_ ? " A " : h == wb_ ? " B " : " ? ");
    hex(a);
    out(" ");
    hex(b);
    out("\n");
}

/// The interactive mode's windows: focus, activation, capture, a popup
/// menu on a right click, a cursor per half (left the arrow, right the
/// hand), and a button that asks SetForegroundWindow for the other window
/// after three seconds (the foreground lock: denied when the user moved to
/// another application meanwhile).
static LRESULT CALLBACK hands_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    switch (m) {
    case WM_ACTIVATE:
        say("activate", h, wp, (unsigned long long)lp);
        break;
    case WM_ACTIVATEAPP:
        say("activateapp", h, wp, (unsigned long long)lp);
        break;
    case WM_SETFOCUS:
        say("setfocus", h, wp, 0);
        break;
    case WM_KILLFOCUS:
        say("killfocus", h, wp, 0);
        break;
    case WM_CAPTURECHANGED:
        say("capturechanged", h, (unsigned long long)lp, 0);
        break;
    case WM_LBUTTONDOWN:
        SetCapture(h);
        say("lbuttondown capture", h, (unsigned long long)GetCapture(), 0);
        break;
    case WM_LBUTTONUP:
        ReleaseCapture();
        break;
    case WM_RBUTTONUP: {
        POINT p = {(short)LOWORD(lp), (short)HIWORD(lp)};
        ClientToScreen(h, &p);
        int c = TrackPopupMenu(popup_, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, 0);
        say("popup returned", h, (unsigned long long)c, 0);
        return 0;
    }
    case WM_SETCURSOR:
        if (LOWORD(lp) == HTCLIENT) {
            DWORD pos = GetMessagePos();
            POINT p = {(short)LOWORD(pos), (short)HIWORD(pos)};
            RECT r;
            ScreenToClient(h, &p);
            GetClientRect(h, &r);
            SetCursor(LoadCursorW(0, (LPCWSTR)(ULONG_PTR)(p.x < r.right / 2 ? 32512 : 32649)));
            return TRUE;
        }
        break;
    case WM_COMMAND:
        if (LOWORD(wp) == 1) {
            SetTimer(h, 1, 3000, 0);
            say("foreground other in 3 s", h, 0, 0);
        }
        return 0;
    case WM_TIMER:
        KillTimer(h, 1);
        say("setforeground", h == wa_ ? wb_ : wa_, (unsigned long long)SetForegroundWindow(h == wa_ ? wb_ : wa_), 0);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void interactive(DWORD seconds) {
    WNDCLASSW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.lpfnWndProc = hands_proc;
    wc.hInstance = inst;
    wc.lpszClassName = L"m9_focus_hands";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    popup_ = CreatePopupMenu();
    AppendMenuW(popup_, MF_STRING, 101, L"&First");
    AppendMenuW(popup_, MF_STRING, 102, L"&Second");
    AppendMenuW(popup_, MF_SEPARATOR, 0, 0);
    AppendMenuW(popup_, MF_STRING, 103, L"&Third");
    wa_ = CreateWindowExW(0, L"m9_focus_hands", L"m9_focus A", WS_OVERLAPPEDWINDOW, 80, 80, 420, 300, 0, 0, inst, 0);
    wb_ = CreateWindowExW(0, L"m9_focus_hands", L"m9_focus B", WS_OVERLAPPEDWINDOW, 540, 80, 420, 300, 0, 0, inst, 0);
    for (int i = 0; i < 2; i++) {
        HWND p = i ? wb_ : wa_;
        CreateWindowExW(WS_EX_CLIENTEDGE, L"Edit", L"type here", WS_CHILD | WS_VISIBLE | WS_TABSTOP, 10, 10, 180, 24, p,
                        (HMENU)10, inst, 0);
        CreateWindowExW(0, L"Button", L"Foreground the other in 3 s", WS_CHILD | WS_VISIBLE | WS_TABSTOP, 10, 44, 220,
                        28, p, (HMENU)1, inst, 0);
    }
    ShowWindow(wa_, SW_SHOW);
    ShowWindow(wb_, SW_SHOW);
    out("interactive: click A and B, Tab between their controls, right-click for the popup (then click outside "
        "it), use the button and move to another application, and hover each half for its cursor\n");
    DWORD end = GetTickCount() + seconds * 1000;
    HWND fg = 0;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            if (!IsDialogMessageW(GetAncestor(m.hwnd, GA_ROOT), &m)) {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        HWND now = GetForegroundWindow();
        if (now != fg) {
            fg = now;
            say("foreground", now, 0, 0);
        }
        MsgWaitForMultipleObjects(0, 0, FALSE, 100, QS_ALLINPUT);
    }
    DestroyWindow(wa_);
    DestroyWindow(wb_);
}

/// The guided mode: the steps that need no keyboard or mouse messages
/// (Tasks 27 and 28 deliver those), on a timeline the user follows:
/// - 0 to 10 s: the cursor is a hand over the process's windows, then an
///   I-beam until 20 s (SetCursor, D369);
/// - at 20 s: A's popup menu opens by itself; a click outside it closes
///   it (the compositor's dismissal, D370) and TrackPopupMenu answers 0;
/// - 5 s after it closes: SetForegroundWindow(B), while the user is in
///   another application (D367's foreground lock: refused, attention
///   asked instead);
/// - ends at `seconds`.
static void guided(DWORD seconds) {
    WNDCLASSW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.lpfnWndProc = hands_proc;
    wc.hInstance = inst;
    wc.lpszClassName = L"m9_focus_guided";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    popup_ = CreatePopupMenu();
    AppendMenuW(popup_, MF_STRING, 101, L"&First");
    AppendMenuW(popup_, MF_STRING, 102, L"&Second");
    AppendMenuW(popup_, MF_SEPARATOR, 0, 0);
    AppendMenuW(popup_, MF_STRING, 103, L"&Third");
    wa_ = CreateWindowExW(0, L"m9_focus_guided", L"m9_focus A", WS_OVERLAPPEDWINDOW, 80, 80, 420, 300, 0, 0, inst, 0);
    wb_ = CreateWindowExW(0, L"m9_focus_guided", L"m9_focus B", WS_OVERLAPPEDWINDOW, 540, 80, 420, 300, 0, 0, inst, 0);
    ShowWindow(wb_, SW_SHOW);
    ShowWindow(wa_, SW_SHOW);
    DWORD start = GetTickCount(), end = start + seconds * 1000;
    int step = 0;
    HWND fg = 0;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DWORD t = GetTickCount() - start;
        if (step == 0) {
            SetCursor(LoadCursorW(0, (LPCWSTR)(ULONG_PTR)32649));
            out("guided: cursor hand\n");
            step = 1;
        } else if (step == 1 && t >= 10000) {
            SetCursor(LoadCursorW(0, (LPCWSTR)(ULONG_PTR)32513));
            out("guided: cursor ibeam\n");
            step = 2;
        } else if (step == 2 && t >= 20000) {
            RECT r;
            GetWindowRect(wa_, &r);
            out("guided: popup open\n");
            int c = TrackPopupMenu(popup_, TPM_RETURNCMD, r.left + 60, r.top + 80, 0, wa_, 0);
            say("guided: popup returned", wa_, (unsigned long long)c, 0);
            start = GetTickCount() - 30000;
            step = 3;
        } else if (step == 3 && t >= 35000) {
            BOOL ok = SetForegroundWindow(wb_);
            say("guided: setforeground", wb_, (unsigned long long)ok, (unsigned long long)GetForegroundWindow());
            step = 4;
        }
        HWND now = GetForegroundWindow();
        if (now != fg) {
            fg = now;
            say("foreground", now, 0, 0);
        }
        MsgWaitForMultipleObjects(0, 0, FALSE, 100, QS_ALLINPUT);
    }
    DestroyWindow(wa_);
    DestroyWindow(wb_);
}

/// The clipboard peer step, in a window: Wayland shows the selection to
/// the focused client only, and a client sets it with its last input
/// (D368, D376). At the window's first activation it offers text, which
/// `wl-paste` should print; then text another client copies (`wl-copy`)
/// is read back once the window has the focus again.
static int offered_;

static void offer_text(void) {
    static const WCHAR text[] = L"minwine m9_focus clipboard";
    if (!OpenClipboard(wa_))
        return;
    EmptyClipboard();
    HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, sizeof text);
    WCHAR *p = (WCHAR *)GlobalLock(g);
    for (unsigned i = 0; i < sizeof text / 2; i++)
        p[i] = text[i];
    GlobalUnlock(g);
    SetClipboardData(CF_UNICODETEXT, g);
    CloseClipboard();
    out("clipboard: offered \"minwine m9_focus clipboard\"\n");
}

static LRESULT CALLBACK clip_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_ACTIVATE && LOWORD(wp) != WA_INACTIVE) {
        out("clipboard: window active\n");
        if (!offered_) {
            offered_ = 1;
            offer_text();
        }
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void clipboard(DWORD seconds) {
    WNDCLASSW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.lpfnWndProc = clip_proc;
    wc.hInstance = inst;
    wc.lpszClassName = L"m9_focus_clip";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    wa_ = CreateWindowExW(0, L"m9_focus_clip", L"m9_focus clipboard", WS_OVERLAPPEDWINDOW, 80, 80, 420, 200, 0, 0, inst,
                          0);
    ShowWindow(wa_, SW_SHOW);
    DWORD seq = GetClipboardSequenceNumber(), end = GetTickCount() + seconds * 1000;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        MsgWaitForMultipleObjects(0, 0, FALSE, 250, QS_ALLINPUT);
        DWORD now = GetClipboardSequenceNumber();
        if (now == seq)
            continue;
        seq = now;
        if (!OpenClipboard(wa_))
            continue;
        HANDLE hd = GetClipboardData(CF_UNICODETEXT);
        out("clipboard: now ");
        if (hd) {
            const WCHAR *w = (const WCHAR *)GlobalLock(hd);
            char b[256];
            unsigned k = 0;
            for (unsigned i = 0; w && w[i] && k < sizeof b - 1; i++)
                b[k++] = w[i] < 128 ? (char)w[i] : '?';
            out_n(b, k);
            GlobalUnlock(hd);
        } else {
            out("(no text)");
        }
        out("\n");
        CloseClipboard();
    }
    DestroyWindow(wa_);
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

static DWORD seconds_at(const WCHAR *cl, int at) {
    DWORD s = 0;
    while (cl[at] >= '0' && cl[at] <= '9')
        s = s * 10 + (DWORD)(cl[at++] - '0');
    return s ? s : 60;
}

void entry(void) {
    inst = GetModuleHandleW(0);
    const WCHAR *cl = GetCommandLineW();
    int at = has_word(cl, " interactive ");
    if (at) {
        interactive(seconds_at(cl, at));
        ExitProcess(0);
    }
    at = has_word(cl, " guided ");
    if (at) {
        guided(seconds_at(cl, at));
        ExitProcess(0);
    }
    at = has_word(cl, " clipboard ");
    if (at) {
        clipboard(seconds_at(cl, at));
        ExitProcess(0);
    }
    identity();
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare();
    out("noise ");
    dec(noise);
    out("\n");
    if (noise > NOISE_MAX) {
        failures++;
        out("FAIL noise: the desktop took the focus too often to check activation\n");
    }
    out(failures ? "m9 focus: fail\n" : "m9 focus: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
