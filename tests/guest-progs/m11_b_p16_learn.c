// level: crt
//
// M11 (D1322, D1323): what msvcrt's text functions do where Wine's msvcrt lacks
// the function or answers otherwise than Microsoft Learn or the C standard, so
// there is no golden (tests/conformance/m11_b_p16_learn). Each line names a
// value, what minwine gave and what is wanted; the exit code counts the
// differences. Native run 51923981536
// (docs/m11-evidence/base-api-waves/r1/cases/m11_b_p16_learn-stdout.txt) shows
// the lines up to `mbs.ismbbkprint.1252` as they are wanted here (D1402), and
// run 52106714478 (r2) those up to `conv.mbstrnlen.null` (D1418).
//
//   text.*     _strerror_s, _strset_s, _strnset's result, errno after a failed
//              _s function, the messages of 0, 34 and 42
//   class.*    the characters the golden case leaves out: a tab does not print,
//              0xAA, 0xAD, 0xB2, 0xB3, 0xB5, 0xB9 and 0xBA on 1252, some wide
//              ones, EOF through tolower and toupper
//   number.*   "0x" without a digit is no number, negative text below an unsigned
//              type is 1, atoi wraps, a short buffer; numbers as before Visual
//              Studio 2015: no hexadecimal, infinity or NaN, but a `d` exponent
//              (Learn); a float from the first digits of a long text; _isnanf in
//              64-bit programs only (Learn)
//   mbs.*      _mbcasemap (native run r3's page 1252), _ismbb* and _ismbc* above
//              0x7F in both locales, and the functions Wine lacks. That single
//              bytes follow LC_CTYPE rather than _mbctype (r2).
//   conv.*     invalid arguments; mblen and mbtowc of no byte; _mbstrnlen;
//              a truncated mbsrtowcs_s
//   format.*   _swprintf_c (what a cut text leaves is inferred), a wcsftime that
//              does not fit, its conversions before Visual Studio 2015, NULL
//   locale.*   the _l forms with a _locale_t of msvcrt's _create_locale, which
//              Windows exports (run 51923981536)
#define MODULE L"msvcrt.dll"
#include <math.h>
#include <time.h>
#include <wchar.h>
typedef unsigned char U;
typedef const char *S;
typedef const wchar_t *W;
#define TWO(r, n, ...) X(r, n, (__VA_ARGS__)) X(r, n##_l, (__VA_ARGS__, _locale_t))
#define BYTE_CLASS(n) X(int, _ismbb##n, (unsigned)) X(int, _ismbb##n##_l, (unsigned, _locale_t))
#define BYTE_CLASSES(Y) Y(alnum) Y(alpha) Y(graph) Y(print) Y(punct) Y(kalnum) Y(kprint) Y(kpunct)
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(char *, setlocale, (int, S)) X(_locale_t, _create_locale, (int, S)) \
    X(int, _strerror_s, (char *, size_t, S)) \
    X(int, _strset_s, (char *, size_t, int)) \
    X(char *, _strnset, (char *, int, size_t)) \
    X(int, _strlwr_s, (char *, size_t)) \
    X(int, _wcsupr_s, (wchar_t *, size_t)) \
    X(wchar_t *, _wcserror, (int)) \
    X(int, isprint, (int)) X(int, isalpha, (int)) X(int, isalnum, (int)) X(int, isdigit, (int)) X(int, ispunct, (int)) \
    X(int, islower, (int)) X(int, iswalpha, (wint_t)) X(int, iswpunct, (wint_t)) X(int, tolower, (int)) \
    X(int, toupper, (int)) X(wint_t, towupper, (wint_t)) X(int, isgraph, (int)) \
    X(long, strtol, (S, char **, int)) \
    X(unsigned long, strtoul, (S, char **, int)) \
    X(unsigned long long, _strtoui64, (S, char **, int)) \
    X(unsigned long, wcstoul, (W, wchar_t **, int)) \
    X(int, atoi, (S)) X(int, _wtoi, (W)) \
    X(errno_t, _ui64toa_s, (unsigned long long, char *, size_t, int)) \
    X(errno_t, _ui64tow_s, (unsigned long long, wchar_t *, size_t, int)) \
    X(double, strtod, (S, char **)) X(double, wcstod, (W, wchar_t **)) X(double, atof, (S)) \
    X(int, _atoflt_l, (float *, S, _locale_t)) X(int, _atodbl, (double *, char *)) X(int, _atoldbl, (_LDOUBLE *, char *)) \
    BYTE_CLASSES(BYTE_CLASS) \
    TWO(int, _ismbcalpha, unsigned) TWO(int, _ismbcdigit, unsigned) TWO(int, _ismbcpunct, unsigned) \
    TWO(int, _ismbcprint, unsigned) TWO(int, _ismbcsymbol, unsigned) \
    TWO(unsigned, _mbctolower, unsigned) TWO(unsigned, _mbctoupper, unsigned) \
    TWO(int, _mbsncoll, const U *, const U *, size_t) \
    TWO(int, _mbsnicoll, const U *, const U *, size_t) \
    TWO(U *, _mbsninc, const U *, size_t) \
    TWO(U *, _mbsstr, const U *, const U *) \
    TWO(errno_t, _mbsncat_s, U *, size_t, const U *, size_t) \
    TWO(errno_t, _mbsncpy_s, U *, size_t, const U *, size_t) \
    TWO(errno_t, _mbsnbcat_s, U *, size_t, const U *, size_t) \
    TWO(errno_t, _mbsnbcpy_s, U *, size_t, const U *, size_t) \
    TWO(errno_t, _mbsset_s, U *, size_t, unsigned) \
    TWO(errno_t, _mbsnset_s, U *, size_t, unsigned, size_t) \
    TWO(errno_t, _mbsnbset_s, U *, size_t, unsigned, size_t) \
    TWO(U *, _mbsnset, U *, unsigned, size_t) \
    TWO(U *, _mbsnbset, U *, unsigned, size_t) \
    TWO(U *, _mbslwr, U *) TWO(U *, _mbsupr, U *) \
    X(size_t, _mbslen, (const U *)) X(int, _mbscmp, (const U *, const U *)) \
    TWO(size_t, _mbstrlen, S) TWO(size_t, _mbstrnlen, S, size_t) \
    X(int, mblen, (S, size_t)) X(int, mbtowc, (wchar_t *, S, size_t)) \
    X(size_t, mbstowcs, (wchar_t *, S, size_t)) X(size_t, wcstombs, (char *, W, size_t)) \
    X(errno_t, mbstowcs_s, (size_t *, wchar_t *, size_t, S, size_t)) \
    X(errno_t, wcstombs_s, (size_t *, char *, size_t, W, size_t)) \
    X(errno_t, mbsrtowcs_s, (size_t *, wchar_t *, size_t, S *, size_t, mbstate_t *)) \
    X(int, _swprintf_c, (wchar_t *, size_t, W, ...)) \
    X(int, swprintf_s, (wchar_t *, size_t, W, ...)) \
    X(int, swscanf, (W, W, ...)) \
    X(size_t, wcsftime, (wchar_t *, size_t, W, const struct tm *)) \
    X(size_t, strftime, (char *, size_t, S, const struct tm *)) \
    X(char *, _strdate, (char *)) \
    X(int, _isalpha_l, (int, _locale_t)) X(int, _toupper_l, (int, _locale_t)) \
    X(size_t, _wcstombs_l, (char *, W, size_t, _locale_t)) \
    X(int, _swprintf_s_l, (wchar_t *, size_t, W, _locale_t, ...))
