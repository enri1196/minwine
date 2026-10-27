// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `critical-section` (D99): uncontended
// EnterCriticalSection/LeaveCriticalSection around a counter, one thread.

#include "bench.h"

#define OPERATIONS 2000000

static CRITICAL_SECTION cs;
static volatile long long counter;

void entry(void) {
    InitializeCriticalSection(&cs);
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        EnterCriticalSection(&cs);
        counter++;
        LeaveCriticalSection(&cs);
    }
    LONGLONG end = bench_now();
    DeleteCriticalSection(&cs);
    bench_report("critical-section", OPERATIONS, frequency, start, end, counter);
}
