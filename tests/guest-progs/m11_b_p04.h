// What the m11_b_p04_* programs share (D1277): ntdll's prototypes are
// phnt's and the SDK's; `NT` declares one import.

#pragma once
#include <winsock2.h>
#include <ws2ipdef.h>
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include "m11_guard.h"

#define NT(type) __declspec(dllimport) type NTAPI
// An import the toolchain's i686 library lacks: a variable `IMPORT` fills.
#define NTP(name, ...) static ULONG(NTAPI *name)(__VA_ARGS__)
#define IMPORT(name) ((*(void **)&name = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), #name)) || missing(#name))
static inline int missing(const char *name) {
    printf("no %s\n", name);
    return 0;
}
#define COUNT(a) (sizeof(a) / sizeof *(a))

typedef struct {
    USHORT Length, MaximumLength;
    WCHAR *Buffer;
} Unicode;
typedef struct {
    USHORT Length, MaximumLength;
    char *Buffer;
} Ansi;

// The counted string of `s`, which includes its terminator in the maximum.
static inline Unicode us(const WCHAR *s) {
    USHORT n = (USHORT)(2 * lstrlenW(s));
    return (Unicode){n, (USHORT)(n + 2), (WCHAR *)s};
}
static inline Ansi as(const char *s) {
    USHORT n = (USHORT)lstrlenA(s);
    return (Ansi){n, (USHORT)(n + 1), (char *)s};
}

static inline USHORT swap16(USHORT v) {
    return (USHORT)(v << 8 | v >> 8);
}

// The self-checking programs' (`oracle = no`) checks: each prints its text
// when it fails, and main returns `checked()`.
static int failures, checks;
static inline void check(int ok, const char *what, int line) {
    checks++;
    if (!ok) {
        failures++;
        printf("FAIL line %d: %s\n", line, what);
    }
}
#define CHECK(x) check(!!(x), #x, __LINE__)
// A status or number, printed when it differs.
static inline void equal(ULONGLONG got, ULONGLONG want, const char *what, int line) {
    check(got == want, what, line);
    if (got != want)
        printf("    got %llx, want %llx\n", got, want);
}
#define EQUAL(a, b) equal((ULONGLONG)(a), (ULONGLONG)(b), #a " == " #b, __LINE__)
// What a program printed is there when it ends early.
__attribute__((constructor)) static void unbuffered(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
}
static inline int checked(void) {
    failures += steps_raised;
    printf("%d checks, %d failed\n", checks, failures);
    return failures != 0;
}
// NTSTATUS values, as the functions here return them (ULONG).
#define ST_INVALID_PARAMETER 0xC000000Du
#define ST_BUFFER_TOO_SMALL 0xC0000023u
#define ST_BUFFER_OVERFLOW 0x80000005u
#define ST_INVALID_PARAMETER_1 0xC00000EFu
#define ST_INVALID_PARAMETER_2 0xC00000F0u
#define ST_INVALID_PARAMETER_3 0xC00000F1u
