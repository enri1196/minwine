// level: crt
//
// M11 (D1322, D1323): msvcrt's formatting into and scanning from strings, and
// its dates, against Wine's (tests/conformance/m11_b_p16_format): swprintf
// (without a count, unlike the later runtimes'), swprintf_s, _swprintf_c,
// _swprintf_p_l; swscanf and swscanf_s; the _l forms with a NULL locale; sscanf;
// wcsftime; _strdate and _strtime beside GetLocalTime. Exponents have three
// digits (Learn before Visual Studio 2015).
//
// Not here, but in m11_b_p16_learn: a buffer too small for _swprintf_c or
// wcsftime, NULL arguments, the time zone's name and the conversions that came
// with Visual Studio 2015.
#define MODULE L"msvcrt.dll"
#include <wchar.h>
#include <time.h>
typedef const wchar_t *W;
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(int, swprintf, (wchar_t *, W, ...)) \
    X(int, swprintf_s, (wchar_t *, size_t, W, ...)) \
    X(int, _swprintf_s_l, (wchar_t *, size_t, W, _locale_t, ...)) \
    X(int, _swprintf_c, (wchar_t *, size_t, W, ...)) \
    X(int, _swprintf_c_l, (wchar_t *, size_t, W, _locale_t, ...)) \
    X(int, _swprintf_p_l, (wchar_t *, size_t, W, _locale_t, ...)) \
    X(int, swscanf, (W, W, ...)) \
    X(int, _swscanf_l, (W, W, _locale_t, ...)) \
    X(int, swscanf_s, (W, W, ...)) \
    X(int, _swscanf_s_l, (W, W, _locale_t, ...)) \
    X(int, sscanf, (const char *, const char *, ...)) \
    X(size_t, wcsftime, (wchar_t *, size_t, W, const struct tm *)) \
    X(size_t, _wcsftime_l, (wchar_t *, size_t, W, const struct tm *, _locale_t)) \
    X(char *, _strdate, (char *)) \
    X(char *, _strtime, (char *))
#include "m11_b_p01.h"

static wchar_t out[2][80];

static void show(const char *f, int r, int l) {
    printf("%s: %d %s%s\n", f, r, r >= 0 ? units(out[0], r + 1) : "", r != l || memcmp(out[0], out[1], sizeof *out) ? " DIFFERS" : "");
}

