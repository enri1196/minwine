// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-atan`: one ucrtbase `atan` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-atan", "atan", double, -10.0, 10.0, -1.6, 1.6)
