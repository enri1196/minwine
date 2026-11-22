// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 27 (D405 to D420): keyboard layouts, translation, key state,
// accelerators, input contexts, DefWindowProc's keyboard and IME messages
// and the ANSI character messages, self-checking. It runs the native
// probe (m9_keyboard_probe.exe, beside it) and compares every line it
// prints with the line of the same name and occurrence native run r4
// printed on Windows Server 2025 (run 45070397530), embedded unedited from
// docs/m9-evidence/task27-keyboard-probe-r4-windows/m9_keyboard_probe-stdout.txt.
//
// Every value, and the trace it ends with, leaves out the runner's and
// Windows' text services' items
// (D420): the system thread timers (thr.0x113), registered thread
// messages (thr.0xc...), IMN_PRIVATE (imenotify:0xf) and WM_IME_REQUEST
// (imereq:); WM_CONTEXTMENU's wParam, a window handle, is compared as a
// handle. Lines follow a stated rule instead of an exact match where
// the value is not minwine's to match:
// - SKIP: the differences the decisions keep: GetThreadLocale (post-M9),
//   German's table (D407), DefWindowProc's last error for WM_SYSCHAR
//   without Alt (D415) and after Alt with a menu bar (D420), the default
//   IME window, ImmSetCompositionStringW's composition and the candidate
//   list's size (D410, D417), best fit (D48) and the double-byte code
//   pages of the ja-JP and zh-CN children (D314, D408);
// - KEYMAP: kl-activate-it and its trace, when the session's layout (the
//   previous layout it returns) is not r4's US (D407, D413);
// - ABSENT: a family the probe reports as "family-absent <family>
//   sendinput" (SendInput is post-M9, D405) is not compared; the only
//   "missing" line allowed is user32's SendInput.
//
// Output: "FAIL probe <line> | want <r4 line>", "probe <family>:
// ok|fail|absent", "keymap <layout>", "m9 keyboard: pass|fail"; the exit code
// is the failures (at most 255).

#include "k32.h"

#define SKIP 1
#define KEYMAP 2

// A key ending in '-' is a prefix; any other is the whole key.
static const struct {
    const char *key;
    int rule;
} RULES[] = {
    {"thread-locale", SKIP},
    {"kl-load-de", SKIP},
    {"kl-list-with-de", SKIP},
    {"kl-list-after-unload-de", SKIP},
    {"kl-list-after-unload-null", SKIP},
    {"dp-syschar-noalt", SKIP},
    {"dp-menu-alt-tap-", SKIP},
    {"imm-default-wnd", SKIP},
    {"imm-default-wnd-", SKIP},
    {"imm-getcontext-imewnd", SKIP},
    {"imm-setcompstr", SKIP},
    {"imm-compstr-trace", SKIP},
    {"imm-open-set-0-trace", SKIP},
    {"imm-candlistcount", SKIP},
    {"cp-none-postw-to-a-0101", SKIP},
    {"cp-utf8-postw-to-a-0101", SKIP},
    {"cp-ja-postw-to-a-0101", SKIP},
    {"cp-zh-postw-to-a-0101", SKIP},
    {"cp-ja-acp", SKIP},
    {"cp-ja-acp-maxchar", SKIP},
    {"cp-zh-acp", SKIP},
    {"cp-zh-acp-maxchar", SKIP},
    {"kl-activate-it", KEYMAP},
    {"kl-activate-it-trace", KEYMAP},
    {0, 0},
};

/// Native run r4's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task27-keyboard-probe-r4-windows/m9_keyboard_probe-stdout.txt"
    , 0};

static int failures, family_failures, family_absent, keymap_other;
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

// ------------------------------------------------------------ traces

/// Trace `v` without the runner's and the text services' items, into `b`.
static unsigned norm(const char *v, unsigned vn, char *b, unsigned cap) {
    unsigned k = 0, at = 0;
    while (at < vn) {
        while (at < vn && v[at] == ' ')
            at++;
        unsigned i = at;
        while (at < vn && v[at] != ' ')
            at++;
        const char *w = v + i;
        unsigned wn = at - i;
        if (!wn || same_n(w, wn, "-", 1))
            continue;
        if (same_n(w, wn, "thr.0x113", 9) || starts(w, wn, "thr.0xc"))
            continue;
        unsigned d = 0;
        while (d < wn && w[d] != '.')
            d++;
        const char *m = w + d + 1;
        unsigned mn = d < wn ? wn - d - 1 : 0;
        if (starts(m, mn, "imenotify:0xf,") || starts(m, mn, "imereq:"))
            continue;
        if (k && k < cap)
            b[k++] = ' ';
        // WM_CONTEXTMENU's wParam is a window handle: compared as one.
        unsigned skip_from = wn, skip_to = wn;
        if (starts(m, mn, "ctxmenu:0x")) {
            skip_from = d + 1 + 8;
            skip_to = skip_from;
            while (skip_to < wn && w[skip_to] != ',')
                skip_to++;
        }
        for (unsigned j = 0; j < wn && k < cap; j++) {
            if (j == skip_from && k < cap)
                b[k++] = 'h';
            if (j < skip_from || j >= skip_to)
                b[k++] = w[j];
        }
    }
    return k;
}

static char ta[1 << 14], tb[1 << 14];

