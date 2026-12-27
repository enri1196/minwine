// level: crt
// cflags: -Wno-deprecated-declarations
//
// M11 (D895): the 66 `_l` locale variants that slice 3 group 4 of the OS
// twins added with their twins, each against its plain function and Learn,
// with a `_locale_t` from _create_locale ("C", ".1252", "en-US", ".UTF8")
// and with NULL (the current locale, "C" unless named):
//
//   convert     _atoi_l, _atol_l, _atoll_l, _atoi64_l, _wtoi_l, _wtol_l,
//               _wtoi64_l, _wtoll_l, _atof_l, _wtof_l, _wcstod_l, _wcstof_l,
//               _atodbl_l, _atoflt_l, _atoldbl_l, _strtoul_l, _strtoll_l,
//               _strtoull_l, _strtoi64_l, _strtoui64_l, _wcstol_l,
//               _wcstoul_l, _wcstoll_l, _wcstoull_l, _wcstoi64_l,
//               _wcstoui64_l
//   ctype       _isctype_l, _isleadbyte_l, _iswctype_l, _tolower_l,
//               _toupper_l, _towlower_l, _towupper_l
//   multibyte   _mblen_l, _mbtowc_l, _wctomb_l, _mbstowcs_l, _wcstombs_l,
//               _mbstowcs_s_l, _wcstombs_s_l, _wctomb_s_l
//   strings     _stricmp_l, _strnicmp_l, _memicmp_l, _strcoll_l,
//               _stricoll_l, _strncoll_l, _strnicoll_l, _wcsicmp_l,
//               _wcsnicmp_l, _wcscoll_l, _wcsicoll_l, _wcsncoll_l,
//               _wcsnicoll_l, _strxfrm_l, _wcsxfrm_l, _strlwr_l, _strupr_l,
//               _strlwr_s_l, _strupr_s_l, _wcslwr_l, _wcsupr_l, _wcslwr_s_l,
//               _wcsupr_s_l
//   time        _strftime_l, _wcsftime_l
//
// A passed locale wins over the current one (current "C" or ".1252",
// passed the other). Every locale is freed and the current one ends "C".
//
// "<what>: ok" for each check that holds, "FAIL <what>" otherwise, the
// failure count as the exit code. The golden is the oracle's. With the
// argument "learn" (m11_crt_slice3d_learn, oracle = no) the
// invalid-parameter paths Learn documents run too, with the checks where
// Wine 11.23 departs from Windows (D49, D895).
#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <locale.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wchar.h>
#include <wctype.h>
#include <windows.h>

#ifndef _OVERFLOW
#define _OVERFLOW 3
#endif

// The names mingw-w64's headers do not declare.
_CRTIMP long long __cdecl _atoll_l(const char *s, _locale_t locale);
_CRTIMP long long __cdecl _wtoll_l(const wchar_t *s, _locale_t locale);
_CRTIMP long long __cdecl _strtoll_l(const char *s, char **end, int base, _locale_t locale);
_CRTIMP unsigned long long __cdecl _strtoull_l(const char *s, char **end, int base, _locale_t locale);
_CRTIMP long long __cdecl _wcstoll_l(const wchar_t *s, wchar_t **end, int base, _locale_t locale);
_CRTIMP unsigned long long __cdecl _wcstoull_l(const wchar_t *s, wchar_t **end, int base, _locale_t locale);
_CRTIMP char *__cdecl _strlwr_l(char *s, _locale_t locale);

static int failures;

