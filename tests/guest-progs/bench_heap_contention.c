// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `heap-contention` (D393): four threads, released together,
// each run heap-alloc-free's pattern on the process heap (batches of 64
// HeapAlloc then 64 HeapFree over the same six sizes, the first and last
// byte of every block written and checked). One operation is one
// HeapAlloc/HeapFree pair; the batch ends when every thread has finished.
// After the threads have exited, HeapValidate of the whole process heap
// must succeed.

#include "bench.h"

#define THREADS 4
#define OPERATIONS 800000
#define BATCH 64

static const SIZE_T sizes[] = {16, 48, 128, 512, 2048, 8192};
static HANDLE start_event;

// One counter per thread, each on its own cache line.
static struct {
    volatile long long n;
    char pad[56];
} checked[THREADS];

static DWORD WINAPI worker(LPVOID arg) {
    int t = (int)(ULONG_PTR)arg;
    unsigned char *blocks[BATCH];
    HANDLE heap = GetProcessHeap();
    WaitForSingleObject(start_event, INFINITE);
    for (int b = 0; b < OPERATIONS / THREADS / BATCH; b++) {
        for (int i = 0; i < BATCH; i++) {
            SIZE_T size = sizes[(b + i + t) % 6];
            unsigned char *p = HeapAlloc(heap, 0, size);
            if (!p)
                bench_fail("HeapAlloc");
            p[0] = p[size - 1] = (unsigned char)(i + t);
            blocks[i] = p;
        }
        for (int i = 0; i < BATCH; i++) {
            SIZE_T size = sizes[(b + i + t) % 6];
            if (blocks[i][0] != (unsigned char)(i + t) || blocks[i][size - 1] != (unsigned char)(i + t))
                bench_fail("block contents");
            if (!HeapFree(heap, 0, blocks[i]))
                bench_fail("HeapFree");
            checked[t].n++;
        }
    }
    return 0;
}

void entry(void) {
    start_event = CreateEventA(0, TRUE, FALSE, 0);
    if (!start_event)
        bench_fail("CreateEventA");
    HANDLE threads[THREADS];
    for (int i = 0; i < THREADS; i++) {
        threads[i] = CreateThread(0, 0, worker, (LPVOID)(ULONG_PTR)i, 0, 0);
        if (!threads[i])
            bench_fail("CreateThread");
    }
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    SetEvent(start_event);
    if (WaitForMultipleObjects(THREADS, threads, TRUE, INFINITE) != WAIT_OBJECT_0)
        bench_fail("WaitForMultipleObjects");
    LONGLONG end = bench_now();
    if (!HeapValidate(GetProcessHeap(), 0, 0))
        bench_fail("HeapValidate");
    long long total = 0;
    for (int i = 0; i < THREADS; i++)
        total += checked[i].n;
    bench_report("heap-contention", OPERATIONS, frequency, start, end, total);
}
