// Contended-lock workloads (D99): THREADS threads, created and parked
// before timing, are released together and each takes the lock
// OPERATIONS / THREADS times around a shared counter. The batch ends when
// every thread has finished; the counter must equal OPERATIONS.

#include "bench.h"

#define THREADS 4

static volatile long long counter;
static HANDLE start_event;

static void lock(void);
static void unlock(void);

static DWORD WINAPI contender(LPVOID arg) {
    long long n = (long long)(ULONG_PTR)arg;
    WaitForSingleObject(start_event, INFINITE);
    for (long long i = 0; i < n; i++) {
        lock();
        counter++;
        unlock();
    }
    return 0;
}

__attribute__((noreturn)) static void contend(const char *id, long long operations) {
    start_event = CreateEventA(0, TRUE, FALSE, 0);
    if (!start_event)
        bench_fail("CreateEventA");
    HANDLE threads[THREADS];
    for (int i = 0; i < THREADS; i++) {
        threads[i] = CreateThread(0, 0, contender, (LPVOID)(ULONG_PTR)(operations / THREADS), 0, 0);
        if (!threads[i])
            bench_fail("CreateThread");
    }
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    SetEvent(start_event);
    if (WaitForMultipleObjects(THREADS, threads, TRUE, INFINITE) != WAIT_OBJECT_0)
        bench_fail("WaitForMultipleObjects");
    LONGLONG end = bench_now();
    bench_report(id, operations, frequency, start, end, counter);
}
