// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-log` (D829): one ucrtbase `log` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-log", "log", double, 0.001, 1000.0, -8.0, 8.0)
