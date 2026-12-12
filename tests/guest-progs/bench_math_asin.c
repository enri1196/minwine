// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-asin`: one ucrtbase `asin` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-asin", "asin", double, -0.99, 0.99, -1.6, 1.6)
