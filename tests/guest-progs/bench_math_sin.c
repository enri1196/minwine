// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-sin` (D829): one ucrtbase `sin` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-sin", "sin", double, -10.0, 10.0, -1.0, 1.0)
