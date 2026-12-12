// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-acos`: one ucrtbase `acos` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-acos", "acos", double, -0.99, 0.99, 0.0, 3.2)
