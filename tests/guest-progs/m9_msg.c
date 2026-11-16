// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 23 (D329 to D334): window messages, self-checking. It runs the
// native probe (m9_msg_probe.exe, beside it) and compares every line it
// prints with the line of the same name native run r2 printed on Windows
// Server 2025 (build 10.0.26100.33674; run 43882775295, built from
// cc803de), embedded unedited from
// docs/m9-evidence/task23-msg-probe-r2-windows/m9_msg_probe-stdout.txt. So
// every expected value is one a native run printed. Lines follow a stated
// rule instead of an exact match where a native value is not the program's
// own or minwine differs on purpose:
// - SKIP: messages Windows' own windows send and post to a probe thread
//   (WM_DWMNCRENDERINGCHANGED 0x31F after a callback send, the queue bits
//   after a window was shown, a sent message after a peek); values that
//   differ between native runs: a 10 ms timer after its removal (r1 0, r2
//   0x100000), the same timer looked at twice in a row and the time its
//   procedure gets against its message's (r2 and r3, run 43887838739), how
//   soon a MsgWait wakes for sent work (r1 <100ms, r2 100ms-1s), whether
//   a callback's result comes during the next send or at the next peek
//   (r1 to r3 during, fixture run r2's probe after, run 43890992943); a 1 s
//   MsgWait timeout read with the guest tick count, which can lag a tick,
//   at the 1 s class boundary; the register a void timer procedure leaves
//   for DispatchMessage; an STA's CoWaitForMultipleHandles with
//   COWAIT_INPUTAVAILABLE, which never returned on Windows (D333 follows
//   Microsoft's documentation), and with COWAIT_DISPATCH_CALLS |
//   COWAIT_DISPATCH_WINDOW_MESSAGES, whose posted and thread messages
//   Windows dispatched in two of ten native samples (fixture runs r3 and
//   r4) when its own windows' new messages woke the wait (D333);
// - PAINTBIT: of a GetQueueStatus answer, only QS_PAINT in both words.
// Output: "FAIL <line> | want <r2 line>" for a difference, "<family>:
// ok|fail" per family, "m9 msg: pass|fail"; the exit code is the failures
// (at most 255).

#include "k32.h"

#define SKIP 1
#define PAINTBIT 2

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"cross-callback-before-peek ", SKIP},
    {"cross-callback-after-peek", SKIP},
    {"cross-msgwait-send-span ", SKIP},
    {"cross-msgwait-post-only-span ", SKIP},
    {"queue-window-shown ", PAINTBIT},
    {"queue-sent-peeked ", SKIP},
    {"queue-timer-removed ", SKIP},
    {"timer-proc-dispatch ", SKIP},
    {"timer-coalesced-right-after ", SKIP},
    {"timer-proc-time ", SKIP},
    {"family-timeout-com-inputavailable", SKIP},
    {"com-dispatched-sta-calls-window ", SKIP},
    {"com-dispatched-sta-event-later ", SKIP},
    {"com-left-sta-thread-message ", SKIP},
    {0, 0},
};

/// Native run r2's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task23-msg-probe-r2-windows/m9_msg_probe-stdout.txt"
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
        // A prefix ending in a space also matches the key at the end.
        if (p[i] == ' ' && !p[i + 1] && st + i == n)
            return RULES[r].rule;
    }
    return 0;
}

static int same_n(const char *a, unsigned an, const char *b, unsigned bn) {
    if (an != bn)
        return 0;
    for (unsigned i = 0; i < an; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// The value after the key.
static const char *value_of(const char *s, unsigned n, unsigned *vn) {
    unsigned st;
    unsigned kn = key_at(s, n, &st);
    unsigned v = st + kn + (st + kn < n ? 1 : 0);
    *vn = n - v;
    return s + v;
}

static unsigned long long hexval(const char *s, unsigned n) {
    unsigned long long v = 0;
    unsigned i = (n > 1 && s[0] == '0' && s[1] == 'x') ? 2 : 0;
    for (; i < n; i++) {
        char c = s[i];
        int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (d < 0)
            break;
        v = v * 16 + (unsigned)d;
    }
    return v;
}

static int matches(const char *got, unsigned gn, const char *want, unsigned wn, int rule) {
    if (rule == 0)
        return same_n(got, gn, want, wn);
    unsigned gv, wv;
    const char *g = value_of(got, gn, &gv);
    const char *w = value_of(want, wn, &wv);
    if (rule == PAINTBIT)
        return (hexval(g, gv) & 0x00200020) == (hexval(w, wv) & 0x00200020);
    return 1;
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

/// Run the probe beside this exe in fixture mode; its output into `got`.
static DWORD run_probe(void) {
    static WCHAR cmd[MAX_PATH + 32];
    WCHAR *d = cmd;
    *d++ = '"';
    DWORD n = GetModuleFileNameW(0, d, MAX_PATH);
    while (n && d[n - 1] != '\\')
        n--;
    const WCHAR *probe = L"m9_msg_probe.exe\"";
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

/// Compare one probe run with the native lines.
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

void entry(void) {
    DWORD code = run_probe();
    if (code != 0) {
        failures++;
        out("FAIL probe-exit ");
        hex(code);
        out(" | want 0x0\n");
    }
    compare("probe");
    out(failures ? "m9 msg: fail\n" : "m9 msg: pass\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
