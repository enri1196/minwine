// Shared by the benchmarks that start child processes: the program starts
// its own exe again with a role word after its quoted path. Every child is
// waited for, its exit code checked and both handles closed, so a run
// leaves no process behind (the prefix-wide process ids of D532 to D537).
// Names a run creates carry the parent's process id.

#include "bench.h"

static WCHAR bench_cmd[MAX_PATH + 64];

/// The arguments after the program's own path in the command line: "" for
/// the harness's launch, the role and its operands for a child.
__attribute__((unused)) static const WCHAR *bench_args(void) {
    const WCHAR *s = GetCommandLineW();
    while (*s == L' ' || *s == L'\t')
        s++;
    if (*s == L'"') {
        s++;
        while (*s && *s != L'"')
            s++;
        if (*s)
            s++;
    } else {
        while (*s && *s != L' ' && *s != L'\t')
            s++;
    }
    while (*s == L' ' || *s == L'\t')
        s++;
    return s;
}

/// Whether `s` starts with the word `w`; `*rest` is what follows its space.
__attribute__((unused)) static int bench_word(const WCHAR *s, const WCHAR *w, const WCHAR **rest) {
    while (*w)
        if (*s++ != *w++)
            return 0;
    if (*s && *s != L' ')
        return 0;
    while (*s == L' ')
        s++;
    *rest = s;
    return 1;
}

/// `prefix` followed by `v` in hex, into `d`; returns the end.
static WCHAR *bench_hex_name(WCHAR *d, const WCHAR *prefix, DWORD v) {
    while (*prefix)
        *d++ = *prefix++;
    for (int i = 28; i >= 0; i -= 4)
        *d++ = L"0123456789abcdef"[(v >> i) & 15];
    *d = 0;
    return d;
}

__attribute__((unused)) static DWORD bench_parse_hex(const WCHAR *s) {
    DWORD v = 0;
    for (int i = 0; i < 8; i++, s++) {
        if (*s >= L'0' && *s <= L'9')
            v = v * 16 + (DWORD)(*s - L'0');
        else if (*s >= L'a' && *s <= L'f')
            v = v * 16 + (DWORD)(*s - L'a' + 10);
        else
            bench_fail("child operand");
    }
    return v;
}

/// The command line `"<own path>" <role> <parent pid in hex>` in
/// `bench_cmd` (the pid is left out when `with_pid` is 0).
__attribute__((unused)) static void bench_child_command(const WCHAR *role, int with_pid) {
    static WCHAR path[MAX_PATH];
    DWORD n = GetModuleFileNameW(0, path, MAX_PATH);
    if (!n || n >= MAX_PATH)
        bench_fail("GetModuleFileNameW");
    WCHAR *d = bench_cmd;
    *d++ = L'"';
    for (DWORD i = 0; i < n; i++)
        *d++ = path[i];
    *d++ = L'"';
    *d++ = L' ';
    while (*role)
        *d++ = *role++;
    *d = 0;
    if (with_pid) {
        *d++ = L' ';
        bench_hex_name(d, L"", GetCurrentProcessId());
    }
}

/// Start the command in `bench_cmd`.
__attribute__((unused)) static void bench_spawn(PROCESS_INFORMATION *pi) {
    static STARTUPINFOW si;
    si.cb = sizeof si;
    if (!CreateProcessW(0, bench_cmd, 0, 0, FALSE, 0, 0, 0, &si, pi))
        bench_fail("CreateProcessW");
}

/// Wait for a child, check its exit code and close both handles.
__attribute__((unused)) static void bench_reap(PROCESS_INFORMATION *pi, DWORD code) {
    DWORD got = 0;
    if (WaitForSingleObject(pi->hProcess, 30000) != WAIT_OBJECT_0 || !GetExitCodeProcess(pi->hProcess, &got)
        || got != code)
        bench_fail("child exit");
    if (!CloseHandle(pi->hThread) || !CloseHandle(pi->hProcess))
        bench_fail("CloseHandle");
}
