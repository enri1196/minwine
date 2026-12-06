// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 28 (D428 to D432, D446 to D449): mouse messages, raw input and the
// cursor functions, self-checking. It runs the native probe
// (m9_mouse_probe.exe, beside it) and compares every line it prints with
// the line of the same name and occurrence native run r5 printed on
// Windows Server 2025 (run 45802158677; r4's families and the built-in
// controls and DoDragDrop by mouse), embedded unedited from
// docs/m9-evidence/task28-mouse-probe-r5-windows/m9_mouse_probe-stdout.txt.
//
// Every value, and the trace it ends with, leaves out the runner's items
// (D447): the system thread timers (thr.0x113, r1). Lines follow a stated
// rule instead of an exact match where the value is not minwine's to
// match:
// - SKIP: the differences the decisions keep: the horizontal wheel
//   (sm-mousehwheelpresent, ridi-mouse-hwheel-mouse: 1 while SDL has a
//   mouse, D429), the current cursor at the start (NULL, D380);
// - NAMES: the device names are minwine's own (D431): their sizes are
//   checked as relations (A twice W, the result W, the length W - 1, a
//   short buffer's size W), not as the native numbers;
// - SESSION: the value describes the session's display (D340): the
//   monitor count and the virtual screen an inverted clip leaves, checked
//   against this process's GetSystemMetrics;
// - WARP: where the probe's SetCursorPos answered FALSE with 5 (minwine
//   warps only inside the surface the pointer is over: D428 item 4,
//   D432), the lines that read a cursor SetCursorPos moved, or that need
//   the pointer where the probe put it (TrackMouseEvent's leaves and
//   hovers), are not compared;
// - CLIP: where the probe's first ClipCursor, made before it has a
//   window, answered FALSE with 5 (D432's foreground rule), the lines that
//   follow from that clip are not compared;
// - MOVES: the traces of injected input (t-*, mm-*, pmm-*) leave out the
//   system's mouse moves, WM_MOUSEMOVE with its WM_NCHITTEST and its
//   WM_SETCURSOR (setcur:...,0x200): Windows adds them around clicks and
//   window changes at times that vary between runs (the fixture's native
//   run r1 against the probe's r4, D448);
// - COUNTS: the counts that follow timing (D449): auto-repeat's
//   SB_LINEDOWN (sb-lines-*), the position a held arrow reaches
//   (sb-*-arrow-hold, D450) and DoDragDrop's calls (dd-counts-*, each
//   name=count) must be within half and twice r5's (0 stays 0); other
//   values on those lines are compared exactly;
// - ABSENT: a family the probe reports as "family-absent <family>
//   sendinput" (SendInput is post-M9, D428) is not compared; the only
//   "missing" line allowed is user32's SendInput.
//
// Output: "FAIL probe <line> | want <r5 line>", "probe <family>:
// ok|fail|absent", "m9 mouse raw: pass|fail"; the exit code is the failures
// (at most 255).
//
// `m9_mouse_raw.exe --no-display` (case m9_mouse_raw_nodisplay) is the
// SDL-free raw-input exit fixture: the device queries, registration and
// the data and buffer reads that need no window and no input, checked
// against D431 and runs r1 to r4.
//
// `m9_mouse_raw.exe hands <seconds>` is the physical desktop's hands-on
// mode (D428 item 8; see `hands`): real pointer input, logged, not checked.
//
// `m9_mouse_raw.exe controls` (case m9_mouse_controls, D449) replays the
// mouse messages r5's control families depend on and checks r5's results
// (see `controls`).

#include "k32.h"

#define SKIP 1
#define WARP 2
#define CLIP 3
#define SESSION 4
#define NAMES 5
#define COUNTS 6

// A key ending in '-' is a prefix; any other is the whole key.
static const struct {
    const char *key;
    int rule;
} RULES[] = {
    {"sm-mousehwheelpresent", SKIP},
    {"ridi-mouse-hwheel-mouse", SKIP},
    {"getcursor-start", SKIP},
    {"ridi-name-chars-w-", NAMES},
    {"ridi-name-chars-a-", NAMES},
    {"ridi-name-w-result-", NAMES},
    {"ridi-name-w-len-", NAMES},
    {"ridi-name-small-size-", NAMES},
    {"sm-cmonitors", SESSION},
    {"getclip-after-fg-inverted", SESSION},
    {"setcursorpos-100", WARP},
    {"cursor-after-100", WARP},
    {"setcursorpos-outside", WARP},
    {"cursor-after-outside", WARP},
    {"setphysicalcursorpos-120", WARP},
    {"cursor-after-physical-120", WARP},
    {"cursor-clipped-low", WARP},
    {"cursor-clipped-high", WARP},
    {"cursor-after-empty", WARP},
    {"t-tmeleave-outside", WARP},
    {"tme-query-leave", WARP},
    {"t-tmeleave-a-to-b", WARP},
    {"tme-query-after-leave", WARP},
    {"t-tmeleave-a-to-child", WARP},
    {"t-tmehover-default", WARP},
    {"tme-query-after-cancel", WARP},
    {"t-tmeafter-cancel", WARP},
    {"t-tmehover-0", WARP},
    {"t-cctmeleave-outside", WARP},
    {"cctme-query-leave", WARP},
    {"t-cctmeleave-a-to-b", WARP},
    {"cctme-query-after-leave", WARP},
    {"t-cctmeleave-a-to-child", WARP},
    {"t-cctmehover-default", WARP},
    {"cctme-query-after-cancel", WARP},
    {"t-cctmeafter-cancel", WARP},
    {"t-cctmehover-0", WARP},
    {"clip-a", CLIP},
    {"getclip-after-a", CLIP},
    {"clip-empty", CLIP},
    {"getclip-after-empty", CLIP},
    {"getclip-after-inverted", CLIP},
    {"getclip-after-beyond-is-virtual-screen", CLIP},
    {"sb-lines-", COUNTS},
    {"dd-counts-", COUNTS},
    {"sb-ctl-arrow-hold", COUNTS},
    {"sb-win-arrow-hold", COUNTS},
    {0, 0},
};

/// Native run r5's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task28-mouse-probe-r5-windows/m9_mouse_probe-stdout.txt"
    , 0};

static int failures, family_failures, family_absent, no_warp, no_clip;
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

/// A signed decimal at `s` (the first `n` characters).
static long long number(const char *s, unsigned n) {
    long long v = 0;
    unsigned i = 0;
    int neg = n && s[0] == '-';
    if (neg)
        i = 1;
    for (; i < n && s[i] >= '0' && s[i] <= '9'; i++)
        v = v * 10 + (s[i] - '0');
    return neg ? -v : v;
}

