// What the probes of shlwapi.dll (D1467) share: a call whose answer or whose
// exception is printed, and texts printed with every unit of their buffer.
#ifndef M11_SHLWAPI_ASK_H
#define M11_SHLWAPI_ASK_H
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include <stdio.h>
#include <windows.h>
#include <shlwapi.h>
#ifdef __i386__
#include "seh32.h"
#endif

static HMODULE shl;
#define F(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(shl, #name)
#define BAD ((void *)0x10)

static volatile DWORD fault;
static volatile long long answer;
static volatile int ended;
#ifdef __i386__
#define GUARDED(call)                                                                                                  \
    do {                                                                                                               \
        struct frame32 f_;                                                                                             \
        fault = 0;                                                                                                     \
        if (GUARD32(f_)) {                                                                                             \
            call;                                                                                                      \
        } else {                                                                                                       \
            fault = f_.code;                                                                                           \
        }                                                                                                              \
        unguard32(&f_);                                                                                                \
    } while (0)
#else
#define GUARDED(call)                                                                                                  \
    do {                                                                                                               \
        fault = 0;                                                                                                     \
        __try {                                                                                                        \
            call;                                                                                                      \
        } __except (fault = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                           \
        }                                                                                                              \
    } while (0)
#endif

/// Make the call and print its answer, or the exception that it raised, and the
/// last error when the call set one.
#define ASK(expr)                                                                                                      \
    ({                                                                                                                 \
        SetLastError(4242);                                                                                            \
        GUARDED(answer = (long long)(expr));                                                                           \
        said();                                                                                                        \
    })

static __attribute__((unused)) void said(void) {
    DWORD e = GetLastError();
    if (fault) printf(" fault %lx", fault);
    else if (answer > 0x7FFFFFFF || answer < -0x7FFFFFFF) printf(" %llx", answer);
    else if (answer < -100 || answer > 0xFFFFF) printf(" %lx", (DWORD)answer);
    else printf(" %lld", answer);
    if (e != 4242) printf(" (error %lu)", e);
}

static void unit(unsigned c) {
    if (c == 0) printf(".");
    else if (c >= 32 && c < 127) printf("%c", c);
    else printf("\\x%x", c);
}
static __attribute__((unused)) void bytes(const char *b, int n) {
    printf(" [");
    for (int i = 0; i < n; i++) unit((BYTE)b[i]);
    printf("]");
}
static __attribute__((unused)) void units(const WCHAR *b, int n) {
    printf(" [");
    for (int i = 0; i < n; i++) unit(b[i]);
    printf("]");
}
static __attribute__((unused)) void hex(const void *b, int n) {
    for (int i = 0; i < n; i++) printf(" %02x", ((const BYTE *)b)[i]);
}

/// Windows wants each exception frame of 32-bit code below the one before it on the stack,
/// which only a call makes sure of.
static __attribute__((noinline, unused)) void run(void (*volatile f)(void)) { f(); }

/// A part of the program, after which the others still run.
#define PART(f)                                                                                                        \
    ({                                                                                                                 \
        printf("== " #f "\n");                                                                                         \
        ended = 0;                                                                                                     \
        GUARDED((run(f), ended = 1));                                                                                    \
        if (!ended) printf("\n!! " #f " ended by %lx\n", fault);                                                        \
    })
#endif

// The parts of each width: T is the character, T_("...") a text, and NAME(x) a
// function's name.
#ifdef WIDE
#undef T
#undef T_
#undef NAME
#undef FT
#undef SHOW
#undef IN
#if WIDE
#define T WCHAR
#define T_(s) L##s
#define NAME(x) x##W
#define FT(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(shl, #name "W")
#define SHOW units
#else
#define T char
#define T_(s) s
#define NAME(x) x##A
#define FT(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(shl, #name "A")
#define SHOW bytes
#endif
#endif
