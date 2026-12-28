// level: kernel32-only
// cflags: -fno-builtin
//
// m11_crt_handler_probe.c with the calls of m11_crt_handler_rows2.h (D1463): files,
// streams and what else reports a bad argument, and ucrtbase.dll's _o_ functions
// besides the plain ones and msvcrt.dll's. It only observes. The file it works on is
// its own, in the current directory, and is gone after it.
#ifdef __i386__
#define WIDE(n) ((__INTPTR_TYPE__)(unsigned)(n)), ((__INTPTR_TYPE__)((long long)(n) >> 32))
#else
#define WIDE(n) (n)
#endif

static const char name[] = "m11_crt_handler.tmp";
static const unsigned short wname[] = L"m11_crt_handler.tmp";
static char big[512];
static void *place;
static long long minus[] = {-5, -5};
static void *empty[] = {0};
static void *words[] = {"abc", 0};

#define MORE_ROWS "m11_crt_handler_rows2.h"
#include "m11_crt_handler_probe.c"
