// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-exp2`: one ucrtbase `exp2` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-exp2", "exp2", double, -20.0, 20.0, 0.0, 1e7)
