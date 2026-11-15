// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `virtual-alloc-free`: a streaming allocator. One
// VirtualAlloc of 64 KiB (reserve and commit, read-write), a write to its
// first and last page, checked, and one VirtualFree(MEM_RELEASE).

#include "bench.h"

#define OPERATIONS 50000
#define SIZE 65536

void entry(void) {
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        volatile unsigned char *p = VirtualAlloc(0, SIZE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        if (!p)
            bench_fail("VirtualAlloc");
        p[0] = (unsigned char)i;
        p[SIZE - 1] = (unsigned char)(i + 1);
        if (p[0] != (unsigned char)i || p[SIZE - 1] != (unsigned char)(i + 1) || p[4096] != 0)
            bench_fail("contents");
        if (!VirtualFree((void *)p, 0, MEM_RELEASE))
            bench_fail("VirtualFree");
        checked++;
    }
    LONGLONG end = bench_now();
    bench_report("virtual-alloc-free", OPERATIONS, frequency, start, end, checked);
}