static unsigned put_dec(char *b, long long v) {
    char t[24];
    unsigned n = 0, k = 0;
    unsigned long long u = v < 0 ? (unsigned long long)-v : (unsigned long long)v;
    do {
        t[n++] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    if (v < 0)
        b[k++] = '-';
    while (n)
        b[k++] = t[--n];
    return k;
}

// ------------------------------------------------------------ traces

/// Is trace item `w` one of the system's mouse moves (D448): a window's
/// WM_MOUSEMOVE (`X.move:`), its WM_NCHITTEST (`X.nchit:`) or a
/// WM_SETCURSOR for a move (`X.setcur:...,0x200`)?
static int system_move(const char *w, unsigned wn) {
    unsigned d = 0;
    while (d < wn && w[d] != '.')
        d++;
    if (d++ >= wn)
        return 0;
    const char *m = w + d;
    unsigned mn = wn - d;
    if ((mn >= 5 && same_n(m, 5, "move:", 5)) || (mn >= 6 && same_n(m, 6, "nchit:", 6)))
        return 1;
    return mn >= 7 && same_n(m, 7, "setcur:", 7) && wn >= 6 && same_n(w + wn - 6, 6, ",0x200", 6);
}

/// Trace `v` without the runner's items (thr.0x113) and, with `moves`, the
/// system's mouse moves (D448), into `b`.
static unsigned norm(const char *v, unsigned vn, char *b, unsigned cap, int moves) {
    unsigned k = 0, at = 0;
    while (at < vn) {
        while (at < vn && v[at] == ' ')
            at++;
        unsigned i = at;
        while (at < vn && v[at] != ' ')
            at++;
        const char *w = v + i;
        unsigned wn = at - i;
        if (!wn || same_n(w, wn, "-", 1) || same_n(w, wn, "thr.0x113", 9))
            continue;
        if (moves && system_move(w, wn))
            continue;
        if (k && k < cap)
            b[k++] = ' ';
        for (unsigned j = 0; j < wn && k < cap; j++)
            b[k++] = w[j];
    }
    return k;
}

static char ta[1 << 14], tb[1 << 14];

/// COUNTS (D449, D450): the same words, each count (alone or after
/// `name=`) within half and twice the native one; a value that is not a
/// count (`foc=P`) compared exactly.
static int same_counts(const char *g, unsigned gn, const char *w, unsigned wn) {
    unsigned gi = 0, wi = 0;
    for (;;) {
        while (gi < gn && g[gi] == ' ')
            gi++;
        while (wi < wn && w[wi] == ' ')
            wi++;
        if (gi >= gn || wi >= wn)
            return gi >= gn && wi >= wn;
        unsigned ge = gi, we = wi;
        while (ge < gn && g[ge] != ' ')
            ge++;
        while (we < wn && w[we] != ' ')
            we++;
        unsigned gk = gi, wk = wi;
        while (gk < ge && g[gk] != '=')
            gk++;
        while (wk < we && w[wk] != '=')
            wk++;
        unsigned gs = gk < ge ? gk + 1 : gi, ws = wk < we ? wk + 1 : wi;
        if (!same_n(g + gi, gs - gi, w + wi, ws - wi))
            return 0;
        int digits = ge > gs && we > ws;
        for (unsigned i = gs; i < ge; i++)
            digits &= g[i] >= '0' && g[i] <= '9';
        for (unsigned i = ws; i < we; i++)
            digits &= w[i] >= '0' && w[i] <= '9';
        if (!digits) {
            if (!same_n(g + gs, ge - gs, w + ws, we - ws))
                return 0;
            gi = ge;
            wi = we;
            continue;
        }
        long long a = number(g + gs, ge - gs), b = number(w + ws, we - ws);
        if (ge == gs || 2 * a < b || a > 2 * b)
            return 0;
        gi = ge;
        wi = we;
    }
}

static int same_trace(const char *g, unsigned gn, const char *w, unsigned wn, int moves) {
    unsigned a = norm(g, gn, ta, sizeof ta, moves);
    unsigned b = norm(w, wn, tb, sizeof tb, moves);
    return same_n(ta, a, tb, b);
}

// ------------------------------------------------------------ the probe

static char got[1 << 20];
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
    wcpy(cmd + 1 + n, L"m9_mouse_probe.exe\"");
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

/// The probe's value for key `k` (first occurrence), or 0.
static const char *got_value(const char *k, unsigned *vn) {
    unsigned gl;
    const char *g = find_got(k, slen(k), 0, &gl);
    return g ? value_of(g, gl, vn) : 0;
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

/// The occurrences of each key seen so far in r5, for repeated keys.
#define MAX_KEYS 1024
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

/// WARP and CLIP: did the probe's SetCursorPos and its first ClipCursor
/// (before it had a window) answer FALSE with ERROR_ACCESS_DENIED?
static void session_rules(void) {
    unsigned vn;
    const char *v = got_value("setcursorpos-100", &vn);
    no_warp = v && same_n(v, vn, "0 5", 3);
    v = got_value("clip-a", &vn);
    no_clip = v && same_n(v, vn, "0 5", 3);
    // Named, not printed as values (m9-check: no absolute values).
    out(no_warp ? "warp outside-surface\n" : "warp moved\n");
    out(no_clip ? "clip refused-without-window\n" : "clip set\n");
}

/// SESSION: the value this session gives line `k`, into `b`.
static unsigned session_value(const char *k, unsigned kn, char *b) {
    if (same_n(k, kn, "sm-cmonitors", 12))
        return put_dec(b, GetSystemMetrics(SM_CMONITORS));
    // An inverted clip in the foreground ends the clip: the virtual screen
    // (D432), relative to its origin.
    unsigned n = 0;
    b[n++] = '0';
    b[n++] = ',';
    b[n++] = '0';
    b[n++] = ',';
    n += put_dec(b + n, GetSystemMetrics(SM_CXVIRTUALSCREEN));
    b[n++] = ',';
    n += put_dec(b + n, GetSystemMetrics(SM_CYVIRTUALSCREEN));
    return n;
}

/// NAMES: a device's name sizes as relations (D431), for `what` (mouse or
/// keyboard), once per device.
static void name_shape(const char *what) {
    static const char *const keys[] = {"ridi-name-chars-w-", "ridi-name-chars-a-", "ridi-name-w-result-",
                                       "ridi-name-w-len-", "ridi-name-small-size-"};
    long long v[5];
    for (unsigned i = 0; i < 5; i++) {
        char k[64];
        unsigned n = 0;
        for (const char *p = keys[i]; *p; p++)
            k[n++] = *p;
        for (const char *p = what; *p; p++)
            k[n++] = *p;
        k[n] = 0;
        unsigned vn;
        const char *x = got_value(k, &vn);
        if (!x) {
            failures++;
            family_failures++;
            out("FAIL probe (missing) | want observe ");
            out(k);
            out(" <size>\n");
            return;
        }
        v[i] = number(x, vn);
    }
    long long w = v[0];
    if (w > 4 && v[1] == 2 * w && v[2] == w && v[3] == w - 1 && v[4] == w)
        return;
    failures++;
    family_failures++;
    out("FAIL probe ridi-name sizes of the ");
    out(what);
    out(" | want W > 4, A = 2W, result = W, length = W - 1, short size = W (D431)\n");
}

/// Compare the probe's lines with the native ones.
static void compare(void) {
    unsigned nn = slen(NATIVE);
    unsigned at = 0;
    const char *x;
    unsigned xn;
    int names_done = 0;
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
        // The probe's last line belongs to no family.
        if (same_n(x + xs, xk, "done", 4))
            end_family();
        if (family_absent)
            continue;
        int rule = rule_of(x + xs, xk);
        if (rule == SKIP || (rule == WARP && no_warp) || (rule == CLIP && no_clip))
            continue;
        if (rule == NAMES) {
            if (!names_done) {
                names_done = 1;
                name_shape("mouse");
                name_shape("keyboard");
            }
            continue;
        }
        unsigned gl = 0;
        const char *g = find_got(x + xs, xk, occ, &gl);
        if (!g) {
            fail_line(0, 0, x, xn);
            continue;
        }
        unsigned gv, wv;
        const char *gval = value_of(g, gl, &gv);
        const char *wval = value_of(x, xn, &wv);
        if (rule == SESSION) {
            char b[64];
            unsigned bn = session_value(x + xs, xk, b);
            if (!same_n(gval, gv, b, bn)) {
                failures++;
                family_failures++;
                out("FAIL probe ");
                out_n(g, gl);
                out(" | want observe ");
                out_n(x + xs, xk);
                out(" ");
                out_n(b, bn);
                out(" (this session)\n");
            }
            continue;
        }
        if (rule == COUNTS) {
            if (!same_counts(gval, gv, wval, wv))
                fail_line(g, gl, x, xn);
            continue;
        }
        // Traces (t-*) and values alike are compared as traces; the traces
        // of injected input (t-*, mm-*, pmm-*) without the system's mouse
        // moves (MOVES, D448).
        const char *key = x + xs;
        int moves = (xk > 2 && same_n(key, 2, "t-", 2)) || (xk > 3 && same_n(key, 3, "mm-", 3)) ||
                    (xk > 4 && same_n(key, 4, "pmm-", 4));
        if (!same_trace(gval, gv, wval, wv, moves))
            fail_line(g, gl, x, xn);
    }
    end_family();
}

/// Lines the probe printed that r5 has not: only SendInput's absence.
static void extra(void) {
    unsigned at = 0;
    const char *l;
    unsigned ln;
    while (next_line(got, got_n, &at, &l, &ln)) {
        unsigned ls;
        unsigned lk = key_at(l, ln, &ls);
        if (!lk)
            continue;
        if (same_n(l + ls, lk, "missing-user32", 14)) {
            unsigned vn;
            const char *v = value_of(l, ln, &vn);
            if (same_n(v, vn, "SendInput", 9))
                continue;
        } else if (starts(l + ls, lk, "family-absent-")) {
            continue;
        } else {
            // Present in r5 under the same key: compared above.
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

// ------------------------------------------------------------ --no-display

// The SDL-free raw-input exit fixture (case m9_mouse_raw_nodisplay): what
// raw input answers without a window and without input, against D431 and
// runs r1 to r4 (`ridl-*`, `ridi-*`, `reg-*`, `rid-*`, `rib-*`, and
// `life-*` for the order of GetRawInputData's checks). Device names are
// checked for their shape only (D431: minwine's own).

static int nd_failures, nd_group_failures;

static void nd_fail(const char *what, long long g, long long g2, long long w, long long w2, int two) {
    nd_failures++;
    nd_group_failures++;
    out("FAIL nodisplay ");
    out(what);
    out(" ");
    dec(g);
    if (two) {
        out(" ");
        dec(g2);
    }
    out(" | want ");
    dec(w);
    if (two) {
        out(" ");
        dec(w2);
    }
    out("\n");
}

/// A value.
static void nd_is(const char *what, long long g, long long w) {
    if (g != w)
        nd_fail(what, g, 0, w, 0, 0);
}

/// A result and the last error.
static void nd_re(const char *what, long long r, DWORD e, long long wr, DWORD we) {
    if (r != wr || e != we)
        nd_fail(what, r, e, wr, we, 1);
}

static void nd_end(const char *group) {
    out("nodisplay ");
    out(group);
    out(nd_group_failures ? ": fail\n" : ": ok\n");
    nd_group_failures = 0;
}

#define RE_(what, expr, wr, we)                                                                                        \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(int)(expr);                                                                         \
        nd_re(what, r_, GetLastError(), wr, we);                                                                       \
    } while (0)

static WCHAR nd_wbuf[512];

/// One device's queries (r1 to r4 `ridi-*-mouse`, `-keyboard`).
static void nd_device(HANDLE dev, DWORD type) {
    UINT n = 0;
    RE_("ridi-name-size-w", GetRawInputDeviceInfoW(dev, RIDI_DEVICENAME, 0, &n), 0, 0);
    UINT w = n;
    if (w <= 4 || w >= 512)
        nd_fail("ridi-name-chars-w (in 5..511)", w, 0, 5, 0, 0);
    UINT na = 0;
    GetRawInputDeviceInfoA(dev, RIDI_DEVICENAME, 0, &na);
    nd_is("ridi-name-chars-a (twice W, D431)", na, 2 * (long long)w);
    if (w > 4 && w < 512) {
        UINT k = 512;
        RE_("ridi-name-w-result", GetRawInputDeviceInfoW(dev, RIDI_DEVICENAME, nd_wbuf, &k), w, 0);
        int prefix = nd_wbuf[0] == '\\' && nd_wbuf[1] == '\\' && nd_wbuf[2] == '?' && nd_wbuf[3] == '\\';
        nd_is("ridi-name-w-prefix (\\\\?\\)", prefix, 1);
        UINT len = 0;
        while (len < 512 && nd_wbuf[len])
            len++;
        nd_is("ridi-name-w-len (W - 1)", len, (long long)w - 1);
    }
    UINT small = 2;
    RE_("ridi-name-small", GetRawInputDeviceInfoW(dev, RIDI_DEVICENAME, nd_wbuf, &small), -1, 122);
    nd_is("ridi-name-small-size (W)", small, w);
    RID_DEVICE_INFO info;
    for (unsigned i = 0; i < sizeof info; i++)
        ((char *)&info)[i] = 0;
    info.cbSize = sizeof info;
    UINT sz = sizeof info;
    RE_("ridi-info", GetRawInputDeviceInfoW(dev, RIDI_DEVICEINFO, &info, &sz), 32, 0);
    nd_is("ridi-info-size", sz, 32);
    nd_is("ridi-info-type (the list's)", info.dwType, type);
    if (info.dwType == RIM_TYPEMOUSE) {
        // The horizontal wheel is D429's (1 while SDL has a mouse): not
        // checked.
        nd_is("ridi-mouse-id", info.mouse.dwId, 256);
        nd_is("ridi-mouse-buttons", info.mouse.dwNumberOfButtons, 5);
        nd_is("ridi-mouse-rate", info.mouse.dwSampleRate, 0);
    } else if (info.dwType == RIM_TYPEKEYBOARD) {
        nd_is("ridi-kbd-type", info.keyboard.dwType, 81);
        nd_is("ridi-kbd-subtype", info.keyboard.dwSubType, 0);
        nd_is("ridi-kbd-mode", info.keyboard.dwKeyboardMode, 1);
        nd_is("ridi-kbd-fkeys", info.keyboard.dwNumberOfFunctionKeys, 12);
        nd_is("ridi-kbd-indicators", info.keyboard.dwNumberOfIndicators, 3);
        nd_is("ridi-kbd-keys", info.keyboard.dwNumberOfKeysTotal, 101);
    }
    RID_DEVICE_INFO bad;
    for (unsigned i = 0; i < sizeof bad; i++)
        ((char *)&bad)[i] = 0;
    sz = sizeof bad;
    RE_("ridi-info-cbsize0", GetRawInputDeviceInfoW(dev, RIDI_DEVICEINFO, &bad, &sz), 32, 0);
    sz = 4;
    RE_("ridi-info-small", GetRawInputDeviceInfoW(dev, RIDI_DEVICEINFO, &info, &sz), -1, 122);
    nd_is("ridi-info-small-size", sz, 32);
    sz = 0;
    RE_("ridi-preparsed-size", GetRawInputDeviceInfoW(dev, RIDI_PREPARSEDDATA, 0, &sz), 0, 0);
    nd_is("ridi-preparsed-bytes", sz, 0);
    sz = 0;
    RE_("ridi-bad-command", GetRawInputDeviceInfoW(dev, 0x12345, 0, &sz), -1, 87);
}

static void nd_devices(void) {
    RAWINPUTDEVICELIST l[32];
    UINT n = 0;
    RE_("ridl-count-query", GetRawInputDeviceList(0, &n, sizeof l[0]), 0, 0);
    UINT total = n;
    RE_("ridl-bad-size", GetRawInputDeviceList(0, &n, sizeof l[0] - 1), -1, 87);
    RE_("ridl-null-count", GetRawInputDeviceList(l, 0, sizeof l[0]), -1, 998);
    UINT k = 0;
    if (total) {
        RE_("ridl-small", GetRawInputDeviceList(l, &k, sizeof l[0]), -1, 122);
        nd_is("ridl-small-count", k, total);
    }
    k = 32;
    SetLastError(0);
    UINT r = GetRawInputDeviceList(l, &k, sizeof l[0]);
    nd_re("ridl-list", (int)r, GetLastError(), total, 0);
    nd_is("ridl-list-count-unchanged", k, 32);
    int mice = 0, kbds = 0, hids = 0;
    for (UINT i = 0; i < r && i < 32; i++) {
        mice += l[i].dwType == RIM_TYPEMOUSE;
        kbds += l[i].dwType == RIM_TYPEKEYBOARD;
        hids += l[i].dwType == RIM_TYPEHID;
        nd_is("ridl-handle-nonzero", l[i].hDevice != 0, 1);
        for (UINT j = 0; j < i; j++)
            nd_is("ridl-handles-distinct", l[i].hDevice != l[j].hDevice, 1);
    }
    // One mouse and one keyboard per seat at most, no HID device (D431).
    nd_is("ridl-mice (at most 1)", mice > 1, 0);
    nd_is("ridl-keyboards (at most 1)", kbds > 1, 0);
    nd_is("ridl-hid", hids, 0);
    for (UINT i = 0; i < r && i < 32; i++)
        nd_device(l[i].hDevice, l[i].dwType);
    UINT sz = 0;
    RE_("ridi-bad-handle", GetRawInputDeviceInfoW((HANDLE)(ULONG_PTR)0x1234, RIDI_DEVICENAME, 0, &sz), -1, 6);
    RE_("ridi-null-handle", GetRawInputDeviceInfoW(0, RIDI_DEVICENAME, 0, &sz), -1, 6);
    RE_("ridi-unknown-device", GetRawInputDeviceInfoW((HANDLE)(ULONG_PTR)0x20003, RIDI_DEVICEINFO, 0, &sz), -1, 6);
}

static BOOL nd_reg(USHORT page, USHORT usage, DWORD flags, HWND h, UINT size) {
    RAWINPUTDEVICE d = {page, usage, flags, h};
    return RegisterRawInputDevices(&d, 1, size);
}

/// GetRegisteredRawInputDevices as "page/usage/0xflags/target" entries
/// (target 0 or "w"), compared with `want`.
static void nd_list(const char *what, const char *want) {
    RAWINPUTDEVICE d[16];
    UINT n = 16;
    SetLastError(0);
    UINT r = GetRegisteredRawInputDevices(d, &n, sizeof d[0]);
    DWORD e = GetLastError();
    char b[512];
    unsigned k = 0;
    k += put_dec(b + k, (int)r);
    b[k++] = ' ';
    k += put_dec(b + k, e);
    for (UINT i = 0; i < r && i < 16 && k < 400; i++) {
        b[k++] = ' ';
        k += put_dec(b + k, d[i].usUsagePage);
        b[k++] = '/';
        k += put_dec(b + k, d[i].usUsage);
        b[k++] = '/';
        b[k++] = '0';
        b[k++] = 'x';
        int started = 0;
        for (int s = 7; s >= 0; s--) {
            unsigned x = (d[i].dwFlags >> (4 * s)) & 15;
            if (x || started || s == 0) {
                b[k++] = "0123456789abcdef"[x];
                started = 1;
            }
        }
        b[k++] = '/';
        b[k++] = d[i].hwndTarget ? 'w' : '0';
    }
    if (!same_n(b, k, want, slen(want))) {
        nd_failures++;
        nd_group_failures++;
        out("FAIL nodisplay ");
        out(what);
        out(" ");
        out_n(b, k);
        out(" | want ");
        out(want);
        out("\n");
    }
}

static void nd_registration(void) {
    const UINT s = sizeof(RAWINPUTDEVICE);
    nd_list("reg-list-start", "0 0");
    {
        UINT cnt = 7;
        RE_("regd-query-start", GetRegisteredRawInputDevices(0, &cnt, s), 0, 0);
        nd_is("regd-query-start-count", cnt, 0);
    }
    // The errors that need no window (D431, r1 to r4 `reg-*`).
    RE_("reg-bad-size", nd_reg(1, 2, 0, 0, s - 1), 0, 87);
    RE_("reg-bad-size-big", nd_reg(1, 2, 0, 0, s + 8), 0, 87);
    RE_("reg-null", RegisterRawInputDevices(0, 1, s), 0, 87);
    {
        RAWINPUTDEVICE d = {1, 2, 0, 0};
        RE_("reg-count0", RegisterRawInputDevices(&d, 0, s), 0, 87);
    }
    RE_("reg-inputsink-no-hwnd", nd_reg(1, 2, RIDEV_INPUTSINK, 0, s), 0, 87);
    RE_("reg-capturemouse-alone", nd_reg(1, 2, RIDEV_CAPTUREMOUSE, 0, s), 0, 1004);
    RE_("reg-capturemouse-nolegacy-no-hwnd", nd_reg(1, 2, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, 0, s), 0, 1004);
    RE_("reg-nohotkeys-mouse", nd_reg(1, 2, RIDEV_NOHOTKEYS, 0, s), 0, 1004);
    RE_("reg-appkeys-mouse", nd_reg(1, 2, RIDEV_APPKEYS, 0, s), 0, 1004);
    RE_("reg-appkeys-keyboard-alone", nd_reg(1, 6, RIDEV_APPKEYS, 0, s), 0, 1004);
    RE_("reg-unknown-flag", nd_reg(1, 2, 0x2, 0, s), 0, 1004);
    RE_("reg-unknown-flag-high", nd_reg(1, 2, 0x80000000, 0, s), 0, 1004);
    RE_("reg-page0", nd_reg(0, 2, 0, 0, s), 0, 87);
    RE_("reg-usage0", nd_reg(1, 0, 0, 0, s), 0, 87);
    RE_("reg-pageonly-usage", nd_reg(1, 2, RIDEV_PAGEONLY, 0, s), 0, 87);
    RE_("reg-bad-hwnd", nd_reg(1, 2, 0, (HWND)(ULONG_PTR)0x1234, s), 0, 87);
    nd_list("reg-list-after-errors", "0 0");
    // Accepted without a window; the listing is by usage page, then usage
    // (r4 `reg-list-many`, registered in another order).
    RE_("reg-nolegacy", nd_reg(1, 2, RIDEV_NOLEGACY, 0, s), 1, 0);
    RE_("reg-appkeys-keyboard-nolegacy", nd_reg(1, 6, RIDEV_APPKEYS | RIDEV_NOLEGACY, 0, s), 1, 0);
    RE_("reg-vendor-page", nd_reg(0xFF00, 1, 0, 0, s), 1, 0);
    RE_("reg-pageonly", nd_reg(1, 0, RIDEV_PAGEONLY, 0, s), 1, 0);
    RE_("reg-exclude", nd_reg(1, 4, RIDEV_EXCLUDE, 0, s), 1, 0);
    RE_("reg-gamepad", nd_reg(1, 5, 0, 0, s), 1, 0);
    nd_list("reg-list-many", "6 0 1/0/0x20/0 1/2/0x30/0 1/4/0x10/0 1/5/0x0/0 1/6/0x430/0 65280/1/0x0/0");
    // One entry per pair: a new registration replaces it.
    RE_("reg-keyboard", nd_reg(1, 6, 0, 0, s), 1, 0);
    RE_("reg-mouse", nd_reg(1, 2, 0, 0, s), 1, 0);
    nd_list("reg-list-replaced", "6 0 1/0/0x20/0 1/2/0x0/0 1/4/0x10/0 1/5/0x0/0 1/6/0x0/0 65280/1/0x0/0");
    // All or nothing: a bad entry fails the call and keeps the good one out
    // (r4 `reg-two-one-bad`).
    {
        RAWINPUTDEVICE d[2] = {{1, 7, 0, 0}, {0, 2, 0, 0}};
        RE_("reg-two-one-bad", RegisterRawInputDevices(d, 2, s), 0, 87);
        nd_list("reg-list-two-one-bad", "6 0 1/0/0x20/0 1/2/0x0/0 1/4/0x10/0 1/5/0x0/0 1/6/0x0/0 65280/1/0x0/0");
    }
    // Removal; a pair never registered is TRUE.
    RE_("reg-remove-mouse", nd_reg(1, 2, RIDEV_REMOVE, 0, s), 1, 0);
    RE_("reg-remove-mouse-again", nd_reg(1, 2, RIDEV_REMOVE, 0, s), 1, 0);
    RE_("reg-remove-keyboard", nd_reg(1, 6, RIDEV_REMOVE, 0, s), 1, 0);
    RE_("reg-remove-never", nd_reg(1, 7, RIDEV_REMOVE, 0, s), 1, 0);
    nd_list("reg-list-after-removes", "4 0 1/0/0x20/0 1/4/0x10/0 1/5/0x0/0 65280/1/0x0/0");
    {
        UINT cnt = 0;
        RE_("regd-query", GetRegisteredRawInputDevices(0, &cnt, s), 0, 0);
        nd_is("regd-query-count", cnt, 4);
    }
    RE_("reg-remove-pageonly", nd_reg(1, 0, RIDEV_REMOVE | RIDEV_PAGEONLY, 0, s), 1, 0);
    RE_("reg-remove-joystick", nd_reg(1, 4, RIDEV_REMOVE, 0, s), 1, 0);
    RE_("reg-remove-gamepad", nd_reg(1, 5, RIDEV_REMOVE, 0, s), 1, 0);
    RE_("reg-remove-vendor", nd_reg(0xFF00, 1, RIDEV_REMOVE, 0, s), 1, 0);
    nd_list("reg-list-end", "0 0");
}

static char nd_raw[1024] __attribute__((aligned(16)));

static void nd_data(void) {
    const UINT h = sizeof(RAWINPUTHEADER);
    // GetRawInputData: no record exists in this process. Null, garbage and
    // stale-shaped handles (D431's generation in the high word) are -1 with
    // 6; a bad header size is checked first (87) and a bad command after
    // the handle (r4 `rid-*`, `life-bad-header-size`, `life-bad-command`);
    // the size is left as it was (r4 `life-small-buffer-size`).
    static const ULONG_PTR handles[] = {0, 0x1234, 0x10001, 0x7FFF0001};
    for (unsigned i = 0; i < 4; i++) {
        HRAWINPUT x = (HRAWINPUT)handles[i];
        UINT sz = 0;
        RE_("rid-query", GetRawInputData(x, RID_INPUT, 0, &sz, h), -1, 6);
        nd_is("rid-query-size", sz, 0);
        sz = 8;
        RE_("rid-read", GetRawInputData(x, RID_INPUT, nd_raw, &sz, h), -1, 6);
        nd_is("rid-read-size", sz, 8);
        sz = sizeof nd_raw;
        RE_("rid-header", GetRawInputData(x, RID_HEADER, nd_raw, &sz, h), -1, 6);
        RE_("rid-bad-header-size", GetRawInputData(x, RID_INPUT, nd_raw, &sz, 16), -1, 87);
        RE_("rid-bad-command", GetRawInputData(x, 0x12345, nd_raw, &sz, h), -1, 6);
    }
    // GetRawInputBuffer with nothing queued (r4 `rib-empty*`, `rib-bad-header`,
    // `rib-null-size`).
    UINT sz = sizeof nd_raw;
    RE_("rib-empty-query", GetRawInputBuffer(0, &sz, h), 0, 0);
    nd_is("rib-empty-query-size", sz, 0);
    sz = sizeof nd_raw;
    RE_("rib-empty", GetRawInputBuffer((RAWINPUT *)nd_raw, &sz, h), 0, 0);
    RE_("rib-bad-header", GetRawInputBuffer((RAWINPUT *)nd_raw, &sz, 16), -1, 87);
    RE_("rib-null-size", GetRawInputBuffer((RAWINPUT *)nd_raw, 0, h), -1, 87);
    // A raw mouse registered without a window: no window, no input, so the
    // buffer stays empty and no WM_INPUT is queued.
    RE_("rib-registered", nd_reg(1, 2, 0, 0, sizeof(RAWINPUTDEVICE)), 1, 0);
    sz = sizeof nd_raw;
    RE_("rib-registered-empty", GetRawInputBuffer((RAWINPUT *)nd_raw, &sz, h), 0, 0);
    nd_is("rib-registered-qs-rawinput", GetQueueStatus(QS_RAWINPUT) & 0xFFFF, 0);
    RE_("rib-unregistered", nd_reg(1, 2, RIDEV_REMOVE, 0, sizeof(RAWINPUTDEVICE)), 1, 0);
}

static void nodisplay(void) {
    nd_devices();
    nd_end("devices");
    nd_registration();
    nd_end("registration");
    nd_data();
    nd_end("data");
    out(nd_failures ? "m9 mouse raw nodisplay: fail\n" : "m9 mouse raw nodisplay: pass\n");
    ExitProcess((UINT)(nd_failures > 255 ? 255 : nd_failures));
}

// ------------------------------------------------------------ hands-on mode

// `m9_mouse_raw.exe hands <seconds>`: the physical desktop's hands-on mode
// (D428 item 8). One window, H, with a child, K (both CS_DBLCLKS). Every
// mouse message is logged with the window it went to: moves, presses,
// releases and double clicks, the wheels with their delta and the sum of
// fractions, capture changes (a press takes the capture until every
// button is up), leaves and hovers (TrackMouseEvent rearmed by each move),
// WM_INPUT's records (relative or absolute, the deltas, the buttons, the
// wheel) and the cursor at each press. Keys switch modes; nothing is
// checked. Every mode is released on focus loss (the clip and the hidden
// cursor; a raw registration is kept, so relative mode can resume on
// return, D432), with R, at Escape, at the end and by the watchdog: the
// user's pointer is never left locked, hidden or confined.

static HINSTANCE hinst_;
static HWND hh_, hk_;
static int hidden_, raw_on_, clip_on_, track_on_, buttons_;
static long long wheel_sum_[2];
static DWORD hands_ms_;

/// Release the clip and the hidden cursor, and the raw registration
/// unless `keep_raw` (a focus loss: relative mode resumes on return).
static void release_modes(const char *why, int keep_raw) {
    int had_clip = clip_on_, had_hidden = hidden_;
    ClipCursor(0);
    while (hidden_ > 0) {
        ShowCursor(TRUE);
        hidden_--;
    }
    clip_on_ = 0;
    out("released ");
    out(why);
    out(had_clip ? ": clip ended" : ": no clip");
    out(had_hidden ? ", cursor shown again" : ", cursor shown");
    if (raw_on_ && !keep_raw) {
        RAWINPUTDEVICE d = {1, 2, RIDEV_REMOVE, 0};
        RegisterRawInputDevices(&d, 1, sizeof d);
        raw_on_ = 0;
        out(", raw mouse removed");
    } else if (raw_on_) {
        out(", raw mouse kept (relative mode may resume on return, D432)");
    }
    out("\n");
}

static void log_cursor(void) {
    POINT p;
    BOOL ok = GetCursorPos(&p);
    out(" cursor ");
    if (ok) {
        dec(p.x);
        out(",");
        dec(p.y);
    } else {
        out("error ");
        dec(GetLastError());
    }
}

static const char *htag(HWND h) {
    return h == hh_ ? "H" : h == hk_ ? "K" : h ? "other" : "0";
}

static void log_point(LPARAM lp) {
    dec((short)LOWORD(lp));
    out(",");
    dec((short)HIWORD(lp));
}

static void log_raw(LPARAM lp) {
    RAWINPUT r;
    UINT sz = sizeof r;
    UINT n = GetRawInputData((HRAWINPUT)lp, RID_INPUT, &r, &sz, sizeof(RAWINPUTHEADER));
    out("input ");
    if (n == (UINT)-1) {
        out("error ");
        dec(GetLastError());
        out("\n");
        return;
    }
    if (r.header.dwType != RIM_TYPEMOUSE) {
        out("type ");
        dec(r.header.dwType);
        out("\n");
        return;
    }
    RAWMOUSE *m = &r.data.mouse;
    out(m->usFlags & MOUSE_MOVE_ABSOLUTE ? "absolute " : "relative ");
    dec(m->lLastX);
    out(",");
    dec(m->lLastY);
    out(" flags ");
    hex(m->usFlags);
    if (m->usButtonFlags) {
        out(" buttons ");
        hex(m->usButtonFlags);
        if (m->usButtonFlags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL)) {
            out(" wheel ");
            dec((short)m->usButtonData);
        }
    }
    out("\n");
}

static void log_wheel(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    int axis = m == WM_MOUSEHWHEEL;
    short d = (short)HIWORD(wp);
    wheel_sum_[axis] += d;
    out(axis ? "hwheel " : "wheel ");
    out(htag(h));
    out(" delta ");
    dec(d);
    out(d % WHEEL_DELTA ? " (fraction)" : "");
    out(" sum ");
    dec(wheel_sum_[axis]);
    out(" = ");
    dec(wheel_sum_[axis] / WHEEL_DELTA);
    out(" notches + ");
    dec(wheel_sum_[axis] % WHEEL_DELTA);
    out("/120 keys ");
    hex(LOWORD(wp));
    out(" at ");
    log_point(lp);
    out("\n");
}

static void center(POINT *p) {
    RECT r;
    GetClientRect(hh_, &r);
    p->x = (r.left + r.right) / 2;
    p->y = (r.top + r.bottom) / 2;
    ClientToScreen(hh_, p);
}

static void client_screen_rect(RECT *c, int quarter) {
    GetClientRect(hh_, c);
    if (quarter) {
        int w = c->right - c->left, h = c->bottom - c->top;
        c->left += w / 4;
        c->top += h / 4;
        c->right -= w / 4;
        c->bottom -= h / 4;
    }
    POINT a = {c->left, c->top}, b = {c->right, c->bottom};
    ClientToScreen(hh_, &a);
    ClientToScreen(hh_, &b);
    c->left = a.x;
    c->top = a.y;
    c->right = b.x;
    c->bottom = b.y;
}

static void mode_key(WPARAM vk) {
    switch (vk) {
    case 'C': {
        RAWINPUTDEVICE d = {1, 2, 0, hh_};
        BOOL ok = RegisterRawInputDevices(&d, 1, sizeof d);
        raw_on_ = raw_on_ || ok;
        if (!hidden_) {
            ShowCursor(FALSE);
            hidden_++;
        }
        RECT c;
        client_screen_rect(&c, 0);
        BOOL clipped = ClipCursor(&c);
        clip_on_ = clipped;
        out("mode C (Doom-style): raw mouse ");
        out(ok ? "registered" : "refused");
        out(", cursor hidden, clip to the client ");
        out(clipped ? "set" : "refused");
        out(": relative mode should engage (D432), WM_INPUT relative\n");
        break;
    }
    case 'N': {
        RAWINPUTDEVICE d = {1, 2, RIDEV_NOLEGACY, hh_};
        BOOL ok = RegisterRawInputDevices(&d, 1, sizeof d);
        raw_on_ = raw_on_ || ok;
        out("mode N: raw mouse with RIDEV_NOLEGACY ");
        out(ok ? "registered" : "refused");
        out(": relative mode should engage, no WM_MOUSEMOVE or button messages (D431, D432)\n");
        break;
    }
    case 'R':
        release_modes("R", 0);
        break;
    case 'W': {
        POINT p;
        center(&p);
        SetLastError(0);
        BOOL ok = SetCursorPos(p.x, p.y);
        out("warp to the client centre: ");
        out(ok ? "TRUE" : "FALSE error ");
        if (!ok)
            dec(GetLastError());
        log_cursor();
        out("\n");
        break;
    }
    case 'L': {
        RECT c;
        client_screen_rect(&c, 1);
        SetLastError(0);
        BOOL ok = ClipCursor(&c);
        clip_on_ = ok;
        out("mode L: clip to the client's middle half ");
        out(ok ? "set" : "refused, error ");
        if (!ok)
            dec(GetLastError());
        out(": the pointer should stay confined (D432)\n");
        break;
    }
    }
}

static LRESULT CALLBACK hands_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    switch (m) {
    case WM_MOUSEMOVE:
        out("move ");
        out(htag(h));
        out(" ");
        log_point(lp);
        out(" keys ");
        hex(wp);
        out("\n");
        if (!track_on_) {
            TRACKMOUSEEVENT t = {sizeof t, TME_LEAVE | TME_HOVER, h, HOVER_DEFAULT};
            track_on_ = TrackMouseEvent(&t);
        }
        return 0;
    case WM_LBUTTONDOWN:
    case WM_RBUTTONDOWN:
    case WM_MBUTTONDOWN:
    case WM_XBUTTONDOWN:
    case WM_LBUTTONDBLCLK:
    case WM_RBUTTONDBLCLK:
    case WM_MBUTTONDBLCLK:
    case WM_XBUTTONDBLCLK:
    case WM_LBUTTONUP:
    case WM_RBUTTONUP:
    case WM_MBUTTONUP:
    case WM_XBUTTONUP: {
        // By offset from WM_LBUTTONDOWN; WM_MOUSEWHEEL (0x20A) sits between
        // the middle and X buttons (the second physical session's log).
        static const char *const names[] = {"ldown", "lup", "ldbl", "rdown", "rup", "rdbl", "mdown",
                                            "mup",   "mdbl", "wheel", "xdown", "xup", "xdbl"};
        out(names[m - WM_LBUTTONDOWN]);
        out(" ");
        out(htag(h));
        out(" ");
        log_point(lp);
        out(" wparam ");
        hex(wp);
        log_cursor();
        out("\n");
        int up = m == WM_LBUTTONUP || m == WM_RBUTTONUP || m == WM_MBUTTONUP || m == WM_XBUTTONUP;
        if (!up) {
            if (!buttons_++)
                SetCapture(h);
        } else if (buttons_ && !--buttons_) {
            ReleaseCapture();
        }
        // An X button's message is handled when it returns TRUE.
        return m >= WM_XBUTTONDOWN ? TRUE : 0;
    }
    case WM_MOUSEWHEEL:
    case WM_MOUSEHWHEEL:
        log_wheel(h, m, wp, lp);
        return 0;
    case WM_CAPTURECHANGED:
        out("capturechanged ");
        out(htag(h));
        out(" to ");
        out(htag((HWND)lp));
        out("\n");
        buttons_ = 0;
        return 0;
    case WM_MOUSELEAVE:
        out("leave ");
        out(htag(h));
        out("\n");
        track_on_ = 0;
        return 0;
    case WM_MOUSEHOVER:
        out("hover ");
        out(htag(h));
        out(" ");
        log_point(lp);
        out("\n");
        track_on_ = 0;
        return 0;
    case WM_INPUT:
        log_raw(lp);
        return DefWindowProcW(h, m, wp, lp);
    case WM_KEYDOWN:
        if (wp == VK_ESCAPE) {
            release_modes("Escape", 0);
            DestroyWindow(hh_);
            return 0;
        }
        mode_key(wp);
        return 0;
    case WM_SETFOCUS:
        out("focus ");
        out(htag(h));
        out("\n");
        return 0;
    case WM_KILLFOCUS:
        // The focus going: never leave the pointer clipped or hidden.
        if (h == hh_)
            release_modes("focus loss", 1);
        return 0;
    case WM_ACTIVATE:
        out(LOWORD(wp) ? "activate\n" : "deactivate\n");
        break;
    case WM_DESTROY:
        if (h == hh_) {
            release_modes("destroy", 0);
            PostQuitMessage(0);
        }
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

/// The hard stop: whatever the window does, the process ends a little
/// after its time with the clip and the hidden cursor released.
static DWORD WINAPI watchdog(void *p) {
    (void)p;
    Sleep(hands_ms_ + 3000);
    ClipCursor(0);
    out("watchdog: time is up, exiting\n");
    ExitProcess(3);
}

static void usage(void) {
    out("m9_mouse_raw hands <seconds>: a window H with a child K; every mouse message, WM_INPUT record and "
        "cursor position is logged, nothing is checked (D428 item 8).\n"
        "keys: C Doom-style capture (raw mouse, cursor hidden, clip to the client: relative mode); N raw mouse "
        "with RIDEV_NOLEGACY (relative mode, no legacy messages); W warp to the client centre; L clip to the "
        "client's middle half (confinement); R release everything; Escape release and quit.\n"
        "steps: (1) move in H and K, leave and come back, rest for a hover; (2) click, double-click, right, "
        "middle and X buttons, in H and K; (3) drag out of H with a button held (capture); (4) wheel and "
        "touchpad, both axes, slowly; (5) C, move to the edges, click, R; (6) N, move, click, Alt+Tab away and "
        "back, R; (7) W; (8) L, push to the edges, R; (9) Escape.\n"
        "every mode is released on focus loss, at Escape and when the time is up.\n");
}

static void hands(DWORD seconds) {
    usage();
    if (!seconds)
        return;
    hands_ms_ = seconds * 1000;
    hinst_ = GetModuleHandleW(0);
    CloseHandle(CreateThread(0, 0, watchdog, 0, 0, 0));
    WNDCLASSW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = hands_proc;
    wc.hInstance = hinst_;
    wc.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"m9_mouse_raw_hands";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    hh_ = CreateWindowExW(0, L"m9_mouse_raw_hands", L"m9_mouse_raw H", WS_OVERLAPPEDWINDOW, 80, 80, 640, 480, 0, 0,
                          hinst_, 0);
    hk_ = CreateWindowExW(0, L"m9_mouse_raw_hands", L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 20, 20, 200, 150, hh_, 0,
                          hinst_, 0);
    ShowWindow(hh_, SW_SHOW);
    SetFocus(hh_);
    out("hands: ");
    dec(seconds);
    out(" s\n");
    DWORD end = GetTickCount() + hands_ms_;
    MSG m;
    int quit = 0;
    while (!quit && (int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            if (m.message == WM_QUIT) {
                quit = 1;
                break;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if (!quit)
            MsgWaitForMultipleObjects(0, 0, FALSE, 100, QS_ALLINPUT);
    }
    release_modes("end", 0);
    if (IsWindow(hh_))
        DestroyWindow(hh_);
    out("end: wheel sum ");
    dec(wheel_sum_[0]);
    out(", hwheel sum ");
    dec(wheel_sum_[1]);
    out("\n");
}

// ------------------------------------------------------------ controls

// The controls' mouse replay (case m9_mouse_controls, D449): minwine has
// no SendInput (post-M9), so the probe's r5 families are absent under it.
// This mode sends the built-in controls the mouse messages the system
// would deliver (MK_* in wParam, the client point, the key state set for
// Shift and Ctrl) and checks what native run r5 (run 45802158677) showed:
// the parent's notifications in order, the selection and the capture.
// Notifications log as "c<id>.<code>", WM_LBTRACKPOINT as "t<item>",
// WM_VSCROLL as "v<code>.<pos>", WM_SYSCOMMAND as "s<hex>", the scroll
// window's WM_CAPTURECHANGED as "kW" (itself) or "k0".

static int ct_failures, ct_group_failures;
static char ct_log[512];
static unsigned ct_n;
static HWND ct_p, ct_w;

static void ct_add(const char *s) {
    if (ct_n && ct_n < sizeof ct_log - 1)
        ct_log[ct_n++] = ' ';
    while (*s && ct_n < sizeof ct_log - 1)
        ct_log[ct_n++] = *s++;
    ct_log[ct_n] = 0;
}
static void ct_addn(char tag, long long a, int two, long long b) {
    char t[48];
    unsigned k = 0;
    t[k++] = tag;
    k += put_dec(t + k, a);
    if (two) {
        t[k++] = '.';
        k += put_dec(t + k, b);
    }
    t[k] = 0;
    ct_add(t);
}
static void ct_clear(void) {
    ct_n = 0;
    ct_log[0] = 0;
}

static void ct_fail_s(const char *what, const char *got, const char *want) {
    ct_failures++;
    ct_group_failures++;
    out("FAIL controls ");
    out(what);
    out(" ");
    out(got);
    out(" | want ");
    out(want);
    out("\n");
}
static void ct_is(const char *what, long long g, long long w) {
    if (g == w)
        return;
    char a[24], b[24];
    a[put_dec(a, g)] = 0;
    b[put_dec(b, w)] = 0;
    ct_fail_s(what, a, b);
}
/// The log so far, then cleared.
static void ct_log_is(const char *what, const char *want) {
    if (!same(ct_log, want))
        ct_fail_s(what, ct_n ? ct_log : "-", *want ? want : "-");
    ct_clear();
}
static void ct_end(const char *group) {
    out("controls ");
    out(group);
    out(ct_group_failures ? ": fail\n" : ": ok\n");
    ct_group_failures = 0;
}

static LRESULT CALLBACK ct_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    switch (m) {
    case WM_COMMAND:
        if (lp)
            ct_addn('c', LOWORD(wp), 1, HIWORD(wp));
        return 0;
    case 0x0131: // WM_LBTRACKPOINT
        ct_addn('t', (long long)wp, 0, 0);
        return 0;
    case WM_MOUSEWHEEL:
        ct_add("w");
        return 0;
    case WM_CAPTURECHANGED:
        if (h == ct_w)
            ct_add((HWND)lp == h ? "kW" : "k0");
        return 0;
    case WM_SYSCOMMAND: {
        char t[16];
        unsigned k = 0;
        t[k++] = 's';
        t[k++] = '0';
        t[k++] = 'x';
        for (int i = 3; i >= 0; i--)
            t[k++] = "0123456789abcdef"[(wp >> (4 * i)) & 15];
        t[k] = 0;
        ct_add(t);
        break;
    }
    case WM_VSCROLL: {
        ct_addn('v', LOWORD(wp), 1, HIWORD(wp));
        // Moved as an application moves it.
        int bar = lp ? SB_CTL : SB_VERT;
        HWND t = lp ? (HWND)lp : h;
        int pos = GetScrollPos(t, bar);
        switch (LOWORD(wp)) {
        case SB_LINEDOWN: pos += 1; break;
        case SB_LINEUP: pos -= 1; break;
        case SB_THUMBTRACK:
        case SB_THUMBPOSITION: pos = HIWORD(wp); break;
        }
        SCROLLINFO si;
        for (unsigned i = 0; i < sizeof si; i++)
            ((char *)&si)[i] = 0;
        si.cbSize = sizeof si;
        si.fMask = SIF_POS;
        si.nPos = pos;
        SetScrollInfo(t, bar, &si, TRUE);
        return 0;
    }
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void ct_pump(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if ((int)(end - GetTickCount()) <= 0)
            return;
        MsgWaitForMultipleObjects(0, 0, FALSE, 20, QS_ALLINPUT);
    }
}

#define CT_WHEEL(d) ((WPARAM)((DWORD)(WORD)(short)(d) << 16))

static LPARAM ct_pt(int x, int y) {
    return (LPARAM)(((DWORD)(WORD)(short)y << 16) | (WORD)(short)x);
}
static LRESULT ct_send(HWND h, UINT m, WPARAM wp, int x, int y) {
    return SendMessageW(h, m, wp, ct_pt(x, y));
}
/// Shift (VK_SHIFT) or Ctrl held, or not, in the thread's key state.
static void ct_key(int vk, int down) {
    BYTE k[256];
    GetKeyboardState(k);
    k[vk] = down ? 0x80 : 0;
    SetKeyboardState(k);
}
static HWND ct_child(const WCHAR *cls, DWORD style, int x, int y, int w, int h, int id, const WCHAR *text) {
    return CreateWindowExW(0, cls, text, WS_CHILD | WS_VISIBLE | style, x, y, w, h, ct_p, (HMENU)(INT_PTR)id,
                           GetModuleHandleW(0), 0);
}

// Buttons (r5 `buttons`).
static void ct_buttons(void) {
    HWND b = ct_child(L"BUTTON", BS_PUSHBUTTON, 20, 20, 100, 30, 101, L"One");
    HWND ck = ct_child(L"BUTTON", BS_AUTOCHECKBOX, 20, 70, 120, 24, 102, L"Check");
    ct_clear();
    // A click: BN_CLICKED (t-bt-click).
    ct_send(b, WM_LBUTTONDOWN, MK_LBUTTON, 50, 15);
    ct_is("bt-click-state-down (0x6c: pushed, focus, the mouse's 0x60)", SendMessageW(b, BM_GETSTATE, 0, 0), 0x6c);
    ct_is("bt-click-capture-down", GetCapture() == b, 1);
    ct_send(b, WM_LBUTTONUP, 0, 50, 15);
    ct_log_is("bt-click", "c101.0");
    ct_is("bt-click-state", SendMessageW(b, BM_GETSTATE, 0, 0), 0x8);
    ct_is("bt-click-capture", GetCapture() == 0, 1);
    // Off the button and released there: nothing (t-bt-press-out-release).
    ct_send(b, WM_LBUTTONDOWN, MK_LBUTTON, 50, 15);
    ct_send(b, WM_MOUSEMOVE, MK_LBUTTON, 280, 240);
    ct_is("bt-press-out-state (0x68)", SendMessageW(b, BM_GETSTATE, 0, 0), 0x68);
    ct_send(b, WM_LBUTTONUP, 0, 280, 240);
    ct_log_is("bt-press-out-release", "");
    ct_is("bt-press-out-release-state", SendMessageW(b, BM_GETSTATE, 0, 0), 0x8);
    // Off and back: a click (t-bt-press-out-back-release).
    ct_send(b, WM_LBUTTONDOWN, MK_LBUTTON, 50, 15);
    ct_send(b, WM_MOUSEMOVE, MK_LBUTTON, 280, 240);
    ct_send(b, WM_MOUSEMOVE, MK_LBUTTON, 50, 15);
    ct_is("bt-press-back-state (0x6c)", SendMessageW(b, BM_GETSTATE, 0, 0), 0x6c);
    ct_send(b, WM_LBUTTONUP, 0, 50, 15);
    ct_log_is("bt-press-out-back-release", "c101.0");
    // A double click: two BN_CLICKED, no BN_DBLCLK without BS_NOTIFY
    // (t-bt-dbl).
    ct_send(b, WM_LBUTTONDOWN, MK_LBUTTON, 50, 15);
    ct_send(b, WM_LBUTTONUP, 0, 50, 15);
    ct_send(b, WM_LBUTTONDBLCLK, MK_LBUTTON, 50, 15);
    ct_send(b, WM_LBUTTONUP, 0, 50, 15);
    ct_log_is("bt-dbl", "c101.0 c101.0");
    // A check box's double click checks it twice (t-bt-dbl-check).
    ct_send(ck, WM_LBUTTONDOWN, MK_LBUTTON, 60, 12);
    ct_send(ck, WM_LBUTTONUP, 0, 60, 12);
    ct_send(ck, WM_LBUTTONDBLCLK, MK_LBUTTON, 60, 12);
    ct_send(ck, WM_LBUTTONUP, 0, 60, 12);
    ct_log_is("bt-dbl-check", "c102.0 c102.0");
    ct_is("bt-dbl-check-state", SendMessageW(ck, BM_GETSTATE, 0, 0), 0x8);
    DestroyWindow(b);
    DestroyWindow(ck);
    ct_end("buttons");
}

/// The client point a little into character `ch` of edit `e`.
static LPARAM ct_char(HWND e, int ch) {
    LRESULT r = SendMessageW(e, EM_POSFROMCHAR, (WPARAM)ch, 0);
    return ct_pt((short)LOWORD(r) + 1, (short)HIWORD(r) + 3);
}

// Edits (r5 `edits`).
static void ct_edits(void) {
    HWND e = ct_child(L"EDIT", WS_BORDER | ES_AUTOHSCROLL, 20, 20, 200, 24, 201, L"alpha beta gamma delta epsilon");
    HWND m = ct_child(L"EDIT", WS_BORDER | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL, 20, 60, 200, 80, 202,
                      L"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\n10\r\n11\r\n12");
    ct_clear();
    // Shift extends from the anchor (ed-shift-click 3,13).
    SendMessageW(e, WM_LBUTTONDOWN, MK_LBUTTON, ct_char(e, 3));
    SendMessageW(e, WM_LBUTTONUP, 0, ct_char(e, 3));
    ct_key(VK_SHIFT, 1);
    SendMessageW(e, WM_LBUTTONDOWN, MK_LBUTTON | MK_SHIFT, ct_char(e, 13));
    SendMessageW(e, WM_LBUTTONUP, MK_SHIFT, ct_char(e, 13));
    ct_key(VK_SHIFT, 0);
    LRESULT s = SendMessageW(e, EM_GETSEL, 0, 0);
    ct_is("ed-shift-click-start", LOWORD(s), 3);
    ct_is("ed-shift-click-end", HIWORD(s), 13);
    // A double click: the word and its space, the capture until the
    // release (ed-dbl-word 6,11).
    SendMessageW(e, WM_LBUTTONDOWN, MK_LBUTTON, ct_char(e, 8));
    SendMessageW(e, WM_LBUTTONUP, 0, ct_char(e, 8));
    SendMessageW(e, WM_LBUTTONDBLCLK, MK_LBUTTON, ct_char(e, 8));
    s = SendMessageW(e, EM_GETSEL, 0, 0);
    ct_is("ed-dbl-word-start", LOWORD(s), 6);
    ct_is("ed-dbl-word-end", HIWORD(s), 11);
    ct_is("ed-dbl-word-capture", GetCapture() == e, 1);
    // And a drag after it goes by words (ed-dbl-drag 6,17).
    SendMessageW(e, WM_MOUSEMOVE, MK_LBUTTON, ct_char(e, 13));
    SendMessageW(e, WM_LBUTTONUP, 0, ct_char(e, 13));
    s = SendMessageW(e, EM_GETSEL, 0, 0);
    ct_is("ed-dbl-drag-start", LOWORD(s), 6);
    ct_is("ed-dbl-drag-end", HIWORD(s), 17);
    ct_is("ed-dbl-drag-capture", GetCapture() == 0, 1);
    // A third of a notch a line, EN_VSCROLL each, the wheel kept
    // (ed-multi-wheel-40x3).
    ct_clear();
    for (int i = 0; i < 3; i++)
        SendMessageW(m, WM_MOUSEWHEEL, CT_WHEEL(-40), 0);
    ct_is("ed-multi-wheel-40x3-first", SendMessageW(m, EM_GETFIRSTVISIBLELINE, 0, 0), 3);
    ct_log_is("ed-multi-wheel-40x3", "c202.1538 c202.1538 c202.1538");
    // Down to the end: the last line shows at the bottom, no more.
    for (int i = 0; i < 10; i++)
        SendMessageW(m, WM_MOUSEWHEEL, CT_WHEEL(-120), 0);
    LRESULT l0 = SendMessageW(m, EM_POSFROMCHAR, 0, 0);
    LRESULT l1 = SendMessageW(m, EM_POSFROMCHAR, (WPARAM)SendMessageW(m, EM_LINEINDEX, 1, 0), 0);
    int lh = (short)HIWORD(l1) - (short)HIWORD(l0);
    RECT fr;
    SendMessageW(m, EM_GETRECT, 0, (LPARAM)&fr);
    int shown = lh > 0 ? (fr.bottom - fr.top) / lh : 1;
    ct_is("ed-multi-wheel-end-first (lines - shown)", SendMessageW(m, EM_GETFIRSTVISIBLELINE, 0, 0),
          SendMessageW(m, EM_GETLINECOUNT, 0, 0) - shown);
    ct_clear();
    DestroyWindow(e);
    DestroyWindow(m);
    ct_end("edits");
}

static LPARAM ct_item(HWND l, int i) {
    RECT r;
    SendMessageW(l, LB_GETITEMRECT, (WPARAM)i, (LPARAM)&r);
    return ct_pt((r.left + r.right) / 2, (r.top + r.bottom) / 2);
}
/// L2's selected items as "1+3", its caret and anchor.
static void ct_sel_is(const char *what, HWND l, const char *want, int caret, int anchor) {
    int items[8];
    LONG c = (LONG)SendMessageW(l, LB_GETSELITEMS, 8, (LPARAM)items);
    char b[40];
    unsigned k = 0;
    for (LONG i = 0; i < c && i < 8; i++) {
        if (i)
            b[k++] = '+';
        k += put_dec(b + k, items[i]);
    }
    b[k] = 0;
    if (!same(b, want))
        ct_fail_s(what, k ? b : "-", want);
    ct_is(what, SendMessageW(l, LB_GETCARETINDEX, 0, 0), caret);
    ct_is(what, SendMessageW(l, LB_GETANCHORINDEX, 0, 0), anchor);
}

// List boxes (r5 `lists`).
static void ct_lists(void) {
    HWND l1 = ct_child(L"LISTBOX", WS_BORDER | WS_VSCROLL | LBS_NOTIFY, 240, 20, 140, 100, 203, L"");
    HWND l2 = ct_child(L"LISTBOX", WS_BORDER | LBS_NOTIFY | LBS_EXTENDEDSEL, 240, 170, 140, 110, 204, L"");
    WCHAR t[4] = {'a', '0', 0, 0};
    for (int i = 0; i < 12; i++) {
        t[1] = (WCHAR)('a' + i);
        SendMessageW(l1, LB_ADDSTRING, 0, (LPARAM)t);
    }
    for (int i = 0; i < 6; i++) {
        t[1] = (WCHAR)('a' + i);
        SendMessageW(l2, LB_ADDSTRING, 0, (LPARAM)t);
    }
    ct_clear();
    // A press tells LBN_SETFOCUS and WM_LBTRACKPOINT; LBN_SELCHANGE comes
    // with the release (t-ls-click).
    SendMessageW(l1, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l1, 2));
    ct_log_is("ls-click-press", "c203.4 t2");
    ct_is("ls-click-capture", GetCapture() == l1, 1);
    SendMessageW(l1, WM_LBUTTONUP, 0, ct_item(l1, 2));
    ct_log_is("ls-click-release", "c203.1");
    ct_is("ls-click-cursel", SendMessageW(l1, LB_GETCURSEL, 0, 0), 2);
    // A drag: one LBN_SELCHANGE at the end (t-ls-drag).
    SendMessageW(l1, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l1, 1));
    SendMessageW(l1, WM_MOUSEMOVE, MK_LBUTTON, ct_item(l1, 4));
    ct_is("ls-drag-cursel-held", SendMessageW(l1, LB_GETCURSEL, 0, 0), 4);
    SendMessageW(l1, WM_LBUTTONUP, 0, ct_item(l1, 4));
    ct_log_is("ls-drag", "t1 c203.1");
    // A double click: the capture taken and let go, LBN_DBLCLK, nothing at
    // the release (t-ls-dbl).
    SendMessageW(l1, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l1, 3));
    SendMessageW(l1, WM_LBUTTONUP, 0, ct_item(l1, 3));
    SendMessageW(l1, WM_LBUTTONDBLCLK, MK_LBUTTON, ct_item(l1, 3));
    ct_is("ls-dbl-capture", GetCapture() == 0, 1);
    SendMessageW(l1, WM_LBUTTONUP, 0, ct_item(l1, 3));
    ct_log_is("ls-dbl", "t3 c203.1 c203.2");
    // The wheel: a line a third of a notch, nothing told (ls-wheel-40x3).
    SendMessageW(l1, LB_SETTOPINDEX, 0, 0);
    for (int i = 0; i < 3; i++)
        SendMessageW(l1, WM_MOUSEWHEEL, CT_WHEEL(-40), 0);
    ct_is("ls-wheel-40x3-top", SendMessageW(l1, LB_GETTOPINDEX, 0, 0), 3);
    ct_log_is("ls-wheel-40x3", "");
    // Held below the list: it scrolls to its end (t-ls-drag-below-hold).
    // Windows' auto-scroll reads the cursor, which real input puts where
    // the last move was, so the cursor goes below the list too (D451:
    // native run 45818635579 stopped at the runner's cursor). minwine
    // follows the last mouse message, and its SetCursorPos may refuse.
    SendMessageW(l1, LB_SETTOPINDEX, 0, 0);
    RECT cr;
    GetClientRect(l1, &cr);
    POINT was = {0, 0};
    GetCursorPos(&was);
    POINT below = {cr.right / 2, cr.bottom + 25};
    ClientToScreen(l1, &below);
    SetCursorPos(below.x, below.y);
    SendMessageW(l1, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l1, 1));
    ct_send(l1, WM_MOUSEMOVE, MK_LBUTTON, cr.right / 2, cr.bottom + 25);
    ct_pump(1500);
    SetCursorPos(was.x, was.y);
    LRESULT ih = SendMessageW(l1, LB_GETITEMHEIGHT, 0, 0);
    int shown = ih > 0 ? cr.bottom / (int)ih : 1;
    ct_is("ls-drag-below-hold-cursel", SendMessageW(l1, LB_GETCURSEL, 0, 0), 11);
    ct_is("ls-drag-below-hold-top (12 - shown)", SendMessageW(l1, LB_GETTOPINDEX, 0, 0), 12 - shown);
    ct_send(l1, WM_LBUTTONUP, 0, cr.right / 2, cr.bottom + 25);
    ct_clear();
    // Extended selection: Ctrl toggles, Shift extends from the anchor, a
    // drag selects from the anchor (ls-ext-*).
    SendMessageW(l2, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l2, 1));
    SendMessageW(l2, WM_LBUTTONUP, 0, ct_item(l2, 1));
    ct_key(VK_CONTROL, 1);
    SendMessageW(l2, WM_LBUTTONDOWN, MK_LBUTTON | MK_CONTROL, ct_item(l2, 3));
    SendMessageW(l2, WM_LBUTTONUP, MK_CONTROL, ct_item(l2, 3));
    ct_key(VK_CONTROL, 0);
    ct_sel_is("ls-ext-ctrl-click", l2, "1+3", 3, 3);
    SendMessageW(l2, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l2, 1));
    SendMessageW(l2, WM_LBUTTONUP, 0, ct_item(l2, 1));
    ct_key(VK_SHIFT, 1);
    SendMessageW(l2, WM_LBUTTONDOWN, MK_LBUTTON | MK_SHIFT, ct_item(l2, 4));
    SendMessageW(l2, WM_LBUTTONUP, MK_SHIFT, ct_item(l2, 4));
    ct_key(VK_SHIFT, 0);
    ct_sel_is("ls-ext-shift-click", l2, "1+2+3+4", 4, 1);
    SendMessageW(l2, WM_LBUTTONDOWN, MK_LBUTTON, ct_item(l2, 0));
    SendMessageW(l2, WM_MOUSEMOVE, MK_LBUTTON, ct_item(l2, 3));
    SendMessageW(l2, WM_LBUTTONUP, 0, ct_item(l2, 3));
    ct_sel_is("ls-ext-drag", l2, "0+1+2+3", 3, 0);
    ct_clear();
    DestroyWindow(l1);
    DestroyWindow(l2);
    ct_end("lists");
}

