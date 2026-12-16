// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// D745: the lookup-miss log. The case runs with the host variable
// MINWINE_LOOKUP_MISSES=lookup-misses, a file in minwine's working
// directory, which is C:\work's host directory in a conformance run.
//
// - GetProcAddress misses by name and by ordinal in kernel32.dll (a DLL
//   minwine ships) and by name in wldap32.dll (an absent DLL, D735; it
//   was winspool.drv until comdlg32's slice 2 made that a guest DLL, then
//   iphlpapi.dll until D907 made that one a guest DLL) are
//   answered as before: NULL with ERROR_PROC_NOT_FOUND or
//   ERROR_INVALID_ORDINAL.
// - Each is named once in the log, in order, as "pid <n>: dll!name",
//   "dll!#ordinal", the absent DLL's with " (absent DLL, D735)"; a miss
//   repeated is not written again; a lookup that succeeds is not written.
// - The program deletes the log at the end, so C:\work stays empty. The
//   case's stderr-lacks lines check that nothing reaches stderr.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. The log is minwine's
// own diagnostic (no Windows counterpart), so there are no goldens.

#include "k32.h"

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

static int starts(const char *s, const char *p) {
    while (*p)
        if (*s++ != *p++)
            return 0;
    return 1;
}

static int line_is(const char *a, int n, const char *b) {
    int i = 0;
    for (; i < n && b[i]; i++)
        if (a[i] != b[i])
            return 0;
    return i == n && !b[i];
}

static char log_text[4096];

/// Line `k` of the log after its "pid <digits>: " prefix, or NULL.
static const char *line_after_pid(int k, int *len) {
    const char *p = log_text;
    for (int i = 0; i < k; i++) {
        while (*p && *p != '\n')
            p++;
        if (!*p)
            return 0;
        p++;
    }
    if (!starts(p, "pid "))
        return 0;
    p += 4;
    if (*p < '0' || *p > '9')
        return 0;
    while (*p >= '0' && *p <= '9')
        p++;
    if (!starts(p, ": "))
        return 0;
    p += 2;
    int n = 0;
    while (p[n] && p[n] != '\n')
        n++;
    *len = n;
    return p;
}

static void expect_line(const char *name, int k, const char *want) {
    int n = 0;
    const char *l = line_after_pid(k, &n);
    expect(name, l != 0 && line_is(l, n, want), 1);
}

void entry(void) {
    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    expect("k32", k32 != 0, 1);

    SetLastError(0);
    expect("name-null", (long long)GetProcAddress(k32, "MinwineNoSuchExport"), 0);
    expect("name-error", GetLastError(), ERROR_PROC_NOT_FOUND);
    SetLastError(0);
    expect("ordinal-null", (long long)GetProcAddress(k32, (LPCSTR)(ULONG_PTR)65000), 0);
    expect("ordinal-error", GetLastError(), ERROR_INVALID_ORDINAL);
    // Found: not a miss.
    expect("found", GetProcAddress(k32, "GetTickCount") != 0, 1);
    // Repeated: written once.
    expect("again-null", (long long)GetProcAddress(k32, "MinwineNoSuchExport"), 0);

    HMODULE ip = LoadLibraryA("wldap32.dll");
    expect("absent-load", ip != 0, 1);
    SetLastError(0);
    expect("absent-null", (long long)GetProcAddress(ip, "ldap_initW"), 0);
    expect("absent-error", GetLastError(), ERROR_PROC_NOT_FOUND);

    HANDLE f = CreateFileA("C:\\work\\lookup-misses", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                           0, OPEN_EXISTING, 0, 0);
    expect("log-open", f != INVALID_HANDLE_VALUE, 1);
    DWORD got = 0;
    if (f != INVALID_HANDLE_VALUE) {
        expect("log-read", ReadFile(f, log_text, sizeof log_text - 1, &got, 0), 1);
        CloseHandle(f);
    }
    log_text[got] = 0;
    expect_line("line-0", 0, "kernel32.dll!MinwineNoSuchExport");
    expect_line("line-1", 1, "kernel32.dll!#65000");
    expect_line("line-2", 2, "wldap32.dll!ldap_initW (absent DLL, D735)");
    int lines = 0;
    for (DWORD i = 0; i < got; i++)
        lines += log_text[i] == '\n';
    expect("lines", lines, 3);
    expect("log-delete", DeleteFileA("C:\\work\\lookup-misses"), 1);

    out(failures ? "t46 lookup misses: failures\n" : "t46 lookup misses: ok\n");
    ExitProcess(failures);
}
