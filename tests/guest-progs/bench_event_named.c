// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `event-ping-pong-named`: `event-ping-pong` with two named
// auto-reset events, in one process. The names carry the process id and
// must be new. Under minwine a named event is an object of the prefix's
// shared region (D272, D273, D537) from its creation, so this measures the
// region's wait and signal path without a second process; the unnamed
// events of `event-ping-pong` stay in the process's own engine. One
// operation is one round trip; the worker counts its side too.

#include "bench_child.h"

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

static HANDLE create_named(const WCHAR *prefix) {
    WCHAR name[40];
    bench_hex_name(name, prefix, GetCurrentProcessId());
    HANDLE h = CreateEventW(0, FALSE, FALSE, name);
    if (!h || GetLastError() == ERROR_ALREADY_EXISTS)
        bench_fail("CreateEventW");
    return h;
}

void entry(void) {
    ping = create_named(L"MinwineBenchPing");
    pong = create_named(L"MinwineBenchPong");
    HANDLE t = CreateThread(0, 0, responder, 0, 0, 0);
    if (!t)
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
    bench_report("event-ping-pong-named", OPERATIONS, frequency, start, end, trips);
}