#include "m11_b_p01.h"
#include <locale.h>

static int failures;

static void check(const char *name, long long got, long long want) {
    printf("%s: %lld%s\n", name, got, got == want ? "" : " WRONG");
    if (got != want) {
        printf("  wanted %lld\n", want);
        failures++;
    }
}

// Whether n bytes are as they should be.
static void same(const char *name, const void *got, const void *want, int n) {
    int ok = memcmp(got, want, n) == 0;
    printf("%s: \"%s\"%s\n", name, bytes(got, n), ok ? "" : " WRONG");
    if (!ok) {
        printf("  wanted \"%s\"\n", bytes(want, n));
        failures++;
    }
}

// A call and the errno it leaves, from 0.
#define ERR(name, call, want, error) \
    *p__errno() = 0; \
    check(name, call, want); \
    check(name ".errno", *p__errno(), error);

static char b[80];
static wchar_t w[80];

static void texts(void) {
    *p__errno() = 2;
    check("text.strerror_s", p__strerror_s(b, 80, "open"), 0);
    same("text.strerror_s.buffer", b, "open: No such file or directory", 32);
    *p__errno() = 2;
    p__strerror_s(b, 80, NULL);
    same("text.strerror_s.null", b, "No such file or directory", 26);
    *p__errno() = 2;
    p__strerror_s(b, 8, "open");
    same("text.strerror_s.cut", b, "No such", 8);
    ERR("text.strerror_s.no_buffer", p__strerror_s(NULL, 8, "open"), 22, 22)
    ERR("text.strerror_s.no_size", p__strerror_s(b, 0, "open"), 22, 22)

    FILL(b), strcpy(b, "abc");
    check("text.strset_s", p__strset_s(b, 8, 'x'), 0);
    same("text.strset_s.buffer", b, "xxx\0#", 5);
    FILL(b);
    ERR("text.strset_s.unterminated", p__strset_s(b, 4, 'x'), 22, 22)
    check("text.strset_s.emptied", b[0], 0);
    ERR("text.strset_s.null", p__strset_s(NULL, 4, 'x'), 22, 22)
    strcpy(b, "abc");
    check("text.strnset", p__strnset(b, 'x', 2) == b, 1);
    same("text.strnset.buffer", b, "xxc", 4);
    ERR("text.strlwr_s.null", p__strlwr_s(NULL, 4), 22, 22)
    FILL(w);
    ERR("text.wcsupr_s.unterminated", p__wcsupr_s(w, 4), 22, 22)
    same("text.wcserror.0", p__wcserror(0), L"No error", 18);
    same("text.wcserror.34", p__wcserror(34), L"Result too large", 34);
    same("text.wcserror.42", p__wcserror(42), L"Illegal byte sequence", 44);
}

