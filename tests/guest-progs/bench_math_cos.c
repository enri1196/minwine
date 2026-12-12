// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-cos`: one ucrtbase `cos` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-cos", "cos", double, -10.0, 10.0, -1.0, 1.0)