// Combo boxes (r5 `combo`).
static HWND ct_cb_list(HWND c, COMBOBOXINFO *ci) {
    for (unsigned i = 0; i < sizeof *ci; i++)
        ((char *)ci)[i] = 0;
    ci->cbSize = sizeof *ci;
    SendMessageW(c, CB_GETCOMBOBOXINFO, 0, (LPARAM)ci);
    return ci->hwndList;
}
/// Item `i` of a dropped list, in the client of window `to`.
static LPARAM ct_cb_item(HWND list, int i, HWND to) {
    RECT r;
    SendMessageW(list, LB_GETITEMRECT, (WPARAM)i, (LPARAM)&r);
    POINT p = {(r.left + r.right) / 2, (r.top + r.bottom) / 2};
    MapWindowPoints(list, to, &p, 1);
    return ct_pt(p.x, p.y);
}

static void ct_combo(void) {
    HWND c = ct_child(L"COMBOBOX", WS_VSCROLL | CBS_DROPDOWNLIST, 20, 20, 150, 200, 301, L"");
    WCHAR t[3] = {'c', '0', 0};
    for (int i = 0; i < 5; i++) {
        t[1] = (WCHAR)('0' + i);
        SendMessageW(c, CB_ADDSTRING, 0, (LPARAM)t);
    }
    COMBOBOXINFO ci;
    HWND list = ct_cb_list(c, &ci);
    int bx = (ci.rcButton.left + ci.rcButton.right) / 2, by = (ci.rcButton.top + ci.rcButton.bottom) / 2;
    ct_pump(50);
    ct_clear();
    // Click the face, click an item: SELENDOK, CLOSEUP, SELCHANGE
    // (t-cb-dl-click-button-click-item).
    ct_send(c, WM_LBUTTONDOWN, MK_LBUTTON, bx, by);
    ct_is("cb-click-dropped", SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0), 1);
    ct_is("cb-click-capture-face (C1)", GetCapture() == c, 1);
    ct_send(c, WM_LBUTTONUP, 0, bx, by);
    ct_is("cb-click-capture-list (CL1)", GetCapture() == list, 1);
    SendMessageW(list, WM_LBUTTONDOWN, MK_LBUTTON, ct_cb_item(list, 2, list));
    SendMessageW(list, WM_LBUTTONUP, 0, ct_cb_item(list, 2, list));
    ct_log_is("cb-dl-click-button-click-item", "c301.3 c301.7 c301.9 c301.8 c301.1");
    ct_is("cb-click-item-cursel", SendMessageW(c, CB_GETCURSEL, 0, 0), 2);
    ct_is("cb-click-item-dropped", SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0), 0);
    ct_is("cb-click-item-capture", GetCapture() == 0, 1);
    // A press off the list cancels; nothing chosen (t-cb-dl-click-outside).
    SendMessageW(c, CB_SETCURSEL, (WPARAM)-1, 0);
    ct_send(c, WM_LBUTTONDOWN, MK_LBUTTON, bx, by);
    ct_send(c, WM_LBUTTONUP, 0, bx, by);
    ct_clear();
    ct_send(list, WM_LBUTTONDOWN, MK_LBUTTON, -40, -60);
    ct_log_is("cb-dl-click-outside", "c301.10 c301.8");
    ct_is("cb-click-outside-cursel", SendMessageW(c, CB_GETCURSEL, 0, 0), -1);
    ct_is("cb-click-outside-dropped", SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0), 0);
    // Press the face, drag onto an item, release (t-cb-dl-press-drag-release).
    ct_send(c, WM_LBUTTONDOWN, MK_LBUTTON, bx, by);
    ct_clear();
    SendMessageW(c, WM_MOUSEMOVE, MK_LBUTTON, ct_cb_item(list, 3, c));
    ct_is("cb-press-drag-capture-list", GetCapture() == list, 1);
    SendMessageW(list, WM_LBUTTONUP, 0, ct_cb_item(list, 3, list));
    ct_log_is("cb-dl-press-drag-release", "c301.9 c301.8 c301.1");
    ct_is("cb-press-drag-cursel", SendMessageW(c, CB_GETCURSEL, 0, 0), 3);
    ct_clear();
    DestroyWindow(c);
    ct_end("combo");
}