static void classes(void) {
    check("class.print.tab", p_isprint('\t') != 0, 0);
    p_setlocale(LC_CTYPE, ".1252");
    static const struct {
        unsigned char c;
        char alpha, alnum, digit, punct, lower;
    } rows[] = {{0x88, 0, 0, 0, 0, 0}, {0xaa, 1, 1, 0, 1, 1}, {0xad, 0, 0, 0, 1, 0}, {0xb2, 0, 1, 1, 1, 0}, {0xb3, 0, 1, 1, 1, 0},
                {0xb5, 1, 1, 0, 1, 1}, {0xb9, 0, 1, 1, 1, 0}, {0xba, 1, 1, 0, 1, 1}};
    for (int i = 0; i < 8; i++) {
        int c = rows[i].c;
        char name[32], got[5] = {p_isalpha(c) != 0, p_isalnum(c) != 0, p_isdigit(c) != 0, p_ispunct(c) != 0, p_islower(c) != 0};
        sprintf(name, "class.narrow.%x", c);
        same(name, got, &rows[i].alpha, 5);
    }
    check("class.print.88", p_isprint(0x88) != 0 || p_isgraph(0x88) != 0, 0);
    // As the byte 0xFF of 1252, not U+0178.
    check("class.towupper.ff", p_towupper(0xff), 0x9f);
    p_setlocale(LC_CTYPE, "C");
    check("class.wide.aa", p_iswalpha(0xaa) != 0, 0);
    check("class.wide.b2", p_iswpunct(0xb2) != 0, 1);
    check("class.wide.20ac", p_iswpunct(0x20ac) != 0, 0);
    check("class.wide.301", p_iswpunct(0x301) != 0, 0);
    check("class.wide.2122", p_iswpunct(0x2122) != 0, 0);
    check("class.wide.2dc", p_iswpunct(0x2dc) != 0, 0);
    check("class.wide.20bf", p_iswpunct(0x20bf) != 0, 0);
    // Byte 0xFF of 1252, also in the "C" locale.
    check("class.lower.eof", p_tolower(-1), 0xff);
    check("class.upper.eof", p_toupper(-1), 0x9f);
}

