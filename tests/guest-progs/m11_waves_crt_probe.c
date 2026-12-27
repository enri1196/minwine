// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
//
// Observation only (M11): what the system's msvcrt.dll does where D1322, D1323
// and the console, time and start-up functions of package P19 follow Learn's
// pages of an old compiler's runtime, or infer. It checks nothing.
//
// The questions, the ones a wrong answer hurts most first:
//   args        does _vswprintf_l, swprintf, vswprintf take a count? The
//               wrong answer reads a number as the format
//   printf      %F, %#p, %hhd, %lld, %zd, unknown conversions, the three-digit
//               exponent, digits after the 17th, 1.#INF, what a text that does
//               not fit returns and leaves
//   scanf       %p, %hhd (how many bytes it writes), %a, inf, d exponents
//   strtod, strtol  the grammar before Visual Studio 2015: hexadecimal, inf,
//               "1d3", digits after the 17th, "0x", overflow
//   ecvt        counts of 0 and below, infinity and NaN
//   time        strftime's conversions, _Gettnames' block and whether
//               _Strftime reads the caller's, asctime of what is no date, TZ
//   start-up    a second __getmainargs with wildcards, descriptors a child
//               finds, a malformed lpReserved2, handles not to be inherited,
//               __pxcptinfoptrs
//   streams     fgets with room for its NUL alone; the use of a closed stream
//   memory      sizes next to the largest size_t, an alignment of 0
//   classes, multibyte, locale  case and class above 0x7F, _setmbcp
//   invalid     what a bad argument does: a code, or the end of the process
// ucrtbase answers beside msvcrt where both have the function.
#include <errno.h>
#include <fcntl.h>
#include <float.h>
#include <io.h>
#include <locale.h>
#include <math.h>
#include <process.h>
#include <signal.h>
#include <time.h>
#include "m11_waves.h"

static HMODULE crt, ucrt;
static int *(__cdecl *crt_errno)(void);

static void __cdecl quiet(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
}