static int ct_sb_part(HWND w, int which, POINT *p) {
    SCROLLBARINFO i;
    for (unsigned k = 0; k < sizeof i; k++)
        ((char *)&i)[k] = 0;
    i.cbSize = sizeof i;
    if (!GetScrollBarInfo(w, OBJID_VSCROLL, &i))
        return 0;
    RECT r = i.rcScrollBar;
    p->x = (r.left + r.right) / 2;
    p->y = which ? r.top + (i.xyThumbTop + i.xyThumbBottom) / 2 : r.bottom - i.dxyLineButton / 2;
    return 1;
}
static void ct_sb_reset(void) {
    SCROLLINFO si;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL;
    si.nMax = 100;
    si.nPage = 10;
    SetScrollInfo(ct_w, SB_VERT, &si, TRUE);
}

// A window's scroll bar (r5 `scrollbars`, r1 `C.syscmd`): the tracking
// loop ends at a WM_LBUTTONUP posted before the press.
static void ct_scrollbars(void) {
    ct_w = CreateWindowExW(0, L"m9_mouse_raw_controls", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL, 80, 20,
                           200, 200, ct_p, (HMENU)(INT_PTR)402, GetModuleHandleW(0), 0);
    ct_sb_reset();
    ct_pump(50);
    POINT a, th;
    if (!ct_sb_part(ct_w, 0, &a) || !ct_sb_part(ct_w, 1, &th)) {
        ct_fail_s("sb-parts", "none", "the bar's parts");
        ct_end("scrollbars");
        return;
    }
    ct_clear();
    // A press on the down arrow: SC_HSCROLL's code with HTVSCROLL, one
    // line, the capture gone, SB_ENDSCROLL (t-sb-win-arrow).
    PostMessageW(ct_w, WM_LBUTTONUP, 0, 0);
    SendMessageW(ct_w, WM_NCLBUTTONDOWN, HTVSCROLL, ct_pt(a.x, a.y));
    ct_log_is("sb-win-arrow", "s0xf087 v1.0 k0 v8.0");
    // A double click there: SC_VSCROLL's code, and the same tracking
    // (t-sb-win-arrow-dbl: W.syscmd:0xf070+7).
    PostMessageW(ct_w, WM_LBUTTONUP, 0, 0);
    SendMessageW(ct_w, WM_NCLBUTTONDBLCLK, HTVSCROLL, ct_pt(a.x, a.y));
    ct_log_is("sb-win-arrow-dbl", "s0xf077 v1.0 k0 v8.0");
    ct_is("sb-win-arrow-dbl-pos", GetScrollPos(ct_w, SB_VERT), 2);
    // The thumb: SB_THUMBTRACK at the press, the capture taken again,
    // then SB_THUMBPOSITION and SB_ENDSCROLL (t-sb-win-thumb-drag).
    ct_sb_reset();
    ct_sb_part(ct_w, 1, &th);
    PostMessageW(ct_w, WM_LBUTTONUP, 0, 0);
    SendMessageW(ct_w, WM_NCLBUTTONDOWN, HTVSCROLL, ct_pt(th.x, th.y));
    ct_log_is("sb-win-thumb-press", "s0xf087 v5.0 kW k0 v4.0 v8.0");
    ct_clear();
    DestroyWindow(ct_w);
    ct_w = 0;
    ct_end("scrollbars");
}

