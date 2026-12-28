// What the programs of the typing of the COM DLLs share (M11, D1481, D1482):
// each part in a process of its own, which has twenty seconds; threads that do
// two things at one moment.
#ifndef M11_TYPED_H
#define M11_TYPED_H
#include "m11_b_p14.h"

static UNUSED void expect(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    if (!ok) InterlockedIncrement((LONG *)&fails);
}
/// Run what a hook holds, once.
static UNUSED void once(void (**hook)(void)) {
    void (*f)(void) = *hook;
    *hook = NULL;
    if (f) f();
}

static UNUSED HANDLE event(void) { return CreateEventW(NULL, FALSE, FALSE, NULL); }
static HANDLE start(LPTHREAD_START_ROUTINE f, void *data) { return CreateThread(NULL, 0, f, data, 0, NULL); }
/// It ended by itself, soon.
static UNUSED int ends(HANDLE thread) { return WaitForSingleObject(thread, 8000) == WAIT_OBJECT_0; }

/// Two threads of the MTA that do `f` at one moment, round after round.
static volatile LONG gate;
static LONG rounds;
static void (*pair[2])(int round);
static HANDLE both[4];

static DWORD WINAPI pair_main(void *data) {
    const int k = (int)(ULONG_PTR)data;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int r = 0;; r++) {
        WaitForSingleObject(both[k], INFINITE);
        if (r == rounds) break;
        InterlockedIncrement(&gate);
        while (gate < 2) YieldProcessor();
        pair[k](r);
        SetEvent(both[2 + k]);
    }
    CoUninitialize();
    return 0;
}
/// `before` and `after` run between the rounds, on this thread.
static UNUSED void together(int n, void (*a)(int), void (*b)(int), void (*before)(int), void (*after)(int)) {
    HANDLE t[2];
    pair[0] = a, pair[1] = b, rounds = n;
    for (int k = 0; k < 4; k++) both[k] = event();
    for (int k = 0; k < 2; k++) t[k] = start(pair_main, (void *)(ULONG_PTR)k);
    for (int r = 0; r < n; r++) {
        if (before) before(r);
        gate = 0;
        SetEvent(both[0]), SetEvent(both[1]);
        // A crash ends its thread, and with it the part.
        if (WaitForMultipleObjects(2, both + 2, TRUE, 5000) != WAIT_OBJECT_0) {
            expect("every round ended", 0);
            return;
        }
        if (after) after(r);
    }
    SetEvent(both[0]), SetEvent(both[1]);
    WaitForMultipleObjects(2, t, TRUE, 5000);
}

/// `f` crashes in a buffer of the program's, and the program goes on.
static UNUSED void caught(const char *what, void (*f)(void)) {
    const int before = fails;
    part(what, f);
    const int crashed = fails == before + 1;
    fails = before;
    expect("it-crashed", crashed);
}

// ------------------------------------------------------------ the parts

/// `ours`: Windows itself does not pass it, so only `ours` runs it.
typedef struct {
    const char *name;
    void (*run)(void);
    int ours;
} Part;

/// What is asked of us and not of Windows, which a native run has shown to do
/// something else: a check with `ours`, else a line that says what there is.
static UNUSED void ours(const char *what, int ok) {
    char v[4];
    if (GetEnvironmentVariableA("TYPED_OURS", v, sizeof v))
        expect(what, ok);
    else
        printf("observe %s: %s\n", what, ok ? "yes" : "no");
}

/// Run part `name` in a process of its own.
static void apart(const char *name) {
    char exe[MAX_PATH], line[2 * MAX_PATH];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    GetModuleFileNameA(NULL, exe, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" %s", exe, name);
    printf("-- %s\n", name);
    fflush(stdout);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return check("process", 0);
    if (WaitForSingleObject(pi.hProcess, 20000) != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, INFINITE);
        printf("%s: FAIL (it hangs)\n", name);
    }
    GetExitCodeProcess(pi.hProcess, &code);
    check(name, code == 0);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

/// Without arguments what Windows passes too, with `ours` everything, with a
/// part's name that part, in this process.
static int run_parts(const Part *parts, size_t n, int argc, char **argv) {
    const int all = argc > 1 && !strcmp(argv[1], "ours");
    // The parts' processes inherit it.
    if (all) SetEnvironmentVariableA("TYPED_OURS", "1");
    for (size_t i = 0; i < n; i++) {
        if (all || (argc < 2 && !parts[i].ours))
            apart(parts[i].name);
        else if (argc > 1 && !strcmp(argv[1], parts[i].name)) {
            part(parts[i].name, parts[i].run);
            fflush(stdout);
            // Threads that wait for ever may be left.
            TerminateProcess(GetCurrentProcess(), fails != 0);
        }
    }
    return finish();
}
#endif
