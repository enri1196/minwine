// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `wait-signalled` (D827): WaitForSingleObject (INFINITE)
// on a manual-reset event that is already signalled; the wait returns at
// once. Every result is checked to be WAIT_OBJECT_0.

#include "bench.h"

#define OPERATIONS 1000000

void entry(void) {
    HANDLE e = CreateEventA(0, TRUE, TRUE, 0);
    if (!e)
        bench_fail("CreateEventA");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        if (WaitForSingleObject(e, INFINITE) != WAIT_OBJECT_0)
            bench_fail("WaitForSingleObject");
        checked++;
    }
    bench_report("wait-signalled", OPERATIONS, frequency, start, bench_now(), checked);
}
