// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark protocol 1 (D91). Only standard Windows NT exports.
// The timed batch includes result validation and loop overhead.

#include "ntdll.h"

IMPORT NTSTATUS NTAPI NtQueryPerformanceCounter(i64 *, i64 *);

#define OPERATIONS 100000

static void fail(void) {
    out("benchmark failed\n");
    NtTerminateProcess(CURRENT_PROCESS, 1);
}

void entry(void) {
    u64 info[6];
    u32 length;
    u64 expected_peb = (u64)peb();
    u64 expected_pid = gs_read(0x40);
    i64 start = 0, end = 0, frequency = 0, end_frequency = 0;
    if (NtQueryPerformanceCounter(&start, &frequency) != 0 || frequency <= 0) {
        fail();
        return;
    }
    u32 completed = 0;
    for (u32 i = 0; i < OPERATIONS; i++) {
        info[1] = info[4] = 0;
        length = 0;
        NTSTATUS status = NtQueryInformationProcess(CURRENT_PROCESS, 0, info, sizeof info, &length);
        if (status != 0 || length != sizeof info || info[1] != expected_peb || info[4] != expected_pid) {
            fail();
            return;
        }
        completed++;
    }
    if (NtQueryPerformanceCounter(&end, &end_frequency) != 0 || end_frequency != frequency || end <= start) {
        fail();
        return;
    }
    out("MWBENCH 1 nt-query operations=");
    dec(OPERATIONS);
    out(" ticks=");
    dec(end - start);
    out(" frequency=");
    dec(frequency);
    out(" checksum=");
    dec(completed);
    out("\n");
    NtTerminateProcess(CURRENT_PROCESS, 0);
}
