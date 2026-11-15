// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `wait-multiple`: one SetEvent of one of eight
// auto-reset events and one WaitForMultipleObjects(8, any, 0) that must
// return that event's index, on one thread: the cost of a game loop's
// multi-object wait without a context switch.

#include "bench.h"

#define OPERATIONS 200000
#define EVENTS 8

void entry(void) {
    HANDLE e[EVENTS];
    for (int i = 0; i < EVENTS; i++)
        if (!(e[i] = CreateEventA(0, FALSE, FALSE, 0)))
            bench_fail("CreateEventA");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        int which = (i * 5) % EVENTS;
        SetEvent(e[which]);
        if (WaitForMultipleObjects(EVENTS, e, FALSE, 0) != WAIT_OBJECT_0 + (DWORD)which)
            bench_fail("WaitForMultipleObjects");
        checked++;
    }
    LONGLONG end = bench_now();
    bench_report("wait-multiple", OPERATIONS, frequency, start, end, checked);
}