static double narrow(S s, int *n) {
    char *end;
    double d = p_strtod(s, &end);
    *n = (int)(end - s);
    return d;
}

static void numbers(void) {
    char *end;
    wchar_t *wide_end;
    int n;
    float f = 1;
    double d = 1;
    // C99 7.20.1.4 takes the "0"; msvcrt takes nothing.
    S hex = "0x", bad_hex = "0xg";
    check("number.0x", p_strtol(hex, &end, 16) == 0 && end == hex, 1);
    check("number.0xg", p_strtol(bad_hex, &end, 0) == 0 && end == bad_hex, 1);
    // The largest value, negated.
    ERR("number.strtoul.below", p_strtoul("-4294967296", NULL, 10), 1, 34)
    ERR("number.wcstoul.below", p_wcstoul(L"-4294967296", &wide_end, 10), 1, 34)
    ERR("number.strtoui64.below", p__strtoui64("-18446744073709551616", NULL, 10), 1, 34)
    // Learn has INT_MAX or INT_MIN and ERANGE.
    ERR("number.atoi.above", p_atoi("5000000000"), 705032704, 0)
    ERR("number.wtoi.below", p__wtoi(L"-5000000000"), -705032704, 0)
    ERR("number.strtol.base", p_strtol("5", NULL, 1), 0, 22)
    ERR("number.strtol.null", p_strtol(NULL, NULL, 10), 0, 22)
    ERR("number.atoi.null", p_atoi(NULL), 0, 0)
    ERR("number.strtod.null", p_strtod(NULL, NULL) == 0, 1, 22)
    // A sign without a number: strtod gives 0, the others -0.
    static const S signs[] = {"-.", "- 1", "--1"};
    for (int i = 0; i < 3; i++) {
        _LDOUBLE l;
        double plain = p_strtod(signs[i], NULL);
        check("number.sign", p__atodbl(&d, (char *)signs[i]) + p__atoflt_l(&f, signs[i], NULL) + p__atoldbl(&l, (char *)signs[i]), 0);
        check("number.sign.values", !signbit(plain) && d == 0 && signbit(d) && f == 0 && signbit(f), 1);
        same("number.sign.extended", &l, "\0\0\0\0\0\0\0\0\0\x80", 10);
    }
    // Between two numbers the smaller one, though the first is odd; what the
    // 29th digit adds is not read.
    check("number.strtod.tie", p_strtod("9007199254740995", NULL) == 9007199254740994.0, 1);
    check("number.strtod.late", p_strtod("9007199254740993.0000000000000000000000000001", NULL) == 9007199254740992.0, 1);
    static const S large[] = {"1.7976931348623159e308", "-1e309", "1e99999"};
    for (int i = 0; i < 3; i++) {
        *p__errno() = 0;
        double v = p_strtod(large[i], NULL);
        check("number.strtod.above", isinf(v) && !signbit(v) == (i != 1) && *p__errno() == 34, 1);
        // The infinity too, but without an error.
        ERR("number.atof.above", p_atof(large[i]) == v, 1, 0)
    }
    // The code is that of the _s siblings Wine has: inferred.
    FILL(b), FILL(w);
    ERR("number.ui64toa_s.short", p__ui64toa_s(12345, b, 4, 10), 34, 34)
    check("number.ui64toa_s.emptied", b[0], 0);
    ERR("number.ui64tow_s.short", p__ui64tow_s(12345, w, 4, 10), 34, 34)
    check("number.ui64tow_s.emptied", w[0], 0);
    // Before Visual Studio 2015.
    check("number.strtod.hex", narrow("0x1p3", &n) == 0 && n == 1, 1);
    check("number.strtod.inf", narrow("inf", &n) == 0 && n == 0, 1);
    check("number.strtod.nan", narrow("nan", &n) == 0 && n == 0, 1);
    check("number.strtod.d", narrow("1.5d2x", &n) == 150 && n == 5, 1);
    check("number.wcstod.d", p_wcstod(L"-2D1", &wide_end) == -20 && *wide_end == 0, 1);
    check("number.wcstod.inf", p_wcstod(L"infinity", &wide_end) == 0 && *wide_end == 'i', 1);
    check("number.atof.d", p_atof("1d1") == 10, 1);
    check("number.atoflt.d", p__atoflt_l(&f, "1d1", NULL) == 0 && f == 10, 1);
    // 1 + 2^-24 and a little in the 35th digit, which is not read, and
    // 1 + 3 2^-24 less a little.
    static const S middles[] = {"1.0000000596046447753906250000000001", "1.00000017881393432617187499"};
    for (int i = 0; i < 2; i++)
        check("number.atoflt.once", p__atoflt_l(&f, middles[i], NULL) == 0 && f == (i ? 1 + 0x1p-23f : 1), 1);
    f = 9;
    check("number.atoflt.underflow", p__atoflt_l(&f, "-7e-46", NULL) == _UNDERFLOW && f == 0, 1);
    int(__cdecl * isnanf_)(float) = (void *)GetProcAddress(LoadLibraryW(MODULE), "_isnanf");
    check("number.isnanf.exported", isnanf_ != NULL, sizeof(void *) == 8);
    if (isnanf_)
        check("number.isnanf", isnanf_(__builtin_nanf("")) && !isnanf_(1) && !isnanf_(__builtin_inff()), 1);
    check("number.atodbl.hex", p__atodbl(&d, (char[]){"0x10"}) == 0 && d == 0, 1);
    // Learn's scanf fields have `e` only, before Visual Studio 2015 too.
    d = 9;
    check("number.swscanf.d", p_swscanf(L"3d1", L"%lf", &d) == 1 && d == 3, 1);
    check("number.swscanf.hex", p_swscanf(L"0x1p3", L"%lf", &d) == 1 && d == 0, 1);
}