// DoDragDrop (r5 `dragdrop`): the keys start from the thread's key state,
// and the loop keeps asking while nothing moves; no target takes the drop.
static int ct_dd_calls, ct_dd_gf;
static DWORD ct_dd_keys = 0xFFFF;
/// IUnknown ({00000000-0000-0000-C000-000000000046}) or the interface whose
/// first word is `first` with the same tail.
static int ct_iid(REFIID r, DWORD first) {
    const unsigned char *b = (const unsigned char *)r;
    static const unsigned char tail[12] = {0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46};
    for (int i = 0; i < 12; i++)
        if (b[4 + i] != tail[i])
            return 0;
    DWORD w = (DWORD)b[0] | (DWORD)b[1] << 8 | (DWORD)b[2] << 16 | (DWORD)b[3] << 24;
    return w == 0 || w == first;
}
static HRESULT STDMETHODCALLTYPE ct_ds_qi(IDropSource *t, REFIID r, void **o) {
    *o = ct_iid(r, 0x121) ? t : 0;
    return *o ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE ct_ds_ref(IDropSource *t) {
    (void)t;
    return 1;
}
static HRESULT STDMETHODCALLTYPE ct_ds_qcd(IDropSource *t, BOOL esc, DWORD keys) {
    (void)t;
    (void)esc;
    if (!ct_dd_calls++)
        ct_dd_keys = keys;
    return ct_dd_calls >= 6 ? DRAGDROP_S_DROP : S_OK;
}
static HRESULT STDMETHODCALLTYPE ct_ds_gf(IDropSource *t, DWORD e) {
    (void)t;
    (void)e;
    ct_dd_gf++;
    return DRAGDROP_S_USEDEFAULTCURSORS;
}
static IDropSourceVtbl ct_ds_vt = {ct_ds_qi, ct_ds_ref, ct_ds_ref, ct_ds_qcd, ct_ds_gf};
static IDropSource ct_ds = {&ct_ds_vt};
/// Observation only (the `observe controls dd-*` lines, no verdict): the
/// data object's calls before the first QueryContinueDrag, in order, as
/// comma-separated items: "E<direction>" EnumFormatEtc, "Q" QueryGetData,
/// "G" GetData, "I<first DWORD of the IID, 8 hex digits>" QueryInterface.
/// Controls run r4 (run 47625263939) filled 200 characters with
/// QueryInterface calls alone, so the record holds 2000.
static char ct_dd_seq[2000];
static unsigned ct_dd_seq_n;
static int ct_dd_seq_full;
static void ct_dd_note(char tag, int digits, unsigned long v) {
    char t[12];
    unsigned k = 0;
    if (ct_dd_calls)
        return;
    t[k++] = tag;
    for (int i = digits - 1; i >= 0; i--)
        t[k++] = "0123456789abcdef"[(v >> (4 * i)) & 15];
    if (digits == 0 && tag == 'E')
        k += put_dec(t + k, (long long)v);
    if (ct_dd_seq_n + k + 1 >= sizeof ct_dd_seq) {
        ct_dd_seq_full = 1;
        return;
    }
    if (ct_dd_seq_n)
        ct_dd_seq[ct_dd_seq_n++] = ',';
    for (unsigned i = 0; i < k; i++)
        ct_dd_seq[ct_dd_seq_n++] = t[i];
    ct_dd_seq[ct_dd_seq_n] = 0;
}
static HRESULT STDMETHODCALLTYPE ct_do_qi(IDataObject *t, REFIID r, void **o) {
    *o = ct_iid(r, 0x10E) ? t : 0;
    return *o ? S_OK : E_NOINTERFACE;
}
/// ct_do_qi's answer, with the call noted.
static HRESULT STDMETHODCALLTYPE ct_do_qi_noted(IDataObject *t, REFIID r, void **o) {
    const unsigned char *b = (const unsigned char *)r;
    ct_dd_note('I', 8, (unsigned long)b[0] | (unsigned long)b[1] << 8 | (unsigned long)b[2] << 16 | (unsigned long)b[3] << 24);
    return ct_do_qi(t, r, o);
}
static ULONG STDMETHODCALLTYPE ct_do_ref(IDataObject *t) {
    (void)t;
    return 1;
}
static HRESULT STDMETHODCALLTYPE ct_do_no(IDataObject *t) {
    (void)t;
    return E_NOTIMPL;
}
/// GetData: E_NOTIMPL, as ct_do_no answers, with the call noted.
static HRESULT STDMETHODCALLTYPE ct_do_gd(IDataObject *t, FORMATETC *f, STGMEDIUM *m) {
    (void)t;
    (void)f;
    (void)m;
    ct_dd_note('G', 0, 0);
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE ct_do_enum(IDataObject *t, DWORD d, IEnumFORMATETC **e) {
    (void)t;
    ct_dd_note('E', 0, d);
    *e = 0;
    return E_NOTIMPL;
}
/// The FORMATETC of the start's first QueryGetData, and how many came.
static FORMATETC ct_dd_fe;
static int ct_dd_qgd;
/// Every QueryGetData's FORMATETC, up to CT_DD_QGD_MAX (observation only).
#define CT_DD_QGD_MAX 8
static FORMATETC ct_dd_fes[CT_DD_QGD_MAX];
static HRESULT STDMETHODCALLTYPE ct_do_qgd(IDataObject *t, FORMATETC *f) {
    (void)t;
    ct_dd_note('Q', 0, 0);
    if (ct_dd_qgd < CT_DD_QGD_MAX && f)
        ct_dd_fes[ct_dd_qgd] = *f;
    if (!ct_dd_qgd++ && f)
        ct_dd_fe = *f;
    return DV_E_FORMATETC;
}
static IDataObjectVtbl ct_do_vt;
static IDataObject ct_do = {&ct_do_vt};
static volatile LONG ct_dd_done;
static DWORD WINAPI ct_dd_guard(void *tid) {
    for (int i = 0; i < 100 && !ct_dd_done; i++)
        Sleep(50);
    if (!ct_dd_done)
        PostThreadMessageW((DWORD)(DWORD_PTR)tid, WM_QUIT, 0, 0);
    return 0;
}

/// The drag start's data-object calls, as observe lines (no verdict): one
/// "dd-qgd.<n>" line per QueryGetData (from 1, at most CT_DD_QGD_MAX; the
/// format's registered name in ASCII, "?" for a space or any other
/// character, or "none"), the call order before the first QueryContinueDrag ("dd-calls", "-" for
/// none, a last ",..." when the record filled) and the QueryGetData count.
static void ct_dd_observe(void) {
    typedef int(WINAPI * name_t)(UINT, LPWSTR, int);
    HMODULE u = GetModuleHandleW(L"user32.dll");
    name_t get_name = u ? (name_t)(void *)GetProcAddress(u, "GetClipboardFormatNameW") : 0;
    for (int i = 0; i < ct_dd_qgd && i < CT_DD_QGD_MAX; i++) {
        const FORMATETC *f = &ct_dd_fes[i];
        char b[200];
        unsigned k = 0;
        out("observe controls dd-qgd.");
        dec(i + 1);
        out(" cf=0x");
        for (int d = 3; d >= 0; d--)
            b[k++] = "0123456789abcdef"[(f->cfFormat >> (4 * d)) & 15];
        b[k] = 0;
        out(b);
        out(" name=");
        WCHAR w[64];
        int n = get_name ? get_name(f->cfFormat, w, 64) : 0;
        if (n <= 0)
            out("none");
        else {
            for (k = 0; k < (unsigned)n && k < sizeof b - 1; k++)
                b[k] = w[k] > 0x20 && w[k] < 0x7F ? (char)w[k] : '?';
            b[k] = 0;
            out(b);
        }
        out(f->ptd ? " ptd=set" : " ptd=NULL");
        out(" aspect=");
        dec(f->dwAspect);
        out(" lindex=");
        dec(f->lindex);
        out(" tymed=");
        dec(f->tymed);
        out("\n");
    }
    out("observe controls dd-calls ");
    out(ct_dd_seq_n ? ct_dd_seq : "-");
    out(ct_dd_seq_full ? ",..." : "");
    out("\nobserve controls dd-qgd-count ");
    dec(ct_dd_qgd);
    out("\n");
}

static void ct_dragdrop(void) {
    HMODULE ole = LoadLibraryW(L"ole32.dll");
    typedef HRESULT(WINAPI * init_t)(void *);
    typedef void(WINAPI * uninit_t)(void);
    typedef HRESULT(WINAPI * dd_t)(IDataObject *, IDropSource *, DWORD, DWORD *);
    init_t init = ole ? (init_t)(void *)GetProcAddress(ole, "OleInitialize") : 0;
    uninit_t uninit = ole ? (uninit_t)(void *)GetProcAddress(ole, "OleUninitialize") : 0;
    dd_t dd = ole ? (dd_t)(void *)GetProcAddress(ole, "DoDragDrop") : 0;
    if (!init || !uninit || !dd) {
        ct_fail_s("dd-ole32", "absent", "loaded");
        ct_end("dragdrop");
        return;
    }
    void **v = (void **)&ct_do_vt;
    for (unsigned i = 0; i < sizeof ct_do_vt / sizeof(void *); i++)
        v[i] = (void *)ct_do_no;
    ct_do_vt.QueryInterface = ct_do_qi_noted;
    ct_do_vt.AddRef = ct_do_ref;
    ct_do_vt.Release = ct_do_ref;
    ct_do_vt.GetData = ct_do_gd;
    ct_do_vt.EnumFormatEtc = ct_do_enum;
    ct_do_vt.QueryGetData = ct_do_qgd;
    init(0);
    ct_key(VK_LBUTTON, 1);
    ct_pump(50);
    PostMessageW(ct_p, WM_MOUSEMOVE, MK_LBUTTON, ct_pt(60, 150));
    ct_dd_done = 0;
    HANDLE g = CreateThread(0, 0, ct_dd_guard, (void *)(DWORD_PTR)GetCurrentThreadId(), 0, 0);
    DWORD eff = 0x55;
    HRESULT hr = dd((IDataObject *)&ct_do, &ct_ds, DROPEFFECT_COPY | DROPEFFECT_MOVE, &eff);
    ct_dd_done = 1;
    WaitForSingleObject(g, 10000);
    CloseHandle(g);
    MSG q;
    while (PeekMessageW(&q, 0, WM_QUIT, WM_QUIT, PM_REMOVE))
        ;
    ct_key(VK_LBUTTON, 0);
    // r5 t-dd-*: ds.qcd:0,0x1 first; dd-counts-still-over-b: the calls go
    // on while still; dd-drop-on-source: DROP with no target, effect 0,
    // GiveFeedback once.
    ct_is("dd-first-keys (MK_LBUTTON)", ct_dd_keys & MK_LBUTTON, MK_LBUTTON);
    ct_is("dd-calls-while-still", ct_dd_calls, 6);
    ct_is("dd-drop-without-target-hr", (unsigned)hr, 0x40100);
    ct_is("dd-drop-without-target-effect", eff, 0);
    ct_is("dd-feedback-without-target", ct_dd_gf, 1);
    // The start's first QueryGetData's FORMATETC, as controls run r3
    // (run 47557822114) shows it on Windows: no target device,
    // DVASPECT_CONTENT, every page (-1) and TYMED_HGLOBAL. Its format is
    // CF_HDROP, as controls run r4 (run 47625263939, `dd-qgd.1 cf=0x000f`)
    // shows it, the drag's only QueryGetData there (D725).
    ct_is("dd-querygetdata", ct_dd_qgd >= 1, 1);
    ct_is("dd-querygetdata-format", ct_dd_fe.cfFormat, CF_HDROP);
    ct_is("dd-querygetdata-no-device", ct_dd_fe.ptd == 0, 1);
    ct_is("dd-querygetdata-aspect", ct_dd_fe.dwAspect, DVASPECT_CONTENT);
    ct_is("dd-querygetdata-lindex", ct_dd_fe.lindex, -1);
    ct_is("dd-querygetdata-tymed", ct_dd_fe.tymed, TYMED_HGLOBAL);
    ct_dd_observe();
    uninit();
    ct_end("dragdrop");
}

static void controls(void) {
    WNDCLASSW wc;
    for (unsigned i = 0; i < sizeof wc; i++)
        ((char *)&wc)[i] = 0;
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = ct_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1);
    wc.lpszClassName = L"m9_mouse_raw_controls";
    RegisterClassW(&wc);
    ct_p = CreateWindowExW(0, L"m9_mouse_raw_controls", L"m9_mouse_raw controls", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                           60, 60, 480, 330, 0, 0, GetModuleHandleW(0), 0);
    ShowWindow(ct_p, SW_SHOW);
    ct_pump(200);
    ct_buttons();
    ct_edits();
    ct_lists();
    ct_combo();
    ct_scrollbars();
    ct_dragdrop();
    DestroyWindow(ct_p);
    out(ct_failures ? "m9 mouse raw controls: fail\n" : "m9 mouse raw controls: pass\n");
    ExitProcess((UINT)(ct_failures > 255 ? 255 : ct_failures));
}

// ------------------------------------------------------------ entry

/// Is `w` a word of the command line? Then the index after it, else 0.
static int word_at(const char *w) {
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && i && cl[i - 1] == ' ')
            return (int)(i + j);
    }
    return 0;
}

/// The seconds after `hands`: 300 when none is given; 0 prints the usage
/// only.
static DWORD number_at(int at) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    if (cl[at] < '0' || cl[at] > '9')
        return 300;
    DWORD v = 0;
    while (cl[at] >= '0' && cl[at] <= '9')
        v = v * 10 + (DWORD)(cl[at++] - '0');
    return v;
}

void entry(void) {
#ifdef M9_MOUSE_CONTROLS
    // m9_mouse_controls.exe: the replay alone, with no arguments, so the
    // native runner (which passes none) runs it as its own case.
    controls();
#endif
    int at = word_at("hands");
    if (at) {
        hands(number_at(at));
        ExitProcess(0);
    }
    if (word_at("--no-display"))
        nodisplay();
    if (word_at("controls"))
        controls();
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    session_rules();
    compare();
    extra();
    out(failures ? "m9 mouse raw: fail\n" : "m9 mouse raw: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
