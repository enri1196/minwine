// The functions clang calls by itself or a program expects from the CRT,
// for `arch: x86` programs without one. The volatile keeps each loop from
// becoming a call to the function it is in.

#pragma once
#include <stddef.h>

void *memset(void *p, int c, size_t n) {
    for (volatile unsigned char *b = p; n; n--)
        *b++ = (unsigned char)c;
    return p;
}

void *memcpy(void *d, const void *s, size_t n) {
    const unsigned char *from = s;
    for (volatile unsigned char *b = d; n; n--)
        *b++ = *from++;
    return d;
}

// 64-bit division, which i386 code calls compiler-rt for.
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

size_t strlen(const char *s) {
    const volatile char *p = s;
    while (*p)
        p++;
    return (size_t)(p - s);
}
