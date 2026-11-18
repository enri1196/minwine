// Shared by the M9 follow-up fixtures of 2026-11-17 (m9_wnd_state.c,
// m9_timerqueue.c, m9_npipe_id.c, m9_shell_idlist.c, m9_apc_ex.c), after
// Task 23's m9_msg.c: run the native probe beside the fixture, then compare
// every "observe" line a native run printed (NATIVE, embedded unedited)
// with the line of the same key the probe prints here. A line follows a
// stated rule instead of an exact match where the fixture's RULES says so.
//
// The including file defines, before including this header:
// - PROBE_EXE, the probe's file name as a wide string literal;
// - NATIVE[], the native run's stdout, NUL-terminated;
// - RULES[], {key prefix, rule} pairs ending with {0, 0}; a prefix ending
//   in a space also matches the key alone;
// - `static int rule_match(int rule, const char *got, unsigned gn, const
//   char *want, unsigned wn)` for its rules other than SKIP (the values
//   after the keys).
// Output: "FAIL <line> | want <native line>" per difference, "<family>:
// ok|fail" per family, then the caller's verdict line; the exit code is the
// failures (at most 255).

#include "k32.h"

#define SKIP 1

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

/// The value after the key.
static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

static int rule_of(const char *line, unsigned n) {
    unsigned st;
    unsigned kn = key_at(line, n, &st);
    if (!kn)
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

static int matches(const char *got, unsigned gn, const char *want, unsigned wn, int rule) {
    if (rule == 0)
        return same_n(got, gn, want, wn);
    unsigned gv, wv;
    const char *g = value_of(got, gn, &gv);
    const char *w = value_of(want, wn, &wv);
    return rule_match(rule, g, gv, w, wv);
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

static char got[1 << 20];
static unsigned got_n;

/// Run the probe beside this exe; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 64];
    WCHAR *d = cmd;
    *d++ = '"';
    DWORD n = GetModuleFileNameW(0, d, MAX_PATH);
    while (n && d[n - 1] != '\\')
        n--;
    const WCHAR *probe = PROBE_EXE;
    for (unsigned i = 0; probe[i]; i++)
        d[n++] = probe[i];
    d[n++] = '"';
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

/// The next line of `s` from `*at`: its start and length (without CR).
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
static void compare(const char *name) {
    run_name = name;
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
            end_family();
            unsigned k = 0;
            for (unsigned i = xs + 6; i < xs + xk && k < 60; i++)
                family_name[k++] = x[i];
            family_name[k] = 0;
            continue;
        }
        int rule = rule_of(x, xn);
        if (rule == SKIP)
            continue;
        // The line of the same key, searched from where the last one was
        // found (the runs print in the same order), then from the start.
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
            out("FAIL ");
            out(name);
            out(" ");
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

/// Run the probe and compare; "<verdict>: pass|fail"; exits with the
/// failure count.
static void probe_fixture(const char *verdict) {
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare("probe");
    out(verdict);
    out(failures ? ": fail\n" : ": pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
