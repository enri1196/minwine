// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 08 follow-up (D345, D346): the ANSI waitable timers,
// NtQueryTimer, NtSetTimerEx, the timer2 family, NtSetTimerResolution and
// the timer queues (Rtl* and kernel32), self-checking. It runs the native
// probe (m9_timer_probe.exe, beside it) and compares every line it prints
// with the line of the same name native run r4 printed on Windows Server
// 2025 (run 44082599385, built from a080bbb), embedded unedited from
// docs/m9-evidence/task08-timer-probe-r4-windows/m9_timer_probe-stdout.txt.
// So every expected value is one a native run printed. Rules instead of an
// exact match:
// - SKIP: a query right after a 1 ms set, whose sign changed between
//   native runs (r1 positive, r3 negative);
// - STATUS: the resolution lines whose "current" value is the machine's
//   (other processes' requests on Windows, D345), compared by status only;
// - NEAR: callback counts of a 20 ms period over 150 ms or 300 ms (r2 14,
//   r3 15), within 2.
// Output: "FAIL <line> | want <r4 line>" for a difference, "<family>:
// ok|fail" per family, "m9 timerqueue: pass|fail"; the exit code is the
// failures (at most 255).

#define PROBE_EXE L"m9_timer_probe.exe"
#define R_STATUS 2
#define R_NEAR 3

static const struct {
    const char *prefix;
    int rule;
} RULES[] = {
    {"query-after-setex-period ", 1},
    {"res-release-unset ", R_STATUS},
    {"res-set-10s ", R_STATUS},
    {"res-release-1 ", R_STATUS},
    {"res-release-2 ", R_STATUS},
    {"res-release-3 ", R_STATUS},
    {"qc-onlyonce-change-count ", R_NEAR},
    {"q-flags-only-once ", R_NEAR},
    {0, 0},
};

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn);

/// Native run r4's stdout, unedited.
static const char NATIVE[] = {
#embed "../../docs/m9-evidence/task08-timer-probe-r4-windows/m9_timer_probe-stdout.txt"
    , 0};

#include "probecmp.h"

/// The first space-separated token's length.
static unsigned first_token(const char *s, unsigned n) {
    unsigned i = 0;
    while (i < n && s[i] != ' ')
        i++;
    return i;
}

/// The number after the last '=' or space.
static long last_number(const char *s, unsigned n) {
    unsigned i = n;
    while (i > 0 && s[i - 1] != ' ' && s[i - 1] != '=')
        i--;
    long v = 0;
    for (; i < n && s[i] >= '0' && s[i] <= '9'; i++)
        v = v * 10 + (s[i] - '0');
    return v;
}

static int rule_match(int rule, const char *g, unsigned gn, const char *w, unsigned wn) {
    if (rule == R_STATUS) {
        unsigned a = first_token(g, gn), b = first_token(w, wn);
        return same_n(g, a, w, b);
    }
    if (rule == R_NEAR) {
        long a = last_number(g, gn), b = last_number(w, wn);
        return a - b <= 2 && b - a <= 2;
    }
    return same_n(g, gn, w, wn);
}

void entry(void) {
    probe_fixture("m9 timerqueue");
}
