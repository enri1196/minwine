// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `qpc` (D99): QueryPerformanceCounter in a loop, each
// value checked to be no earlier than the one before. The batch includes
// the loop and check, a few instructions per call.

#include "bench.h"

#define OPERATIONS 1000000

void entry(void) {
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now(), last = start;
    for (int i = 0; i < OPERATIONS; i++) {
        LARGE_INTEGER t;
        if (!QueryPerformanceCounter(&t) || t.QuadPart < last)
            bench_fail("QueryPerformanceCounter");
        last = t.QuadPart;
        checked++;
    }
    bench_report("qpc", OPERATIONS, frequency, start, bench_now(), checked);
}