/// False without msvcrt.dll. This program's own runtime, ucrtbase, ends no
/// process for a bad argument, so that its answer can be seen.
static int start(void) {
    crt = LoadLibraryA("msvcrt.dll");
    ucrt = GetModuleHandleA("ucrtbase.dll");
    _set_invalid_parameter_handler(quiet);
    crt_errno = (int *(__cdecl *)(void))(void *)GetProcAddress(crt, "_errno");
    if (!crt || !crt_errno)
        return missing("msvcrt.dll");
    return 1;
}
#define FROM(type, name, args) type(__cdecl *name) args = (type(__cdecl *) args)(void *)GetProcAddress(crt, #name)
#define NEED(type, name, args)                                                                                         \
    FROM(type, name, args);                                                                                            \
    if (!name) {                                                                                                       \
        missing(#name);                                                                                                \
        return;                                                                                                        \
    }
#define E0() (*crt_errno() = 0)
#define EN() (*crt_errno())

static void bits(double d) {
    ULONGLONG u;
    memcpy(&u, &d, 8);
    printf("%016llx", u);
}

// ---------------------------------------------------------------- arguments

/// Which of the functions this is about there are.
static void exports(void) {
    static const char *const names[] = {"_vswprintf_l", "__vswprintf_l", "_swprintf_l", "__swprintf_l", "_vswprintf_c_l", "_vsnwprintf_l", "_swprintf_c_l", "_vswprintf_s_l", "_vsprintf_l", "_vsnprintf_l",
                                        "vswprintf", "swprintf", "_vswprintf_c", "_swprintf_c", "_vswprintf", "_swprintf", "__swprintf", "__vswprintf", "_set_invalid_parameter_handler", "_invalid_parameter", "_create_locale"};
    if (!start())
        return;
    for (int i = 0; i < COUNT(names); i++)
        printf("msvcrt exports %s: %s\n", names[i], GetProcAddress(crt, names[i]) ? "yes" : "no");
}

/// Each name twice, each in a child: called as if it took no count, and with
/// one. The right call gives 6 and "<1234>"; the wrong one reads the count as
/// the format, or the format as the count and NULL as the format. What was not
/// written is <5a5a>.
static void arguments(void) {
    static const char *const names[] = {"_vswprintf_l", "vswprintf", "swprintf", "__vswprintf_l"};
    if (!start())
        return;
    const char *name = names[which / 2];
    void *f = (void *)GetProcAddress(crt, name);
    if (!f) {
        missing(name);
        return;
    }
    WCHAR out[64];
    memset(out, 0x5A, sizeof out);
    out[20] = 0;
    // The arguments of a va_list are words one after another in both widths.
    ULONG_PTR list[4] = {1234, 0, 0, 0};
    int counted = which % 2, r = 0;
    if (which / 2 == 0 || which / 2 == 3) {
        if (counted)
            GUARD(r = ((int(__cdecl *)(WCHAR *, size_t, const WCHAR *, void *, void *))f)(out, 20, L"<%d>", NULL, list));
        else
            GUARD(r = ((int(__cdecl *)(WCHAR *, const WCHAR *, void *, void *, void *))f)(out, L"<%d>", NULL, list, list));
    } else if (which / 2 == 1) {
        if (counted)
            GUARD(r = ((int(__cdecl *)(WCHAR *, size_t, const WCHAR *, void *))f)(out, 20, L"<%d>", list));
        else
            GUARD(r = ((int(__cdecl *)(WCHAR *, const WCHAR *, void *, void *))f)(out, L"<%d>", list, list));
    } else {
        if (counted)
            GUARD(r = ((int(__cdecl *)(WCHAR *, size_t, const WCHAR *, ...))f)(out, 20, L"<%d>", 1234));
        else
            GUARD(r = ((int(__cdecl *)(WCHAR *, const WCHAR *, ...))f)(out, L"<%d>", 1234, 1234));
    }
    printf("%s %s a count: ", name, counted ? "with" : "without");
    if (raised) {
        printf("exception %lx\n", raised);
        return;
    }
    printf("%d ", r);
    put_w(out, 8);
    putchar('\n');
}

// ---------------------------------------------------------------- printf

typedef int(__cdecl *Vsnprintf)(char *, size_t, const char *, va_list);
typedef int(__cdecl *Vsnwprintf)(WCHAR *, size_t, const WCHAR *, va_list);
static Vsnprintf vsn;
static Vsnwprintf vsw;

static void say(const char *format, ...) {
    char out[700];
    va_list v;
    volatile int r = 0;
    memset(out, 0, sizeof out);
    va_start(v, format);
    E0();
    GUARD(r = vsn(out, 600, format, v));
    int e = EN();
    va_end(v);
    put_a(format, -1);
    if (raised) {
        printf(": exception %lx\n", raised);
        return;
    }
    printf(": %d errno %d ", r, e);
    put_a(out, -1);
    putchar('\n');
}

static void sayw(const WCHAR *format, ...) {
    WCHAR out[200] = {0};
    va_list v;
    volatile int r = 0;
    va_start(v, format);
    E0();
    GUARD(r = vsw(out, 190, format, v));
    int e = EN();
    va_end(v);
    printf("L");
    put_w(format, -1);
    if (raised) {
        printf(": exception %lx\n", raised);
        return;
    }
    printf(": %d errno %d ", r, e);
    put_w(out, -1);
    putchar('\n');
}

static int printf_start(void) {
    if (!start())
        return 0;
    vsn = (Vsnprintf)(void *)GetProcAddress(crt, "_vsnprintf");
    vsw = (Vsnwprintf)(void *)GetProcAddress(crt, "_vsnwprintf");
    return (vsn && vsw) || missing("_vsnprintf");
}

static void print_numbers(void) {
    if (!printf_start())
        return;
    void *p = (void *)(ULONG_PTR)0x1A2B3C;
    say("%p|%#p|%12p|%-24p", p, p, p, p);
    say("%P", p);
    say("%F", 1.5);
    say("%.2F|%#F", 1e10, 2.0);
    say("%e|%E|%.0e|%#.0e", 12345.678, 1e-7, 2.5, 3.0);
    say("%e|%e", 1e100, 1e-300);
    say("%g|%G|%g|%g|%#g", 1e-5, 1e20, 100000.0, 1000000.0, 1.0);
    say("%a", 1.0);
    say("%A|%.2a|%.0a|%a|%a", 0.1, 1.999, 1.5, 0.0, 5e-324);
    say("%hhd|%hhu|%hhx|%hd", 0x1234, 0x1FF, 0xABCDEF, 0x12345);
    say("%lld|%llx", -5000000000LL, 0x123456789ALL);
    say("%I64d|%I64x|%I32d", -5000000000LL, 0x123456789ALL, 77);
    say("%Id|%Ix", (INT_PTR)-7, (INT_PTR)0x77);
    say("%zd", (size_t)9);
    say("%zu %d", (size_t)9, 4);
    say("%jd", 9LL);
    say("%td", (ptrdiff_t)9);
    say("%Lf|%lf|%hf", 1.5, 2.5, 3.5);
    say("%wd", 12);
    say("%qd", 12LL);
    say("%#x|%#o|%#X|%#.0x|%#.0o|%.0d|%+.0d", 0, 0, 255, 0, 0, 0, 0);
    say("%+d|% d|%+ d|%05d|%-05d|%05.3d|%+u", 5, 5, 5, -42, 42, 7, 9);
    say("%'d", 1234567);
    say("%*d|%-*d|%.*f|%.*f|%*d", 6, 1, 6, 2, 2, 1.005, -3, 1.5, -6, 3);
    say("%2$d %1$d", 1, 2);
}

static void print_floats(void) {
    if (!printf_start())
        return;
    double inf = HUGE_VAL, nan = NAN;
    // Exact halves, and decimal digits after the 17th.
    say("%.0f|%.0f|%.0f|%.0f", 0.5, 1.5, 2.5, 3.5);
    say("%.1f|%.2f|%.2f|%.3f", 0.25, 0.125, 0.375, 1.0005);
    say("%.25f", 0.1);
    say("%.40f", 1.0 / 3);
    say("%.30f", 0.1);
    say("%.30f", 2.0 / 3);
    say("%.25e", 0.1);
    say("%.25e", 1.0 / 3);
    say("%.25e|%.30f", 123456789.123456789, 123456789.123456789);
    // 2^70: every digit is one of its value's.
    say("%.0f|%.25e", 1180591620717411303424.0, 1180591620717411303424.0);
    say("%.20e|%.30g", 0.1, 0.1);
    say("%.0f", 1e23);
    say("%f", 1.7976931348623157e308);
    say("%.17g|%.18g|%.16g", 0.3, 0.3, 0.3);
    say("%f|%e|%g|%a", inf, inf, inf, inf);
    say("%f|%G|%F", -inf, -inf, -inf);
    say("%f|%f|%e", nan, -nan, nan);
    say("%.0f|%.1f|%.2f|%.3f|%.4f|%.5f", inf, inf, inf, inf, inf, inf);
    say("%.0f|%.1f|%.2f|%.3f|%.4f|%.5f", nan, nan, nan, nan, nan, nan);
    say("%.2e|%.3g|%.10f", inf, inf, inf);
    say("%12f|%-12f|%012f|%+f|% f", inf, inf, inf, inf, inf);
    say("%f|%g|%.0f|%e", -0.0, -0.0, -0.2, -0.0);
    say("%.300f", 1e-300);
}

static void print_text(void) {
    if (!printf_start())
        return;
    say("%s|%.2s|%5s|%-5s|%05s", "abc", "abc", "ab", "ab", "ab");
    say("%s", (char *)NULL);
    say("%.3s", (char *)NULL);
    say("%S|%ls|%ws|%hs", L"abc", L"def", L"ghi", "jkl");
    say("%S", (WCHAR *)NULL);
    say("%C|%lc|%wc|%hc|%c", L'a', L'b', L'c', 'd', 0);
    say("%ls!", L"a\x20ac" L"b");
    say("%ls!", L"a\x0436" L"b");
    say("%lc!", 0x0436);
    ANSI_STRING counted = {3, 4, "xyzw"};
    UNICODE_STRING wide = {4, 6, L"uvw"};
    say("%Z", &counted);
    say("%wZ", &wide);
    say("%Z", NULL);
    int n = -1;
    say("abc%nd", &n);
    printf("  stored %d\n", n);
    sayw(L"%s|%S|%hs|%ls|%c|%C", L"wide", "narrow", "narrow", L"wide", L'w', 'n');
    sayw(L"%s", (WCHAR *)NULL);
    sayw(L"%F|%f|%hhd|%p|%zd", 1.5, HUGE_VAL, 300, (void *)16, (size_t)3);
    sayw(L"%y|%k");
}

/// Conversions that are none; 41 is what follows them.
static void print_unknown(void) {
    static const char odd[] = "bBDHJKLMNOQRTUVWjklmqrtvyz!;@_$&";
    char format[] = "[%?] %d %d";
    if (!printf_start())
        return;
    for (const char *p = odd; *p; p++) {
        format[2] = *p;
        say(format, 41, 42, 43);
    }
    say("100%");
    say("a%");
    say("%5");
    say("%-08.3%|%5%|%%");
    say("%l");
    say("%ll!", 1, 2);
}

static void print_room(void) {
    if (!printf_start())
        return;
    FROM(int, _snprintf, (char *, size_t, const char *, ...));
    FROM(int, _snwprintf, (WCHAR *, size_t, const WCHAR *, ...));
    FROM(int, _swprintf_c, (WCHAR *, size_t, const WCHAR *, ...));
    FROM(int, _scprintf, (const char *, ...));
    for (size_t n = 0; n < 7; n++) {
        char a[8];
        WCHAR w[8];
        char name[32];
        memset(a, '#', sizeof a);
        for (int i = 0; i < 8; i++)
            w[i] = '#';
        if (_snprintf) {
            sprintf(name, "_snprintf of 5 into %d", (int)n);
            P(name, _snprintf(a, n, "%d", 12345));
            printf(" ");
            put_a(a, 8);
            printf("\n");
        }
        if (_snwprintf) {
            sprintf(name, "_snwprintf of 5 into %d", (int)n);
            P(name, _snwprintf(w, n, L"%d", 12345));
            printf(" ");
            put_w(w, 8);
            printf("\n");
        }
    }
    if (_snprintf)
        PL("_snprintf of 5 to nowhere", _snprintf(NULL, 0, "%d", 12345));
    if (_snwprintf)
        PL("_snwprintf of 5 to nowhere", _snwprintf(NULL, 0, L"%d", 12345));
    if (_scprintf)
        PL("_scprintf", _scprintf("%d", 12345));
    // ISO C's swprintf: a text that does not fit is negative; is it cut?
    if (_swprintf_c) {
        for (size_t n = 1; n < 7; n++) {
            WCHAR w[8];
            char name[32];
            for (int i = 0; i < 8; i++)
                w[i] = '#';
            sprintf(name, "_swprintf_c of 5 into %d", (int)n);
            P(name, _swprintf_c(w, n, L"%d", 12345));
            printf(" ");
            put_w(w, 8);
            printf("\n");
        }
    } else {
        missing("_swprintf_c");
    }
}

// ---------------------------------------------------------------- scanf

typedef int(__cdecl *Sscanf)(const char *, const char *, ...);
static Sscanf scan;

/// One conversion into 16 bytes of 0xEE: how many it writes can be seen.
static void in(const char *text, const char *format) {
    BYTE to[16];
    volatile int r = 0;
    memset(to, 0xEE, sizeof to);
    E0();
    GUARD(r = scan(text, format, to, to + 8, to + 12));
    put_a(text, -1);
    printf(" by ");
    put_a(format, -1);
    if (raised) {
        printf(": exception %lx\n", raised);
        return;
    }
    printf(": %d errno %d ", r, EN());
    put_bytes(to, 16);
    printf("\n");
}

static void scanning(void) {
    if (!start())
        return;
    scan = (Sscanf)(void *)GetProcAddress(crt, "sscanf");
    if (!scan) {
        missing("sscanf");
        return;
    }
    in("12AB", "%p");
    in("0x12AB", "%p");
    in("0x1f", "%p");
    in("1f", "%p");
    in("00000000000012AB", "%p");
    in("300", "%hhd");
    in("-1", "%hhu");
    in("70000", "%hd");
    in("5000000000", "%d");
    in("-5000000000", "%d");
    in("5000000000", "%lld");
    in("5000000000", "%I64d");
    in("5000000000", "%ld");
    in("7", "%zd");
    in("7", "%jd");
    in("7", "%td");
    in("-1", "%u");
    in("0x1F", "%i");
    in("0x", "%i");
    in("0xg", "%x");
    in("017", "%i");
    in("089", "%i");
    in("+5", "%d");
    in("1.5", "%f");
    in("1.5", "%lf");
    in("1.5", "%F");
    in("1.5", "%Lf");
    in("1.5", "%a");
    in("0x1.8p1", "%lf");
    in("inf", "%lf");
    in("nan", "%lf");
    in("1d2", "%lf");
    in("1e2", "%lf");
    in("1e", "%lf");
    in(".5", "%lf");
    in(".", "%lf");
    in("abc def", "%s");
    in("abc", "%2s");
    in("abc", "%2c");
    in("abc", "%S");
    in("abc", "%ls");
    in("abc", "%hs");
    in("caba-", "%[a-c]");
    in("a-c", "%[c-]");
    in("cba", "%[c-a]");
    in("a]b", "%[]a]");
    in("xyz", "%[^z]");
    in("abc", "abc%n");
    in("", "%d");
    in("  ", "%d");
    in("x", "%d");
    in("5%", "%d%%");
    in("12", "%1d%hhd");
    in("5", "%y");
}

// ---------------------------------------------------------------- numbers

static void reading_floats(void) {
    static const char *const text[] = {
        "1e3", "1d3", "1D+3", "1E-3", "0x10", "0x1p4", "inf", "infinity", "nan", "nan(1)", "1.#INF", "1.5e", "1.5e+", "1.5ex", "1e400", "-1e400",
        "1e-400", "2.2250738585072011e-308", "4.9e-324", "2e-324", "-0", "  7", "\v\f7", "+.5", "-.", ".e1", "1.2.3", "",
        // A tie between two doubles, and the same with a digit far behind it.
        "1.00000000000000011102230246251565404236316680908203125",
        "1.000000000000000111022302462515654042363166809082031250000001",
        "9007199254740993", "9007199254740993.00000000000001", "0.1000000000000000055511151231257827021181583404541015625",
        "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880"};
    if (!start())
        return;
    NEED(double, strtod, (const char *, char **));
    NEED(double, atof, (const char *));
    for (int i = 0; i < COUNT(text); i++) {
        char *end = NULL;
        E0();
        double d = strtod(text[i], &end);
        printf("strtod %.60s: ", text[i][0] == '\v' ? "vertical tab, form feed, 7" : text[i]);
        bits(d);
        printf(" end %d errno %d", (int)(end - text[i]), EN());
        E0();
        d = atof(text[i]);
        printf(" atof ");
        bits(d);
        printf(" errno %d\n", EN());
    }
    FROM(int, _atodbl, (void *, char *));
    FROM(int, _atoflt_l, (void *, char *, void *));
    FROM(int, _atoldbl, (void *, char *));
    static const char *const few[] = {"1.5", "1d3", "0x10", "inf", "1e39", "1e-46", "1e-40", "1e400", "1e5000", "1e-400", "1e-5000", "x", "",
                                      "1.00000005960464477540", "3.14159265358979323846264338327950288"};
    for (int i = 0; i < COUNT(few); i++) {
        BYTE to[16];
        printf("_atodbl, _atoflt_l, _atoldbl of ");
        put_a(few[i], -1);
        memset(to, 0xEE, sizeof to);
        if (_atodbl) {
            printf(": %d ", _atodbl(to, (char *)few[i]));
            put_bytes(to, 8);
        }
        memset(to, 0xEE, sizeof to);
        if (_atoflt_l) {
            volatile int r = 0;
            GUARD(r = _atoflt_l(to, (char *)few[i], NULL));
            printf(", %d ", raised ? -99 : r);
            put_bytes(to, 4);
        }
        memset(to, 0xEE, sizeof to);
        if (_atoldbl) {
            printf(", %d ", _atoldbl(to, (char *)few[i]));
            put_bytes(to, 12);
        }
        printf("\n");
    }
}

static void reading_integers(void) {
    static const char *const text[] = {"0x", "0xg", "0x1F", "08", "010", "", "-", "+-1", " \t\r\n5", "2147483648", "-2147483649", "4294967296", "-1",
                                       "-4294967295", "-4294967296", "9223372036854775808", "18446744073709551616", "-18446744073709551615", "12z"};
    if (!start())
        return;
    NEED(long, strtol, (const char *, char **, int));
    NEED(unsigned long, strtoul, (const char *, char **, int));
    NEED(__int64, _strtoi64, (const char *, char **, int));
    NEED(unsigned __int64, _strtoui64, (const char *, char **, int));
    NEED(int, atoi, (const char *));
    NEED(__int64, _atoi64, (const char *));
    NEED(int, _wtoi, (const WCHAR *));
    for (int i = 0; i < COUNT(text); i++)
        for (int radix = 0; radix <= 16; radix = radix == 0 ? 10 : radix == 10 ? 16 : 99) {
            char *e1, *e2;
            E0();
            long a = strtol(text[i], &e1, radix);
            int n1 = EN();
            E0();
            unsigned long b = strtoul(text[i], &e2, radix);
            printf("base %d ", radix);
            put_a(text[i], -1);
            printf(": strtol %ld end %d errno %d, strtoul %lu end %d errno %d", a, (int)(e1 - text[i]), n1, b, (int)(e2 - text[i]), EN());
            E0();
            printf(", _strtoi64 %lld", _strtoi64(text[i], &e1, radix));
            printf(" errno %d", EN());
            E0();
            printf(", _strtoui64 %llu", _strtoui64(text[i], &e1, radix));
            printf(" errno %d\n", EN());
        }
    for (int i = 0; i < COUNT(text); i++) {
        WCHAR w[32];
        for (int k = 0; (w[k] = (BYTE)text[i][k]) != 0; k++) {
        }
        put_a(text[i], -1);
        E0();
        printf(": atoi %d", atoi(text[i]));
        printf(" errno %d", EN());
        E0();
        printf(", _atoi64 %lld", _atoi64(text[i]));
        printf(" errno %d", EN());
        E0();
        printf(", _wtoi %d", _wtoi(w));
        printf(" errno %d\n", EN());
    }
    // Digits of other scripts, a no-break space and a fullwidth sign.
    NEED(long, wcstol, (const WCHAR *, WCHAR **, int));
    static const WCHAR *const wide[] = {L"\x0664\x0665", L"\xff15", L"\xa0" L"5", L"\x3000" L"5", L"\xff0d" L"5", L"\x0967", L"\x0e53"};
    for (int i = 0; i < COUNT(wide); i++) {
        WCHAR *end;
        long v = wcstol(wide[i], &end, 10);
        printf("wcstol ");
        put_w(wide[i], -1);
        printf(": %ld end %d\n", v, (int)(end - wide[i]));
    }
}

/// _ecvt, _fcvt and _gcvt, of msvcrt and of ucrtbase.
static void converting(void) {
    static const double values[] = {0, 1.5, -123.456, 0.00012345, 0.5, 2.5, 9.996, 1e22, 1e-300, 1.7976931348623157e308};
    static const int counts[] = {-20, -2, -1, 0, 1, 2, 5, 17, 25};
    if (!start())
        return;
    HMODULE m = which % 2 ? ucrt : crt;
    printf("%s\n", which % 2 ? "ucrtbase" : "msvcrt");
    char *(__cdecl * ecvt)(double, int, int *, int *) = (void *)GetProcAddress(m, "_ecvt");
    char *(__cdecl * fcvt)(double, int, int *, int *) = (void *)GetProcAddress(m, "_fcvt");
    char *(__cdecl * gcvt)(double, int, char *) = (void *)GetProcAddress(m, "_gcvt");
    if (!ecvt || !fcvt || !gcvt)
        return;
    double all[COUNT(values) + 4];
    memcpy(all, values, sizeof values);
    all[COUNT(values)] = HUGE_VAL;
    all[COUNT(values) + 1] = -HUGE_VAL;
    all[COUNT(values) + 2] = NAN;
    all[COUNT(values) + 3] = -NAN;
    // The numbers, then infinities and NaN: a crash there loses only them.
    int from = which / 2 ? COUNT(values) : 0, to = which / 2 ? COUNT(all) : COUNT(values);
    for (int i = from; i < to; i++)
        for (int c = 0; c < COUNT(counts); c++) {
            int dec = -99, sign = -99;
            char *volatile r = NULL;
            char own[400];
            bits(all[i]);
            printf(" count %d: ecvt ", counts[c]);
            GUARD(r = ecvt(all[i], counts[c], &dec, &sign));
            raised ? (void)printf("exception %lx", raised) : r ? put_a(r, -1) : (void)printf("NULL");
            printf(" %d %d, fcvt ", dec, sign);
            dec = sign = -99;
            r = NULL;
            GUARD(r = fcvt(all[i], counts[c], &dec, &sign));
            raised ? (void)printf("exception %lx", raised) : r ? put_a(r, -1) : (void)printf("NULL");
            printf(" %d %d, gcvt ", dec, sign);
            r = NULL;
            memset(own, 0, sizeof own);
            GUARD(r = gcvt(all[i], counts[c], own));
            raised ? (void)printf("exception %lx", raised) : r ? put_a(r, -1) : (void)printf("NULL");
            printf("\n");
        }
}

/// The value and errno of the math functions at the ends of their domains.
static void math_errors(void) {
    static const char *const names[] = {"exp", "atan", "tanh", "sinh", "cosh", "log", "log10", "sqrt", "sin", "cos", "tan", "asin", "acos", "floor", "ceil", "fabs"};
    if (!start())
        return;
    double nan = NAN;
    ULONGLONG signalling = 0x7FF4000000000001ull;
    double snan;
    memcpy(&snan, &signalling, 8);
    const double at[] = {HUGE_VAL, -HUGE_VAL, nan, snan, 0.0, -0.0, -1, 2, 1000, -1000, 1e-310};
    for (int m = 0; m < 2; m++)
        for (int i = 0; i < COUNT(names); i++) {
            double(__cdecl * f)(double) = (void *)GetProcAddress(m ? ucrt : crt, names[i]);
            int *(__cdecl * en)(void) = m ? (int *(__cdecl *)(void))(void *)GetProcAddress(ucrt, "_errno") : crt_errno;
            if (!f) {
                missing(names[i]);
                continue;
            }
            printf("%s %s:", m ? "ucrtbase" : "msvcrt", names[i]);
            for (int k = 0; k < COUNT(at); k++) {
                *en() = 0;
                volatile double r = f(at[k]);
                printf(" ");
                bits(r);
                printf("/%d", *en());
            }
            printf("\n");
        }
    static const char *const two[] = {"pow", "fmod", "atan2"};
    const double pairs[][2] = {{0, -1}, {-0.0, -3}, {-1, 0.5}, {10, 400}, {10, -400}, {1, nan}, {nan, 0}, {-1, HUGE_VAL}, {1, 0}, {HUGE_VAL, 1}, {1, HUGE_VAL}, {0, 0}};
    for (int m = 0; m < 2; m++)
        for (int i = 0; i < COUNT(two); i++) {
            double(__cdecl * f)(double, double) = (void *)GetProcAddress(m ? ucrt : crt, two[i]);
            int *(__cdecl * en)(void) = m ? (int *(__cdecl *)(void))(void *)GetProcAddress(ucrt, "_errno") : crt_errno;
            if (!f)
                continue;
            printf("%s %s:", m ? "ucrtbase" : "msvcrt", two[i]);
            for (int k = 0; k < COUNT(pairs); k++) {
                *en() = 0;
                volatile double r = f(pairs[k][0], pairs[k][1]);
                printf(" ");
                bits(r);
                printf("/%d", *en());
            }
            printf("\n");
        }
}

// ---------------------------------------------------------------- time

static struct tm sample(void) {
    // Tuesday, 2 July 2013, 15:04:05; not summer time.
    struct tm t = {5, 4, 15, 2, 6, 113, 2, 182, 0};
    return t;
}

/// strftime by conversion: a child each, as a bad one may end the process.
static const char conversions[] = "aAbBcCdDeFgGhHIjklmMnpPrRsStTuUvVwWxXyYzZ%";
static void dates(void) {
    if (!start())
        return;
    NEED(size_t, strftime, (char *, size_t, const char *, const struct tm *));
    static const char prefix[] = {0, '#', 'E', 'O'};
    char format[8];
    int n = COUNT(conversions) - 1;
    char *p = format;
    *p++ = '%';
    if (prefix[which / n])
        *p++ = prefix[which / n];
    *p++ = conversions[which % n];
    *p = 0;
    char out[200] = "";
    struct tm t = sample();
    printf("strftime %s: ", format);
    E0();
    size_t r = strftime(out, sizeof out, format, &t);
    printf("%d errno %d ", (int)r, EN());
    // A zone's name is the machine's.
    if (strchr("zZ", conversions[which % n])) {
        char **names = (char **)(void *)GetProcAddress(crt, "_tzname");
        printf("is the zone's name: %d\n", names && !strcmp(out, names[0]));
        return;
    }
    put_a(out, -1);
    printf("\n");
}

/// _Gettnames' block: what each word of it leads to, as offsets.
static void names_block(void) {
    if (!start())
        return;
    NEED(void *, _Gettnames, (void));
    NEED(size_t, _msize, (void *));
    BYTE *b = _Gettnames();
    if (!b) {
        printf("_Gettnames: NULL\n");
        return;
    }
    size_t size = 0;
    GUARD(size = _msize(b));
    printf("_Gettnames block: %d bytes\n", raised ? -1 : (int)size);
    if (raised || size < 64 || size > 0x10000)
        size = 0x100;
    size_t strings = size;
    for (size_t i = 0; i + sizeof(void *) <= strings; i += sizeof(void *)) {
        ULONG_PTR v = *(ULONG_PTR *)(b + i);
        printf("  +%d: ", (int)i);
        if (v >= (ULONG_PTR)b && v < (ULONG_PTR)b + size) {
            size_t to = v - (ULONG_PTR)b;
            if (to < strings && to > i)
                strings = to;
            printf("to +%d ", (int)to);
            BYTE *s = (BYTE *)v;
            if (s[0] && !s[1] && to + 4 < size) {
                printf("L");
                put_w((WCHAR *)s, -1);
            } else {
                put_a((char *)s, -1);
            }
        } else if (v < 0x10000) {
            printf("number %d", (int)v);
        } else {
            printf("elsewhere");
        }
        printf("\n");
    }
    // Does _Strftime read the block it is given?
    NEED(size_t, _Strftime, (char *, size_t, const char *, const struct tm *, void *));
    struct tm t = sample();
    t.tm_wday = 0;
    char out[64] = "";
    char *first = *(char **)b;
    size_t r = _Strftime(out, sizeof out, "%a %A", &t, b);
    printf("_Strftime with the block: %d ", (int)r);
    put_a(out, -1);
    if ((BYTE *)first > b && (BYTE *)first < b + size) {
        first[0] = '*';
        out[0] = 0;
        r = _Strftime(out, sizeof out, "%a %A", &t, b);
        printf(", its first name changed: %d ", (int)r);
        put_a(out, -1);
    }
    printf("\n");
    FROM(char *, _Getdays, (void));
    FROM(char *, _Getmonths, (void));
    if (_Getdays && _Getmonths) {
        put_a(_Getdays(), -1);
        printf(" ");
        put_a(_Getmonths(), -1);
        printf("\n");
    }
    out[0] = 0;
    r = 0;
    GUARD(r = _Strftime(out, sizeof out, "%a", &t, NULL));
    printf("_Strftime without a block: ");
    raised ? printf("exception %lx\n", raised) : printf("%d \"%s\"\n", (int)r, out);
}

/// asctime of what is no date, msvcrt's and ucrtbase's in turn.
static const struct tm impossible[] = {
    {5, 4, 15, 2, 6, 113, 2, 182, 0},   {5, 4, 15, 45, 6, 113, 2, 182, 0},  {5, 4, 15, 31, 1, 113, 2, 182, 0}, {5, 4, 15, 0, 6, 113, 2, 182, 0},
    {5, 4, 15, 2, 12, 113, 2, 182, 0},  {5, 4, 15, 2, -1, 113, 2, 182, 0},  {5, 4, 15, 2, 6, 113, 7, 182, 0},  {5, 4, 15, 2, 6, 113, -1, 182, 0},
    {5, 4, 24, 2, 6, 113, 2, 182, 0},   {60, 4, 15, 2, 6, 113, 2, 182, 0},  {5, 60, 15, 2, 6, 113, 2, 182, 0}, {5, 4, 15, 2, 6, 8099, 2, 182, 0},
    {5, 4, 15, 2, 6, 8100, 2, 182, 0},  {5, 4, 15, 2, 6, -1, 2, 182, 0},    {5, 4, 15, 2, 6, -901, 2, 182, 0}, {5, 4, 15, 2, 6, -1901, 2, 182, 0},
};
static void asctimes(void) {
    if (!start())
        return;
    const struct tm *t = &impossible[which / 2];
    HMODULE m = which % 2 ? ucrt : crt;
    char *(__cdecl * f)(const struct tm *) = (void *)GetProcAddress(m, "asctime");
    int *(__cdecl * en)(void) = (void *)GetProcAddress(m, "_errno");
    printf("%s asctime of %d-%d-%d %d:%d:%d, weekday %d: ", which % 2 ? "ucrtbase" : "msvcrt", t->tm_year + 1900, t->tm_mon + 1, t->tm_mday, t->tm_hour, t->tm_min,
           t->tm_sec, t->tm_wday);
    if (!f || !en) {
        missing("asctime");
        return;
    }
    *en() = 0;
    char *volatile s = NULL;
    GUARD(s = f(t));
    if (raised)
        printf("exception %lx", raised);
    else if (s)
        put_a(s, -1);
    else
        printf("NULL");
    printf(" errno %d\n", *en());
}

/// _tzset with zones of the program's own; the machine's is never printed.
static void zones(void) {
    static const char *const tz[] = {"TZ=ABC5DEF", "TZ=ABC5", "TZ=XYZ-3:30QRS", "TZ=ABC", "TZ=ABC5:30:15DEF", "TZ=A5", "TZ=ABCDE5FGHIJ", "TZ=ABC5DEF,M3.2.0,M11.1.0"};
    if (!start())
        return;
    for (int m = 0; m < 2; m++) {
        HMODULE from = m ? ucrt : crt;
        int(__cdecl * put)(const char *) = (void *)GetProcAddress(from, "_putenv");
        void(__cdecl * set)(void) = (void *)GetProcAddress(from, "_tzset");
        struct tm *(__cdecl * local)(const __time64_t *) = (void *)GetProcAddress(from, "_localtime64");
        int *daylight;
        long *zone, *bias;
        char **name;
        if (m) {
            daylight = __daylight();
            bias = __dstbias();
            zone = __timezone();
            name = __tzname();
        } else {
            daylight = (int *)(void *)GetProcAddress(from, "_daylight");
            bias = (long *)(void *)GetProcAddress(from, "_dstbias");
            zone = (long *)(void *)GetProcAddress(from, "_timezone");
            name = (char **)(void *)GetProcAddress(from, "_tzname");
        }
        printf("%s\n", m ? "ucrtbase" : "msvcrt");
        if (!put || !set || !local || !daylight || !bias || !zone || !name) {
            printf("  not all there\n");
            continue;
        }
        if (!m)
            printf("before the first _tzset: daylight %d dstbias %ld timezone %ld %s %s\n", *daylight, *bias, *zone, name[0], name[1]);
        for (int i = 0; i < COUNT(tz); i++) {
            // The second round after a bias of the program's own.
            for (int k = 0; k < 2; k++) {
                if (k)
                    *bias = 1234, *daylight = 7;
                printf("%s%s: putenv %d", tz[i], k ? " again" : "", put(tz[i]));
                set();
                printf(" daylight %d dstbias %ld timezone %ld \"%s\" \"%s\"", *daylight, *bias, *zone, name[0], name[1]);
                // Noon UTC on 1 January, 15 March, 1 July and 5 November 2013,
                // and on 1 April 2005, when the rules were others.
                static const __time64_t at[] = {1357041600, 1363348800, 1372680000, 1383652800, 1112356800};
                for (int j = 0; j < COUNT(at); j++) {
                    struct tm *t = local(&at[j]);
                    t ? printf(" %d:%02d/%d", t->tm_hour, t->tm_min, t->tm_isdst) : printf(" NULL");
                }
                printf("\n");
            }
        }
    }
}

// ---------------------------------------------------------------- memory

static void sizes(void) {
    if (!start())
        return;
    static const SIZE_T below[] = {0, 1, 7, 8, 15, 16, 17, 31, 32, 63, 64, 100, 4095, 4096, 65535, 65536, 0x100000};
    HANDLE heap = GetProcessHeap();
    NEED(void *, malloc, (size_t));
    NEED(void *, calloc, (size_t, size_t));
    NEED(void *, realloc, (void *, size_t));
    void *(__cdecl * umalloc)(size_t) = (void *)GetProcAddress(ucrt, "malloc");
    F(void *NTAPI, RtlAllocateHeap, (void *, ULONG, SIZE_T));
    if (!HAS(nt, RtlAllocateHeap) || !umalloc)
        return;
    for (int i = 0; i < COUNT(below); i++) {
        SIZE_T n = (SIZE_T)-1 - below[i];
        printf("the largest size less %d: ", (int)below[i]);
        P("HeapAlloc", HeapAlloc(heap, 0, n) != 0);
        P(", zeroed", HeapAlloc(heap, HEAP_ZERO_MEMORY, n) != 0);
        P(", raising", HeapAlloc(heap, HEAP_GENERATE_EXCEPTIONS, n) != 0);
        P(", RtlAllocateHeap", pRtlAllocateHeap(heap, 0, n) != 0);
        P(", GlobalAlloc", GlobalAlloc(GMEM_MOVEABLE, n) != 0);
        P(", LocalAlloc", LocalAlloc(0, n) != 0);
        void *p = HeapAlloc(heap, 0, 16);
        P(", HeapReAlloc", HeapReAlloc(heap, 0, p, n) != 0);
        E0();
        P(", msvcrt malloc", malloc(n) != 0);
        printf(" errno %d", EN());
        E0();
        P(", realloc", realloc(NULL, n) != 0);
        printf(" errno %d", EN());
        errno = 0;
        P(", ucrtbase malloc", umalloc(n) != 0);
        printf(" errno %d\n", errno);
    }
    E0();
    P("msvcrt calloc of half the sizes there are, by 3", calloc((size_t)-1 / 2, 3) != 0);
    printf(" errno %d\n", EN());
}

static void alignments(void) {
    static const struct {
        SIZE_T size, align, offset;
    } q[] = {{16, 0, 0}, {16, 1, 0}, {16, 2, 0}, {16, 3, 0}, {0, 16, 0}, {(SIZE_T)-1, 16, 0}, {(SIZE_T)-40, 16, 0}, {16, 16, 4}, {16, 16, 16}, {16, 16, 20}, {16, 0, 4}, {16, 4096, 0}};
    if (!start())
        return;
    HMODULE m = which % 2 ? ucrt : crt;
    void *(__cdecl * f)(size_t, size_t, size_t) = (void *)GetProcAddress(m, "_aligned_offset_malloc");
    void *(__cdecl * g)(size_t, size_t) = (void *)GetProcAddress(m, "_aligned_malloc");
    int *(__cdecl * en)(void) = (void *)GetProcAddress(m, "_errno");
    int i = which / 2;
    printf("%s aligned %lld by %d offset %d: ", which % 2 ? "ucrtbase" : "msvcrt", (long long)(SSIZE_T)q[i].size, (int)q[i].align, (int)q[i].offset);
    if (!f || !g || !en) {
        missing("_aligned_malloc");
        return;
    }
    *en() = 0;
    ULONG_PTR p = 0;
    GUARD(p = (ULONG_PTR)(q[i].offset ? f(q[i].size, q[i].align, q[i].offset) : g(q[i].size, q[i].align)));
    if (raised)
        printf("exception %lx\n", raised);
    else
        printf("%s errno %d, aligned %d\n", p ? "a block" : "NULL", *en(), p && q[i].align ? !((p + q[i].offset) % q[i].align) : -1);
}

// ---------------------------------------------------------------- start-up

static void main_arguments(void) {
    if (!start())
        return;
    typedef struct {
        int mode;
    } Start;
    NEED(int, __getmainargs, (int *, char ***, char ***, int, Start *));
    CloseHandle(CreateFileA("wild one.txt", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    CloseHandle(CreateFileA("wold2.txt", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    for (int k = 0; k < 4; k++) {
        static const int wild[] = {0, 1, 0, 1};
        int argc = -1;
        char **argv = NULL, **env = NULL;
        Start s = {0};
        volatile int r = 0;
        GUARD(r = __getmainargs(&argc, &argv, &env, wild[k], &s));
        printf("__getmainargs with wildcards %d: ", wild[k]);
        if (raised) {
            printf("exception %lx\n", raised);
            continue;
        }
        printf("%d, %d arguments", r, argc);
        for (int i = 1; i < argc; i++) {
            printf(" ");
            put_a(argv[i], -1);
        }
        printf(" and NULL: %d, environment: %d\n", argv && !argv[argc], env != NULL);
    }
}

/// What a child finds above the standard descriptors, by either runtime.
static void child_descriptors(void) {
    if (!start())
        return;
    for (int m = 0; m < 2; m++) {
        intptr_t(__cdecl * get)(int) = (void *)GetProcAddress(m ? ucrt : crt, "_get_osfhandle");
        int(__cdecl * wr)(int, const void *, unsigned) = (void *)GetProcAddress(m ? ucrt : crt, "_write");
        printf("%s finds", m ? "ucrtbase" : "msvcrt");
        for (int fd = 3; fd < 7; fd++) {
            volatile intptr_t h = -1;
            GUARD(h = get(fd));
            volatile int n = -1;
            if (h != -1 && h != -2)
                GUARD(n = wr(fd, "\n", 1));
            printf(" %d: %d/%d", fd, h != -1 && h != -2, n);
        }
        printf("\n");
    }
}

static void spawned_descriptors(void) {
    if (!start())
        return;
    char exe[MAX_PATH], quoted[MAX_PATH + 2];
    GetModuleFileNameA(NULL, exe, sizeof exe);
    sprintf(quoted, "\"%s\"", exe);
    for (int m = 0; m < 2; m++) {
        HMODULE from = m ? ucrt : crt;
        int(__cdecl * op)(const char *, int, ...) = (void *)GetProcAddress(from, "_open");
        intptr_t(__cdecl * sp)(int, const char *, const char *, ...) = (void *)GetProcAddress(from, "_spawnl");
        if (!op || !sp)
            continue;
        // 3 a file, 4 one not to be inherited, 5 text, and none at 6.
        int a = op("a", _O_CREAT | _O_RDWR | _O_BINARY, 0600), b = op("b", _O_CREAT | _O_RDWR | _O_NOINHERIT, 0600), c = op("c", _O_CREAT | _O_RDWR | _O_TEXT, 0600);
        printf("%s has %d %d %d; its child:\n", m ? "ucrtbase" : "msvcrt", a, b, c);
        printf("  exit code %d\n", (int)sp(_P_WAIT, exe, quoted, "-descriptors", NULL));
        int(__cdecl * cl)(int) = (void *)GetProcAddress(from, "_close");
        cl(a), cl(b), cl(c);
    }
}

static void inheriting(void) {
    if (!start())
        return;
    static const char *const modes[] = {"w", "wN", "wbN", "wtN", "wD", "r+N", "wTD", "w,ccs=UTF-8"};
    for (int m = 0; m < 2; m++) {
        HMODULE from = m ? ucrt : crt;
        const char *who = m ? "ucrtbase" : "msvcrt";
        FILE *(__cdecl * open_file)(const char *, const char *) = (void *)GetProcAddress(from, "fopen");
        int(__cdecl * no)(FILE *) = (void *)GetProcAddress(from, "_fileno");
        intptr_t(__cdecl * get)(int) = (void *)GetProcAddress(from, "_get_osfhandle");
        int(__cdecl * op)(const char *, int, ...) = (void *)GetProcAddress(from, "_open");
        int(__cdecl * dup)(int) = (void *)GetProcAddress(from, "_dup");
        int(__cdecl * mkpipe)(int *, unsigned, int) = (void *)GetProcAddress(from, "_pipe");
        int *(__cdecl * en)(void) = (void *)GetProcAddress(from, "_errno");
        DWORD flags = 99;
        if (!open_file || !no || !get || !op || !dup || !mkpipe || !en) {
            missing(who);
            continue;
        }
        for (int i = 0; i < COUNT(modes); i++) {
            // A file for each, so that none is refused for sharing.
            char name[8] = {'f', (char)('0' + m), (char)('a' + i)};
            CloseHandle(CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
            FILE *volatile f = NULL;
            *en() = 0;
            GUARD(f = open_file(name, modes[i]));
            printf("%s fopen %s: ", who, modes[i]);
            if (raised) {
                printf("exception %lx\n", raised);
            } else if (!f) {
                printf("NULL errno %d\n", *en());
            } else {
                flags = 99;
                GetHandleInformation((HANDLE)get(no(f)), &flags);
                printf("inherit %lu\n", flags & HANDLE_FLAG_INHERIT);
            }
        }
        int fd = op("n1", _O_CREAT | _O_RDWR | _O_NOINHERIT, 0600), fd2 = op("n2", _O_CREAT | _O_RDWR, 0600), two[2] = {-1, -1};
        flags = 99, GetHandleInformation((HANDLE)get(fd), &flags);
        printf("%s _open _O_NOINHERIT: %lu", who, flags);
        flags = 99, GetHandleInformation((HANDLE)get(fd2), &flags);
        printf(", without %lu", flags);
        flags = 99, GetHandleInformation((HANDLE)get(dup(fd)), &flags);
        printf(", its _dup %lu", flags);
        for (int k = 0; k < 2; k++) {
            int r = mkpipe(two, 256, _O_BINARY | (k ? _O_NOINHERIT : 0));
            flags = 99, GetHandleInformation((HANDLE)get(two[0]), &flags);
            printf(", _pipe%s %d %lu", k ? " _O_NOINHERIT" : "", r, flags);
        }
        printf("\n");
    }
}

/// The start of a block for lpReserved2 as the C runtimes make it: how many
/// descriptors, a byte of flags and a handle for each.
static int block_of(BYTE *b, int count, int said, const BYTE *flags, const HANDLE *handles) {
    memcpy(b, &said, 4);
    memcpy(b + 4, flags, count);
    memcpy(b + 4 + count, handles, count * sizeof(HANDLE));
    return 4 + count + count * (int)sizeof(HANDLE);
}
static const char *const malformed[] = {"well formed", "the handles missing", "the last handle missing", "half of the last handle missing", "a count of 1000", "a count of -1", "2 bytes", "no bytes", "handles that are none",
                                        "handles without the open flag", "a count of 0", "a count of 3000 with room for it"};

/// The child of `reserved`: what it finds is written without a C runtime's
/// descriptors, which are what is asked about.
static void reserved_child(void) {
    char line[200];
    int n = sprintf(line, "  the child runs;");
    if (start())
        for (int m = 0; m < 2; m++) {
            intptr_t(__cdecl * get)(int) = (void *)GetProcAddress(m ? ucrt : crt, "_get_osfhandle");
            n += sprintf(line + n, " %s", m ? "ucrtbase" : "msvcrt");
            for (int fd = 0; fd < 6; fd++) {
                volatile intptr_t h = -1;
                DWORD flags;
                GUARD(h = get(fd));
                n += sprintf(line + n, " %s", raised ? "!" : h == -1 ? "no" : h == -2 ? "none" : GetHandleInformation((HANDLE)h, &flags) ? "open" : "bad");
            }
        }
    line[n++] = '\n';
    DWORD done;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, n, &done, NULL);
    ExitProcess(0);
}

static void reserved(void) {
    static BYTE block[3000 * 9 + 16];
    static BYTE all_flags[3000];
    static HANDLE all[3000];
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    // 0 to 2 are left to the standard handles; 3 and 4 are files.
    HANDLE a = CreateFileA("a", GENERIC_READ | GENERIC_WRITE, 0, &sa, CREATE_ALWAYS, 0, NULL), b = CreateFileA("b", GENERIC_READ | GENERIC_WRITE, 0, &sa, CREATE_ALWAYS, 0, NULL);
    for (int i = 0; i < 3000; i++)
        all[i] = INVALID_HANDLE_VALUE;
    all[3] = a, all[4] = b;
    all_flags[3] = all_flags[4] = 1;
    if (which == 8)
        all[3] = (HANDLE)(ULONG_PTR)0x7770, all[4] = (HANDLE)(ULONG_PTR)0x7774;
    if (which == 9)
        all_flags[3] = all_flags[4] = 0;
    int count = which == 11 ? 3000 : 5, size = block_of(block, count, which == 4 ? 1000 : which == 5 ? -1 : which == 10 ? 0 : count, all_flags, all);
    size -= which == 1 ? 5 * (int)sizeof(HANDLE) : which == 2 ? (int)sizeof(HANDLE) : which == 3 ? (int)sizeof(HANDLE) / 2 : 0;
    size = which == 6 ? 2 : which == 7 ? 0 : size;
    char exe[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, exe, sizeof exe);
    sprintf(line, "\"%s\" -reserved 0", exe);
    STARTUPINFOA si = {.cb = sizeof si, .dwFlags = STARTF_USESTDHANDLES, .cbReserved2 = (WORD)size, .lpReserved2 = block};
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    printf("%s, %d bytes\n", malformed[which], size);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("  not started, error %lu\n", GetLastError());
        return;
    }
    DWORD code = 0;
    if (WaitForSingleObject(pi.hProcess, 8000)) {
        TerminateProcess(pi.hProcess, 3);
        printf("  stopped after 8 seconds\n");
    } else {
        GetExitCodeProcess(pi.hProcess, &code);
        printf("  its exit code %lx\n", code);
    }
}

// ---------------------------------------------------------------- streams

static void __cdecl report_invalid(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    printf("[the invalid parameter handler] ");
}

static const char *const uses[] = {"fgets, n 1", "fgets, n 0", "fgets, n -1", "fgets, n 1 at the end", "fgets, n 2", "fprintf", "fputc", "fclose", "fwrite", "fflush", "fgetc", "fseek", "_fileno", "fgetws, n 1"};
/// One use a child, by msvcrt and by ucrtbase; from the sixth on the stream is closed.
static void streams(void) {
    if (!start())
        return;
    HMODULE from = which % 2 ? ucrt : crt;
    int k = which / 2;
    FILE *(__cdecl * op)(const char *, const char *) = (void *)GetProcAddress(from, "fopen");
    int(__cdecl * cl)(FILE *) = (void *)GetProcAddress(from, "fclose");
    int *(__cdecl * en)(void) = (void *)GetProcAddress(from, "_errno");
    void *(__cdecl * set)(void *) = (void *)GetProcAddress(from, "_set_invalid_parameter_handler");
    char name[8] = "fgets";
    const char *f = k < 5 ? name : k == 13 ? "fgetws" : uses[k];
    // ucrtbase has fprintf only as __stdio_common_vfprintf.
    void *g = (void *)GetProcAddress(from, f);
    printf("%s %s%s: ", which % 2 ? "ucrtbase" : "msvcrt", uses[k], k >= 5 && k < 13 ? " of a closed stream" : "");
    if (!g || !op || !cl || !en) {
        missing(f);
        return;
    }
    if (set)
        set((void *)report_invalid);
    DWORD done;
    HANDLE h = CreateFileA("t", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, "xyz\n", k == 3 ? 0 : 4, &done, NULL);
    CloseHandle(h);
    FILE *s = op("t", "r+");
    if (!s) {
        printf("not opened\n");
        return;
    }
    if (k >= 5 && k < 13)
        cl(s);
    char to[8] = "~~~~~~~";
    WCHAR wide[8] = L"~~~~~~~";
    long long v = 0;
    *en() = 0;
    if (k < 5) {
        static const int n[] = {1, 0, -1, 1, 2};
        GUARD(v = ((char *(__cdecl *)(char *, int, FILE *))g)(to, n[k], s) != NULL);
    } else if (k == 5) {
        GUARD(v = ((int(__cdecl *)(FILE *, const char *, ...))g)(s, "%d", 5));
    } else if (k == 6) {
        GUARD(v = ((int(__cdecl *)(int, FILE *))g)('a', s));
    } else if (k == 8) {
        GUARD(v = (long long)((size_t(__cdecl *)(const void *, size_t, size_t, FILE *))g)("ab", 1, 2, s));
    } else if (k == 11) {
        GUARD(v = ((int(__cdecl *)(FILE *, long, int))g)(s, 0, 0));
    } else if (k == 13) {
        GUARD(v = ((WCHAR * (__cdecl *)(WCHAR *, int, FILE *))g)(wide, 1, s) != NULL);
    } else {
        GUARD(v = ((int(__cdecl *)(FILE *))g)(s));
    }
    raised ? printf("exception %lx", raised) : printf("%lld", v);
    printf(" errno %d ", *en());
    if (k < 5)
        put_a(to, 7);
    if (k == 13)
        put_w(wide, 7);
    if (k < 5 || k == 13) {
        int(__cdecl * next)(FILE *) = (void *)GetProcAddress(from, "fgetc");
        int(__cdecl * end)(FILE *) = (void *)GetProcAddress(from, "feof");
        if (next && end) {
            printf(" feof %d", end(s) != 0);
            printf(", the next character %d", next(s));
        }
    }
    printf("\n");
}

static void **(__cdecl *infos)(void);
static void *(__cdecl *resignal)(int, void *);
static void __cdecl on_signal(int s) {
    void **p = infos();
    printf("  handler of %d, __pxcptinfoptrs %s", s, !p ? "nowhere" : *p ? "set" : "NULL");
    if (p && *p) {
        EXCEPTION_POINTERS *e = *p;
        printf(", record %d code %lx", e->ExceptionRecord != NULL, e->ExceptionRecord ? e->ExceptionRecord->ExceptionCode : 0);
    }
    printf(", now set to %s\n", resignal(s, (void *)on_signal) == NULL ? "SIG_DFL" : "another");
}
static void signals(void) {
    static const int all[] = {SIGSEGV, SIGFPE, SIGILL, SIGINT, SIGTERM, SIGABRT};
    if (!start())
        return;
    HMODULE m = which % 2 ? ucrt : crt;
    int s = all[which / 2];
    infos = (void *)GetProcAddress(m, "__pxcptinfoptrs");
    resignal = (void *)GetProcAddress(m, "signal");
    int(__cdecl * rs)(int) = (void *)GetProcAddress(m, "raise");
    printf("%s raise(%d)\n", which % 2 ? "ucrtbase" : "msvcrt", s);
    if (!infos || !resignal || !rs) {
        missing("signal");
        return;
    }
    resignal(s, (void *)on_signal);
    int r = rs(s);
    printf("  raise: %d, afterwards __pxcptinfoptrs %s\n", r, infos() && *infos() ? "set" : "NULL");
}

// ---------------------------------------------------------------- classes, multibyte, locale

static void class_line(const char *name, int(__cdecl *f)(int), int last) {
    if (!f) {
        missing(name);
        return;
    }
    printf("%s:", name);
    int run = -1;
    for (int c = 0; c <= last + 1; c++) {
        int is = c <= last && f(c);
        if (is && run < 0)
            run = c;
        if (!is && run >= 0) {
            run == c - 1 ? printf(" %x", run) : printf(" %x-%x", run, c - 1);
            run = -1;
        }
    }
    printf("\n");
}

static void classes(void) {
    static const char *const narrow[] = {"isalpha", "isupper", "islower", "isdigit", "isxdigit", "isspace", "ispunct", "isalnum", "isprint", "isgraph", "iscntrl",
                                         "_ismbbalnum", "_ismbbalpha", "_ismbbpunct", "_ismbbprint", "_ismbblead", "_ismbcupper", "_ismbclower", "_ismbcalpha", "_ismbcprint",
                                         "_ismbcpunct", "_ismbcspace"};
    static const char *const wide[] = {"iswalpha", "iswupper", "iswlower", "iswdigit", "iswxdigit", "iswspace", "iswpunct", "iswprint", "iswgraph", "iswcntrl"};
    if (!start())
        return;
    NEED(char *, setlocale, (int, const char *));
    for (int l = 0; l < 2; l++) {
        printf("locale %s\n", l ? "English_United States.1252" : "C");
        if (l && !setlocale(LC_ALL, "English_United States.1252")) {
            printf("  refused\n");
            break;
        }
        for (int i = 0; i < COUNT(narrow); i++)
            class_line(narrow[i], (void *)GetProcAddress(crt, narrow[i]), 0xFF);
        for (int i = 0; i < COUNT(wide); i++)
            class_line(wide[i], (void *)GetProcAddress(crt, wide[i]), 0x2FF);
        static const char *const maps[] = {"tolower", "toupper", "_mbctolower", "_mbctoupper", "_mbbtombc"};
        for (int i = 0; i < COUNT(maps); i++) {
            int(__cdecl * f)(int) = (void *)GetProcAddress(crt, maps[i]);
            if (!f)
                continue;
            printf("%s:", maps[i]);
            for (int c = 0x80; c < 0x100; c++)
                if (f(c) != c)
                    printf(" %x=%x", c, f(c));
            printf("\n");
        }
        unsigned short(__cdecl * up)(unsigned short) = (void *)GetProcAddress(crt, "towupper"), (__cdecl * down)(unsigned short) = (void *)GetProcAddress(crt, "towlower");
        printf("towupper:");
        for (int c = 0x80; c < 0x180; c++)
            if (up(c) != c)
                printf(" %x=%x", c, up(c));
        printf("\ntowlower:");
        for (int c = 0x80; c < 0x180; c++)
            if (down(c) != c)
                printf(" %x=%x", c, down(c));
        printf("\n");
        NEED(int, _mbsicmp, (const char *, const char *));
        NEED(int, _stricmp, (const char *, const char *));
        NEED(int, _strnicmp, (const char *, const char *, size_t));
        NEED(int, _wcsicmp, (const WCHAR *, const WCHAR *));
        NEED(int, strcmp, (const char *, const char *));
        NEED(int, strcoll, (const char *, const char *));
        printf("_mbsicmp \\xC9 \\xE9: %d, _stricmp: %d, _wcsicmp: %d\n", _mbsicmp("\xC9", "\xE9"), _stricmp("\xC9", "\xE9"), _wcsicmp(L"\xC9", L"\xE9"));
        printf("results: strcmp %d %d, _stricmp %d %d, _strnicmp %d, _wcsicmp %d, strcoll %d\n", strcmp("ab", "ae"), strcmp("ae", "ab"), _stricmp("ab", "AE"), _stricmp("a_", "aB"),
               _strnicmp("ab", "AE", 2), _wcsicmp(L"ab", L"AE"), strcoll("ab", "AE"));
    }
    // Where msvcrt's wide classes part from CTYPE1.
    NEED(int, iswctype, (unsigned short, unsigned short));
    int differ = 0;
    printf("CTYPE1 and msvcrt's iswctype differ at:");
    for (int c = 0; c < 0x10000; c++) {
        WCHAR w = (WCHAR)c;
        WORD type = 0, mask = 0;
        GetStringTypeW(CT_CTYPE1, &w, 1, &type);
        for (int b = 1; b < 0x200; b <<= 1)
            if (iswctype(w, (unsigned short)b))
                mask |= (WORD)b;
        if (mask != (type & 0x1FF) && ++differ <= 60)
            printf(" %x:%x/%x", c, type & 0x1FF, mask);
    }
    printf(" in all %d\n", differ);
}

static void multibyte(void) {
    if (!start())
        return;
    NEED(int, mblen, (const char *, size_t));
    NEED(int, mbtowc, (WCHAR *, const char *, size_t));
    NEED(int, wctomb, (char *, WCHAR));
    NEED(int, _setmbcp, (int));
    NEED(int, _getmbcp, (void));
    NEED(unsigned char *, _mbsnset, (unsigned char *, unsigned, size_t));
    NEED(unsigned char *, _mbsnbset, (unsigned char *, unsigned, size_t));
    NEED(char *, _strnset, (char *, int, size_t));
    WCHAR w = 0;
    char to[8];
    PL("mblen(a, 0)", mblen("a", 0));
    PL("mblen(empty, 0)", mblen("", 0));
    PL("mblen(empty, 1)", mblen("", 1));
    PL("mblen(\\xE9, 1)", mblen("\xE9", 1));
    PL("mbtowc(a, 0)", mbtowc(&w, "a", 0));
    PL("mbtowc(\\x80, 1)", mbtowc(&w, "\x80", 1));
    printf("  gives %x\n", w);
    E0();
    P("wctomb(U+20AC)", wctomb(to, 0x20AC));
    printf(" errno %d\n", EN());
    E0();
    P("wctomb(U+00E9)", wctomb(to, 0xE9));
    printf(" errno %d\n", EN());
    E0();
    P("wctomb(U+0436)", wctomb(to, 0x436));
    printf(" errno %d\n", EN());
    unsigned char s[] = "abcd";
    PL("_mbsnset returns the start plus", _mbsnset(s, 'x', 2) - s);
    PL("_mbsnbset returns the start plus", _mbsnbset(s, 'y', 2) - s);
    PL("_strnset returns the start plus", _strnset((char *)s, 'z', 2) - (char *)s);
    static const int pages[] = {-2, -3, -4, 0, 1252, 437, 932, 936, 949, 950, 1361, 65001, 1234, 28591};
    unsigned char *type = (void *)GetProcAddress(crt, "_mbctype"), *folded = (void *)GetProcAddress(crt, "_mbcasemap");
    PL("_getmbcp at the start", _getmbcp());
    for (int i = 0; i < COUNT(pages); i++) {
        E0();
        printf("_setmbcp(%d): %d errno %d, then _getmbcp %d", pages[i], _setmbcp(pages[i]), EN(), _getmbcp());
        if (type && folded) {
            printf(", lead bytes");
            int run = -1;
            for (int c = 0; c <= 0x100; c++) {
                int is = c < 0x100 && type[c + 1] & 4;
                if (is && run < 0)
                    run = c;
                if (!is && run >= 0)
                    printf(" %x-%x", run, c - 1), run = -1;
            }
            unsigned sum = 0;
            for (int c = 0; c < 0x100; c++)
                sum = sum * 31 + folded[c];
            printf(", case map %x", sum);
        }
        printf("\n");
    }
}

static void locales(void) {
    static const char *const names[] = {"C", "", "English_United States.1252", "English_United States", "english", "en-US", "en_US", "en-US.1252", "USA", ".1252", ".437", ".932", ".ACP", ".OCP",
                                        ".65001", ".UTF-8", "German_Germany.1252", "german", "LC_CTYPE=C", "LC_COLLATE=C;LC_CTYPE=English_United States.1252;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C", "nowhere"};
    if (!start())
        return;
    NEED(char *, setlocale, (int, const char *));
    int(__cdecl * most)(void) = (void *)GetProcAddress(crt, "___mb_cur_max_func");
    unsigned(__cdecl * page)(void) = (void *)GetProcAddress(crt, "___lc_codepage_func");
    int *mostp = (int *)(void *)GetProcAddress(crt, "__mb_cur_max");
    for (int i = 0; i < COUNT(names); i++) {
        setlocale(LC_ALL, "C");
        char *volatile s = NULL;
        GUARD(s = setlocale(LC_ALL, names[i]));
        printf("setlocale ");
        put_a(names[i], -1);
        printf(": ");
        raised ? (void)printf("exception %lx", raised) : s ? put_a(s, -1) : (void)printf("NULL");
        printf(", MB_CUR_MAX %d, page %d\n", most ? most() : mostp ? *mostp : -1, page ? (int)page() : -1);
    }
    setlocale(LC_ALL, "C");
    setlocale(LC_CTYPE, "English_United States.1252");
    printf("one category of six: ");
    put_a(setlocale(LC_ALL, NULL), -1);
    printf("\n");
}

// ---------------------------------------------------------------- bad arguments

/// One bad argument a child: the code and errno, or how the process ended.
static void invalid(void) {
    char a[8] = "######";
    WCHAR w[8] = L"######";
    if (!start())
        return;
    int r = 0;
#define ASK(text, type, name, args, call)                                                                              \
    do {                                                                                                               \
        printf(text ": ");                                                                                             \
        type(__cdecl * name) args = (void *)GetProcAddress(crt, #name);                                                \
        if (!name) {                                                                                                   \
            missing(#name);                                                                                            \
            return;                                                                                                    \
        }                                                                                                              \
        E0();                                                                                                          \
        GUARD(r = (int)(call));                                                                                        \
        raised ? printf("exception %lx", raised) : printf("%d errno %d ", r, EN());                                    \
        put_a(a, 7);                                                                                                   \
        putchar(' ');                                                                                                  \
        put_w(w, 7);                                                                                                   \
        putchar('\n');                                                                                                 \
    } while (0)
    switch (which) {
    case 0: ASK("swprintf_s without a format", int, swprintf_s, (WCHAR *, size_t, const WCHAR *, ...), swprintf_s(w, 7, NULL)); break;
    case 1: ASK("swprintf_s that does not fit", int, swprintf_s, (WCHAR *, size_t, const WCHAR *, ...), swprintf_s(w, 3, L"%d", 12345)); break;
    case 2: ASK("sprintf_s that does not fit", int, sprintf_s, (char *, size_t, const char *, ...), sprintf_s(a, 3, "%d", 12345)); break;
    case 3: ASK("_snprintf_s that does not fit", int, _snprintf_s, (char *, size_t, size_t, const char *, ...), _snprintf_s(a, 3, 10, "%d", 12345)); break;
    case 4: ASK("_snprintf_s, _TRUNCATE", int, _snprintf_s, (char *, size_t, size_t, const char *, ...), _snprintf_s(a, 3, _TRUNCATE, "%d", 12345)); break;
    case 5: ASK("strcpy_s without a source", int, strcpy_s, (char *, size_t, const char *), strcpy_s(a, 7, NULL)); break;
    case 6: ASK("strcpy_s that does not fit", int, strcpy_s, (char *, size_t, const char *), strcpy_s(a, 3, "abc")); break;
    case 7: ASK("strcat_s without an end", int, strcat_s, (char *, size_t, const char *), strcat_s(a, 3, "abc")); break;
    case 8: ASK("_i64toa_s that does not fit", int, _i64toa_s, (__int64, char *, size_t, int), _i64toa_s(-12345, a, 4, 10)); break;
    case 9: ASK("_ui64toa_s that does not fit", int, _ui64toa_s, (unsigned __int64, char *, size_t, int), _ui64toa_s(12345, a, 4, 10)); break;
    case 10: ASK("_itoa_s of a bad base", int, _itoa_s, (int, char *, size_t, int), _itoa_s(5, a, 7, 1)); break;
    case 11: ASK("strtol of a bad base", long, strtol, (const char *, char **, int), strtol("5", NULL, 1)); break;
    case 12: ASK("strtol of NULL", long, strtol, (const char *, char **, int), strtol(NULL, NULL, 10)); break;
    case 13: ASK("atoi of NULL", int, atoi, (const char *), atoi(NULL)); break;
    case 14: ASK("fopen of NULL", FILE *, fopen, (const char *, const char *), fopen(NULL, "r") != NULL); break;
    case 15: ASK("fopen of a bad mode", FILE *, fopen, (const char *, const char *), fopen("x", "q") != NULL); break;
    case 16: ASK("_close(99)", int, _close, (int), _close(99)); break;
    case 17: ASK("_get_osfhandle(99)", intptr_t, _get_osfhandle, (int), _get_osfhandle(99)); break;
    case 18: ASK("sprintf without a format", int, sprintf, (char *, const char *, ...), sprintf(a, NULL)); break;
    case 19: ASK("_vsnprintf without a buffer", int, _snprintf, (char *, size_t, const char *, ...), _snprintf(NULL, 5, "%d", 1)); break;
    case 20: ASK("fclose of NULL", int, fclose, (FILE *), fclose(NULL)); break;
    case 21: ASK("localtime of -1", struct tm *, _localtime64, (const __time64_t *), _localtime64(&(__time64_t){-1}) != NULL); break;
    case 22: ASK("strftime without a date", size_t, strftime, (char *, size_t, const char *, const struct tm *), strftime(a, 7, "%d", NULL)); break;
    case 23: ASK("strftime that does not fit", size_t, strftime, (char *, size_t, const char *, const struct tm *), strftime(a, 3, "%Y", &(struct tm){.tm_mday = 1, .tm_year = 100})); break;
    case 24: ASK("qsort without a compare", int, qsort, (void *, size_t, size_t, void *), (qsort(a, 3, 1, NULL), 0)); break;
    }
}

static const Section sections[] = {
    {"exports", exports, 0, 0},         {"args", arguments, 8, 0},          {"printf-numbers", print_numbers, 0, 0}, {"printf-floats", print_floats, 0, 0},    {"printf-text", print_text, 0, 0},
    {"printf-unknown", print_unknown, 0, 0}, {"printf-room", print_room, 0, 0},  {"scanf", scanning, 0, 0},                {"strtod", reading_floats, 0, 0},
    {"strtol", reading_integers, 0, 0}, {"ecvt", converting, 4, 0},              {"math", math_errors, 0, 0},              {"strftime", dates, 4 * (COUNT(conversions) - 1), 0},
    {"tnames", names_block, 0, 0},      {"asctime", asctimes, 2 * COUNT(impossible), 0}, {"zones", zones, 0, 0},           {"sizes", sizes, 0, 0},
    {"aligned", alignments, 24, 0},     {"mainargs", main_arguments, 0, 0},      {"spawn", spawned_descriptors, 0, 0},     {"-descriptors", child_descriptors, 0, 0},
    {"reserved", reserved, COUNT(malformed), 0}, {"-reserved", reserved_child, 0, 0}, {"streams", streams, 2 * COUNT(uses), 6},
    {"inherit", inheriting, 0, 0},      {"signals", signals, 12, 0},             {"classes", classes, 0, 0},               {"multibyte", multibyte, 0, 0},
    {"locale", locales, 0, 0},          {"invalid", invalid, 25, 0},
};

int main(int argc, char **argv) {
    return main_of("m11_waves_crt", sections, COUNT(sections), argc, argv);
}
