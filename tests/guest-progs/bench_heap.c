// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `heap-alloc-free` (D99): batches of 64 HeapAlloc calls
// on the process heap over fixed size classes, each block tagged at both
// ends, then checked and freed. One operation is one alloc/free pair.

#include "bench.h"

#define OPERATIONS 200000
#define BATCH 64

static const SIZE_T sizes[] = {16, 48, 128, 512, 2048, 8192};
static unsigned char *blocks[BATCH];

void entry(void) {
    HANDLE heap = GetProcessHeap();
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int b = 0; b < OPERATIONS / BATCH; b++) {
        for (int i = 0; i < BATCH; i++) {
            SIZE_T size = sizes[(b + i) % 6];
            unsigned char *p = HeapAlloc(heap, 0, size);
            if (!p)
                bench_fail("HeapAlloc");
            p[0] = p[size - 1] = (unsigned char)i;
            blocks[i] = p;
        }
        for (int i = 0; i < BATCH; i++) {
            SIZE_T size = sizes[(b + i) % 6];
            if (blocks[i][0] != (unsigned char)i || blocks[i][size - 1] != (unsigned char)i)
                bench_fail("block contents");
            if (!HeapFree(heap, 0, blocks[i]))
                bench_fail("HeapFree");
            checked++;
        }
    }
    bench_report("heap-alloc-free", OPERATIONS, frequency, start, bench_now(), checked);
}
