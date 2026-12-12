// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-acosf` (D829): one ucrtbase `acosf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-acosf", "acosf", float, -0.99, 0.99, 0.0, 3.2)
