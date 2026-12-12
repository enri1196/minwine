// The CRT maths workloads (D829): one call of a ucrtbase export, found with
// LoadLibraryA and GetProcAddress so every engine runs its own ucrtbase's
// function (mingw's static maths is not involved). 1,024 inputs from a fixed
// generator over a range a game uses, called in turn; every result is
// checked to lie in the function's range (and not be a NaN).

#include "bench.h"

#define INPUTS 1024
#define OPERATIONS 200000

static unsigned bench_seed = 0x2545f491u;

/// A value from a fixed sequence, uniform in [lo, hi).
static double bench_uniform(double lo, double hi) {
    bench_seed = bench_seed * 1664525u + 1013904223u;
    return lo + (hi - lo) * (double)(bench_seed >> 8) / 16777216.0;
}

static void *bench_crt(const char *name) {
    HMODULE m = LoadLibraryA("ucrtbase.dll");
    if (!m)
        bench_fail("LoadLibraryA(ucrtbase.dll)");
    void *p = (void *)GetProcAddress(m, name);
    if (!p)
        bench_fail(name);
    return p;
}

/// One-argument function `name` of type `T`: inputs in [lo, hi), results
/// checked in [rlo, rhi].
#define BENCH_MATH1(id, name, T, lo, hi, rlo, rhi)                                                                  \
    static T inputs_x[INPUTS];                                                                                     \
    void entry(void) {                                                                                             \
        T (*fn)(T) = (T(*)(T))bench_crt(name);                                                                     \
        for (int i = 0; i < INPUTS; i++)                                                                           \
            inputs_x[i] = (T)bench_uniform(lo, hi);                                                                \
        LONGLONG frequency = bench_frequency();                                                                    \
        long long checked = 0;                                                                                     \
        LONGLONG start = bench_now();                                                                              \
        for (int i = 0; i < OPERATIONS; i++) {                                                                     \
            T r = fn(inputs_x[i & (INPUTS - 1)]);                                                                  \
            if (!(r >= (T)(rlo) && r <= (T)(rhi)))                                                                 \
                bench_fail(name);                                                                                  \
            checked++;                                                                                             \
        }                                                                                                          \
        bench_report(id, OPERATIONS, frequency, start, bench_now(), checked);                                      \
    }

/// Two-argument function: x in [lo, hi), y in [ylo, yhi).
#define BENCH_MATH2(id, name, T, lo, hi, ylo, yhi, rlo, rhi)                                                        \
    static T inputs_x[INPUTS], inputs_y[INPUTS];                                                                   \
    void entry(void) {                                                                                             \
        T (*fn)(T, T) = (T(*)(T, T))bench_crt(name);                                                               \
        for (int i = 0; i < INPUTS; i++) {                                                                         \
            inputs_x[i] = (T)bench_uniform(lo, hi);                                                                \
            inputs_y[i] = (T)bench_uniform(ylo, yhi);                                                              \
        }                                                                                                          \
        LONGLONG frequency = bench_frequency();                                                                    \
        long long checked = 0;                                                                                     \
        LONGLONG start = bench_now();                                                                              \
        for (int i = 0; i < OPERATIONS; i++) {                                                                     \
            T r = fn(inputs_x[i & (INPUTS - 1)], inputs_y[i & (INPUTS - 1)]);                                      \
            if (!(r >= (T)(rlo) && r <= (T)(rhi)))                                                                 \
                bench_fail(name);                                                                                  \
            checked++;                                                                                             \
        }                                                                                                          \
        bench_report(id, OPERATIONS, frequency, start, bench_now(), checked);                                      \
    }
