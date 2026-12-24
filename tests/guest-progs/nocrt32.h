// The functions clang calls by itself or a program expects from the CRT,
// for `arch: x86` programs without one. The volatile keeps each loop from
// becoming a call to the function it is in.

#pragma once
#include <stddef.h>

#include "div64.h"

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

size_t strlen(const char *s) {
    const volatile char *p = s;
    while (*p)
        p++;
    return (size_t)(p - s);
}
