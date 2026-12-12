// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-expf` (D829): one ucrtbase `expf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-expf", "expf", float, -20.0, 20.0, 0.0, 1e9)
