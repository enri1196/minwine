// level: crt
//
// M8b Task 21 phase 3 (D182, D49): argument and format checks of UCRT's
// positional and secure printf entry points, from Learn ("printf_p
// Positional Parameters", "printf_s", the "_vsnprintf_s" behaviour
// summary). Self-checking; exits 1 on a failure. D182 records which of
// these the oracle Wine shares; "buffer NULL, size 0, count 0 returns 0"
// is one it does not (Wine returns 1).
#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int handled, failed;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed |= !ok;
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
    char b[16];
    int r = _sprintf_p(b, sizeof b, "%1$d %d", 1, 2);
    check("_sprintf_p mixing positional and ordinary: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = _sprintf_p(b, sizeof b, "%2$d", 1, 2);
    check("_sprintf_p unused parameter 1: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = _sprintf_p(b, sizeof b, "%101$d", 1);
    check("_sprintf_p position past _ARGMAX: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = fprintf_s(stdout, "%y");
    check("fprintf_s invalid specification: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = fprintf_s(stdout, NULL);
    check("fprintf_s NULL format: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);

    memcpy(b, "zzzz", 5);
    r = vs(NULL, 0, 0, "%d", 1);
    check("_vsnprintf_s buffer NULL, size 0, count 0: 0, no handler", r == 0 && handled == 0);
    r = vs(NULL, 4, 0, "%d", 1);
    check("_vsnprintf_s buffer NULL, size 4: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = vs(b, 0, 3, "%d", 1);
    check("_vsnprintf_s size 0: -1, handler, EINVAL, nothing written", r == -1 && handled == 1 && errno == EINVAL && b[0] == 'z');
    r = vs(b, 10, 0, "%d", 1);
    check("_vsnprintf_s count 0: -1, terminated, no handler", r == -1 && b[0] == 0 && handled == 0);
    memcpy(b, "zzzz", 5);
    r = vs(b, 10, 20, "%s", "0123456789abc");
    check("_vsnprintf_s too long, count >= size: -1, handler, ERANGE, emptied",
          r == -1 && handled == 1 && errno == ERANGE && b[0] == 0);
    r = vs(b, 10, 5, NULL);
    check("_vsnprintf_s NULL format: -1, handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    return failed;
}
