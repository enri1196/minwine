// level: crt
//
// M8b Task 21 phase 4 (D183): UCRT's scanf entry points
// __stdio_common_vsscanf, __stdio_common_vswscanf, __stdio_common_vfscanf
// and __stdio_common_vfwscanf, through the header wrappers (sscanf,
// _snscanf, sscanf_s, swscanf, swscanf_s, fscanf, fscanf_s, fwscanf) and
// directly with an explicit options word. Learn's "Format specification
// fields: scanf and wscanf functions", "scanf Type Field Characters",
// "scanf Width Specification" and the sscanf/sscanf_s/fscanf pages.
// Documented behaviour the oracle does not share is in crt_scanf21_windows
// (D49).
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

static void wide(const wchar_t *s) {
    for (; *s; s++) printf(*s < 128 ? "%c" : "\\u%04x", *s);
}

// The narrow and wide string functions with an explicit options word.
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
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    int a = 0, b = 0, c = 0, n = 0;
    unsigned u = 0;
    short h = 0;
    signed char hh = 0;
    long long ll = 0;
    void *p = 0;
    float f = 0;
    double d = 0;
    char s1[32], s2[32], ch[4];
    wchar_t w1[32], w2[32];

    // Integers, sizes and bases.
    int r = sscanf("  42 -7 0x1A 012 ff 4294967295", "%d %i %i %i %x %u", &a, &b, &c, &n, &u, &u);
    printf("ints: %d [%d %d %d %d %x]\n", r, a, b, c, n, u);
    r = sscanf("-1 70000 8000000000 1234", "%hhd %hd %lld %p", &hh, &h, &ll, &p);
    printf("sizes: %d [%d %d %lld %llx]\n", r, hh, h, ll, (unsigned long long)(uintptr_t)p);
    r = sscanf("123456", "%2d%3d%d", &a, &b, &c);
    printf("widths: %d [%d %d %d]\n", r, a, b, c);
    r = sscanf("077 0X10 -0", "%o %x %i", &a, &b, &c);
    printf("octal hex: %d [%d %d %d]\n", r, a, b, c);
    r = ss(0, "99999 2147483648", (size_t)-1, "%I64d %I32d", &ll, &a);
    printf("I64 I32: %d [%lld %d]\n", r, ll, a);

    // Floats: float by default, double with l and L.
    r = ss(0, "3.25 1.5e2 -0x1.8p1 inf", (size_t)-1, "%f %lf %lf %Lf", &f, &d, &d, &d);
    printf("floats: %d [%g %g]\n", r, f, d);
    r = sscanf("-0x1.8p1", "%lf", &d);
    printf("hexadecimal through %%lf: %d [%g]\n", r, d);
    r = sscanf("1.5e2", "%lf", &d);
    printf("exponent: %d [%g]\n", r, d);
    r = sscanf("2.5xyz", "%lf%s", &d, s1);
    printf("float stop: %d [%g %s]\n", r, d, s1);

    // Strings, characters, sets and suppression.
    r = sscanf("hello world", "%s %s", s1, s2);
    printf("strings: %d [%s|%s]\n", r, s1, s2);
    memset(ch, '#', sizeof ch);
    r = sscanf("  abcdef", "%3c", ch);
    printf("chars keep white space: %d [%.4s]\n", r, ch);
    r = sscanf("abc123def", "%[a-z]%[0-9]%s", s1, s2, s1 + 16);
    printf("sets: %d [%s|%s|%s]\n", r, s1, s2, s1 + 16);
    r = sscanf("xyz]q", "%[^]]%*c%s", s1, s2);
    printf("negated set with ]: %d [%s|%s]\n", r, s1, s2);
    r = sscanf("zyx", "%[z-x]", s1);
    printf("reversed range: %d [%s]\n", r, s1);
    r = sscanf("1 2 3", "%d %*d %d", &a, &b);
    printf("suppressed: %d [%d %d]\n", r, a, b);
    r = sscanf("abc 12", "%*s %d%n", &a, &n);
    printf("count: %d [%d %d]\n", r, a, n);

    // Literals, matching failures and EOF.
    printf("empty input: %d\n", sscanf("", "%d", &a));
    printf("no digits: %d\n", sscanf("abc", "%d", &a));
    printf("literal match: %d\n", sscanf("5,6", "%d,%d", &a, &b));
    printf("literal mismatch: %d\n", sscanf("5;6", "%d,%d", &a, &b));
    printf("input ends after first: %d\n", sscanf("5", "%d,%d", &a, &b));
    printf("percent: %d\n", sscanf("100%", "%d%%", &a));
    printf("format white space matches none: %d\n", sscanf("12", "%d %n", &a, &n));

    // _snscanf: the count limits the input.
    r = _snscanf("15 12 14...", 6, "%s %f", s1, &f);
    printf("_snscanf: %d [%s %g]\n", r, s1, f);
    r = _snscanf("12345", 3, "%d", &a);
    printf("_snscanf digits: %d [%d]\n", r, a);

    // Secure forms: a size follows every c, s and [ buffer.
    r = sscanf_s("15 12 14...", "%s", s1, (unsigned)sizeof s1);
    printf("sscanf_s string: %d [%s]\n", r, s1);
    r = sscanf_s("xyz", "%c", ch, 1u);
    printf("sscanf_s char: %d [%c]\n", r, ch[0]);
    r = sscanf_s("abcd efgh", "%4c %[a-z]", ch, 4u, s2, (unsigned)sizeof s2);
    printf("sscanf_s %%4c and set: %d [%.4s|%s]\n", r, ch, s2);
    r = sscanf_s("abcdefgh 7", "%3s", s1, 4u);
    printf("sscanf_s width fits: %d [%s]\n", r, s1);
    r = sscanf_s("1 abc 2", "%d %*s %d", &a, &b);
    printf("sscanf_s suppressed takes no size: %d [%d %d]\n", r, a, b);

    // Wide strings, through swscanf (mingw's options: legacy wide
    // specifiers, so %s is wide and %hs narrow).
    r = swscanf(L"wide 42 narrow", L"%s %d %hs", w1, &a, s1);
    printf("swscanf: %d [", r);
    wide(w1);
    printf(" %d %s]\n", a, s1);
    r = swscanf(L"\x00e9t\x00e9 x", L"%s %c", w1, w2);
    printf("swscanf Latin-1: %d [", r);
    wide(w1);
    printf(" %c]\n", (char)w2[0]);
    r = swscanf(L"ab12", L"%[a-z]%d", w1, &a);
    printf("swscanf set: %d [", r);
    wide(w1);
    printf(" %d]\n", a);
    r = swscanf(L"one two", L"%S %ls", s1, w2);
    printf("swscanf %%S narrow, %%ls wide: %d [%s ", r, s1);
    wide(w2);
    printf("]\n");
    r = swscanf_s(L"abc def", L"%s %hs", w1, 32u, s1, 32u);
    printf("swscanf_s: %d [", r);
    wide(w1);
    printf(" %s]\n", s1);
    r = swscanf(L"1.5 0x10", L"%lf %x", &d, &a);
    printf("swscanf numbers: %d [%g %d]\n", r, d, a);

    // Narrow functions storing wide characters.
    r = sscanf("abc d", "%ls %lc", w1, w2);
    printf("sscanf %%ls %%lc: %d [", r);
    wide(w1);
    printf(" %c]\n", (char)w2[0]);
    r = sscanf("xy", "%S", w1);
    printf("sscanf %%S: %d [", r);
    wide(w1);
    printf("]\n");

    // Options explicitly: the length bounds the input.
    r = sw(2, L"12345", 2, L"%d", &a);
    printf("vswscanf length: %d [%d]\n", r, a);
    r = ss(0, "77 88", 2, "%d %d", &a, &b);
    printf("vsscanf length: %d [%d]\n", r, a);
    r = ss(1, "secure", (size_t)-1, "%s", s1, (unsigned)sizeof s1);
    printf("vsscanf secure option: %d [%s]\n", r, s1);

    // Streams: what stops a field stays in the stream.
    FILE *fp = fopen("scanf21.txt", "w+");
    if (!fp) return 1;
    fputs("a-string 65000 3.14159x\n12abc 0x1Fz  word\n", fp);
    rewind(fp);
    long l = 0;
    r = fscanf(fp, "%s", s1);
    printf("fscanf string: %d [%s]\n", r, s1);
    r = fscanf(fp, "%ld", &l);
    printf("fscanf long: %d [%ld]\n", r, l);
    r = fscanf(fp, "%f", &f);
    printf("fscanf float: %d [%f]\n", r, f);
    r = fscanf(fp, "%c", ch);
    printf("fscanf char: %d [%c]\n", r, ch[0]);
    r = fscanf(fp, "%d", &a);
    printf("fscanf int: %d [%d] next '%c'\n", r, a, fgetc(fp));
    r = fscanf(fp, "%*s %x", &a);
    printf("fscanf hex: %d [%d] next '%c'\n", r, a, fgetc(fp));
    r = fscanf_s(fp, "%s", s2, (unsigned)sizeof s2);
    printf("fscanf_s: %d [%s]\n", r, s2);
    rewind(fp);
    r = fwscanf(fp, L"%s %d", w1, &a);
    printf("fwscanf: %d [", r);
    wide(w1);
    printf(" %d] next '%c'\n", a, fgetc(fp));
    fclose(fp);
    remove("scanf21.txt");
    printf("handler calls: %d\n", handled);
    return 0;
}
