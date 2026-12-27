// M11 (D1329): what the m11_b_p19_* programs share, over m11_b_p01.h: a line
// for each value with what it should be when it is not, and errno beside a
// call. The exit code counts the differences.
#ifndef MODULE
#define MODULE L"msvcrt.dll"
#endif
#include "m11_b_p01.h"

static int failures;

// What a program printed before a crash is not lost.
__attribute__((constructor)) static void unbuffered(void) { setvbuf(stdout, 0, _IONBF, 0); }

__attribute__((unused)) static void check(const char *name, long long got, long long want) {
    printf("%s: %lld%s\n", name, got, got == want ? "" : " WRONG");
    if (got != want) {
        printf("  wanted %lld\n", want);
        failures++;
    }
}

// A condition; the line does not show a value that differs between runs.
__attribute__((unused)) static void yes(const char *name, int ok) {
    printf("%s: %s\n", name, ok ? "yes" : "no WRONG");
    failures += !ok;
}

__attribute__((unused)) static void text(const char *name, const char *got, const char *want) {
    int ok = got && !strcmp(got, want);
    printf("%s: \"%s\"%s\n", name, got ? bytes(got, (int)strlen(got)) : "(null)", ok ? "" : " WRONG");
    if (!ok) {
        printf("  wanted \"%s\"\n", bytes(want, (int)strlen(want)));
        failures++;
    }
}

__attribute__((unused)) static void wide(const char *name, const wchar_t *got, const wchar_t *want) {
    int ok = got && !wcscmp(got, want);
    printf("%s: L\"%s\"%s\n", name, got ? units(got, (int)wcslen(got)) : "(null)", ok ? "" : " WRONG");
    if (!ok) {
        printf("  wanted L\"%s\"\n", units(want, (int)wcslen(want)));
        failures++;
    }
}

// A call and the errno it leaves, from 0; needs _errno in FUNCTIONS.
#define ERR(name, call, want, error) \
    do { \
        *p__errno() = 0; \
        long long got_ = (long long)(call); \
        int errno_ = *p__errno(); \
        check(name, got_, want); \
        check(name ".errno", errno_, error); \
    } while (0)

static int done(void) {
    printf("missing: %d\nfailures: %d\n", missing, failures);
    return failures + missing;
}
