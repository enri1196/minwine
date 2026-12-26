// What P17's programs share (D1324): shlwapi through the SDK's import
// library, checks that are counted, and text comparisons in both widths.
#ifndef M11_B_P17_H
#define M11_B_P17_H
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <shlwapi.h>

static int fails;

static __attribute__((unused)) void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static __attribute__((unused)) void observe(const char *what, long long value) {
    printf("observe %s: %lld\n", what, value);
}

static __attribute__((unused)) void observe_text(const char *what, const WCHAR *text) {
    printf("observe %s: %ls\n", what, text);
}

static __attribute__((unused)) int same_w(const WCHAR *a, const WCHAR *b) {
    int ok = a && wcscmp(a, b) == 0;
    if (!ok) printf("  got \"%ls\" want \"%ls\"\n", a ? a : L"(null)", b);
    return ok;
}

static __attribute__((unused)) int same_a(const char *a, const char *b) {
    int ok = a && strcmp(a, b) == 0;
    if (!ok) printf("  got \"%s\" want \"%s\"\n", a ? a : "(null)", b);
    return ok;
}

/// A character's place in its string, -1 for NULL.
#define AT(call, text) at_((call), (text), sizeof *(text))
static __attribute__((unused)) long long at_(const void *p, const void *text, size_t unit) {
    return p ? ((const char *)p - (const char *)text) / (long long)unit : -1;
}

/// The function `ret name(...)` of `dll`, for names the SDK's library or
/// header lacks.
static __attribute__((unused)) FARPROC proc_of(const char *dll, const char *name) {
    FARPROC p = GetProcAddress(LoadLibraryA(dll), name);
    if (!p) {
        printf("export %s: FAIL\n", name);
        fflush(stdout);
        ExitProcess(2);
    }
    return p;
}
#define FN(dll, ret, name, ...)                                                                                        \
    typedef ret(WINAPI *name##_t)(__VA_ARGS__);                                                                        \
    name##_t p##name = (name##_t)(void *)proc_of(dll, #name)
#endif