static void check(int ok, const char *what) {
    if (ok)
        printf("%s: ok\n", what);
    else {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// The invalid-parameter paths and the checks where Wine 11.23 departs
/// from Windows (D49): only with the argument "learn", in the self-checking
/// case m11_crt_slice3d_learn.
static int learn;
#define LEARN_CHECK(cond, what)                                                                                      \
    do {                                                                                                             \
        if (learn)                                                                                                   \
            check((cond), (what));                                                                                   \
    } while (0)

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

/// Reset the handler count and errno before a call that should fail.
static void arm(void) {
    handled = 0;
    errno = 0;
}

static _locale_t c_loc, ansi, us, u8;

static void test_convert(void) {
    check(_atoi_l("  42x", c_loc) == 42 && _atoi_l("-7", NULL) == -7, "_atoi_l");
    check(_atol_l("123", ansi) == 123, "_atol_l");
    check(_atoll_l("-9000000000", c_loc) == -9000000000LL, "_atoll_l");
    check(_atoi64_l("9000000000", NULL) == 9000000000LL, "_atoi64_l");
    check(_wtoi_l(L"17", c_loc) == 17 && _wtol_l(L"-17", ansi) == -17, "_wtoi_l, _wtol_l");
    check(_wtoi64_l(L"9000000000", us) == 9000000000LL && _wtoll_l(L"-9000000000", NULL) == -9000000000LL,
          "_wtoi64_l, _wtoll_l");
    check(_atof_l("1.5", ansi) == 1.5 && _atof_l("-0.25", NULL) == -0.25, "_atof_l");
    check(_wtof_l(L"2.25", c_loc) == 2.25, "_wtof_l");
    wchar_t *we = NULL;
    check(_wcstod_l(L"3.5x", &we, us) == 3.5 && *we == L'x', "_wcstod_l");
    check(_wcstof_l(L"0.25", &we, NULL) == 0.25f && *we == 0, "_wcstof_l");

    char *e = NULL;
    check(_strtoul_l("ff", &e, 16, c_loc) == 255 && *e == 0, "_strtoul_l base 16");
    check(_strtoll_l("-9000000000", &e, 10, ansi) == -9000000000LL, "_strtoll_l");
    check(_strtoull_l("18446744073709551615", &e, 10, NULL) == ULLONG_MAX, "_strtoull_l");
    check(_strtoi64_l(" 0x10z", &e, 0, c_loc) == 16 && *e == 'z', "_strtoi64_l base 0");
    check(_strtoui64_l("777", &e, 8, us) == 511, "_strtoui64_l base 8");
    check(_wcstol_l(L"-12", &we, 10, c_loc) == -12, "_wcstol_l");
    check(_wcstoul_l(L"zz", &we, 36, ansi) == 1295, "_wcstoul_l base 36");
    check(_wcstoll_l(L"-9000000000", &we, 10, NULL) == -9000000000LL, "_wcstoll_l");
    check(_wcstoull_l(L"18446744073709551615", &we, 10, c_loc) == ULLONG_MAX, "_wcstoull_l");
    check(_wcstoi64_l(L"0x7fffffffffffffff", &we, 16, c_loc) == INT64_MAX, "_wcstoi64_l");
    check(_wcstoui64_l(L"101", &we, 2, us) == 5, "_wcstoui64_l");
    arm();
    check(_strtoul_l("99999999999", &e, 10, c_loc) == ULONG_MAX && errno == ERANGE, "_strtoul_l overflow: ERANGE");
    arm();
    check(_wcstoll_l(L"99999999999999999999", &we, 10, c_loc) == LLONG_MAX && errno == ERANGE,
          "_wcstoll_l overflow: ERANGE");

    _CRT_DOUBLE d;
    _CRT_FLOAT f;
    _LDOUBLE ld;
    check(_atodbl_l(&d, "1.25", c_loc) == 0 && d.x == 1.25, "_atodbl_l");
    check(_atoflt_l(&f, "0.5", ansi) == 0 && f.f == 0.5f, "_atoflt_l");
    check(_atoldbl_l(&ld, "2", NULL) == 0, "_atoldbl_l");
    check(_atodbl_l(&d, "1e999", c_loc) == _OVERFLOW, "_atodbl_l overflow: _OVERFLOW");

    arm();
    LEARN_CHECK(_strtoul_l("1", &e, 1, c_loc) == 0 && errno == EINVAL && handled == 1, "_strtoul_l base 1: EINVAL, handler");
    arm();
    LEARN_CHECK(_atoi_l(NULL, c_loc) == 0 && errno == EINVAL && handled == 1, "_atoi_l NULL: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_wcstod_l(NULL, &we, c_loc) == 0 && errno == EINVAL && handled == 1, "_wcstod_l NULL: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_wtoi64_l(NULL, NULL) == 0 && errno == EINVAL && handled == 1, "_wtoi64_l NULL: 0, EINVAL, handler");
}

static void test_ctype(void) {
    check(_isctype_l('A', _UPPER, c_loc) != 0 && _isctype_l('a', _UPPER, c_loc) == 0, "_isctype_l ASCII");
    check(_isctype_l(0xE4, _ALPHA, ansi) != 0 && _isctype_l(0xE4, _LOWER, ansi) != 0, "_isctype_l .1252 a-umlaut");
    check(_isctype_l(0xE4, _ALPHA, c_loc) == 0, "_isctype_l C a-umlaut: no class");
    check(_isctype_l(0xE4, _ALPHA, NULL) == 0, "_isctype_l NULL: the current C");
    check(_isleadbyte_l(0x81, c_loc) == 0 && _isleadbyte_l(0x81, ansi) == 0 && _isleadbyte_l('a', NULL) == 0,
          "_isleadbyte_l: no lead bytes in C and 1252");
    check(_iswctype_l(0xE4, _ALPHA, c_loc) != 0 && _iswctype_l(L'1', _DIGIT, NULL) != 0, "_iswctype_l");
    check(_iswctype_l(L'a', _UPPER, ansi) == 0, "_iswctype_l not upper");

    check(_tolower_l(0xC4, ansi) == 0xE4 && _toupper_l(0xE4, ansi) == 0xC4, "_tolower_l, _toupper_l .1252");
    check(_tolower_l(0xC4, c_loc) == 0xC4 && _toupper_l(0xE4, c_loc) == 0xE4, "_tolower_l, _toupper_l C: unmapped");
    check(_tolower_l('A', c_loc) == 'a' && _toupper_l('z', NULL) == 'Z', "_tolower_l, _toupper_l ASCII");
    check(_toupper_l(0xE4, NULL) == 0xE4, "_toupper_l NULL: the current C");
    check(_towlower_l(0xC4, ansi) == 0xE4 && _towupper_l(0xE4, us) == 0xC4, "_towlower_l, _towupper_l .1252, en-US");
    check(_towlower_l(L'A', c_loc) == L'a' && _towupper_l(L'b', NULL) == L'B', "_towlower_l, _towupper_l ASCII");
    check(_towupper_l(WEOF, c_loc) == WEOF, "_towupper_l WEOF");
    // D889, native run r1: "C" maps A to Z only.
    check(_towlower_l(0xC4, c_loc) == 0xC4 && _towupper_l(0xE4, NULL) == 0xE4, "_towlower_l, _towupper_l C: unmapped");

    // A passed locale wins over the current one.
    check(setlocale(LC_ALL, ".1252") != NULL, "setlocale .1252");
    check(_isctype_l(0xE4, _ALPHA, c_loc) == 0 && _isctype_l(0xE4, _ALPHA, NULL) != 0, "_isctype_l passed C over .1252");
    check(_tolower_l(0xC4, c_loc) == 0xC4 && _tolower_l(0xC4, NULL) == 0xE4, "_tolower_l passed C over .1252");
    setlocale(LC_ALL, "C");
    check(_toupper_l(0xE4, ansi) == 0xC4 && toupper(0xE4) == 0xE4, "_toupper_l passed .1252 over C");
    LEARN_CHECK(_isleadbyte_l(0xC3, u8) == 0x8000 && !_isleadbyte_l(0xC1, u8) && !_isleadbyte_l(0xF5, u8),
                "_isleadbyte_l .UTF8: C2 to F4"); // native run C13
}

static void test_multibyte(void) {
    wchar_t w = 0, wb[8];
    char mb[8];
    check(_mbtowc_l(&w, "\x80", 1, ansi) == 1 && w == 0x20AC, "_mbtowc_l .1252: euro");
    check(_mbtowc_l(&w, "\x80", 1, c_loc) == 1 && w == 0x80, "_mbtowc_l C: the byte");
    check(_mbtowc_l(&w, "\x80", 1, NULL) == 1 && w == 0x80, "_mbtowc_l NULL: the current C");
    check(_mbtowc_l(&w, "", 1, ansi) == 0 && _mbtowc_l(&w, NULL, 0, ansi) == 0, "_mbtowc_l terminator, NULL");
    check(_mblen_l("\x80", 1, ansi) == 1 && _mblen_l("", 1, c_loc) == 0 && _mblen_l(NULL, 0, NULL) == 0, "_mblen_l");
    check(_wctomb_l(mb, 0x20AC, ansi) == 1 && (unsigned char)mb[0] == 0x80, "_wctomb_l .1252: euro");
    arm();
    check(_wctomb_l(mb, 0x20AC, c_loc) == -1 && errno == EILSEQ, "_wctomb_l C: euro EILSEQ");
    check(_mbstowcs_l(wb, "a\x80", 8, ansi) == 2 && wb[0] == L'a' && wb[1] == 0x20AC && wb[2] == 0, "_mbstowcs_l .1252");
    check(_mbstowcs_l(NULL, "abc", 0, c_loc) == 3, "_mbstowcs_l count only");
    check(_wcstombs_l(mb, L"a\x20ac", 8, ansi) == 2 && (unsigned char)mb[1] == 0x80 && mb[2] == 0, "_wcstombs_l .1252");
    arm();
    check(_wcstombs_l(mb, L"a\x20ac", 8, c_loc) == (size_t)-1 && errno == EILSEQ, "_wcstombs_l C: EILSEQ");
    size_t n = 0;
    check(_mbstowcs_s_l(&n, wb, 8, "a\x80", _TRUNCATE, ansi) == 0 && n == 3 && wb[1] == 0x20AC, "_mbstowcs_s_l .1252");
    check(_mbstowcs_s_l(&n, wb, 8, "a\x80", _TRUNCATE, NULL) == 0 && n == 3 && wb[1] == 0x80, "_mbstowcs_s_l NULL");
    check(_wcstombs_s_l(&n, mb, 8, L"a\x20ac", _TRUNCATE, ansi) == 0 && n == 3 && (unsigned char)mb[1] == 0x80,
          "_wcstombs_s_l .1252");
    int r = 0;
    check(_wctomb_s_l(&r, mb, 8, 0x20AC, ansi) == 0 && r == 1 && (unsigned char)mb[0] == 0x80, "_wctomb_s_l .1252");
    arm();
    check(_wctomb_s_l(&r, mb, 8, 0x20AC, c_loc) == EILSEQ && r == -1 && errno == EILSEQ, "_wctomb_s_l C: EILSEQ");

    check(_mbtowc_l(&w, "\xc3\xa4", 2, u8) == 2 && w == 0xE4, "_mbtowc_l .UTF8");
    check(_wctomb_l(mb, 0xE4, u8) == 2 && (unsigned char)mb[0] == 0xC3 && (unsigned char)mb[1] == 0xA4, "_wctomb_l .UTF8");
    check(_mbstowcs_l(wb, "\xe2\x82\xac", 8, u8) == 1 && wb[0] == 0x20AC, "_mbstowcs_l .UTF8");

    // A passed locale wins over the current one.
    check(setlocale(LC_ALL, ".UTF8") != NULL, "setlocale .UTF8");
    check(_mbtowc_l(&w, "\x80", 1, ansi) == 1 && w == 0x20AC, "_mbtowc_l passed .1252 over UTF-8");
    check(_mbtowc_l(&w, "\xc3\xa4", 2, NULL) == 2 && w == 0xE4, "_mbtowc_l NULL: the current UTF-8");
    arm();
    LEARN_CHECK(_mbtowc_l(&w, "\x80", 1, NULL) == -1 && errno == EILSEQ, "_mbtowc_l NULL: the current UTF-8, EILSEQ");
    setlocale(LC_ALL, "C");

    arm();
    LEARN_CHECK(_mbstowcs_l(wb, NULL, 8, c_loc) == (size_t)-1 && errno == EINVAL && handled == 1,
                "_mbstowcs_l NULL: -1, EINVAL, handler");
    arm();
    LEARN_CHECK(_wcstombs_s_l(&n, mb, 8, NULL, 1, ansi) == EINVAL && errno == EINVAL && handled == 1,
                "_wcstombs_s_l NULL: EINVAL, handler");
    arm();
    LEARN_CHECK(_mbstowcs_s_l(&n, NULL, 8, "a", 1, ansi) == EINVAL && handled == 1, "_mbstowcs_s_l NULL buffer: EINVAL, handler");
    arm();
    // As wctomb_s in native run C4 (52148117732, D1461).
    LEARN_CHECK(_wctomb_s_l(&r, NULL, 4, L'a', c_loc) == 0 && handled == 0, "_wctomb_s_l NULL with a size: 0, no handler");
}

static void test_strings(void) {
    check(_stricmp_l("ABC", "abc", c_loc) == 0 && _stricmp_l("a", "B", ansi) < 0, "_stricmp_l");
    check(_strnicmp_l("ABcx", "abCy", 3, NULL) == 0 && _strnicmp_l("ab", "AC", 2, us) < 0, "_strnicmp_l");
    check(_memicmp_l("AB\0x", "ab\0y", 3, c_loc) == 0 && _memicmp_l("a", "B", 1, ansi) < 0, "_memicmp_l");
    check(_strcoll_l("abc", "abd", c_loc) < 0 && _strcoll_l("b", "a", ansi) > 0 && _strcoll_l("x", "x", NULL) == 0,
          "_strcoll_l");
    check(_stricoll_l("ABC", "abd", c_loc) < 0 && _stricoll_l("abc", "ABC", ansi) == 0, "_stricoll_l");
    check(_strncoll_l("abcx", "abcy", 3, c_loc) == 0 && _strncoll_l("abd", "abc", 3, ansi) > 0, "_strncoll_l");
    check(_strnicoll_l("ABCx", "abcy", 3, ansi) == 0 && _strnicoll_l("abd", "ABC", 3, NULL) > 0, "_strnicoll_l");
    check(_wcsicmp_l(L"ABC", L"abc", c_loc) == 0 && _wcsicmp_l(L"a", L"B", ansi) < 0, "_wcsicmp_l");
    check(_wcsnicmp_l(L"ABcx", L"abCy", 3, NULL) == 0, "_wcsnicmp_l");
    check(_wcscoll_l(L"abc", L"abd", c_loc) < 0 && _wcscoll_l(L"b", L"a", ansi) > 0, "_wcscoll_l");
    check(_wcsicoll_l(L"ABC", L"abc", c_loc) == 0, "_wcsicoll_l");
    check(_wcsncoll_l(L"abcx", L"abcy", 3, c_loc) == 0, "_wcsncoll_l");
    check(_wcsnicoll_l(L"ABCx", L"abcy", 3, ansi) == 0, "_wcsnicoll_l");

    char buf[16];
    wchar_t wb[16];
    check(_strxfrm_l(buf, "abc", sizeof buf, c_loc) == 3 && !strcmp(buf, "abc"), "_strxfrm_l C: identity");
    check(_strxfrm_l(NULL, "abcd", 0, NULL) == 4, "_strxfrm_l length only");
    check(_wcsxfrm_l(wb, L"abc", 16, c_loc) == 3 && !wcscmp(wb, L"abc"), "_wcsxfrm_l C: identity");
    check(_wcsxfrm_l(NULL, L"abcd", 0, NULL) == 4, "_wcsxfrm_l NULL: the current C");

    char s[8];
    strcpy(s, "A\xC4z");
    check(_strlwr_l(s, ansi) == s && !strcmp(s, "a\xE4z"), "_strlwr_l .1252");
    strcpy(s, "A\xC4z");
    check(_strlwr_l(s, c_loc) == s && !strcmp(s, "a\xC4z"), "_strlwr_l C: ASCII only");
    strcpy(s, "a\xE4Z");
    check(_strupr_l(s, ansi) == s && !strcmp(s, "A\xC4Z"), "_strupr_l .1252");
    strcpy(s, "a\xE4Z");
    check(_strupr_l(s, NULL) == s && !strcmp(s, "A\xE4Z"), "_strupr_l NULL: the current C");
    strcpy(s, "A\xC4");
    check(_strlwr_s_l(s, sizeof s, ansi) == 0 && !strcmp(s, "a\xE4"), "_strlwr_s_l .1252");
    strcpy(s, "a\xE4");
    check(_strupr_s_l(s, sizeof s, us) == 0 && !strcmp(s, "A\xC4"), "_strupr_s_l en-US");
    wcscpy(wb, L"A\xC4z");
    check(_wcslwr_l(wb, ansi) == wb && !wcscmp(wb, L"a\xE4z"), "_wcslwr_l .1252");
    wcscpy(wb, L"a\xE4Z");
    check(_wcsupr_l(wb, us) == wb && !wcscmp(wb, L"A\xC4Z"), "_wcsupr_l en-US");
    wcscpy(wb, L"A\xC4");
    check(_wcslwr_s_l(wb, 16, ansi) == 0 && !wcscmp(wb, L"a\xE4"), "_wcslwr_s_l .1252");
    wcscpy(wb, L"a\xE4");
    check(_wcsupr_s_l(wb, 16, ansi) == 0 && !wcscmp(wb, L"A\xC4"), "_wcsupr_s_l .1252");
    wcscpy(wb, L"aB");
    check(_wcsupr_l(wb, c_loc) == wb && !wcscmp(wb, L"AB"), "_wcsupr_l C ASCII");
    // D889, native run r1: "C" maps A to Z only.
    wcscpy(wb, L"a\xE4");
    check(_wcsupr_l(wb, c_loc) == wb && !wcscmp(wb, L"A\xE4"), "_wcsupr_l C: ASCII only");
    wcscpy(wb, L"A\xC4");
    check(_wcslwr_s_l(wb, 16, NULL) == 0 && !wcscmp(wb, L"a\xC4"), "_wcslwr_s_l NULL: the current C");

    // A passed locale wins over the current one.
    check(setlocale(LC_ALL, ".1252") != NULL, "setlocale .1252");
    strcpy(s, "a\xE4");
    check(_strupr_l(s, c_loc) == s && !strcmp(s, "A\xE4"), "_strupr_l passed C over .1252");
    strcpy(s, "a\xE4");
    check(_strupr_l(s, NULL) == s && !strcmp(s, "A\xC4"), "_strupr_l NULL: the current .1252");
    setlocale(LC_ALL, "C");

    arm();
    LEARN_CHECK(_stricmp_l(NULL, "a", c_loc) == _NLSCMPERROR && errno == EINVAL && handled == 1,
                "_stricmp_l NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    LEARN_CHECK(_wcsnicoll_l(L"a", NULL, 1, ansi) == _NLSCMPERROR && errno == EINVAL && handled == 1,
                "_wcsnicoll_l NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    LEARN_CHECK(_strupr_l(NULL, ansi) == NULL && errno == EINVAL && handled == 1, "_strupr_l NULL: NULL, EINVAL, handler");
    arm();
    LEARN_CHECK(_strlwr_s_l(NULL, 4, c_loc) == EINVAL && errno == EINVAL && handled == 1, "_strlwr_s_l NULL: EINVAL, handler");
    arm();
    LEARN_CHECK(_wcsupr_s_l(wb, 0, c_loc) == EINVAL && errno == EINVAL && handled == 1, "_wcsupr_s_l size 0: EINVAL, handler");
    arm();
    LEARN_CHECK(_strxfrm_l(buf, NULL, 4, c_loc) == INT_MAX && errno == EINVAL && handled == 1,
                "_strxfrm_l NULL: INT_MAX, EINVAL, handler");
    arm();
    LEARN_CHECK(_wcsxfrm_l(NULL, L"a", 4, ansi) == INT_MAX && errno == EINVAL && handled == 1,
                "_wcsxfrm_l NULL buffer: INT_MAX, EINVAL, handler");
}

static void test_time(void) {
    struct tm t = {0};
    t.tm_year = 126, t.tm_mon = 11, t.tm_mday = 16, t.tm_hour = 9, t.tm_min = 5, t.tm_sec = 7;
    t.tm_wday = 3, t.tm_yday = 349;
    char buf[64];
    wchar_t wb[64];
    check(_strftime_l(buf, sizeof buf, "%A %B %d %H:%M:%S", &t, c_loc) == 30 && !strcmp(buf, "Wednesday December 16 09:05:07"),
          "_strftime_l C names");
    check(_strftime_l(buf, sizeof buf, "%A %B", &t, us) > 0 && !strcmp(buf, "Wednesday December"), "_strftime_l en-US names");
    check(_strftime_l(buf, sizeof buf, "%x %X", &t, c_loc) > 0 && !strcmp(buf, "12/16/26 09:05:07"), "_strftime_l C %x %X");
    check(_strftime_l(buf, sizeof buf, "%x", &t, NULL) > 0 && !strcmp(buf, "12/16/26"), "_strftime_l NULL: the current C");
    check(_wcsftime_l(wb, 64, L"%x %H", &t, c_loc) > 0 && !wcscmp(wb, L"12/16/26 09"), "_wcsftime_l C");
    check(_wcsftime_l(wb, 64, L"%B", &t, us) > 0 && !wcscmp(wb, L"December"), "_wcsftime_l en-US");
    // D204's Windows-verified English-US forms.
    check(_strftime_l(buf, sizeof buf, "%x %X", &t, us) > 0 && !strcmp(buf, "12/16/2026 9:05:07 AM"),
                "_strftime_l en-US %x %X");
    check(_wcsftime_l(wb, 64, L"%x", &t, ansi) > 0 && !wcscmp(wb, L"12/16/2026"), "_wcsftime_l .1252 %x");
    // A passed locale wins over the current one.
    check(setlocale(LC_ALL, "en-US") != NULL, "setlocale en-US");
    check(_strftime_l(buf, sizeof buf, "%x", &t, c_loc) > 0 && !strcmp(buf, "12/16/26"), "_strftime_l passed C over en-US");
    check(_strftime_l(buf, sizeof buf, "%x", &t, NULL) > 0 && !strcmp(buf, "12/16/2026"),
                "_strftime_l NULL: the current en-US");
    setlocale(LC_ALL, "C");

    arm();
    check(_strftime_l(buf, 3, "%x", &t, c_loc) == 0 && errno == ERANGE && handled == 0, "_strftime_l too small: 0, ERANGE");
    arm();
    LEARN_CHECK(_strftime_l(NULL, 64, "%x", &t, c_loc) == 0 && errno == EINVAL && handled == 1,
                "_strftime_l NULL buffer: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_wcsftime_l(wb, 64, NULL, &t, us) == 0 && errno == EINVAL && handled == 1,
                "_wcsftime_l NULL format: 0, EINVAL, handler");
}

int main(int argc, char **argv) {
    learn = argc > 1 && strcmp(argv[1], "learn") == 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    c_loc = _create_locale(LC_ALL, "C");
    ansi = _create_locale(LC_ALL, ".1252");
    us = _create_locale(LC_ALL, "en-US");
    u8 = _create_locale(LC_ALL, ".UTF8");
    check(c_loc && ansi && us && u8, "_create_locale C, .1252, en-US, .UTF8");
    if (!(c_loc && ansi && us && u8))
        return 1;
    test_convert();
    test_ctype();
    test_multibyte();
    test_strings();
    test_time();
    _free_locale(c_loc);
    _free_locale(ansi);
    _free_locale(us);
    _free_locale(u8);
    check(!strcmp(setlocale(LC_ALL, NULL), "C"), "the current locale ends C");
    printf("failures: %d\n", failures);
    return failures;
}
