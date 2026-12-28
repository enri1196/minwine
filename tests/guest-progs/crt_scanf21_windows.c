// level: crt
//
// M8b Task 21 phase 4 (D183, D49): documented scanf behaviour the oracle
// Wine does not share. Self-checking; exits 1 on a failure.
// - EOF when the input ends before the first conversion, also after white
//   space or a matched literal (Learn's sscanf/fscanf return values; Wine
//   returns 0);
// - %a/%A read hexadecimal floats (Learn's type field table; Wine fails);
// - a secure field that does not fit writes nothing (Learn's scanf_s;
//   Wine clears the first element);
// - NULL input, format or stream and a zero _snscanf length invoke the
//   handler and give EOF with EINVAL (Learn; Wine faults or skips the
//   handler);
// - the wide functions without LEGACY_WIDE_SPECIFIERS read %s narrow (the
//   options word's meaning, D106; Wine ignores it).
#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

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

static int ss(unsigned long long options, const char *in, size_t n, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = __stdio_common_vsscanf(options, in, n, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int sw(unsigned long long options, const wchar_t *in, size_t n, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = __stdio_common_vswscanf(options, in, n, fmt, NULL, ap);
    va_end(ap);
    return r;
}

int main(void) {
    _set_invalid_parameter_handler(handler);
    int a = 5, b = 6;
    double d = 0;
    char s[8];
    wchar_t w[8];

    check("white space only: EOF", sscanf("   ", "%d", &a) == EOF);
    check("matched literal then end: EOF", sscanf("x", "x%d", &a) == EOF);
    check("%la reads a hexadecimal float", ss(0, "-0x1.8p1", (size_t)-1, "%la", &d) == 1 && d == -3.0);
    check("%lA too", ss(0, "0x1p-2", (size_t)-1, "%lA", &d) == 1 && d == 0.25);

    memset(s, '#', sizeof s);
    int r = sscanf_s("toolong 7", "%s %d", s, 4u, &a);
    check("sscanf_s too small: field not counted, scan ends", r == 0 && a == 5);
    check("sscanf_s too small: an empty string over what was read", s[0] == 0 && s[1] == 'o' && s[3] == '#'); // C13
    memset(s, '#', sizeof s);
    r = sscanf_s("abcd", "%3c", s, 2u);
    check("sscanf_s %3c into 2: an empty string over what was read", r == 0 && s[0] == 0 && s[1] == 'b' && s[2] == '#');

    const char *volatile no_text = NULL;
    FILE *volatile no_file = NULL;
    r = sscanf(no_text, "%d", &a);
    check("NULL input: EOF, handler, EINVAL", r == EOF && handled == 1 && errno == EINVAL);
    r = ss(0, "1", (size_t)-1, no_text, &a);
    check("NULL format: EOF, handler, EINVAL", r == EOF && handled == 1 && errno == EINVAL);
    r = fscanf(no_file, "%d", &a);
    check("NULL stream: EOF, handler, EINVAL", r == EOF && handled == 1 && errno == EINVAL);
    r = _snscanf("12", 0, "%d", &a);
    check("_snscanf length 0: EOF, no error", r == EOF && handled == 0 && errno == 0); // native run C13

    memset(s, 0, sizeof s);
    r = sw(0, L"iso wide", (size_t)-1, L"%s %ls", s, w);
    check("ISO wide specifiers: %s narrow", r == 2 && strcmp(s, "iso") == 0 && wcscmp(w, L"wide") == 0);

    FILE *fp = fopen("scanf21w.txt", "w+");
    if (!fp) return 1;
    fputs("12\n", fp);
    rewind(fp);
    r = fscanf(fp, "%d", &a);
    r = fscanf(fp, "%d", &b);
    check("fscanf: end of file after white space: EOF", r == EOF && feof(fp));
    fclose(fp);
    remove("scanf21w.txt");
    return failed;
}
