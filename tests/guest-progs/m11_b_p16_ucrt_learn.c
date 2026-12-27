// level: crt
//
// M11 (D1323): what ucrtbase's text functions do where P16 touched the code they
// share with msvcrt and Wine's ucrtbase is no measure: it answers otherwise than
// Microsoft Learn, or nothing says what Windows does
// (tests/conformance/m11_b_p16_ucrt_learn). Each line names a value, what
// minwine gave and what is wanted; the exit code counts the differences. Every
// line is what native run 51923981536 gave
// (docs/m11-evidence/base-api-waves/r1/cases/m11_b_p16_ucrt_learn-stdout.txt,
// D1332).
//
//   float.*   a float is the nearest one to the text, not to the double next to
//             it; ERANGE for overflow and underflow (Learn, strtof). A
//             hexadecimal text below the smallest normal float that rounds up to
//             it gives 0 without an error, as Windows does
//   time.*    the E and O modifiers are "parsed but ignored" (Learn, "Visual C++
//             change history 2003 - 2015")
//   class.*   islower of 0xAA, 0xB5 and 0xBA on 1252, and some wide characters
#define MODULE L"ucrtbase.dll"
#include <math.h>
#include <time.h>
#include <wchar.h>
typedef const char *S;
typedef const wchar_t *W;
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(char *, setlocale, (int, S)) \
    X(float, strtof, (S, char **)) \
    X(float, wcstof, (W, wchar_t **)) \
    X(int, _atoflt, (float *, S)) \
    X(int, _atoflt_l, (float *, S, _locale_t)) \
    X(int, __stdio_common_vsscanf, (unsigned __int64, S, size_t, S, _locale_t, va_list)) \
    X(size_t, strftime, (char *, size_t, S, const struct tm *)) \
    X(size_t, wcsftime, (wchar_t *, size_t, W, const struct tm *)) \
    X(int, islower, (int)) \
    X(int, iswspace, (wint_t)) \
    X(int, iswpunct, (wint_t)) \
    X(int, iswlower, (wint_t))
#include "m11_b_p01.h"
#include <locale.h>

static int failures;

static void check(const char *name, long long got, long long want) {
    printf("%s: %llx%s\n", name, got, got == want ? "" : " WRONG");
    if (got != want) {
        printf("  wanted %llx\n", want);
        failures++;
    }
}

static unsigned bits(float f) {
    unsigned u;
    memcpy(&u, &f, 4);
    return u;
}

static int scan(S text, S format, ...) {
    va_list v;
    va_start(v, format);
    int r = p___stdio_common_vsscanf(0, text, (size_t)-1, format, NULL, v);
    va_end(v);
    return r;
}

