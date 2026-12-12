// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-logf` (D829): one ucrtbase `logf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-logf", "logf", float, 0.001, 1000.0, -8.0, 8.0)