static void multibyte(void) {
    const U *map = (const U *)GetProcAddress(LoadLibraryW(MODULE), "_mbcasemap");
    // Both ways, a letter without another case itself, and no letter.
    static const U index[] = {'a', 'A', 0xe9, 0xc9, 0x8a, 0x9f, 0xdf, 0xb5, '1', 0xd7}, want[] = "Aa\xc9\xe9\x9a\xff\xdf\xb5";
    U got[10];
    for (int i = 0; i < 10; i++)
        got[i] = map[index[i]];
    same("mbs.casemap", got, want, 10 - 1);
    check("mbs.casemap.other", got[9], 0);

    for (int k = 0; k < 2; k++) {
        p_setlocale(LC_CTYPE, k ? ".1252" : "C");
        // Of e acute, a digit, a stop and a tab.
        char row[4], name[40];
#define Y(n) \
    { \
        static const U c[] = {0xe9, '5', '.', '\t'}; \
        int alnum = strstr(#n, "alnum") || strstr(#n, "graph") || strstr(#n, "print"), punct = strstr(#n, "punct") != NULL; \
        int kana = #n[0] == 'k'; /* Learn: characters that are not ASCII, on page 932 */ \
        /* On 1252 a tab prints (its blank bit), in "C" not. */ \
        char is[4] = {k && !punct, alnum, punct || strstr(#n, "graph") || strstr(#n, "print"), k && strstr(#n, "print")}; \
        int apart = 0; \
        if (kana) \
            memset(is, 0, 4); \
        for (int i = 0; i < 4; i++) \
            row[i] = p__ismbb##n(c[i]) != 0, apart += row[i] != (p__ismbb##n##_l(c[i], NULL) != 0); \
        sprintf(name, "mbs.ismbb" #n ".%s", k ? "1252" : "C"); \
        same(name, row, is, 4); \
        check("mbs.ismbb" #n "_l", apart, 0); \
    }
        BYTE_CLASSES(Y)
#undef Y
        check("mbs.ismbcalpha.e9", p__ismbcalpha(0xe9) != 0 && p__ismbcalpha_l(0xe9, NULL) != 0, k);
        check("mbs.ismbcpunct.a9", p__ismbcpunct(0xa9) != 0 && p__ismbcpunct_l(0xa9, NULL) != 0, k);
        // As isdigit, which says yes there on 1252 (class.narrow.b2).
        check("mbs.ismbcdigit.b2", p__ismbcdigit(0xb2) && p__ismbcdigit_l(0xb2, NULL), k);
        check("mbs.ismbcprint.tab", p__ismbcprint('\t') || p__ismbcprint_l('\t', NULL), k);
        check("mbs.ismbcsymbol", p__ismbcsymbol(' ') || p__ismbcsymbol_l('.', NULL), 0);
        // By _mbcasemap, whatever the locale.
        check("mbs.mbctolower.c9", p__mbctolower(0xc9) == p__mbctolower_l(0xc9, NULL) ? p__mbctolower(0xc9) : 0, 0xe9);
        check("mbs.mbctoupper.e9", p__mbctoupper(0xe9) == p__mbctoupper_l(0xe9, NULL) ? p__mbctoupper(0xe9) : 0, 0xc9);
    }
    p_setlocale(LC_CTYPE, "C");
    // By _mbcasemap in the "C" locale too.
    FILL(b), strcpy(b, "Z\xc9\xe9");
    p__mbslwr((U *)b);
    same("mbs.lwr", b, "z\xe9\xe9\0#", 5);
    p__mbsupr_l((U *)b, NULL);
    same("mbs.upr_l", b, "Z\xc9\xc9\0#", 5);

#define M(s) ((const U *)(s))
    check("mbs.ncoll", SIGN(p__mbsncoll(M("abc"), M("abd"), 3)) * 4 + p__mbsncoll(M("abc"), M("abd"), 2), -4);
    check("mbs.ncoll_l", SIGN(p__mbsncoll_l(M("abd"), M("abc"), 3, NULL)), 1);
    check("mbs.nicoll", p__mbsnicoll(M("ABC"), M("abd"), 2), 0);
    check("mbs.nicoll_l", SIGN(p__mbsnicoll_l(M("ABC"), M("abd"), 3, NULL)), -1);
    const U *s = M("abcabc");
    check("mbs.ninc_l", OFF(p__mbsninc_l(s, 4, NULL), s), 4);
    check("mbs.ninc_l.past", OFF(p__mbsninc_l(s, 40, NULL), s), 6);
    check("mbs.str_l", OFF(p__mbsstr_l(s, M("ca"), NULL), s), 2);
    check("mbs.str_l.none", OFF(p__mbsstr_l(s, M("cb"), NULL), s), -1);

    U *t = (U *)b, u[80];
#define COPY(name, f, start, size, src, n, result, after) \
    { \
        FILL(b), FILL(u); \
        strcpy(b, start), strcpy((char *)u, start); \
        check("mbs." name, p__mbs##f(t, size, M(src), n), result); \
        check("mbs." name "_l", p__mbs##f##_l(u, size, M(src), n, NULL), result); \
        same("mbs." name ".buffer", b, after, sizeof after - 1); \
        same("mbs." name "_l.buffer", u, after, sizeof after - 1); \
    }
    COPY("ncat_s", ncat_s, "ab", 9, "cdef", 2, 0, "abcd\0#")
    COPY("ncat_s.truncate", ncat_s, "ab", 5, "cdef", _TRUNCATE, 80, "abcd\0#")
    COPY("ncat_s.short", ncat_s, "ab", 5, "cdef", 4, 34, "")
    check("mbs.ncat_s.emptied", b[0], 0);
    COPY("nbcat_s.truncate", nbcat_s, "ab", 5, "cdef", _TRUNCATE, 80, "abcd\0#")
    COPY("ncpy_s", ncpy_s, "", 9, "cdef", 2, 0, "cd\0#")
    COPY("ncpy_s.truncate", ncpy_s, "", 3, "cdef", _TRUNCATE, 80, "cd\0#")
    COPY("ncpy_s.short", ncpy_s, "z", 3, "cdef", 3, 34, "")
    check("mbs.ncpy_s.emptied", b[0], 0);
    COPY("nbcpy_s.truncate", nbcpy_s, "", 3, "cdef", _TRUNCATE, 80, "cd\0#")

#define FILLS(name, call, call_l, result, after) \
    FILL(b), FILL(u); \
    strcpy(b, "abcd"), strcpy((char *)u, "abcd"); \
    check("mbs." name, call, result); \
    check("mbs." name "_l", call_l, result); \
    same("mbs." name ".buffer", b, after, 6); \
    same("mbs." name "_l.buffer", u, after, 6);
    FILLS("set_s", p__mbsset_s(t, 9, 'x'), p__mbsset_s_l(u, 9, 'x', NULL), 0, "xxxx\0#")
    FILLS("nset_s", p__mbsnset_s(t, 9, 'x', 2), p__mbsnset_s_l(u, 9, 'x', 2, NULL), 0, "xxcd\0#")
    FILLS("nbset_s", p__mbsnbset_s(t, 9, 'x', 9), p__mbsnbset_s_l(u, 9, 'x', 9, NULL), 0, "xxxx\0#")
    FILLS("nset", p__mbsnset(t, 'x', 2) == t, p__mbsnset_l(u, 'x', 2, NULL) == u, 1, "xxcd\0#")
    FILLS("nbset", p__mbsnbset(t, 'x', 2) == t, p__mbsnbset_l(u, 'x', 2, NULL) == u, 1, "xxcd\0#")
    ERR("mbs.set_s.null", p__mbsset_s(NULL, 9, 'x'), 22, 22)
    ERR("mbs.set_s.unterminated", p__mbsset_s(t, 3, 'x'), 22, 22)
    ERR("mbs.cmp.null", p__mbscmp(NULL, s), 0x7fffffff, 22)
}

static void conversions(void) {
    // Learn has -1 where the first count bytes hold no character; probe crt of
    // the native run has 0.
    check("conv.mblen.0", p_mblen("a", 0), 0);
    check("conv.mbtowc.0", p_mbtowc(w, "a", 0), 0);
    check("conv.mblen.null", p_mblen(NULL, 5), 0);
    check("conv.mbtowc.null", p_mbtowc(w, NULL, 5), 0);
    // Counted without being converted (run 52106714478).
    ERR("conv.wcstombs.length", (int)p_wcstombs(NULL, L"q\x20ac", 0), 2, 0)
    ERR("conv.mbstowcs.null", (int)p_mbstowcs(w, NULL, 4), -1, 22)
    ERR("conv.wcstombs.null", (int)p_wcstombs(b, NULL, 4), -1, 22)
    check("conv.mbstrnlen", p__mbstrnlen("abcd", 9) * 10 + p__mbstrnlen_l("abcd", 9, NULL), 44);
    check("conv.mbstrnlen.cut", p__mbstrnlen("abcd", 2) * 10 + p__mbstrnlen_l("abcd", 2, NULL), 22);
    ERR("conv.mbstrnlen.null", (int)p__mbstrnlen(NULL, 2), -1, 22)
    // _mbstrlen(NULL) ended the process in run 52106714478: what follows has not
    // run on Windows.

    size_t n = 7;
    mbstate_t st = {0};
    S s = "abcd", at = s;
    FILL(w);
    // Not the STRUNCATE of `mbstowcs_s`: native run 52256522220 (docs/m11-evidence/typed/C20).
    check("conv.mbsrtowcs_s.truncate", p_mbsrtowcs_s(&n, w, 3, &at, _TRUNCATE, &st), 0);
    same("conv.mbsrtowcs_s.buffer", w, L"\0bc", 6);
    check("conv.mbsrtowcs_s.count", n, 4);
    check("conv.mbsrtowcs_s.source", OFF(at, s), 3);
    w[0] = 'x', b[0] = 'x';
    ERR("conv.mbstowcs_s.short", p_mbstowcs_s(&n, w, 3, s, 9), 34, 34)
    check("conv.mbstowcs_s.emptied", w[0], 0);
    ERR("conv.wcstombs_s.short", p_wcstombs_s(&n, b, 3, L"abcd", 9), 34, 34)
    check("conv.wcstombs_s.emptied", b[0], 0);
    w[0] = 'x';
    ERR("conv.mbstowcs_s.null", p_mbstowcs_s(&n, w, 3, NULL, 2), 22, 22)
    check("conv.mbstowcs_s.null.emptied", w[0], 0);
    ERR("conv.wcstombs_s.no_buffer", p_wcstombs_s(&n, NULL, 3, L"a", 2), 22, 22)
}

static void formats(void) {
    static const struct tm day = {5, 4, 3, 1, 0, 100, 6, 0, 0};
    FILL(w);
    check("format.c.short", p__swprintf_c(w, 4, L"%s", L"abcdef") < 0, 1);
    same("format.c.cut", w, L"\0bcd\x2323", 10); // native run 51923981536
    FILL(w);
    ERR("format.s.short", p_swprintf_s(w, 4, L"%s", L"abcdef"), -1, 34)
    check("format.s.emptied", w[0], 0);
    FILL(w);
    ERR("format.s.null", p_swprintf_s(w, 4, NULL), -1, 22)
    check("format.s.null.untouched", w[0], 0x2323); // native run 51923981536
    ERR("format.scan.null", p_swscanf(NULL, L"%d", b), -1, 22)
    ERR("format.time.short", p_wcsftime(w, 4, L"%Y", &day), 0, 34)
    check("format.time.exact", p_wcsftime(w, 5, L"%Y", &day), 4);
    ERR("format.time.null", p_wcsftime(w, 5, NULL, &day), 0, 22)
    ERR("format.date.null", p__strdate(NULL) == NULL, 1, 22)
    struct tm bad = day;
    bad.tm_mon = 12;
    ERR("format.time.month", p_wcsftime(w, 40, L"%m", &bad), 0, 22)
    // Learn, "Visual C++ change history 2003 - 2015": not before that.
    int refused = 0;
    for (S c = "CDeFgGhnrRtTuV"; *c; c++) {
        wchar_t spec[] = {'%', *c, 0};
        char text[] = {'%', *c, 0};
        *p__errno() = 0;
        refused += p_wcsftime(w, 40, spec, &day) == 0 && *p__errno() == 22;
        *p__errno() = 0;
        refused += p_strftime(b, 40, text, &day) == 0 && *p__errno() == 22;
    }
    check("format.time.later", refused, 28);
    // %z is the zone's name, as %Z.
    wchar_t upper[80] = {0};
    p_wcsftime(w, 80, L"%z.", &day), p_wcsftime(upper, 80, L"%Z.", &day);
    check("format.time.zone", wcscmp(w, upper), 0);
    p_strftime(b, 80, "%c", &day);
    same("format.strftime.c", b, "01/01/00 03:04:05", 18);
}

static void locales(void) {
    _locale_t loc = p__create_locale(LC_CTYPE, ".1252");
    check("locale.made", loc != NULL, 1);
    check("locale.unknown", p__create_locale(LC_CTYPE, "no such locale") == NULL, 1);
    check("locale.isalpha", p__isalpha_l(0xe9, loc) != 0 && !p__isalpha_l(0xe9, NULL), 1);
    check("locale.toupper", p__toupper_l(0xe9, loc), 0xc9);
    check("locale.wcstombs", p__wcstombs_l(b, L"\x20ac", 2, loc) == 1 && (U)b[0] == 0x80, 1);
    check("locale.ismbcalpha", p__ismbcalpha_l(0xe9, loc) != 0, 1);
    check("locale.swprintf_s", p__swprintf_s_l(w, 9, L"%hs", loc, "\x80"), 1);
    check("locale.swprintf_s.unit", w[0], 0x20ac);
    void(__cdecl * release)(_locale_t) = (void *)GetProcAddress(LoadLibraryW(MODULE), "_free_locale");
    printf("locale.free.exported: %d (asked, not known)\n", release != NULL);
    if (release)
        release(loc);
}

int main(void) {
    (void)units;
    // So that a run that ends early shows how far it came.
    setvbuf(stdout, NULL, _IONBF, 0);
    load();
    if (missing)
        return 100;
    texts();
    classes();
    numbers();
    multibyte();
    conversions();
    formats();
    locales();
    printf("failures: %d\n", failures);
    return failures;
}
