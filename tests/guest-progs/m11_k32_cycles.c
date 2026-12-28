// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 (D1107): cycle times of threads, processes and processors, and
// EnableProcessOptionalXStateFeatures, through their documented contracts.
// Self-checking (D49, oracle = no). Relations only: no counts. Run with
// "child" it burns a little CPU time and exits.
#include <intrin.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void check_error(const char *what, BOOL r, DWORD want) {
    DWORD e = GetLastError();
    if (r || e != want)
        printf("  returned %d, error %lu\n", r, (unsigned long)e);
    check(what, !r && e == want);
}

typedef BOOL(WINAPI *cycles_t)(HANDLE, ULONG64 *);
typedef BOOL(WINAPI *idle_t)(ULONG *, ULONG64 *);
typedef BOOL(WINAPI *idle_ex_t)(USHORT, ULONG *, ULONG64 *);
typedef BOOL(WINAPI *system_t)(USHORT, ULONG64 *, DWORD *);
typedef BOOL(WINAPI *xstate_t)(DWORD64);

#define LOOKUP(type, name)                                                           \
    type name##_ = (type)(void *)GetProcAddress(GetModuleHandleA("kernel32"), #name); \
    if (!name##_) {                                                                  \
        check("export " #name, 0);                                                   \
        return;                                                                      \
    }

// Use the CPU for `cycles` cycles of the thread's own.
static void burn(ULONG64 cycles, cycles_t of_thread) {
    ULONG64 start = 0, now = 0;
    of_thread(GetCurrentThread(), &start);
    do
        of_thread(GetCurrentThread(), &now);
    while (now - start < cycles);
}

static cycles_t thread_cycles;

static DWORD WINAPI worker(void *arg) {
    burn(20000000, thread_cycles);
    WaitForSingleObject((HANDLE)arg, INFINITE);
    return 0;
}

static void threads(void) {
    LOOKUP(cycles_t, QueryThreadCycleTime)
    LOOKUP(cycles_t, QueryProcessCycleTime)
    thread_cycles = QueryThreadCycleTime_;
    printf("-- threads\n");
    HANDLE me = GetCurrentThread(), go = CreateEventA(NULL, TRUE, FALSE, NULL);
    ULONG64 a = 0, b = 0, p = 0, q = 0;
    check("a thread's cycles", QueryThreadCycleTime_(me, &a) && a > 0);
    ULONG64 tsc = __rdtsc();
    burn(20000000, QueryThreadCycleTime_);
    tsc = __rdtsc() - tsc;
    check("grow while it runs", QueryThreadCycleTime_(me, &b) && b > a);
    // No more than the time that passed, with room for the rate's error.
    check("at most by the counter's difference", b - a <= tsc + tsc / 50 + 1000000);
    Sleep(1);
    QueryThreadCycleTime_(me, &a);
    tsc = __rdtsc();
    Sleep(100);
    QueryThreadCycleTime_(me, &b);
    tsc = __rdtsc() - tsc;
    check("and hardly while it sleeps", b - a < tsc / 4);

    HANDLE t = CreateThread(NULL, 0, worker, go, CREATE_SUSPENDED, NULL);
    check("a thread that never ran has none", QueryThreadCycleTime_(t, &a) && a == 0);
    QueryProcessCycleTime_(GetCurrentProcess(), &p);
    ResumeThread(t);
    do {
        Sleep(1);
        QueryThreadCycleTime_(t, &a);
    } while (a < 20000000);
    SetEvent(go);
    WaitForSingleObject(t, INFINITE);
    check("another thread's count", a >= 20000000);
    check("stays after its end", QueryThreadCycleTime_(t, &b) && b >= a && QueryThreadCycleTime_(t, &a) && a == b);
    check("the process's holds it", QueryProcessCycleTime_(GetCurrentProcess(), &q) && q >= p + 20000000);
    SetLastError(0);
    check_error("a bad thread handle", QueryThreadCycleTime_((HANDLE)(ULONG_PTR)0x1230, &a), ERROR_INVALID_HANDLE);
    SetLastError(0);
    check_error("a thread as a process", QueryProcessCycleTime_(t, &a), ERROR_INVALID_HANDLE);
    CloseHandle(t);
    CloseHandle(go);

    char self[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" child", self);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        check("a child starts", 0);
        return;
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    check("a child's count after its end", QueryProcessCycleTime_(pi.hProcess, &a) && a > 0);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

static void processors(void) {
    LOOKUP(idle_t, QueryIdleProcessorCycleTime)
    LOOKUP(idle_ex_t, QueryIdleProcessorCycleTimeEx)
    LOOKUP(system_t, GetProcessorSystemCycleTime)
    printf("-- processors\n");
    static ULONG64 a[64], b[64];
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    ULONG n = 0, bytes = si.dwNumberOfProcessors * 8, i;
    SetLastError(0);
    // Not Learn's ERROR_INSUFFICIENT_BUFFER: Windows succeeds (native run 52289337856).
    check("no buffer", QueryIdleProcessorCycleTime_(&n, NULL));
    check("gets the bytes needed", n == bytes);
    n = sizeof a;
    check("the idle cycles", QueryIdleProcessorCycleTime_(&n, a));
    Sleep(200);
    n = sizeof b;
    check("of group 0", QueryIdleProcessorCycleTimeEx_(0, &n, b));
    int grew = 0;
    for (i = 0; i < si.dwNumberOfProcessors; i++)
        grew |= b[i] > a[i];
    check("some processor was idle while this slept", grew);
    n = sizeof b;
    check("no group 99", !QueryIdleProcessorCycleTimeEx_(99, &n, b));

    DWORD size = 0;
    SetLastError(0);
    check_error("no buffer for the interrupt cycles", GetProcessorSystemCycleTime_(0, NULL, &size),
                ERROR_INSUFFICIENT_BUFFER);
    check("gets the bytes needed", size == bytes);
    check("the interrupt cycles", GetProcessorSystemCycleTime_(0, a, &size) && size == bytes);
}

#ifndef __i386__
static void xstate(void) {
    LOOKUP(xstate_t, EnableProcessOptionalXStateFeatures)
    printf("-- extended state\n");
    check("features that need no enabling", EnableProcessOptionalXStateFeatures_(GetEnabledXStateFeatures()));
    // Bit 62: no processor has it.
    check("a feature there is not", !EnableProcessOptionalXStateFeatures_(1ull << 62));
}
#endif

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child")) {
        cycles_t c = (cycles_t)(void *)GetProcAddress(GetModuleHandleA("kernel32"), "QueryThreadCycleTime");
        if (c)
            burn(200000000, c);
        return 0;
    }
    threads();
    processors();
#ifndef __i386__ // The 32-bit kernel32 has none of the XSTATE functions (D1154).
    xstate();
#endif
    printf("done: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