// Through swprintf and _swprintf_c_l, and again through swprintf_s and its _l.
#define FORMAT(f, ...) \
    FILL(out); \
    show(#f, p_swprintf(out[0], L##f, ##__VA_ARGS__), p__swprintf_c_l(out[1], 80, L##f, NULL, ##__VA_ARGS__)); \
    FILL(out); \
    if (p_swprintf_s(out[0], 80, L##f, ##__VA_ARGS__) != p__swprintf_s_l(out[1], 80, L##f, NULL, ##__VA_ARGS__) || \
        wcscmp(out[0], out[1])) \
        printf("  the _s forms DIFFER\n");

static void format(void) {
    FORMAT("%d|%i|%u", -7, 42, 4000000000u)
    FORMAT("%5d|%-5d|%05d|%+d|% d", 42, 42, 42, 42, 42)
    FORMAT("%x|%X|%#x|%#X|%o|%#o", 0xbeef, 0xbeef, 0xbeef, 0xbeef, 8, 8)
    FORMAT("%.3d|%8.3d|%.0d|%*d|%-*d|%.*d", 5, 5, 0, 4, 1, 4, 1, 2, 1)
    FORMAT("%hd|%hu|%ld|%lu", 65537, 65537, -5L, 5UL)
    FORMAT("%I64d|%I64x|%I32d|%I64u", -5000000000LL, 0x123456789LL, -3, 18446744073709551615ULL)
    FORMAT("%s|%ls|%hs|%S", L"wide", L"wide", "narrow", "narrow")
    FORMAT("%8s|%-8s|%.2s|%8.2s", L"abc", L"abc", L"abc", L"abc")
    FORMAT("%c|%C|%hc|%lc|%3c|%-3c|", 'a', 'b', 'c', L'd', 'e', 'f')
    FORMAT("%f|%.2f|%8.1f|%-8.1f|%08.1f|%+.0f", 1.5, 2.25, -3.5, 3.5, 3.5, 7.0)
    FORMAT("%e|%.2E|%.0e|%#.0e", 12345.678, 0.00012345, 5.0, 5.0)
    FORMAT("%g|%g|%G|%#g|%.3g", 0.0001, 1e10, 1e-10, 2.0, 1234.5)
    FORMAT("%%|100%%")
    FORMAT("no conversion")
    FORMAT("")
    int n = -1, m = -1;
    FILL(out);
    show("abc%nd", p_swprintf(out[0], L"abc%nd", &n), p__swprintf_c(out[1], 80, L"abc%nd", &m));
    printf("%%n %d %d\n", n, m);
    FILL(out);
    show("exact room", p__swprintf_c(out[0], 4, L"%s", L"abc"), p_swprintf_s(out[1], 4, L"%s", L"abc"));
    FILL(out);
    int r = p__swprintf_p_l(out[0], 80, L"%2$s-%1$d-%2$s", NULL, 5, L"x");
    printf("_swprintf_p_l: %d %s\n", r, units(out[0], 6));
    r = p__swprintf_p_l(out[0], 80, L"%d %s", NULL, 5, L"x");
    printf("_swprintf_p_l: %d %s\n", r, units(out[0], 4));
}

static void scan(void) {
    int i[4], r;
    short h;
    long long q;
    float f;
    double d;
    wchar_t a[8], b[8], c;
    char n[8];
    memset(i, 0, sizeof i);
    r = p_swscanf(L" 12 -0x1F 017 ff", L"%d %i %o %x", i, i + 1, i + 2, i + 3);
    printf("swscanf ints: %d %d %d %d %d\n", r, i[0], i[1], i[2], i[3]);
    r = p__swscanf_l(L"123456 -5000000000", L"%2d%*2d%hd %I64d", NULL, i, &h, &q);
    printf("_swscanf_l widths: %d %d %d %lld\n", r, i[0], h, q);
    r = p_swscanf(L"1.5e1,-2.25", L"%f,%lf", &f, &d);
    printf("swscanf floats: %d %.3f %.3f\n", r, f, d);
    FILL(a), FILL(b);
    r = p_swscanf(L"one two", L"%s%7ls", a, b);
    printf("swscanf words: %d %s %s\n", r, units(a, 5), units(b, 5));
    FILL(a), FILL(n);
    r = p_swscanf(L"one two", L"%hs %c%C", n, &c, n + 5);
    printf("swscanf narrow: %d %s %s\n", r, bytes(n, 8), units(&c, 1));
    FILL(a), FILL(b);
    r = p_swscanf(L"abc123-x]", L"%[a-c]%[^-]-%*c%n%[]]", a, b, i, n);
    printf("swscanf sets: %d %s %s at %d\n", r, units(a, 5), units(b, 5), i[0]);
    printf("swscanf none: %d %d %d\n", p_swscanf(L"", L"%d", i), p_swscanf(L"x", L"%d", i), p_swscanf(L"1 x", L"%d %d", i, i));
    printf("swscanf literal: %d %d\n", p_swscanf(L"a 5", L"a%d", i), p_swscanf(L"b5", L"a%d", i));
    FILL(a), FILL(b);
    r = p_swscanf_s(L"one two 7", L"%s %3s %d", a, 8u, b, 8u, i);
    printf("swscanf_s: %d %s %s %d\n", r, units(a, 5), units(b, 5), i[0]);
    FILL(a), FILL(b);
    r = p__swscanf_s_l(L"xyz abcdefgh 7", L"%c%[y-z] %[a-z] %d", NULL, &c, 1u, a, 4u, b, 4u, i);
    printf("_swscanf_s_l: %d %s %s\n", r, units(&c, 1), units(a, 4));
    FILL(n);
    char m[8];
    FILL(m);
    r = p_sscanf(" 12 0x1f,abc:de 2.5", "%d %i,%[a-c]:%2c%lf", i, i + 1, n, m, &d);
    printf("sscanf: %d %d %d %s %s %.2f\n", r, i[0], i[1], bytes(n, 5), bytes(m, 4), d);
    FILL(a);
    r = p_sscanf("one 5000000000 -3 ff", "%ls %I64d %hd %x", a, &q, &h, i);
    printf("sscanf sizes: %d %s %lld %d %x\n", r, units(a, 5), q, h, i[0]);
}

static void dates(void) {
    // Days of three kinds: the first of a leap year, its last, and a Sunday noon.
    static const struct tm days[] = {
        {5, 4, 3, 1, 0, 100, 6, 0, 0}, {59, 59, 23, 31, 11, 100, 0, 365, 0}, {0, 0, 12, 4, 6, 99, 0, 184, 0}};
    static const wchar_t *const each[] = {L"%a|%A|%b|%B", L"%c|%x|%X", L"%d|%H|%I|%j|%m|%M|%p|%S", L"%U|%w|%W|%y|%Y|%%",
                                          L"%#d|%#H|%#I|%#j|%#m|%#M|%#S|%#U|%#w|%#W|%#y|%#Y", L"%#c", L"%#x", L"plain"};
    wchar_t a[120], b[120];
    for (int i = 0; i < 3; i++)
        for (int k = 0; k < (int)(sizeof each / sizeof *each); k++) {
            FILL(a), FILL(b);
            int r = (int)p_wcsftime(a, 120, each[k], &days[i]), l = (int)p__wcsftime_l(b, 120, each[k], &days[i], NULL);
            printf("wcsftime %s: %d %s%s\n", units(each[k], (int)wcslen(each[k])), r, units(a, r + 1),
                   r != l || memcmp(a, b, sizeof a) ? " _l DIFFERS" : "");
        }

    char date[12], time[12], want[2][24];
    int ok = 0;
    for (int tries = 0; tries < 5 && !ok; tries++) {
        SYSTEMTIME now[2];
        FILL(date), FILL(time);
        GetLocalTime(&now[0]);
        char *d = p__strdate(date), *t = p__strtime(time);
        GetLocalTime(&now[1]);
        for (int i = 0; i < 2; i++)
            sprintf(want[i], "%02d/%02d/%02d %02d:%02d:%02d", now[i].wMonth, now[i].wDay, now[i].wYear % 100, now[i].wHour,
                    now[i].wMinute, now[i].wSecond);
        char got[24];
        sprintf(got, "%s %s", d, t);
        ok = d == date && t == time && (!strcmp(got, want[0]) || !strcmp(got, want[1])) && date[9] == '#' && time[9] == '#';
    }
    printf("_strdate and _strtime are GetLocalTime's: %s\n", ok ? "yes" : "no");
}

int main(void) {
    load();
    if (missing)
        return 100;
    format();
    scan();
    dates();
    return 0;
}
