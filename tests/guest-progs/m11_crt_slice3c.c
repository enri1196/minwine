// level: crt
// cflags: -Wno-deprecated-declarations -Wno-attribute-warning
//
// M11 (D894): the plain ucrtbase functions that slice 3 group 3 of the OS
// twins added with their twins, each against what Learn documents for it, in
// the "C" locale:
//
//   strerror    _strerror, _strerror_s, _wcserror, _wcserror_s, __wcserror
//   strings     _stricoll, _strncoll, _strnicoll, _wcsncoll, _wcsnicoll,
//               _wcslwr, _wcsset, _wcsnset, _strset_s, _strnset_s,
//               _wcsset_s, _wcsnset_s, _strlwr_s, _strupr_s, _swab,
//               memcpy_s, wmemmove_s
//   ctype       iswascii, iswblank, is_wctype, __pwctype_func
//   convert     _ltoa_s, _ultoa_s, _ltow, _ultow, _i64tow, _ui64tow,
//               _i64tow_s, _wtoll, wcstof, _atodbl, _atoflt, _atoldbl,
//               _ecvt, _fcvt, _gcvt, _ecvt_s, _fcvt_s, _gcvt_s
//   multibyte   btowc, wctob, mblen, mbrtoc16, mbrtoc32, mbsrtowcs_s,
//               wcsrtombs_s, wcrtomb_s, wctomb_s, _wsetlocale,
//               ___lc_collate_cp_func
//   search      _lfind, _lsearch, _lfind_s, _lsearch_s, bsearch_s
//   startup     _get_pgmptr, _get_wpgmptr, __p__pgmptr, __p__wpgmptr,
//               __p__wcmdln, _sleep, _seterrormode
//   c++         __std_exception_copy, __std_exception_destroy,
//               __std_type_info_name of ucrtbase and vcruntime140 (D897)
//   streams     the _nolock forms, fread_s, _getw, _putw, _fputchar,
//               _fputwchar, putwchar, _putws (on stdout), and on stdin
//               (the case's stdin.txt) gets, gets_s, _getws, _getws_s,
//               _fgetchar, getwchar, _fgetwchar
//
// "<what>: ok" for each check that holds, "FAIL <what>" otherwise, the
// failure count as the exit code. The golden is the oracle's. With the
// argument "learn" (m11_crt_slice3c_learn, oracle = no) the
// invalid-parameter paths Learn documents run too, with the checks where
// Wine departs from Learn (D49: _gcvt's examples, wctomb_s of NULL and 0,
// gets_s at the end, _swab of NULL, _sleep's wait) and the functions Wine
// 11.23 stubs (_strerror_s, _strset_s, mbrtoc16, mbrtoc32, _lsearch_s,
// _getws_s). The one temporary file is removed and the error mode is put
// back.
#include <errno.h>
#include <locale.h>
#include <search.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <uchar.h>
#include <wchar.h>
#include <wctype.h>
#include <windows.h>

// This program's file name; its 32-bit twin has another.
#ifndef SELF
#define SELF "m11_crt_slice3c.exe"
#endif

// The names mingw-w64 supplies itself or as macros, called in ucrtbase.
static void *crt(const char *name) {
    return (void *)GetProcAddress(GetModuleHandleA("ucrtbase.dll"), name);
}
#undef getwchar
#undef putwchar
#undef _getwc_nolock
#undef _putwc_nolock
#define btowc(c) ((wint_t(__cdecl *)(int))crt("btowc"))(c)
#define wctob(c) ((int(__cdecl *)(wint_t))crt("wctob"))(c)
#undef iswblank
#define iswblank(c) ((int(__cdecl *)(wint_t))crt("iswblank"))(c)
#define wcstof(s, e) ((float(__cdecl *)(const wchar_t *, wchar_t **))crt("wcstof"))(s, e)
#define getwchar() ((wint_t(__cdecl *)(void))crt("getwchar"))()
#define putwchar(c) ((wint_t(__cdecl *)(wchar_t))crt("putwchar"))(c)
#define _getwc_nolock(f) ((wint_t(__cdecl *)(FILE *))crt("_getwc_nolock"))(f)
#define _putwc_nolock(c, f) ((wint_t(__cdecl *)(wchar_t, FILE *))crt("_putwc_nolock"))(c, f)

