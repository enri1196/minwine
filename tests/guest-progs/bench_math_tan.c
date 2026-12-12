// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-tan`: one ucrtbase `tan` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-tan", "tan", double, -1.5, 1.5, -100.0, 100.0)
