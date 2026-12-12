// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-log2`: one ucrtbase `log2` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-log2", "log2", double, 0.001, 1000.0, -10.0, 10.0)
