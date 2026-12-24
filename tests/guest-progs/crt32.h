// What the self-checking `level: crt` programs use of the CRT, for their
// `arch: x86` twins: there is no 32-bit CRT DLL yet (D1133). printf and
// sprintf know %s, %c, %d, %u and %x, with `ll`, zero padding and a width. A twin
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

char *strcat(char *d, const char *s) {
    strcpy(d + strlen(d), s);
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

// To *to, which moves on, or to the standard output if that is 0.
static void crt32_out(char **to, const char *s, size_t n) {
    DWORD written;
    if (!*to) {
        // Text mode, as the CRT's standard output is: a line feed is CR LF.
        HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE);
        for (size_t i = 0; i < n; i++)
            if (s[i] == '\n') {
                WriteFile(out, s, (DWORD)i, &written, 0);
                WriteFile(out, "\r\n", 2, &written, 0);
                s += i + 1, n -= i + 1, i = (size_t)-1;
            }
        if (n)
            WriteFile(out, s, (DWORD)n, &written, 0);
        return;
    }
    memcpy(*to, s, n);
    *to += n;
    **to = 0;
}

static void crt32_format(char *to, const char *f, va_list ap) {
    if (to)
        *to = 0;
    for (; *f; f++) {
        if (*f != '%') {
            crt32_out(&to, f, 1);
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
            crt32_out(&to, s, strlen(s));
            continue;
        }
        case 'c':
            b[0] = (char)va_arg(ap, int);
            crt32_out(&to, b, 1);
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
        crt32_out(&to, b + at, sizeof b - (size_t)at);
    }
}

static int crt32_printf(const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    crt32_format(0, f, ap);
    va_end(ap);
    return 0;
}

int sprintf(char *to, const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    crt32_format(to, f, ap);
    va_end(ap);
    return (int)strlen(to);
}

#define printf crt32_printf
#define puts(s) crt32_printf("%s\n", s)
#define setvbuf(f, b, m, n) ((void)0)
#define malloc(n) HeapAlloc(GetProcessHeap(), 0, n)
#define free(p) HeapFree(GetProcessHeap(), 0, p)
#define exit ExitProcess

#define main crt32_main
#pragma clang diagnostic ignored "-Wdeprecated-non-prototype"
int crt32_main(); // with (int, char **) or without

// The arguments are what the spaces of the command line part: no quotes.
void entry(void) {
    static char *argv[8];
    int argc = 0;
    char *p = GetCommandLineA();
    if (*p == '"') {
        argv[argc++] = ++p;
        while (*p && *p != '"')
            p++;
        if (*p)
            *p++ = 0;
    }
    while (*p && argc < 7) {
        while (*p == ' ')
            *p++ = 0;
        if (*p)
            argv[argc++] = p;
        while (*p && *p != ' ')
            p++;
    }
    ExitProcess((UINT)((int (*)(int, char **))crt32_main)(argc, argv));
}
