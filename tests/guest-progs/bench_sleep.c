// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `sleep-1ms`: frame pacing. One Sleep(1); each must last
// at least 0.5 ms by QueryPerformanceCounter. The time per operation is
// the granularity a game's frame limiter gets: closer to 1 ms is better.

#include "bench.h"

#define OPERATIONS 500

void entry(void) {
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now(), last = start;
    for (int i = 0; i < OPERATIONS; i++) {
        Sleep(1);
        LONGLONG now = bench_now();
        if ((now - last) * 2000 < frequency)
            bench_fail("Sleep(1) returned early");
        last = now;
        checked++;
    }
    bench_report("sleep-1ms", OPERATIONS, frequency, start, last, checked);
}
