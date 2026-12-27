// Shared by the P13 programs (M11, D1316, D1317): named result lines and an
// exit code of the number of failures.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int failures;
static void check(const char *name, int ok) {
    printf("%s: %s\n", name, ok ? "yes" : "NO");
    fflush(stdout);
    failures += !ok;
}
/// A check that Windows answered otherwise in native run r2 (52106714478,
/// D1419), and why or how is not known, or that asks for what is minwine's own;
/// the last error is shown for a later run.
static __attribute__((unused)) void minwine_own(const char *name, int ok) {
    char line[200];
    DWORD e = GetLastError();
    snprintf(line, sizeof line, "%s (minwine's own, error %lu)", name, e);
    check(line, ok);
}
/// A check that needs a person's desktop: run r2 had none with the input.
static __attribute__((unused)) void at_a_desktop(const char *name, int ok) {
    char line[200];
    snprintf(line, sizeof line, "%s (at a person's desktop)", name);
    check(line, ok);
}
/// `check`, with the value when it is not the one expected.
static __attribute__((unused)) void is(const char *name, unsigned long long got, unsigned long long want) {
    if (got != want) printf("%s: got %llu (%#llx), wanted %llu\n", name, got, got, want);
    check(name, got == want);
}
/// Run the thread's messages for `ms`, or until `*done`.
static __attribute__((unused)) void run_for(DWORD ms, const volatile int *done) {
    DWORD start = GetTickCount(), spent;
    while (!(done && *done) && (spent = GetTickCount() - start) < ms) {
        MSG m;
        MsgWaitForMultipleObjectsEx(0, NULL, ms - spent < 20 ? ms - spent : 20, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
}
/// Start this program again with `arguments`.
static __attribute__((unused)) HANDLE again(const char *arguments) {
    char path[MAX_PATH], line[MAX_PATH + 200];
    GetModuleFileNameA(NULL, path, sizeof path);
    snprintf(line, sizeof line, "\"%s\" %s", path, arguments);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}
