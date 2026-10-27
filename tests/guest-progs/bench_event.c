// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `event-ping-pong` (D99): two threads hand control back
// and forth through two auto-reset events. One operation is one round trip;
// the worker counts its side too.

#include "bench.h"

#define OPERATIONS 20000

static HANDLE ping, pong;
static volatile long long answered;

static DWORD WINAPI responder(LPVOID arg) {
    (void)arg;
    for (int i = 0; i < OPERATIONS; i++) {
        if (WaitForSingleObject(ping, INFINITE) != WAIT_OBJECT_0)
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
        if (WaitForSingleObject(pong, INFINITE) != WAIT_OBJECT_0)
            bench_fail("main wait");
        trips++;
    }
    LONGLONG end = bench_now();
    if (WaitForSingleObject(t, INFINITE) != WAIT_OBJECT_0 || answered != trips)
        bench_fail("worker count");
    bench_report("event-ping-pong", OPERATIONS, frequency, start, end, trips);
}
