// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Task 44 item 3 measurement: the cost of arming and disarming a waitable
// timer. One SetWaitableTimer 10 s out and one CancelWaitableTimer; each
// wakes the timer scheduler, which re-reads the deadlines.

#include "bench.h"

#define OPERATIONS 20000

void entry(void) {
    LONGLONG frequency = bench_frequency();
    HANDLE timer = CreateWaitableTimerW(0, TRUE, 0);
    if (!timer)
        bench_fail("CreateWaitableTimerW");
    LARGE_INTEGER due;
    due.QuadPart = -100000000LL;
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        if (!SetWaitableTimer(timer, &due, 0, 0, 0, FALSE))
            bench_fail("SetWaitableTimer");
        if (!CancelWaitableTimer(timer))
            bench_fail("CancelWaitableTimer");
        checked++;
    }
    LONGLONG end = bench_now();
    if (WaitForSingleObject(timer, 0) != WAIT_TIMEOUT)
        bench_fail("signalled");
    bench_report("timer-set-cancel", OPERATIONS, frequency, start, end, checked);
}