static int same_trace(const char *g, unsigned gn, const char *w, unsigned wn) {
    unsigned a = norm(g, gn, ta, sizeof ta);
    unsigned b = norm(w, wn, tb, sizeof tb);
    return same_n(ta, a, tb, b);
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

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    cmd[0] = '"';
    DWORD n = GetModuleFileNameW(0, cmd + 1, MAX_PATH);
    while (n && cmd[n] != '\\')
        n--;
    wcpy(cmd + 1 + n, L"m9_keyboard_probe.exe\"");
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

/// The `occ`-th line (from 0) of `got` with key `k`, if any.
static const char *find_got(const char *k, unsigned kn, unsigned occ, unsigned *gl) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    while (next_line(got, got_n, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (lk == kn && same_n(l + ls, lk, k, kn)) {
            if (!occ--) {
                *gl = ln;
                return l;
            }
        }
    }
    return 0;
}

/// Did the probe report family `name` as not run (no SendInput)?
static int absent(const char *name) {
    char k[96];
    unsigned n = 0;
    for (const char *p = "family-absent-"; *p; p++)
        k[n++] = *p;
    for (const char *p = name; *p && n < sizeof k; p++)
        k[n++] = *p;
    unsigned gl;
    const char *g = find_got(k, n, 0, &gl);
    if (!g)
        return 0;
    unsigned vn;
    const char *v = value_of(g, gl, &vn);
    return same_n(v, vn, "sendinput", 9);
}

static void fail_line(const char *g, unsigned gl, const char *x, unsigned xn) {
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

static void end_family(void) {
    if (family_name[0]) {
        out("probe ");
        out(family_name);
        out(family_absent ? ": absent\n" : family_failures ? ": fail\n" : ": ok\n");
    }
    family_failures = 0;
    family_absent = 0;
    family_name[0] = 0;
}

/// The occurrences of each key seen so far in r4, for repeated keys.
#define MAX_KEYS 2048
static const char *seen_k[MAX_KEYS];
static unsigned seen_n[MAX_KEYS], seen_c[MAX_KEYS], seen_count;

static unsigned occurrence(const char *k, unsigned kn) {
    for (unsigned i = 0; i < seen_count; i++)
        if (same_n(seen_k[i], seen_n[i], k, kn))
            return seen_c[i]++;
    if (seen_count < MAX_KEYS) {
        seen_k[seen_count] = k;
        seen_n[seen_count] = kn;
        seen_c[seen_count] = 1;
        seen_count++;
    }
    return 0;
}

/// The session's layout differs from r4's US: kl-activate-it returns the
/// layout the compositor's keymap gave the thread (D413).
static void session_keymap(void) {
    unsigned gl, wl;
    const char *g = find_got("kl-activate-it", 14, 0, &gl);
    unsigned wat = 0;
    const char *w = 0, *l;
    unsigned ln;
    while (next_line(NATIVE, slen(NATIVE), &wat, &l, &ln))
        if (starts(l, ln, "observe kl-activate-it ")) {
            w = l;
            wl = ln;
            break;
        }
    if (!g || !w)
        return;
    unsigned gv, wv;
    const char *ga = value_of(g, gl, &gv);
    const char *wa = value_of(w, wl, &wv);
    unsigned a = 0, b = 0;
    while (a < gv && ga[a] != ' ')
        a++;
    while (b < wv && wa[b] != ' ')
        b++;
    // Named, not printed as a value (m9-check: no absolute values).
    out("keymap ");
    out(same_n(ga, a, "0x4090409", 9)            ? "us"
        : same_n(ga, a, "0xfffffffff0010409", 18) ? "us-international"
        : same_n(ga, a, "0x4100410", 9)          ? "italian"
                                                 : "other");
    out("\n");
    keymap_other = !same_n(ga, a, wa, b);
}

/// Compare the probe's lines with the native ones.
static void compare(void) {
    unsigned nn = slen(NATIVE);
    unsigned at = 0;
    const char *x;
    unsigned xn;
    while (next_line(NATIVE, nn, &at, &x, &xn)) {
        unsigned xs;
        unsigned xk = key_at(x, xn, &xs);
        if (!xk)
            continue;
        unsigned occ = occurrence(x + xs, xk);
        if (xk > 6 && same_n(x + xs, 6, "begin-", 6)) {
            end_family();
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            family_absent = absent(family_name);
            continue;
        }
        if (family_absent)
            continue;
        int rule = rule_of(x + xs, xk);
        if (rule == SKIP || (rule == KEYMAP && keymap_other))
            continue;
        unsigned gl = 0;
        const char *g = find_got(x + xs, xk, occ, &gl);
        if (!g) {
            fail_line(0, 0, x, xn);
            continue;
        }
        unsigned gv, wv;
        const char *gval = value_of(g, gl, &gv);
        const char *wval = value_of(x, xn, &wv);
        // Values end with their trace too (dp-*, ta-*): every value is
        // compared as one.
        if (!same_trace(gval, gv, wval, wv))
            fail_line(g, gl, x, xn);
    }
    end_family();
}

/// Lines the probe printed that r4 has not: only SendInput's absence.
static void extra(void) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    while (next_line(got, got_n, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (!lk)
            continue;
        if (same_n(l + ls, lk, "missing", 7)) {
            unsigned vn;
            const char *v = value_of(l, ln, &vn);
            if (same_n(v, vn, "user32 SendInput", 16))
                continue;
        } else if (starts(l + ls, lk, "family-absent-")) {
            continue;
        } else {
            // Present in r4 under the same key: compared above.
            unsigned wat = 0;
            const char *w;
            unsigned wn;
            int found = 0;
            while (!found && next_line(NATIVE, slen(NATIVE), &wat, &w, &wn)) {
                unsigned ws;
                unsigned wk = key_at(w, wn, &ws);
                found = wk == lk && same_n(w + ws, wk, l + ls, lk);
            }
            if (found)
                continue;
        }
        failures++;
        out("FAIL probe extra ");
        out_n(l, ln);
        out("\n");
    }
}

void entry(void) {
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    session_keymap();
    compare();
    extra();
    out(failures ? "m9 keyboard: fail\n" : "m9 keyboard: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
