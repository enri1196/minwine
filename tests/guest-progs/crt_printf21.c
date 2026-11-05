// level: crt
//
// M8b Task 21 phase 3 (D182): UCRT's positional (_p) and secure (_s)
// printf entry points: __stdio_common_vfprintf_p, _vfwprintf_p,
// _vsprintf_p, _vswprintf_p, _vfprintf_s, _vfwprintf_s, _vsnprintf_s and
// _vsnwprintf_s, through the header wrappers that call them. Learn's
// examples and its _vsnprintf_s behaviour summary. Argument checks the
// oracle does not share are in crt_printf21_windows (D49).
#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void show(const char *what, int r, const char *buf) {
    printf("%s: ret %d [%s] handler %d errno %d\n", what, r, buf, handled, r < 0 ? errno : 0);
    handled = 0;
    errno = 0;
}

static void show_wide(const char *what, int r, const wchar_t *buf) {
    printf("%s: ret %d [", what, r);
    for (; *buf; buf++) printf("%c", (char)*buf);
    printf("] handler %d\n", handled);
    handled = 0;
    errno = 0;
}

static int vs(char *buf, size_t size, size_t count, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = _vsnprintf_s(buf, size, count, fmt, ap);
    va_end(ap);
    return r;
}

int main(void) {
    _set_invalid_parameter_handler(handler);
    int i = 1, j = 2, k = 3;
    double x = 0.1, y = 2.22, z = 333.3333;
    const char *s1 = "abc", *s2 = "def", *s3 = "ghi";

    // Learn's positional_args.c, through _fprintf_p to stdout.
    _fprintf_p(stdout, "%d %d %d\n", i, j, k);
    _fprintf_p(stdout, "%3$d %1$d %2$d\n", i, j, k);
    _fprintf_p(stdout, "%1$d %2$d %1$d\n", i, j);
    _fprintf_p(stdout, "%1$s %2$s %3$s\n", s1, s2, s3);
    _fprintf_p(stdout, "%3$s %1$s %2$s\n", s1, s2, s3);
    _fprintf_p(stdout, "%3$*5$f %2$.*4$f %1$*4$.*5$f\n", x, y, z, j, k);
    _fprintf_p(stdout, "%1$*2$s|\n", "Hello", 10);
    _fprintf_p(stdout, "%2$*1$s|\n", 10, "Hello");
    fflush(stdout);
    _fwprintf_p(stdout, L"%2$ls %1$d %2$ls\n", 7, L"wide");
    fflush(stdout);

    char b[64];
    show("_sprintf_p", _sprintf_p(b, sizeof b, "%2$s-%1$s-%2$s", "a", "b"), b);
    show("_sprintf_p ordinary", _sprintf_p(b, sizeof b, "%s+%d", "n", 5), b);
    wchar_t w[32];
    show_wide("_swprintf_p", _swprintf_p(w, 32, L"%2$d %1$d", 10, 20), w);

    int n = fprintf_s(stdout, "fprintf_s %s %5.2f\n", "ok", 2.5);
    fflush(stdout);
    printf("fprintf_s returned %d\n", n);
    n = fwprintf_s(stdout, L"fwprintf_s %d\n", 42);
    fflush(stdout);
    printf("fwprintf_s returned %d\n", n);

    // The _vsnprintf_s behaviour summary, with a 10-unit buffer.
    show("Learn example 1", vs(b, 10, _TRUNCATE, "%s %s", "Hi", "there"), b);
    show("Learn example 2", vs(b, 10, _TRUNCATE, "%s %s", "Hi", "there!"), b);
    show("Learn example 3", vs(b, 10, _TRUNCATE, "%s %s", "Hi", "there!!"), b);
    show("count < size, fits", vs(b, 10, 5, "%s", "abc"), b);
    show("count < size, longer", vs(b, 10, 5, "%s", "abcdefgh"), b);
    show("count >= size, fits", vs(b, 10, 20, "%s", "abc"), b);
    wchar_t ww[6];
    int r = _snwprintf_s(ww, 6, _TRUNCATE, L"%ls", L"abcdefgh");
    show_wide("_snwprintf_s truncate", r, ww);
    r = _snwprintf_s(ww, 6, 3, L"%d", 123456);
    show_wide("_snwprintf_s count", r, ww);
    return 0;
}
