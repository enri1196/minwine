// Common benchmark protocol 1 (D91, D99, D180):
// time a fixed, validated batch with QueryPerformanceCounter and print one
// `MWBENCH 1 <id> operations=N ticks=T frequency=F checksum=C` line. The
// checksum counts operations whose result was checked; the runner requires
// it to equal N. Reporting uses only standard kernel32 exports.

#include "k32.h"

// CRT workloads can direct diagnostics to stderr without using CRT reporting.
// Preserve the established failure path for the existing kernel32 workloads.
#ifndef BENCH_DIAGNOSTIC
#define BENCH_DIAGNOSTIC(s) out(s)
#endif

__attribute__((noreturn)) static void bench_fail(const char *why) {
    BENCH_DIAGNOSTIC("benchmark failed: ");
    BENCH_DIAGNOSTIC(why);
    BENCH_DIAGNOSTIC("\n");
    ExitProcess(1);
}

static LONGLONG bench_frequency(void) {
    LARGE_INTEGER f;
    if (!QueryPerformanceFrequency(&f) || f.QuadPart <= 0)
        bench_fail("QueryPerformanceFrequency");
    return f.QuadPart;
}

static LONGLONG bench_now(void) {
    LARGE_INTEGER t;
    if (!QueryPerformanceCounter(&t))
        bench_fail("QueryPerformanceCounter");
    return t.QuadPart;
}

/// Print the result line and exit 0.
__attribute__((noreturn, unused)) static void bench_report(const char *id, long long operations, LONGLONG frequency,
                                                   LONGLONG start, LONGLONG end, long long checksum) {
    if (end <= start || bench_frequency() != frequency)
        bench_fail("clock");
    out("MWBENCH 1 ");
    out(id);
    out(" operations=");
    dec(operations);
    out(" ticks=");
    dec(end - start);
    out(" frequency=");
    dec(frequency);
    out(" checksum=");
    dec(checksum);
    out("\n");
    ExitProcess(0);
}
