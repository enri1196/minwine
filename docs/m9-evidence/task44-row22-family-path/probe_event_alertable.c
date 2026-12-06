// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Task 44 row 22 probe, not a manifest workload: `event-ping-pong` with
// alertable waits (WaitForSingleObjectEx(.., TRUE)). Under minwine an
// alertable wait never takes the guest fast path (D421), and a SetEvent
// with an engine waiter queued takes the gateway, so this is the local
// engine's gateway round trip; on Windows the wait is the same wait.

#include "bench.h"

#define OPERATIONS 20000

static HANDLE ping, pong;
static volatile long long answered;

static DWORD WINAPI responder(LPVOID arg) {
    (void)arg;
    for (int i = 0; i < OPERATIONS; i++) {
        if (WaitForSingleObjectEx(ping, INFINITE, TRUE) != WAIT_OBJECT_0)
            bench_fail("worker wait");
        answered++;
        SetEvent(pong);
    }
    return 0;
}

void entry(void) {
    ping = CreateEventA(0, FALSE, FALSE, 0);
    pong = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, responder, 0, 0, 0);
    if (!ping || !pong || !t)
        bench_fail("setup");
    LONGLONG frequency = bench_frequency();
    long long trips = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        SetEvent(ping);
        if (WaitForSingleObjectEx(pong, INFINITE, TRUE) != WAIT_OBJECT_0)
            bench_fail("main wait");
        trips++;
    }
    LONGLONG end = bench_now();
    if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0 || answered != trips)
        bench_fail("worker count");
    bench_report("probe-event-alertable", OPERATIONS, frequency, start, end, trips);
}
