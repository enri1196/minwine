// What P06's programs share (D1171): kernel32's functions looked up by name,
// so that a missing export is a line of the output, and the checks' counting.
#ifndef M11_B_P06_H
#define M11_B_P06_H
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

static int fails;

static __attribute__((unused)) void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static __attribute__((unused)) void observe(const char *what, long long value) {
    printf("observe %s: %lld\n", what, value);
}

static __attribute__((unused)) void observe_text(const char *what, const WCHAR *text) {
    printf("observe %s: %ls\n", what, text);
}

static __attribute__((unused)) FARPROC proc_of(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA("kernel32.dll"), name);
    if (!p) {
        printf("export %s: FAIL\n", name);
        fflush(stdout);
        ExitProcess(2);
    }
    return p;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(WINAPI *name##_t)(__VA_ARGS__);                                                                        \
    name##_t name = (name##_t)(void *)proc_of(#name)

/// The call fails (returns 0) with the last error `want`.
#define FAILS(call, want) (SetLastError(0xdead), (call) == 0 && GetLastError() == (want))

/// The text of `call`, which writes `buf` of 128 characters, is `want`.
#define TEXT_IS(call, want) (memset(buf, 0xAA, sizeof buf), (call) == (int)wcslen(want) + 1 && wcscmp(buf, want) == 0)
#endif
