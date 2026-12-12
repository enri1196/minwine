// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-asinf` (D829): one ucrtbase `asinf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-asinf", "asinf", float, -0.99, 0.99, -1.6, 1.6)