#undef iswascii
_CRTIMP int __cdecl iswascii(wint_t c);
_CRTIMP int __cdecl is_wctype(wint_t c, wctype_t type);
_CRTIMP const unsigned short *__cdecl __pwctype_func(void);
_CRTIMP unsigned int __cdecl ___lc_collate_cp_func(void);
_CRTIMP char **__cdecl __p__pgmptr(void);
_CRTIMP wchar_t **__cdecl __p__wpgmptr(void);
_CRTIMP wchar_t **__cdecl __p__wcmdln(void);
_CRTIMP void __cdecl _sleep(unsigned long duration);
_CRTIMP void __cdecl _seterrormode(int mode);
_CRTIMP char *__cdecl _strerror(const char *msg);
_CRTIMP errno_t __cdecl _strerror_s(char *buf, size_t size, const char *msg);
_CRTIMP wchar_t *__cdecl __wcserror(const wchar_t *msg);
_CRTIMP errno_t __cdecl _wcserror_s(wchar_t *buf, size_t size, int e);
_CRTIMP size_t __cdecl _fread_nolock_s(void *buf, size_t size, size_t elem, size_t count, FILE *f);
_CRTIMP wchar_t *__cdecl _getws(wchar_t *buffer);
_CRTIMP wchar_t *__cdecl _getws_s(wchar_t *buffer, size_t size);
_CRTIMP long long __cdecl _wtoll(const wchar_t *s);
#ifndef _OVERFLOW
#define _OVERFLOW 3
#endif

typedef struct {
    const char *what;
    char do_free;
} std_exception_data;
_CRTIMP void __cdecl __std_exception_copy(const std_exception_data *from, std_exception_data *to);
_CRTIMP void __cdecl __std_exception_destroy(std_exception_data *data);

static int failures;

