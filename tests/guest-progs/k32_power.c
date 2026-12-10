// level: crt
//
// M9 Task 46 (D436): SetThreadExecutionState and GetSystemPowerStatus,
// which Chocolate Doom's SDL2.dll imports (SumatraPDF imports the first),
// self-checking against what Learn documents. Wine 11.22 keeps one state
// for the process and checks no flags, so the case has no goldens.
// - SetThreadExecutionState returns the calling thread's previous state;
//   a thread starts with ES_CONTINUOUS alone; a call without
//   ES_CONTINUOUS resets the idle timers and leaves the state; another
//   thread has its own state; ES_USER_PRESENT ("not supported"), an
//   unknown bit and ES_AWAYMODE_REQUIRED without ES_CONTINUOUS fail with
//   NULL and change nothing.
// - GetSystemPowerStatus succeeds and its fields are consistent: the
//   values Learn lists, 255 / 0xFFFFFFFF where unknown, no battery
//   meaning no percentage or times, the flag matching the percentage, no
//   remaining time on AC. The values depend on the host: none is printed.
// Output: "<check>: ok|FAIL ...", "k32 power: pass|fail"; the exit code is
// the failures.
#include <stdio.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok, unsigned long got) {
    printf("%s: %s", what, ok ? "ok" : "FAIL");
    if (!ok)
        printf(" (got 0x%lx)", got);
    printf("\n");
    fails += !ok;
}

// An EXECUTION_STATE by its flags' names, "|"-joined; bits with no name
// in hex ("0x0" for none).
static const char *es_name(EXECUTION_STATE s) {
    static const struct {
        EXECUTION_STATE bit;
        const char *name;
    } flags[] = {{ES_CONTINUOUS, "ES_CONTINUOUS"},
                 {ES_SYSTEM_REQUIRED, "ES_SYSTEM_REQUIRED"},
                 {ES_DISPLAY_REQUIRED, "ES_DISPLAY_REQUIRED"},
                 {ES_USER_PRESENT, "ES_USER_PRESENT"},
                 {ES_AWAYMODE_REQUIRED, "ES_AWAYMODE_REQUIRED"}};
    static char b[2][128];
    static unsigned n;
    char *p = b[n++ & 1];
    size_t at = 0;
    p[0] = 0;
    for (unsigned i = 0; i < sizeof flags / sizeof *flags; i++)
        if (s & flags[i].bit) {
            at += snprintf(p + at, sizeof b[0] - at, "%s%s", at ? "|" : "", flags[i].name);
            s &= ~flags[i].bit;
        }
    if (s || !at)
        snprintf(p + at, sizeof b[0] - at, "%s0x%lx", at ? "|" : "", (unsigned long)s);
    return p;
}

// check() for an EXECUTION_STATE: a failure names the flags it got.
static void check_es(const char *what, int ok, EXECUTION_STATE got) {
    printf("%s: %s", what, ok ? "ok" : "FAIL");
    if (!ok)
        printf(" (got %s)", es_name(got));
    printf("\n");
    fails += !ok;
}

static DWORD other_first, other_second;

static DWORD WINAPI other(void *p) {
    (void)p;
    other_first = SetThreadExecutionState(ES_CONTINUOUS);
    SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
    other_second = SetThreadExecutionState(ES_CONTINUOUS);
    return 0;
}

static void execution_state(void) {
    EXECUTION_STATE r = SetThreadExecutionState(ES_CONTINUOUS);
    check_es("first-call", r == ES_CONTINUOUS, r);
    r = SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    check_es("set-continuous", r == ES_CONTINUOUS, r);
    r = SetThreadExecutionState(ES_SYSTEM_REQUIRED);
    check_es("one-off-returns-state", r == (ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED), r);
    r = SetThreadExecutionState(ES_DISPLAY_REQUIRED);
    check_es("one-off-keeps-state", r == (ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED), r);

    HANDLE t = CreateThread(NULL, 0, other, NULL, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    check_es("other-thread-own-state", other_first == ES_CONTINUOUS, other_first);
    check_es("other-thread-set", other_second == (ES_CONTINUOUS | ES_SYSTEM_REQUIRED), other_second);

    EXECUTION_STATE bad[] = {ES_USER_PRESENT, ES_CONTINUOUS | ES_USER_PRESENT,
                             ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_USER_PRESENT, ES_AWAYMODE_REQUIRED, 0x100,
                             ES_CONTINUOUS | 0x20};
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; i++) {
        char name[128];
        snprintf(name, sizeof name, "refused-%s", es_name(bad[i]));
        r = SetThreadExecutionState(bad[i]);
        check_es(name, r == 0, r);
    }
    r = SetThreadExecutionState(ES_CONTINUOUS | ES_AWAYMODE_REQUIRED | ES_SYSTEM_REQUIRED);
    check_es("refused-changed-nothing", r == (ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED), r);
    r = SetThreadExecutionState(ES_CONTINUOUS);
    check_es("away-mode-kept", r == (ES_CONTINUOUS | ES_AWAYMODE_REQUIRED | ES_SYSTEM_REQUIRED), r);
    r = SetThreadExecutionState(ES_CONTINUOUS);
    check_es("cleared", r == ES_CONTINUOUS, r);
}

static void power_status(void) {
    SYSTEM_POWER_STATUS s;
    memset(&s, 0x77, sizeof s);
    BOOL ok = GetSystemPowerStatus(&s);
    check("status-succeeds", ok == TRUE, ok);
    check("ac-line-value", s.ACLineStatus == 0 || s.ACLineStatus == 1 || s.ACLineStatus == 255, s.ACLineStatus);
    check("system-status-value", s.SystemStatusFlag == 0 || s.SystemStatusFlag == 1, s.SystemStatusFlag);
    BYTE f = s.BatteryFlag, p = s.BatteryLifePercent;
    int flag_ok;
    if (f == 255)
        flag_ok = 1;
    else if (f & 128)
        flag_ok = f == 128 && p == 255 && s.BatteryLifeTime == (DWORD)-1 && s.BatteryFullLifeTime == (DWORD)-1;
    else
        flag_ok = (f & ~15) == 0 && p <= 100 && ((f & 1) != 0) == (p > 66) && ((f & 2) != 0) == (p < 33) &&
                  ((f & 4) != 0) == (p < 5);
    check("battery-flag-consistent", flag_ok, f | (p << 8));
    check("percent-value", p <= 100 || p == 255, p);
    check("no-remaining-time-on-ac", s.ACLineStatus != 1 || s.BatteryLifeTime == (DWORD)-1, s.BatteryLifeTime);
}

int main(void) {
    execution_state();
    power_status();
    printf("k32 power: %s\n", fails ? "fail" : "pass");
    return fails > 255 ? 255 : fails;
}
