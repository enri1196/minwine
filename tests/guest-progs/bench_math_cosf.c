// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-cosf` (D829): one ucrtbase `cosf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-cosf", "cosf", float, -10.0, 10.0, -1.0, 1.0)
