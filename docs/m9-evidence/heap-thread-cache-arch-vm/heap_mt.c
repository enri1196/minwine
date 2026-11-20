// scratch: THREADS threads doing bench_heap's alloc/free batches on the process heap
#include "bench.h"
#ifndef THREADS
#define THREADS 4
#endif
#define OPS_PER_THREAD 200000
#define BATCH 64
static const SIZE_T sizes[] = {16, 48, 128, 512, 2048, 8192};
static HANDLE start_event;
static volatile long checked[THREADS];
static DWORD WINAPI worker(LPVOID arg) {
    int t = (int)(ULONG_PTR)arg;
    unsigned char *blocks[BATCH];
    HANDLE heap = GetProcessHeap();
    WaitForSingleObject(start_event, INFINITE);
    for (int b = 0; b < OPS_PER_THREAD / BATCH; b++) {
        for (int i = 0; i < BATCH; i++) {
            SIZE_T size = sizes[(b + i) % 6];
            unsigned char *p = HeapAlloc(heap, 0, size);
            if (!p) bench_fail("HeapAlloc");
            p[0] = p[size - 1] = (unsigned char)i;
            blocks[i] = p;
        }
        for (int i = 0; i < BATCH; i++) {
            SIZE_T size = sizes[(b + i) % 6];
            if (blocks[i][0] != (unsigned char)i || blocks[i][size - 1] != (unsigned char)i) bench_fail("contents");
            if (!HeapFree(heap, 0, blocks[i])) bench_fail("HeapFree");
            checked[t]++;
        }
    }
    return 0;
}
void entry(void) {
    start_event = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE th[THREADS];
    for (int i = 0; i < THREADS; i++) th[i] = CreateThread(0, 0, worker, (LPVOID)(ULONG_PTR)i, 0, 0);
    LONGLONG f = bench_frequency(); LONGLONG s = bench_now();
    SetEvent(start_event);
    WaitForMultipleObjects(THREADS, th, TRUE, INFINITE);
    LONGLONG e = bench_now(); long long c = 0;
    for (int i = 0; i < THREADS; i++) c += checked[i];
    bench_report("heap-mt", (long long)THREADS * OPS_PER_THREAD, f, s, e, c);
}
