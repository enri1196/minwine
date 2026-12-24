// The 64-bit division that i386 code calls compiler-rt for, for `arch: x86`
// programs linked without it.

#pragma once

unsigned long long __udivdi3(unsigned long long a, unsigned long long b) {
    unsigned long long q = 0, r = 0;
    for (int i = 63; i >= 0; i--) {
        r = r << 1 | (a >> i & 1);
        q <<= 1;
        if (r >= b)
            r -= b, q |= 1;
    }
    return q;
}

long long __divdi3(long long a, long long b) {
    unsigned long long q = __udivdi3(a < 0 ? 0ull - (unsigned long long)a : (unsigned long long)a,
                                     b < 0 ? 0ull - (unsigned long long)b : (unsigned long long)b);
    return (long long)((a < 0) != (b < 0) ? 0ull - q : q);
}

unsigned long long __umoddi3(unsigned long long a, unsigned long long b) {
    return a - __udivdi3(a, b) * b;
}

long long __moddi3(long long a, long long b) {
    return a - __divdi3(a, b) * b;
}
