// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables
//
// D109: QueryPerformanceCounter reads the TSC in user mode once the runtime
// has calibrated it, and the system call before that. Checked here, by the
// program itself (D49), across that switch:
// - the counter never goes back, on one thread or between two threads
//   handing values to each other;
// - it runs at QueryPerformanceFrequency (10 MHz) by Sleep;
// - it is written in user mode, as on Windows 10: an output page that is
//   reserved or read-only raises STATUS_ACCESS_VIOLATION. The pinned Wine
//   returns TRUE there, so the case has `oracle = no`.
// It prints "FAIL <check>" for each check that does not hold and exits with
// the number of failures.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static LONGLONG now(void) {
    LARGE_INTEGER t;
    if (!QueryPerformanceCounter(&t))
        expect("QueryPerformanceCounter returns TRUE", 0);
    return t.QuadPart;
}

/// The last value either thread read; each reads after taking it.
static volatile LONGLONG handed;
static volatile LONG backwards;

#define ROUNDS 200000

static DWORD WINAPI other(void *arg) {
    (void)arg;
    for (int i = 0; i < ROUNDS; i++) {
        LONGLONG seen = __atomic_load_n(&handed, __ATOMIC_ACQUIRE);
        LONGLONG t = now();
        if (t < seen)
            backwards = 1;
        __atomic_store_n(&handed, t, __ATOMIC_RELEASE);
    }
    return 0;
}

static DWORD raises(LARGE_INTEGER *p) {
    __try {
        QueryPerformanceCounter(p);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return GetExceptionCode();
    }
    return 0;
}

void entry(void) {
    LARGE_INTEGER f;
    expect("QueryPerformanceFrequency is 10 MHz", QueryPerformanceFrequency(&f) && f.QuadPart == 10000000);

    // From the first call on, so the switch to the TSC is inside the loop.
    LONGLONG first = now(), last = first;
    int monotonic = 1;
    for (int i = 0; i < 2000000; i++) {
        LONGLONG t = now();
        if (t < last)
            monotonic = 0;
        last = t;
    }
    expect("monotonic on one thread", monotonic);
    expect("advances", last > first);

    HANDLE h = CreateThread(0, 0, other, 0, 0, 0);
    expect("CreateThread", h != 0);
    for (int i = 0; i < ROUNDS; i++) {
        LONGLONG seen = __atomic_load_n(&handed, __ATOMIC_ACQUIRE);
        LONGLONG t = now();
        if (t < seen)
            backwards = 1;
        __atomic_store_n(&handed, t, __ATOMIC_RELEASE);
    }
    WaitForSingleObject(h, INFINITE);
    expect("monotonic between threads", !backwards);

    LONGLONG before = now();
    Sleep(50);
    LONGLONG slept = now() - before;
    expect("50 ms of Sleep are at least 49 ms", slept >= 490000);
    expect("50 ms of Sleep are under 1 s", slept < 10000000);

    char *page = VirtualAlloc(0, 0x2000, MEM_RESERVE, PAGE_NOACCESS);
    expect("a reserved page raises", raises((LARGE_INTEGER *)page) == 0xC0000005);
    VirtualAlloc(page, 0x1000, MEM_COMMIT, PAGE_READONLY);
    expect("a read-only page raises", raises((LARGE_INTEGER *)page) == 0xC0000005);
    ExitProcess(failures);
}
