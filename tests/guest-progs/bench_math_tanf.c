// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-tanf` (D829): one ucrtbase `tanf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-tanf", "tanf", float, -1.5, 1.5, -100.0, 100.0)
