// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-sinf` (D829): one ucrtbase `sinf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-sinf", "sinf", float, -10.0, 10.0, -1.0, 1.0)
