// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-exp2f` (D829): one ucrtbase `exp2f` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH1("math-exp2f", "exp2f", float, -20.0, 20.0, 0.0, 1e7)