static void check(int ok, const char *what) {
    if (ok)
        printf("%s: ok\n", what);
    else {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// Learn's checks Wine does not pass and the invalid-parameter paths (D49):
/// only with the argument "learn", in the self-checking case
/// m11_crt_slice3c_learn.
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

static void arm(void) {
    handled = 0;
    errno = 0;
}

// --------------------------------------------------------------- strerror

static void test_strerror(void) {
    errno = ENOENT;
    char *s = _strerror("pre");
    check(s && strcmp(s, "pre: No such file or directory\n") == 0, "_strerror with a prefix");
    errno = EACCES;
    s = _strerror(NULL);
    check(s && strcmp(s, "Permission denied\n") == 0, "_strerror NULL");
    char buf[128];
    errno = ENOENT;
    // Without a newline (native run C14 of the typing work).
    LEARN_CHECK(_strerror_s(buf, sizeof buf, "x") == 0 && strcmp(buf, "x: No such file or directory") == 0,
                "_strerror_s");
    wchar_t *w = _wcserror(ENOENT);
    check(w && wcscmp(w, L"No such file or directory") == 0, "_wcserror");
    errno = EACCES;
    w = __wcserror(L"w");
    check(w && wcscmp(w, L"w: Permission denied\n") == 0, "__wcserror with a prefix");
    wchar_t wbuf[128];
    check(_wcserror_s(wbuf, 128, EBADF) == 0 && wcscmp(wbuf, L"Bad file descriptor") == 0, "_wcserror_s");
    arm();
    LEARN_CHECK(_strerror_s(NULL, 10, NULL) == EINVAL && handled == 1 && errno == EINVAL,
                "_strerror_s NULL buffer: EINVAL, handler");
    arm();
    LEARN_CHECK(_wcserror_s(wbuf, 0, 1) == EINVAL && handled == 1, "_wcserror_s size 0: EINVAL, handler");
}

// ---------------------------------------------------------------- strings

static void test_strings(void) {
    check(_stricoll("abc", "ABD") < 0 && _stricoll("ABC", "abc") == 0, "_stricoll");
    check(_strncoll("abcx", "abcy", 3) == 0 && _strncoll("abcx", "abcy", 4) < 0, "_strncoll");
    check(_strnicoll("ABCx", "abcy", 3) == 0 && _strnicoll("b", "A", 1) > 0, "_strnicoll");
    check(_wcsncoll(L"ab", L"ac", 1) == 0 && _wcsncoll(L"ab", L"ac", 2) < 0, "_wcsncoll");
    check(_wcsnicoll(L"AB", L"ab", 2) == 0 && _wcsnicoll(L"a", L"B", 1) < 0, "_wcsnicoll");
    arm();
    LEARN_CHECK(_strncoll(NULL, "a", 1) == _NLSCMPERROR && handled == 1 && errno == EINVAL,
                "_strncoll NULL: _NLSCMPERROR, handler");

    wchar_t w[16] = L"AbC";
    check(_wcslwr(w) == w && wcscmp(w, L"abc") == 0, "_wcslwr");
    check(_wcsset(w, L'x') == w && wcscmp(w, L"xxx") == 0, "_wcsset");
    wcscpy(w, L"abcd");
    check(_wcsnset(w, L'z', 2) == w && wcscmp(w, L"zzcd") == 0, "_wcsnset");
    wcscpy(w, L"abcd");
    check(_wcsnset(w, L'z', 10) == w && wcscmp(w, L"zzzz") == 0, "_wcsnset past the end");
    char b[16] = "abc";
    LEARN_CHECK(_strset_s(b, sizeof b, 'x') == 0 && strcmp(b, "xxx") == 0, "_strset_s");
    strcpy(b, "abcd");
    check(_strnset_s(b, sizeof b, 'q', 2) == 0 && strcmp(b, "qqcd") == 0, "_strnset_s");
    wcscpy(w, L"abc");
    check(_wcsset_s(w, 16, L'y') == 0 && wcscmp(w, L"yyy") == 0, "_wcsset_s");
    wcscpy(w, L"abcd");
    check(_wcsnset_s(w, 16, L'k', 3) == 0 && wcscmp(w, L"kkkd") == 0, "_wcsnset_s");
    strcpy(b, "MiXeD");
    check(_strlwr_s(b, sizeof b) == 0 && strcmp(b, "mixed") == 0, "_strlwr_s");
    check(_strupr_s(b, sizeof b) == 0 && strcmp(b, "MIXED") == 0, "_strupr_s");
    arm();
    LEARN_CHECK(_strset_s(NULL, 4, 'x') == EINVAL && handled == 1, "_strset_s NULL: EINVAL, handler");
    arm();
    LEARN_CHECK(_strlwr_s(NULL, 4) == EINVAL && handled == 1, "_strlwr_s NULL: EINVAL, handler");
    strcpy(b, "abcdef");
    arm();
    LEARN_CHECK(_strupr_s(b, 3) == EINVAL && handled == 1 && b[0] == 0,
                "_strupr_s unterminated within the size: EINVAL, emptied");

    char src[8] = "abcdef", dst[8] = "......";
    _swab(src, dst, 4);
    check(memcmp(dst, "badc..", 6) == 0, "_swab of 4 bytes");
    if (learn) {
        arm();
        _swab(NULL, dst, 2);
        check(handled == 1 && errno == EINVAL, "_swab NULL: EINVAL, handler");
    }

    char m[8] = {0};
    check(memcpy_s(m, sizeof m, "1234", 4) == 0 && memcmp(m, "1234", 4) == 0, "memcpy_s");
    check(memcpy_s(m, sizeof m, NULL, 0) == 0, "memcpy_s of 0 bytes");
    arm();
    check(memcpy_s(m, 2, "1234", 4) == ERANGE && m[0] == 0 && m[1] == 0, "memcpy_s too small: ERANGE, zeroed");
    LEARN_CHECK(handled == 1, "memcpy_s too small: handler");
    wchar_t mv[8] = L"abcdef";
    check(wmemmove_s(mv + 1, 5, mv, 3) == 0 && wcscmp(mv, L"aabcef") == 0, "wmemmove_s overlapping");
    arm();
    check(wmemmove_s(mv, 2, L"xyz", 3) == ERANGE, "wmemmove_s too small: ERANGE");
    LEARN_CHECK(handled == 1, "wmemmove_s too small: handler");
}

// ------------------------------------------------------------------ ctype

static void test_ctype(void) {
    check(iswascii(L'A') && !iswascii(0x80), "iswascii");
    check(iswblank(L' ') && iswblank(L'\t') && !iswblank(L'a'), "iswblank");
    check(is_wctype(L'A', _UPPER) && !is_wctype(L'a', _UPPER), "is_wctype");
    const unsigned short *t = __pwctype_func();
    check(t && (t[L'A'] & _UPPER) && (t[L'0'] & _DIGIT) && (t[L' '] & _SPACE) && !(t[L'a'] & _UPPER),
          "__pwctype_func's table");
}

// ---------------------------------------------------------------- convert

static void test_convert(void) {
    char b[64];
    wchar_t w[80];
    check(_ltoa_s(-12, b, sizeof b, 10) == 0 && strcmp(b, "-12") == 0, "_ltoa_s");
    check(_ultoa_s(255, b, sizeof b, 16) == 0 && strcmp(b, "ff") == 0, "_ultoa_s");
    check(_ltoa_s(123456, b, 4, 10) == ERANGE && b[0] == 0, "_ltoa_s too small: ERANGE");
    check(_ltow(-7, w, 10) == w && wcscmp(w, L"-7") == 0, "_ltow");
    check(_ultow(255, w, 2) == w && wcscmp(w, L"11111111") == 0, "_ultow");
    check(_i64tow(-1234567890123LL, w, 10) == w && wcscmp(w, L"-1234567890123") == 0, "_i64tow");
    check(_ui64tow(0xFFFFFFFFFFFFFFFFULL, w, 16) == w && wcscmp(w, L"ffffffffffffffff") == 0, "_ui64tow");
    check(_i64tow_s(-5, w, 80, 10) == 0 && wcscmp(w, L"-5") == 0, "_i64tow_s");
    check(_wtoll(L"  -42x") == -42, "_wtoll");
    wchar_t *end;
    const wchar_t *f = L"1.5e1x";
    check(wcstof(f, &end) == 15.0f && end == f + 5, "wcstof");

    _CRT_DOUBLE d;
    _CRT_FLOAT fl;
    check(_atodbl(&d, "3.25") == 0 && d.x == 3.25, "_atodbl");
    check(_atoflt(&fl, "3.141592654") == 0 && fl.f > 3.1415f && fl.f < 3.1416f, "_atoflt");
    check(_atoflt(&fl, "abc") == 0 && fl.f == 0.0f, "_atoflt of no number: 0");
    check(_atoflt(&fl, "1.0E+5000") == _OVERFLOW && fl.f > 1e38f, "_atoflt overflow: _OVERFLOW, infinity");
    _LDOUBLE ldv;
    unsigned char *ld = (unsigned char *)&ldv;
    check(_atoldbl(&ldv, "1") == 0 && ld[7] == 0x80 && ld[0] == 0 && ld[8] == 0xff && ld[9] == 0x3f,
          "_atoldbl of 1: the 80-bit value");

    int dec = -99, sign = -99;
    char *e = _ecvt(3.1415926535, 10, &dec, &sign);
    check(e && strcmp(e, "3141592654") == 0 && dec == 1 && sign == 0, "_ecvt (Learn's example)");
    e = _ecvt(-1234.5678, 2, &dec, &sign);
    check(e && strcmp(e, "12") == 0 && dec == 4 && sign != 0, "_ecvt negative, rounded");
    e = _ecvt(9.96, 2, &dec, &sign);
    check(e && strcmp(e, "10") == 0 && dec == 2, "_ecvt carrying");
    e = _ecvt(0.00125, 3, &dec, &sign);
    check(e && strcmp(e, "125") == 0 && dec == -2, "_ecvt below 1");
    e = _fcvt(3.1415926535, 7, &dec, &sign);
    check(e && strcmp(e, "31415927") == 0 && dec == 1 && sign == 0, "_fcvt (Learn's example)");
    e = _fcvt(12.345678, 2, &dec, &sign);
    check(e && strcmp(e, "1235") == 0 && dec == 2, "_fcvt 12.345678 2");
    char cb[_CVTBUFSIZE];
    check(_ecvt_s(cb, sizeof cb, 1.2, 5, &dec, &sign) == 0 && strcmp(cb, "12000") == 0 && dec == 1,
          "_ecvt_s (Learn's example)");
    check(_fcvt_s(cb, sizeof cb, 1234.5678, 1, &dec, &sign) == 0 && strcmp(cb, "12346") == 0 && dec == 4,
          "_fcvt_s");
    double v = -1234567890.123;
    const char *want[] = {"-1234567890.12", "-12345678901.2", "-123456789012", "-1.23456789012e+012"};
    int ok = 1;
    for (int i = 0; i < 4; i++, v *= 10)
        ok &= _gcvt(v, 12, cb) == cb && strcmp(cb, want[i]) == 0;
    LEARN_CHECK(ok, "_gcvt (Learn's example, large)");
    v = -12.34567890123;
    const char *small[] = {"-12.3456789012", "-1.23456789012", "-0.123456789012", "-1.23456789012e-002"};
    ok = 1;
    for (int i = 0; i < 4; i++, v /= 10)
        ok &= _gcvt(v, 12, cb) == cb && strcmp(cb, small[i]) == 0;
    LEARN_CHECK(ok, "_gcvt (Learn's example, small)");
    check(_gcvt_s(cb, sizeof cb, 1.2, 5) == 0 && strcmp(cb, "1.2") == 0, "_gcvt_s (Learn's example)");
    arm();
    LEARN_CHECK(_ecvt_s(NULL, 10, 1.0, 3, &dec, &sign) == EINVAL && handled == 1, "_ecvt_s NULL: EINVAL, handler");
    arm();
    LEARN_CHECK(_fcvt_s(cb, sizeof cb, 1.0, 3, NULL, &sign) == EINVAL && handled == 1,
                "_fcvt_s NULL dec: EINVAL, handler");
    strcpy(cb, "keep");
    arm();
    LEARN_CHECK(_gcvt_s(cb, 5, 1.0, 5) == ERANGE && handled == 1 && cb[0] == 0,
                "_gcvt_s digits not below the size: ERANGE, empty (C12)");
    arm();
    LEARN_CHECK(_gcvt(1.0, 3, NULL) == NULL && handled == 1 && errno == EINVAL, "_gcvt NULL: EINVAL, handler");
    arm();
    LEARN_CHECK(_ecvt(1.0, 3, NULL, &sign) == NULL && handled == 1 && errno == EINVAL,
                "_ecvt NULL dec: EINVAL, handler");
}

// -------------------------------------------------------------- multibyte

static void test_multibyte(void) {
    check(btowc('A') == L'A' && btowc(EOF) == WEOF, "btowc");
    check(wctob(L'A') == 'A' && wctob(0x100) == EOF, "wctob");
    check(mblen("ab", 2) == 1 && mblen("", 1) == 0 && mblen(NULL, 0) == 0, "mblen");

    mbstate_t st;
    memset(&st, 0, sizeof st);
    if (learn) {
        char16_t c16 = 0;
        const char *smile = "\xF0\x9F\x98\x80";
        size_t r = mbrtoc16(&c16, smile, 4, &st);
        check(r == 4 && c16 == 0xD83D, "mbrtoc16 U+1F600: the high surrogate");
        r = mbrtoc16(&c16, smile + 4, 1, &st);
        check(r == (size_t)-3 && c16 == 0xDE00, "mbrtoc16 then: -3, the low surrogate");
        r = mbrtoc16(&c16, "\xC3", 1, &st);
        check(r == (size_t)-2, "mbrtoc16 incomplete: -2");
        r = mbrtoc16(&c16, "\xA4", 1, &st);
        check(r == 1 && c16 == 0xE4, "mbrtoc16 completed");
        errno = 0;
        r = mbrtoc16(&c16, "\xFF", 1, &st);
        check(r == (size_t)-1 && errno == EILSEQ, "mbrtoc16 invalid: -1, EILSEQ");
        memset(&st, 0, sizeof st);
        char32_t c32 = 0;
        r = mbrtoc32(&c32, "\xC3\xA4", 2, &st);
        check(r == 2 && c32 == 0xE4, "mbrtoc32");
        r = mbrtoc32(&c32, smile, 4, &st);
        check(r == 4 && c32 == 0x1F600, "mbrtoc32 U+1F600");
        r = mbrtoc32(&c32, "", 1, &st);
        check(r == 0 && c32 == 0, "mbrtoc32 of the terminator: 0");
        // D897: a NULL state is the function's own internal one, kept
        // between calls (Learn; r3 mbrtoc-c16-2byte-plain-plain).
        r = mbrtoc16(&c16, "\xC3", 1, NULL);
        check(r == (size_t)-2 && mbrtoc16(&c16, "\xA4", 1, NULL) == 1 && c16 == 0xE4, "mbrtoc16 internal state");
        r = mbrtoc32(&c32, "\xC3", 1, NULL);
        check(r == (size_t)-2 && mbrtoc32(&c32, "\xA4", 1, NULL) == 1 && c32 == 0xE4, "mbrtoc32 internal state");
    }

    size_t n = 0;
    wchar_t w[16];
    const char *p = "abc";
    check(mbsrtowcs_s(&n, w, 16, &p, _TRUNCATE, NULL) == 0 && n == 4 && wcscmp(w, L"abc") == 0 && p == NULL,
          "mbsrtowcs_s");
    p = "abcdef";
    check(mbsrtowcs_s(&n, w, 16, &p, 2, NULL) == 0 && n == 3 && wcscmp(w, L"ab") == 0 && p != NULL &&
              strcmp(p, "cdef") == 0,
          "mbsrtowcs_s of 2: stops past the second");
    p = "abc";
    check(mbsrtowcs_s(&n, NULL, 0, &p, 0, NULL) == 0 && n == 4, "mbsrtowcs_s measuring");
    char b[16];
    const wchar_t *wp = L"xyz";
    check(wcsrtombs_s(&n, b, sizeof b, &wp, _TRUNCATE, NULL) == 0 && n == 4 && strcmp(b, "xyz") == 0 && wp == NULL,
          "wcsrtombs_s");
    memset(&st, 0, sizeof st);
    check(wcrtomb_s(&n, b, sizeof b, L'Q', &st) == 0 && n == 1 && b[0] == 'Q', "wcrtomb_s (Learn's example)");
    int i = -5;
    check(wctomb_s(&i, b, sizeof b, L'a') == 0 && i == 1 && b[0] == 'a', "wctomb_s (Learn's example)");
    // Native run C4 (52148117732, D1461): Learn has them the other way round.
    LEARN_CHECK(wctomb_s(&i, NULL, 0, L'a') == 0 && i == 1, "wctomb_s NULL, 0: 0, the length");
    i = 7;
    arm();
    LEARN_CHECK(wctomb_s(&i, NULL, 4, L'a') == 0 && handled == 0 && i == 0, "wctomb_s NULL with a size: 0, no handler");
    i = 7;
    arm();
    LEARN_CHECK(wctomb_s(&i, b, sizeof b, 0x100) == EILSEQ && i == -1, "wctomb_s unconvertible: EILSEQ, -1");
    arm();
    LEARN_CHECK(wcrtomb_s(&n, b, sizeof b, 0x100, NULL) == EILSEQ && n == (size_t)-1,
                "wcrtomb_s unconvertible: EILSEQ, -1");
    arm();
    p = "abcdef";
    // Not Learn's ERANGE: native run 52256522220 (docs/m11-evidence/typed/C20).
    LEARN_CHECK(mbsrtowcs_s(&n, w, 3, &p, 5, NULL) == 0 && handled == 0 && w[0] == 0 && n == 4,
                "mbsrtowcs_s too small: an empty text");

    wchar_t *l = _wsetlocale(LC_ALL, NULL);
    check(l && wcscmp(l, L"C") == 0, "_wsetlocale query: C");
    l = _wsetlocale(LC_NUMERIC, L"C");
    check(l && wcscmp(l, L"C") == 0, "_wsetlocale LC_NUMERIC C");
    check(_wsetlocale(LC_ALL, L"m11s3c-none") == NULL, "_wsetlocale of an unknown name: NULL");
    check(___lc_collate_cp_func() == ___lc_codepage_func(), "___lc_collate_cp_func in C");
}

// ----------------------------------------------------------------- search

static int __cdecl cmp_int(const void *a, const void *b) {
    return *(const int *)a - *(const int *)b;
}

static int __cdecl cmp_int_ctx(void *ctx, const void *a, const void *b) {
    ++*(int *)ctx;
    return *(const int *)a - *(const int *)b;
}

static void test_search(void) {
    int a[8] = {4, 1, 3, 2};
    unsigned num = 4;
    int key = 3;
    check(_lfind(&key, a, &num, sizeof(int), cmp_int) == &a[2], "_lfind found");
    key = 9;
    check(_lfind(&key, a, &num, sizeof(int), cmp_int) == NULL && num == 4, "_lfind not found: NULL");
    int *got = _lsearch(&key, a, &num, sizeof(int), cmp_int);
    check(got == &a[4] && a[4] == 9 && num == 5, "_lsearch appends");
    int calls = 0;
    key = 2;
    check(_lfind_s(&key, a, &num, sizeof(int), cmp_int_ctx, &calls) == &a[3] && calls == 4, "_lfind_s");
    if (learn) {
        key = 7;
        calls = 0;
        got = _lsearch_s(&key, a, &num, sizeof(int), cmp_int_ctx, &calls);
        check(got == &a[5] && a[5] == 7 && num == 6 && calls == 5, "_lsearch_s appends");
    }
    int sorted[5] = {1, 3, 5, 7, 9};
    key = 7;
    calls = 0;
    check(bsearch_s(&key, sorted, 5, sizeof(int), cmp_int_ctx, &calls) == &sorted[3] && calls > 0, "bsearch_s");
    key = 4;
    check(bsearch_s(&key, sorted, 5, sizeof(int), cmp_int_ctx, &calls) == NULL, "bsearch_s not found");
    arm();
    LEARN_CHECK(_lfind(NULL, a, &num, sizeof(int), cmp_int) == NULL && handled == 1 && errno == EINVAL,
                "_lfind NULL key: EINVAL, handler");
    arm();
    LEARN_CHECK(_lsearch_s(&key, a, &num, 0, cmp_int_ctx, NULL) == NULL && handled == 1,
                "_lsearch_s zero size: EINVAL, handler");
    arm();
    LEARN_CHECK(bsearch_s(NULL, sorted, 0, sizeof(int), cmp_int_ctx, NULL) == NULL && handled == 1,
                "bsearch_s NULL key: EINVAL, handler");
}

// ---------------------------------------------------------------- startup

static int ends_with(const char *s, const char *tail) {
    size_t n = strlen(s), k = strlen(tail);
    return n >= k && _stricmp(s + n - k, tail) == 0;
}

static void test_startup(void) {
    char *p = NULL;
    check(_get_pgmptr(&p) == 0 && p && ends_with(p, SELF), "_get_pgmptr: the executable");
    check(*__p__pgmptr() == p, "__p__pgmptr: _pgmptr");
    char full[MAX_PATH];
    GetModuleFileNameA(NULL, full, MAX_PATH);
    check(p && strcmp(p, full) == 0, "_pgmptr matches GetModuleFileNameA");
    wchar_t **wc = __p__wcmdln();
    check(wc && *wc && wcscmp(*wc, GetCommandLineW()) == 0, "__p__wcmdln: the command line");
    arm();
    LEARN_CHECK(_get_pgmptr(NULL) == EINVAL && handled == 1, "_get_pgmptr NULL: EINVAL, handler");
    wchar_t *wp = NULL;
    _get_wpgmptr(&wp);
    LEARN_CHECK(wp && *__p__wpgmptr() == wp, "_get_wpgmptr and __p__wpgmptr");

    LARGE_INTEGER q0, q1, qf;
    QueryPerformanceFrequency(&qf);
    QueryPerformanceCounter(&q0);
    _sleep(20);
    QueryPerformanceCounter(&q1);
    LEARN_CHECK((q1.QuadPart - q0.QuadPart) * 1000 / qf.QuadPart >= 10, "_sleep waits");
    UINT old = SetErrorMode(0);
    _seterrormode(SEM_FAILCRITICALERRORS);
    check((GetErrorMode() & SEM_FAILCRITICALERRORS) != 0, "_seterrormode sets the error mode");
    SetErrorMode(old);

    std_exception_data from = {"owned text", 1}, to = {(const char *)1, 9};
    __std_exception_copy(&from, &to);
    check(to.what && to.what != from.what && strcmp(to.what, "owned text") == 0 && to.do_free == 1,
          "__std_exception_copy owned: a copy");
    __std_exception_destroy(&to);
    check(to.what == NULL && to.do_free == 0, "__std_exception_destroy");
    std_exception_data borrowed = {"shared", 0};
    __std_exception_copy(&borrowed, &to);
    check(to.what == borrowed.what && to.do_free == 0, "__std_exception_copy borrowed: shared");

    // D897: __std_type_info_name, ucrtbase's and vcruntime140's: the
    // undecorated name stored in the data's first field, a node pushed on
    // the list (r3 typeinfo-*: filled=yes field=same depth-change=1), the
    // field returned without a push once set, the list freed by
    // __std_type_info_destroy_list.
    typedef const char *(__cdecl * TypeName)(void *, SLIST_HEADER *);
    typedef void(__cdecl * DestroyList)(SLIST_HEADER *);
    HMODULE vc = LoadLibraryA("vcruntime140.dll");
    TypeName names[2] = {(TypeName)crt("__std_type_info_name"),
                         vc ? (TypeName)(void *)GetProcAddress(vc, "__std_type_info_name") : NULL};
    DestroyList destroy = (DestroyList)crt("__std_type_info_destroy_list");
    static const char *const forms[][2] = {
        {".H", "int"},
        {".?AVfoo@@", "class foo"},
        {".?AUbar@ns@@", "struct ns::bar"},
        {".?AW4color@@", "enum color"},
    };
    for (int k = 0; k < 2; k++) {
        SLIST_HEADER root;
        memset(&root, 0, sizeof root);
        int good = names[k] != NULL && destroy != NULL;
        for (size_t f = 0; good && f < sizeof forms / sizeof *forms; f++) {
            struct {
                const char *name;
                char decorated[24];
            } data = {NULL, ""};
            strcpy(data.decorated, forms[f][0]);
            const char *t = names[k](&data, &root);
            good = t && strcmp(t, forms[f][1]) == 0 && data.name == t && names[k](&data, &root) == t;
            if (!good)
                printf("# %s: %s\n", forms[f][0], t ? t : "(null)");
        }
        check(good && QueryDepthSList(&root) == 4, k ? "__std_type_info_name (vcruntime140)" : "__std_type_info_name");
        if (destroy)
            destroy(&root);
        check(QueryDepthSList(&root) == 0, k ? "__std_type_info_destroy_list (vcruntime140's names)"
                                             : "__std_type_info_destroy_list");
    }
    struct {
        const char *name;
        char decorated[24];
    } preset = {"preset", ".H"};
    SLIST_HEADER root;
    memset(&root, 0, sizeof root);
    check(names[0] && names[0](&preset, &root) == preset.name && QueryDepthSList(&root) == 0,
          "__std_type_info_name of a set field: the field");
    preset.name = NULL;
    strcpy(preset.decorated, ".PEAD");
    const char *ptr = names[0] ? names[0](&preset, &root) : NULL;
    LEARN_CHECK(ptr && strcmp(ptr, "char * __ptr64") == 0, "__std_type_info_name: char * __ptr64 (r3 typeinfo-plain-char-ptr)");
    if (destroy)
        destroy(&root);
}

// ---------------------------------------------------------------- streams

static void test_streams(void) {
    char path[MAX_PATH];
    GetTempPathA(MAX_PATH, path);
    strcat(path, "m11s3c.bin");
    FILE *f = fopen(path, "w+b");
    check(f != NULL, "fopen w+b");
    if (!f)
        return;
    _lock_file(f);
    check(_fwrite_nolock("abcdef", 1, 6, f) == 6, "_fwrite_nolock");
    check(_putc_nolock('g', f) == 'g', "_putc_nolock");
    check(_fputwc_nolock(L'h', f) == L'h', "_fputwc_nolock (binary: two bytes)");
    check(_putwc_nolock(L'i', f) == L'i', "_putwc_nolock");
    check(_fflush_nolock(f) == 0, "_fflush_nolock");
    check(_ftell_nolock(f) == 11 && _ftelli64_nolock(f) == 11, "_ftell_nolock, _ftelli64_nolock");
    check(_fseek_nolock(f, 1, SEEK_SET) == 0 && _getc_nolock(f) == 'b', "_fseek_nolock, _getc_nolock");
    check(_ungetc_nolock('Z', f) == 'Z' && _getc_nolock(f) == 'Z', "_ungetc_nolock");
    char buf[8] = {0};
    check(_fread_nolock(buf, 1, 2, f) == 2 && memcmp(buf, "cd", 2) == 0, "_fread_nolock");
    check(_fseeki64_nolock(f, 7, SEEK_SET) == 0 && _fgetwc_nolock(f) == L'h', "_fseeki64_nolock, _fgetwc_nolock");
    check(_getwc_nolock(f) == L'i', "_getwc_nolock");
    check(_ungetwc_nolock(L'q', f) == L'q' && _fgetwc_nolock(f) == L'q', "_ungetwc_nolock");
    _unlock_file(f);
    rewind(f);
    memset(buf, 0, sizeof buf);
    check(fread_s(buf, sizeof buf, 2, 2, f) == 2 && memcmp(buf, "abcd", 4) == 0, "fread_s");
    check(_fread_nolock_s(buf, sizeof buf, 1, 2, f) == 2 && memcmp(buf, "ef", 2) == 0, "_fread_nolock_s");
    check(fread_s(buf, sizeof buf, 0, 5, f) == 0, "fread_s of size 0: 0");
    arm();
    LEARN_CHECK(fread_s(NULL, 4, 1, 2, f) == 0 && handled == 1 && errno == EINVAL, "fread_s NULL: EINVAL, handler");
    fseek(f, 0, SEEK_END);
    check(_putw(0x01020304, f) == 0x01020304, "_putw");
    check(_putw(-1, f) == -1 && !ferror(f), "_putw of -1");
    fseek(f, 11, SEEK_SET);
    check(_getw(f) == 0x01020304, "_getw");
    check(_getw(f) == -1 && !feof(f), "_getw of a stored -1");
    check(_getw(f) == EOF && feof(f), "_getw at the end: EOF");
    check(_fclose_nolock(f) == 0, "_fclose_nolock");
    remove(path);

    check(_fputchar('<') == '<', "_fputchar");
    check(_fputwchar(L'>') == L'>', "_fputwchar");
    check(putwchar(L'\n') == L'\n', "putwchar");
    check(_putws(L"_putws line") >= 0, "_putws");
    arm();
    LEARN_CHECK(_putws(NULL) == WEOF && handled == 1, "_putws NULL: WEOF, handler");
}

// The case's stdin.txt, line by line.
static void test_stdin(void) {
    char line[64];
    wchar_t wline[64];
    check(gets(line) == line && strcmp(line, "first line") == 0, "gets");
    check(gets_s(line, sizeof line) == line && strcmp(line, "second") == 0, "gets_s");
    check(_getws(wline) == wline && wcscmp(wline, L"wide line") == 0, "_getws");
    if (learn)
        check(_getws_s(wline, 64) == wline && wcscmp(wline, L"w2") == 0, "_getws_s");
    else
        check(_getws(wline) == wline && wcscmp(wline, L"w2") == 0, "_getws again");
    check(_fgetchar() == 'A', "_fgetchar");
    check(getwchar() == L'B', "getwchar");
    check(_fgetwchar() == L'C', "_fgetwchar");
    check(gets(line) == line && strcmp(line, "DEF") == 0, "gets the rest of the line");
    if (learn) {
        arm();
        check(gets_s(line, 4) == NULL && handled == 1 && errno == ERANGE && line[0] == 0,
              "gets_s too small: NULL, ERANGE, handler");
    } else {
        check(gets(line) == line && strcmp(line, "toolongline") == 0, "gets a long line");
    }
    check(gets(line) == line && strcmp(line, "") == 0, "gets an empty line");
    check(gets(line) == line && strcmp(line, "last") == 0, "gets the last line without a newline");
    check(gets(line) == NULL && feof(stdin), "gets at the end: NULL");
    LEARN_CHECK(gets_s(line, sizeof line) == NULL && line[0] == 0, "gets_s at the end: NULL, empty");
    LEARN_CHECK(_getws_s(wline, 64) == NULL, "_getws_s at the end: NULL");
}

int main(int argc, char **argv) {
    learn = argc > 1 && strcmp(argv[1], "learn") == 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    test_strerror();
    test_strings();
    test_ctype();
    test_convert();
    test_multibyte();
    test_search();
    test_startup();
    test_streams();
    test_stdin();
    printf("failures: %d\n", failures);
    return failures;
}
