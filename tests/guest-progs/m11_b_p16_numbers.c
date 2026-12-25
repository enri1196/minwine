// level: crt
//
// M11 (D1322, D1323): msvcrt's numbers from text and text from integers, each
// function with its wide form and its form with a locale, against Wine's
// (tests/conformance/m11_b_p16_numbers). The inputs follow the C standard's
// grammar of the strto functions, each part of it present, absent and wrong,
// and the limits of the types. One line has the results of the narrow function;
// "other" counts the forms that answered otherwise.
//
// Not here, because Wine answers otherwise than C, Learn or its own other
// functions, but in m11_b_p16_learn: "0x" without a digit, a negative number out
// of an unsigned type's range, atoi's saturation, _ui64toa_s and _ui64tow_s with
// a buffer too small, and the text of floating-point numbers that only one of
// the old and the new C runtimes reads.
#define MODULE L"msvcrt.dll"
#define TO_TEXT(name, type) \
    X(char *, _##name##toa, (type, char *, int)) \
    X(wchar_t *, _##name##tow, (type, wchar_t *, int)) \
    X(errno_t, _##name##toa_s, (type, char *, size_t, int)) \
    X(errno_t, _##name##tow_s, (type, wchar_t *, size_t, int))
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(long, strtol, (const char *, char **, int)) \
    X(unsigned long, strtoul, (const char *, char **, int)) \
    X(__int64, _strtoi64, (const char *, char **, int)) \
    X(unsigned __int64, _strtoui64, (const char *, char **, int)) \
    X(long, _strtol_l, (const char *, char **, int, _locale_t)) \
    X(unsigned long, _strtoul_l, (const char *, char **, int, _locale_t)) \
    X(__int64, _strtoi64_l, (const char *, char **, int, _locale_t)) \
    X(unsigned __int64, _strtoui64_l, (const char *, char **, int, _locale_t)) \
    X(long, wcstol, (const wchar_t *, wchar_t **, int)) \
    X(unsigned long, wcstoul, (const wchar_t *, wchar_t **, int)) \
    X(__int64, _wcstoi64, (const wchar_t *, wchar_t **, int)) \
    X(unsigned __int64, _wcstoui64, (const wchar_t *, wchar_t **, int)) \
    X(long, _wcstol_l, (const wchar_t *, wchar_t **, int, _locale_t)) \
    X(unsigned long, _wcstoul_l, (const wchar_t *, wchar_t **, int, _locale_t)) \
    X(__int64, _wcstoi64_l, (const wchar_t *, wchar_t **, int, _locale_t)) \
    X(unsigned __int64, _wcstoui64_l, (const wchar_t *, wchar_t **, int, _locale_t)) \
    X(int, atoi, (const char *)) \
    X(int, _atoi_l, (const char *, _locale_t)) \
    X(long, atol, (const char *)) \
    X(long, _atol_l, (const char *, _locale_t)) \
    X(int, _wtoi, (const wchar_t *)) \
    X(int, _wtoi_l, (const wchar_t *, _locale_t)) \
    X(long, _wtol, (const wchar_t *)) \
    X(long, _wtol_l, (const wchar_t *, _locale_t)) \
    X(__int64, _atoi64, (const char *)) \
    X(__int64, _atoi64_l, (const char *, _locale_t)) \
    X(__int64, _wtoi64, (const wchar_t *)) \
    X(__int64, _wtoi64_l, (const wchar_t *, _locale_t)) \
    X(double, atof, (const char *)) \
    X(double, _atof_l, (const char *, _locale_t)) \
    X(double, _wtof, (const wchar_t *)) \
    X(double, _wtof_l, (const wchar_t *, _locale_t)) \
    X(double, strtod, (const char *, char **)) \
    X(double, _strtod_l, (const char *, char **, _locale_t)) \
    X(double, wcstod, (const wchar_t *, wchar_t **)) \
    X(double, _wcstod_l, (const wchar_t *, wchar_t **, _locale_t)) \
    X(int, _atodbl, (_CRT_DOUBLE *, char *)) \
    X(int, _atodbl_l, (_CRT_DOUBLE *, char *, _locale_t)) \
    X(int, _atoflt_l, (_CRT_FLOAT *, const char *, _locale_t)) \
    X(int, _atoldbl, (_LDOUBLE *, char *)) \
    X(int, _atoldbl_l, (_LDOUBLE *, char *, _locale_t)) \
    X(int, _isnan, (double)) \
    X(int, _isnanf, (float)) \
    TO_TEXT(i, int) \
    TO_TEXT(l, long) \
    TO_TEXT(ul, unsigned long) \
    TO_TEXT(i64, __int64) \
    TO_TEXT(ui64, unsigned __int64)
#include "m11_b_p01.h"
#include <limits.h>
#include <wchar.h>

static wchar_t wide[400];
static const wchar_t *widen(const char *s) {
    size_t i = 0;
    do
        wide[i] = (unsigned char)s[i];
    while (s[i++]);
    return wide;
}

// The string with its control characters readable.
static void quoted(const char *s) {
    printf("\"");
    if (strlen(s) > 60)
        printf("%.20s...%u characters", s, (unsigned)strlen(s));
    else
        for (; *s; s++)
            printf(*s < ' ' ? "\\x%x" : "%c", *s);
    printf("\"");
}

// One integer function by its narrow name and the other three forms of it.
#define INTEGER(T, unsigned_name, format, narrow, wide_name) \
    { \
        char *end = NULL; \
        wchar_t *wend = NULL; \
        *p__errno() = 0; \
        T v = p_##narrow(s, &end, base); \
        int e = *p__errno(), other = 0; \
        *p__errno() = 0; \
        char *end2 = NULL; \
        other += p__##unsigned_name##_l(s, &end2, base, NULL) != v || end2 != end || *p__errno() != e; \
        *p__errno() = 0; \
        other += p_##wide_name(w, &wend, base) != v || wend - w != end - s || *p__errno() != e; \
        *p__errno() = 0; \
        wend = NULL; \
        other += INTEGER_L(wide_name)(w, &wend, base, NULL) != v || wend - w != end - s || *p__errno() != e; \
        *p__errno() = 0; \
        other += p_##narrow(s, NULL, base) != v || p_##wide_name(w, NULL, base) != v; \
        printf(" " format " end %d errno %d", v, (int)(end - s), e); \
        if (other) \
            printf(" OTHER %d", other); \
    }
#define INTEGER_L(name) INTEGER_L_##name
#define INTEGER_L_wcstol p__wcstol_l
#define INTEGER_L_wcstoul p__wcstoul_l
#define INTEGER_L__wcstoi64 p__wcstoi64_l
#define INTEGER_L__wcstoui64 p__wcstoui64_l

static void integer(const char *s, int base) {
    const wchar_t *w = widen(s);
    quoted(s);
    printf(" base %d:", base);
    INTEGER(long, strtol, "%ld", strtol, wcstol)
    INTEGER(unsigned long, strtoul, "%lu", strtoul, wcstoul)
    printf("\n   ");
    INTEGER(__int64, strtoi64, "%lld", _strtoi64, _wcstoi64)
    INTEGER(unsigned __int64, strtoui64, "%llu", _strtoui64, _wcstoui64)
    printf("\n");
}

static void integers(void) {
    static const char *const forms[] = {
        // Nothing, only parts of the prefix, then digits after each of them.
        "", " ", "+", "-", "x", "0", "7", "+7", "-7", " 7", "\t\n\v\f\r 7", "7 ", "7x", "--7", "+-7", "- 7", "\b7",
        "0x7", "-0X7f", "00x7", "08", "010", "-010", "0b11", "1.5", "1e2", "1_000",
        "0000000000000000000000000000000000000012",
    };
    static const char *const limits[] = {
        // LONG_MAX, LONG_MIN, ULONG_MAX and their 64-bit relatives, one more, and
        // many more digits.
        "2147483647", "2147483648", "-2147483648", "-2147483649", "4294967295", "4294967296", "-4294967295",
        "9223372036854775807", "9223372036854775808", "18446744073709551615", "18446744073709551616",
        "99999999999999999999999999999999z",
    };
    static const char digits[] = "0123456789abcdefghijklmnopqrstuvwxyz";

    for (int i = 0; i < (int)(sizeof forms / sizeof *forms); i++)
        for (int b = 0; b < 3; b++)
            integer(forms[i], (int[]){0, 10, 16}[b]);
    for (int i = 0; i < (int)(sizeof limits / sizeof *limits); i++)
        integer(limits[i], 10);
    integer("0x7fffffff", 0), integer("0x80000000", 0), integer("0xffffffff", 0), integer("0x100000000", 0);
    integer("0x7fffffffffffffff", 0), integer("0x8000000000000000", 0), integer("0xffffffffffffffff", 0);
    integer("037777777777", 0), integer("040000000000", 0), integer("1777777777777777777777", 8);
    // Each base takes its digits in either case, and stops at the next one.
    for (int base = 2; base <= 36; base++) {
        char s[4] = {digits[base - 1], digits[base - 1], digits[base % 36], 0};
        integer(s, base);
        _strupr(s);
        integer(s, base);
    }
}

#define SAME(a, b) (memcmp(&(a), &(b), sizeof(a)) == 0)

static void whole(void) {
    static const char *const texts[] = {
        "", "x", "0", "42", "+42", "-42", " \t\n42abc", "- 42", "0x10", "010", "2147483647", "-2147483648",
    };
    static const char *const more[] = {"9223372036854775807", "-9223372036854775808"};
    for (int i = 0; i < 2; i++)
        printf("%s: %lld %lld\n", more[i], p__atoi64(more[i]), p__wtoi64(widen(more[i])));
    for (int i = 0; i < (int)(sizeof texts / sizeof *texts); i++) {
        const char *s = texts[i];
        const wchar_t *w = widen(s);
        int v = p_atoi(s);
        __int64 q = p__atoi64(s);
        quoted(s);
        printf(" atoi %d other %d", v,
               (p__atoi_l(s, NULL) != v) + (p_atol(s) != v) + (p__atol_l(s, NULL) != v) + (p__wtoi(w) != v) +
                   (p__wtoi_l(w, NULL) != v) + (p__wtol(w) != v) + (p__wtol_l(w, NULL) != v));
        printf(" _atoi64 %lld other %d\n", q,
               (p__atoi64_l(s, NULL) != q) + (p__wtoi64(w) != q) + (p__wtoi64_l(w, NULL) != q));
    }
}

static void real(const char *s) {
    const wchar_t *w = widen(s);
    char *end = NULL, *end2 = NULL;
    wchar_t *wend = NULL, *wend2 = NULL;
    *p__errno() = 0;
    double v = p_strtod(s, &end);
    int e = *p__errno();
    int other = 0;
    double r;
#define FORM(call, same_end) \
    *p__errno() = 0; \
    r = call; \
    other += !SAME(r, v) || !(same_end) || *p__errno() != e;
    FORM(p_strtod(s, NULL), 1)
    FORM(p__strtod_l(s, &end2, NULL), end2 == end)
    FORM(p_wcstod(w, &wend), wend - w == end - s)
    FORM(p__wcstod_l(w, &wend2, NULL), wend2 == wend)
    FORM(p_atof(s), 1)
    FORM(p__atof_l(s, NULL), 1)
    FORM(p__wtof(w), 1)
    FORM(p__wtof_l(w, NULL), 1)
#undef FORM
    unsigned __int64 bits;
    memcpy(&bits, &v, 8);
    quoted(s);
    printf(" %016llx end %d errno %d other %d\n", bits, (int)(end - s), e, other);

    _CRT_DOUBLE d = {1}, d2 = {1};
    _CRT_FLOAT f = {1};
    _LDOUBLE l, l2;
    memset(&l, 0x55, sizeof l), memset(&l2, 0x55, sizeof l2);
    int rd = p__atodbl(&d, (char *)s), rd2 = p__atodbl_l(&d2, (char *)s, NULL), rf = p__atoflt_l(&f, s, NULL),
        rl = p__atoldbl(&l, (char *)s), rl2 = p__atoldbl_l(&l2, (char *)s, NULL);
    unsigned fbits;
    memcpy(&fbits, &f, 4);
    printf("    _atodbl %d as strtod %d, _atoflt_l %d %08x", rd, SAME(d.x, v), rf, fbits);
    printf(", _atoldbl %d %s others %d\n", rl, bytes(&l, 10), (rd2 != rd || !SAME(d2.x, d.x)) + (rl2 != rl || memcmp(&l, &l2, sizeof l)));
}

static void reals(void) {
    static const char *const texts[] = {
        // The grammar: sign, digits, point, digits, exponent; each alone or missing.
        "", "+", ".", "e5", "-.", ".e5", "0", "-0", "1", "+1", "-1", "1.", ".5", "-.5", "1.5", "  \t1.5", "1.5 ",
        "- 1", "--1", "1e2", "1E2", "1e+2", "1e-2", "1.e2", ".5e1", "1e", "1e+", "1e-", "1ex", "1.5.5", "1,5", "1f",
        "1e2.5", "0001.500", "0e999",
        // Rounding: exact ties, a bit more and a bit less than one.
        "9007199254740992", "9007199254740993", "9007199254740993.0000000000000000000000000001", "9007199254740995",
        "0.1", "3.14159265358979323846264338327950288419716939937510",
        "123456789012345678901234567890123456789012345678901234567890",
        "0.000000000000000000000000000000000123456789",
    };
    // The limits of double and of float.
    static const char *const limits[] = {
        "1.7976931348623157e308", "1.7976931348623159e308", "-1e309", "1e99999", "2.2250738585072014e-308",
        "3.4028234e38", "3.4028236e38", "1.17549435e-38", "1e-46",
    };
    for (int i = 0; i < (int)(sizeof texts / sizeof *texts); i++)
        real(texts[i]);
    for (int i = 0; i < (int)(sizeof limits / sizeof *limits); i++)
        real(limits[i]);
}

// A value by one of the five types' four functions, in a base and buffer.
#define WRITE(name, type, value, short_fails) \
    { \
        char a[80], b[80]; \
        wchar_t w[80], x[80]; \
        int other = 0, n; \
        memset(a, '#', sizeof a), memset(b, '#', sizeof b), wmemset(w, '#', 80), wmemset(x, '#', 80); \
        other += p__##name##toa(value, a, radix) != a; \
        n = (int)strlen(a); \
        other += p__##name##tow(value, w, radix) != w || (int)wcslen(w) != n; \
        other += p__##name##toa_s(value, b, n + 1, radix) != 0 || strcmp(a, b) != 0 || b[n + 1] != '#'; \
        other += p__##name##tow_s(value, x, n + 1, radix) != 0 || wcscmp(w, x) != 0 || x[n + 1] != '#'; \
        for (int i = 0; i <= n; i++) \
            other += w[i] != a[i]; \
        printf(" %s", a); \
        if (other) \
            printf(" OTHER %d", other); \
        /* One less than it needs, then none. */ \
        *p__errno() = 0; \
        errno_t r = p__##name##toa_s(value, b, n, radix), s = p__##name##tow_s(value, x, n, radix); \
        errno_t r0 = p__##name##toa_s(value, b + 1, 0, radix), s0 = p__##name##tow_s(value, x + 1, 0, radix); \
        if (short_fails && (r != 34 || s != 34 || r0 != 22 || s0 != 22 || b[0] || x[0])) \
            printf(" FAILS %d %d %d %d %d %d", r, s, r0, s0, b[0], x[0]); \
    }

static void texts(void) {
    static const __int64 values[] = {0, 1, -1, 35, 36, -36, 1234567890, INT_MAX, INT_MIN, UINT_MAX, _I64_MAX, _I64_MIN};
    static const int radixes[] = {2, 3, 8, 10, 16, 35, 36};
    for (int v = 0; v < (int)(sizeof values / sizeof *values); v++)
        for (int r = 0; r < 7; r++) {
            int radix = radixes[r];
            printf("%lld in %d:", values[v], radix);
            WRITE(i, int, (int)values[v], 1)
            WRITE(l, long, (long)values[v], 1)
            WRITE(ul, unsigned long, (unsigned long)values[v], 1)
            WRITE(i64, __int64, values[v], 1)
            WRITE(ui64, unsigned __int64, (unsigned __int64)values[v], 0)
            printf("\n");
        }
}

static void nans(void) {
    static const unsigned __int64 doubles[] = {0, 0x3ff0000000000000, 0x7ff0000000000000, 0xfff0000000000000,
                                               0x7ff0000000000001, 0x7ff8000000000000, 0xffffffffffffffff};
    static const unsigned floats[] = {0, 0x3f800000, 0x7f800000, 0xff800000, 0x7fc00000, 0xffffffff};
    printf("_isnan");
    for (int i = 0; i < 7; i++) {
        double d;
        memcpy(&d, &doubles[i], 8);
        printf(" %d", p__isnan(d) != 0);
    }
    printf(" _isnanf");
    for (int i = 0; i < 6; i++) {
        float f;
        memcpy(&f, &floats[i], 4);
        printf(" %d", p__isnanf ? p__isnanf(f) != 0 : -1);
    }
    printf("\n");
}

int main(void) {
    (void)units;
    load();
    if (missing)
        return 100;
    integers();
    whole();
    reals();
    texts();
    nans();
    return 0;
}
