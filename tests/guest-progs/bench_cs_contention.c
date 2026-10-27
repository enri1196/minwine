// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `critical-section-contention` (D99): four threads on
// one critical section (bench_contention.h).

#include "bench_contention.h"

#define OPERATIONS 1000000

static CRITICAL_SECTION cs;

static void lock(void) { EnterCriticalSection(&cs); }
static void unlock(void) { LeaveCriticalSection(&cs); }

void entry(void) {
    InitializeCriticalSection(&cs);
    contend("critical-section-contention", OPERATIONS);
}
