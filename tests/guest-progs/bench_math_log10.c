// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-log10`: one ucrtbase `log10` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-log10", "log10", double, 0.001, 1000.0, -3.0, 3.0)