// A float has 24 bits: 1 + 2^-24 and 1 + 3 2^-24 are the middles next to
// 1 + 2^-23, and 2^-150 is half the smallest float.
static void floats(void) {
    static const struct {
        S text;
        unsigned want;
        int range; // what _atoflt returns
    } rows[] = {
        {"1.000000059604644775390625", 0x3f800000, 0},
        {"1.0000000596046447753906250000000001", 0x3f800001, 0},
        {"1.00000017881393432617187499", 0x3f800001, 0},
        {"1.000000178813934326171875", 0x3f800002, 0},
        {"-16777217.000000000000000000001", 0xcb800001, 0},
        {"0x1.00000100000000001p0", 0x3f800001, 0},
        {"0x1.7fffffffffffffffp-149", 1, 0},
        {"0x0.ffffffp-126", 0, 0},
        {"340282356779733661637539395458142568447", 0x7f7fffff, 0},
        {"340282356779733661637539395458142568448", 0x7f800000, _OVERFLOW},
        {"-1e999", 0xff800000, _OVERFLOW},
        {"7e-46", 0, _UNDERFLOW},
        {"-1e-999", 0x80000000, _UNDERFLOW},
    };
    for (int i = 0; i < (int)(sizeof rows / sizeof *rows); i++) {
        char name[80];
        wchar_t wide[80];
        char *end;
        wchar_t *wide_end;
        float f = 9, g = 9, h = 9;
        size_t n = strlen(rows[i].text);
        for (size_t k = 0; k <= n; k++)
            wide[k] = (unsigned char)rows[i].text[k];
#define CHECK(what, got, want) sprintf(name, "float.%d." what, i), check(name, got, want)
        *p__errno() = 0;
        CHECK("strtof", bits(p_strtof(rows[i].text, &end)), rows[i].want);
        CHECK("strtof.errno", *p__errno(), rows[i].range ? ERANGE : 0);
        CHECK("strtof.end", end - rows[i].text, n);
        *p__errno() = 0;
        CHECK("wcstof", bits(p_wcstof(wide, &wide_end)), rows[i].want);
        CHECK("wcstof.errno", *p__errno(), rows[i].range ? ERANGE : 0);
        CHECK("wcstof.end", wide_end - wide, n);
        CHECK("atoflt", p__atoflt(&f, rows[i].text), rows[i].range);
        CHECK("atoflt.value", bits(f), rows[i].want);
        CHECK("atoflt_l", p__atoflt_l(&g, rows[i].text, NULL), rows[i].range);
        CHECK("atoflt_l.value", bits(g), rows[i].want);
        CHECK("sscanf", scan(rows[i].text, "%f", &h), 1);
        CHECK("sscanf.value", bits(h), rows[i].want);
    }
}

static void times(void) {
    static const struct tm day = {5, 4, 3, 1, 0, 100, 6, 0, 0};
    static const struct {
        S modified, plain;
    } rows[] = {{"%Ey", "%y"}, {"%EY", "%Y"}, {"%Ec", "%c"}, {"%Ex", "%x"}, {"%Od", "%d"},
                {"%OH.%OM.%OS", "%H.%M.%S"}, {"%#Od", "%#d"}, {"a%Emb", "a%mb"}};
    for (int i = 0; i < (int)(sizeof rows / sizeof *rows); i++) {
        char got[80] = "", want[80] = "", name[40];
        wchar_t f[20], w[80] = L"";
        for (int k = 0; !k || f[k - 1]; k++)
            f[k] = (unsigned char)rows[i].modified[k];
        size_t n = p_strftime(want, 80, rows[i].plain, &day);
        sprintf(name, "time.%s", rows[i].modified);
        check(name, p_strftime(got, 80, rows[i].modified, &day) == n && n && !strcmp(got, want), 1);
        int same = p_wcsftime(w, 80, f, &day) == n;
        for (size_t k = 0; k <= n; k++)
            same &= w[k] == (unsigned char)want[k];
        strcat(name, ".wide");
        check(name, same, 1);
    }
}

static void classes(void) {
    p_setlocale(LC_CTYPE, ".1252");
    check("class.islower.aa", p_islower(0xaa) != 0, 1);
    check("class.islower.b5", p_islower(0xb5) != 0, 1);
    check("class.islower.ba", p_islower(0xba) != 0, 1);
    p_setlocale(LC_CTYPE, "C");
    check("class.iswlower.aa", p_iswlower(0xaa) != 0, 1);
    check("class.iswspace.85", p_iswspace(0x85) != 0, 1);
    static const wchar_t symbols[] = {0xb2, 0xbd, 0x2dc, 0x301, 0x20ac, 0x20bf, 0x2122, 0x2192};
    static const char punct[] = {1, 1, 0, 0, 0, 0, 0, 0};
    for (int i = 0; i < 8; i++) {
        char name[40];
        sprintf(name, "class.iswpunct.%x", symbols[i]);
        check(name, p_iswpunct(symbols[i]) != 0, punct[i]);
    }
}

int main(void) {
    (void)units, (void)bytes;
    setvbuf(stdout, NULL, _IONBF, 0);
    load();
    if (missing)
        return 100;
    floats();
    times();
    classes();
    printf("failures: %d\n", failures);
    return failures;
}
