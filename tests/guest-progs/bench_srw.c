// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `srw-contention` (D99): four threads taking one SRW
// lock exclusively (bench_contention.h).

#include "bench_contention.h"

#define OPERATIONS 1000000

static SRWLOCK srw = SRWLOCK_INIT;

static void lock(void) { AcquireSRWLockExclusive(&srw); }
static void unlock(void) { ReleaseSRWLockExclusive(&srw); }

void entry(void) { contend("srw-contention", OPERATIONS); }
