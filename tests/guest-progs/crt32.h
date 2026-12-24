// What the self-checking `level: crt` programs use of the CRT, for their
// `arch: x86` twins: there is no 32-bit CRT DLL yet (D1115). printf knows
// %s, %c, %d, %u and %x, with `ll`, zero padding and a width. A twin
// includes this before the program, whose main becomes crt32_main.

#pragma once
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#include "nocrt32.h"

// The i386 stack probe: EAX bytes, each page touched in turn, then ESP moved.
__asm__(".globl __alloca\n"
        "__alloca:\n"
        "    push %ecx\n"
        "    lea 8(%esp), %ecx\n"
        "1:  cmp $4096, %eax\n"
        "    jb 2f\n"
        "    sub $4096, %ecx\n"
        "    testl %ecx, (%ecx)\n"
        "    sub $4096, %eax\n"
        "    jmp 1b\n"
        "2:  sub %eax, %ecx\n"
        "    testl %ecx, (%ecx)\n"
        "    mov %esp, %eax\n"
        "    mov %ecx, %esp\n"
        "    mov (%eax), %ecx\n"
        "    push 4(%eax)\n"
        "    ret\n");

int memcmp(const void *a, const void *b, size_t n) {
    const volatile unsigned char *x = a, *y = b;
    for (; n; n--, x++, y++)
        if (*x != *y)
            return *x < *y ? -1 : 1;
    return 0;
}

int strcmp(const char *a, const char *b) {
    const volatile unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    while (*x && *x == *y)
        x++, y++;
    return *x - *y;
}

char *strcpy(char *d, const char *s) {
    memcpy(d, s, strlen(s) + 1);
    return d;
}

wchar_t *wcscpy(wchar_t *d, const wchar_t *s) {
    volatile wchar_t *p = d;
    while ((*p++ = *s++))
        ;
    return d;
}

size_t wcslen(const wchar_t *s) {
    const volatile wchar_t *p = s;
    while (*p)
        p++;
    return (size_t)(p - s);
}

int wcscmp(const wchar_t *a, const wchar_t *b) {
    const volatile wchar_t *x = a, *y = b;
    while (*x && *x == *y)
        x++, y++;
    return *x - *y;
}

static void crt32_out(const char *s, size_t n) {
    DWORD written;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, (DWORD)n, &written, 0);
}

static int crt32_printf(const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    for (; *f; f++) {
        if (*f != '%') {
            crt32_out(f, 1);
            continue;
        }
        char pad = ' ', b[24];
        int width = 0, wide = 0, at = sizeof b;
        if (*++f == '0')
            pad = '0', f++;
        for (; *f >= '0' && *f <= '9'; f++)
            width = width * 10 + *f - '0';
        for (; *f == 'l'; f++)
            wide++;
        unsigned long long v = 0;
        switch (*f) {
        case 's': {
            const char *s = va_arg(ap, const char *);
            crt32_out(s, strlen(s));
            continue;
        }
        case 'c':
            b[0] = (char)va_arg(ap, int);
            crt32_out(b, 1);
            continue;
        case 'd':
            v = wide > 1 ? (unsigned long long)va_arg(ap, long long) : (unsigned long long)va_arg(ap, int);
            break;
        case 'u':
        case 'x':
            v = wide > 1 ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned);
            break;
        default:
            ExitProcess(250); // a format the shim lacks: never a wrong line
        }
        int minus = *f == 'd' && (long long)v < 0;
        if (minus)
            v = 0 - v;
        unsigned base = *f == 'x' ? 16 : 10;
        do
            b[--at] = "0123456789abcdef"[v % base];
        while (v /= base);
        if (minus)
            b[--at] = '-';
        while ((int)sizeof b - at < width && at > 0)
            b[--at] = pad;
        crt32_out(b + at, sizeof b - (size_t)at);
    }
    va_end(ap);
    return 0;
}

#define printf crt32_printf
#define puts(s) crt32_printf("%s\n", s)
#define setvbuf(f, b, m, n) ((void)0)
#define malloc(n) HeapAlloc(GetProcessHeap(), 0, n)
#define free(p) HeapFree(GetProcessHeap(), 0, p)
#define exit ExitProcess

#define main crt32_main
int crt32_main();

void entry(void) {
    ExitProcess((UINT)crt32_main());
}
