// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables
// Common benchmark `seh-throw-catch` (D99): RaiseException caught by a C
// __try/__except one frame up, through the system dispatcher and unwinder.
// The filter checks the code and the argument.

#include "bench.h"

#define OPERATIONS 20000
#define CODE 0xE0000042

static long long caught;

static int filter(EXCEPTION_POINTERS *e, int i) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    return r->ExceptionCode == CODE && r->NumberParameters == 1 && r->ExceptionInformation[0] == (ULONG_PTR)i
               ? EXCEPTION_EXECUTE_HANDLER
               : EXCEPTION_CONTINUE_SEARCH;
}

__attribute__((noinline)) static void raise(int i) {
    ULONG_PTR arg = (ULONG_PTR)i;
    RaiseException(CODE, 0, 1, &arg);
}

void entry(void) {
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        __try {
            raise(i);
        } __except (filter(GetExceptionInformation(), i)) {
            caught++;
        }
    }
    bench_report("seh-throw-catch", OPERATIONS, frequency, start, bench_now(), caught);
}
