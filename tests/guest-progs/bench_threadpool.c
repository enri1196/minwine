// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `threadpool-work`: an engine job queue. One
// SubmitThreadpoolWork of a work object whose callback counts; the batch
// ends with WaitForThreadpoolWorkCallbacks, and the count must equal the
// submissions.

#include "bench.h"

#define OPERATIONS 50000

static volatile LONG ran;

static VOID CALLBACK job(PTP_CALLBACK_INSTANCE instance, PVOID context, PTP_WORK work) {
    (void)instance;
    (void)context;
    (void)work;
    InterlockedIncrement(&ran);
}

void entry(void) {
    PTP_WORK w = CreateThreadpoolWork(job, 0, 0);
    if (!w)
        bench_fail("CreateThreadpoolWork");
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++)
        SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    LONGLONG end = bench_now();
    if (ran != OPERATIONS)
        bench_fail("callback count");
    CloseThreadpoolWork(w);
    bench_report("threadpool-work", OPERATIONS, frequency, start, end, ran);
}
