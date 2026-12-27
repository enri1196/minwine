// level: crt
//
// M11 (D1329): msvcrt's locale tables, class tables, conversions and messages
// (tests/conformance/m11_b_p19_locale). The scenarios are written from
// Microsoft Learn's pages ("_setmbcp", "_getmbcp", "setlocale, _wsetlocale",
// "_pctype, _pwctype, _wctype", "_ecvt", "_fcvt", "_gcvt" and their _s forms,
// "wctomb_s", "wcrtomb_s", "_wcserror", "iscsym", "_freea",
// "__crtLCMapStringW", "_sys_errlist") and the declarations of <ctype.h>,
// <locale.h> and <malloc.h>, not from another implementation's tests.
//
//   table.*  _ctype, _pctype, _wctype and _pwctype say what the functions say,
//            and _pctype follows setlocale
//   names.*  __lc_handle and its kin before and after setlocale; _wsetlocale
//   page.*   _setmbcp: its constants, a double-byte page and what the _mbs
//            functions then do, a page there is not
//   digits.* _ecvt, _fcvt and _gcvt: Learn's examples, rounding, errors
//   old.*    those three where msvcrt differs from ucrtbase: a count of 0 or
//            less, an infinity, a NaN; native run 51923981536, [ecvt]
//   wctomb.* wctomb_s, _wctomb_l, _wctomb_s_l, wcrtomb_s
//   text.*   __wcserror, __wcserror_s, _sys_errlist
//   class.*  __isascii, __toascii, __iscsym, __iscsymf, _chvalidator
//   count.*  __strncnt, __wcsncnt
//   map.*    __crtLCMapStringW
//   freea.*  _freea on blocks marked as _malloca marks them
#include <stddef.h>
#define FUNCTIONS \
    X(int *, _errno, (void)) X(char *, setlocale, (int, const char *)) X(wchar_t *, _wsetlocale, (int, const wchar_t *)) \
    X(const unsigned short *, __pctype_func, (void)) X(const unsigned short *, __pwctype_func, (void)) \
    X(int, _isctype, (int, int)) X(int, iswctype, (wint_t, wctype_t)) \
    X(unsigned long *, ___lc_handle_func, (void)) X(unsigned, ___lc_collate_cp_func, (void)) \
    X(unsigned, ___lc_codepage_func, (void)) \
    X(int, _setmbcp, (int)) X(int, _getmbcp, (void)) X(int, _ismbblead, (unsigned)) \
    X(size_t, _mbslen, (const unsigned char *)) \
    X(char *, _ecvt, (double, int, int *, int *)) X(char *, _fcvt, (double, int, int *, int *)) \
    X(int, _ecvt_s, (char *, size_t, double, int, int *, int *)) \
    X(int, _fcvt_s, (char *, size_t, double, int, int *, int *)) \
    X(char *, _gcvt, (double, int, char *)) X(int, _gcvt_s, (char *, size_t, double, int)) \
    X(int, wctomb_s, (int *, char *, size_t, wchar_t)) X(int, _wctomb_l, (char *, wchar_t, void *)) \
    X(int, _wctomb_s_l, (int *, char *, size_t, wchar_t, void *)) \
    X(int, wcrtomb_s, (size_t *, char *, size_t, wchar_t, void *)) \
    X(wchar_t *, __wcserror, (const wchar_t *)) X(int, __wcserror_s, (wchar_t *, size_t, const wchar_t *)) \
    X(char *, strerror, (int)) \
    X(int, __isascii, (int)) X(int, __toascii, (int)) X(int, __iscsym, (int)) X(int, __iscsymf, (int)) \
    X(int, _chvalidator, (int, int)) X(int, _chvalidator_l, (void *, int, int)) \
    X(size_t, __strncnt, (const char *, size_t)) X(size_t, __wcsncnt, (const wchar_t *, size_t)) \
    X(int, __crtLCMapStringW, (const wchar_t *, DWORD, const wchar_t *, int, wchar_t *, int)) \
    X(void, _freea, (void *)) X(intptr_t, _get_heap_handle, (void)) X(void *, malloc, (size_t)) X(size_t, _msize, (void *))
#include <windows.h>
#include <errno.h>
#include <locale.h>
#include <wctype.h>
#include <math.h>
#include "m11_b_p19.h"

static void *data(const char *name) {
    void *p = (void *)GetProcAddress(GetModuleHandleW(MODULE), name);
    if (!p) printf("missing: %s\n", name), missing++;
    return p;
}

// Whether table[c] is what _isctype answers for each of its bits, EOF too.
static int agrees(const unsigned short *table) {
    for (int c = -1; c < 256; c++)
        for (int bit = 1; bit < 0x200; bit <<= 1)
            if ((table[c] & bit) != (p__isctype(c, bit) & bit)) {
                printf("  differs at %d for %#x\n", c, bit);
                return 0;
            }
    return 1;
}

static void tables(void) {
    const unsigned short *ctype = data("_ctype"), **pctype = data("_pctype");
    const unsigned short *wctype_ = data("_wctype"), **pwctype = data("_pwctype");
    // Not both on Windows (run 52106714478), which does not show which.
    printf("observe table.pctype: %d %d\n", *pctype == ctype + 1, p___pctype_func() == *pctype);
    yes("table.pwctype-is-wctype", *pwctype == wctype_ + 1 && p___pwctype_func() == *pwctype);
    check("table.eof", ctype[0] | wctype_[0], 0);
    // _UPPER and _HEX; <ctype.h> does not say whether the bit 0x100 of _ALPHA comes too.
    check("table.A", (*pctype)['A'] & ~0x100, 0x81);
    check("table.digit", (*pctype)['7'], 0x84);   // _DIGIT, _HEX
    check("table.space", (*pctype)[' '], 0x48);   // _SPACE, _BLANK
    check("table.above-ascii", (*pctype)[0xe9], 0);
    yes("table.c-locale", agrees(*pctype));
    int same = 1;
    for (int c = 0; c < 256; c++)
        for (int bit = 1; bit < 0x200; bit <<= 1) same &= (((*pwctype)[c] & bit) != 0) == (p_iswctype(c, bit) != 0);
    yes("table.wide", same);
}

static void names(void) {
    unsigned long *handle = data("__lc_handle");
    unsigned *codepage = data("__lc_codepage"), *collate = data("__lc_collate_cp");
    const unsigned short **pctype = data("_pctype");
    printf("observe names.function: %d\n", p____lc_handle_func() == handle); // 0 on Windows (run 52106714478)
    check("names.c", handle[1] | handle[2] | handle[3] | handle[4] | handle[5], 0);
    check("names.c.codepage", *codepage, 0);
    check("names.c.collate", *collate, 0);
    wide("names.query", p__wsetlocale(LC_ALL, 0), L"C");
    wide("names.set", p__wsetlocale(LC_CTYPE, L"English_United States.1252"), L"English_United States.1252");
    check("names.set.handle", handle[LC_CTYPE], 0x409);
    check("names.set.others", handle[LC_COLLATE] | handle[LC_MONETARY] | handle[LC_NUMERIC] | handle[LC_TIME], 0);
    check("names.set.codepage", *codepage, 1252);
    check("names.set.codepage-function", p____lc_codepage_func(), 1252);
    check("names.set.collate", p____lc_collate_cp_func(), 0);
    text("names.set.narrow", p_setlocale(LC_CTYPE, 0), "English_United States.1252");
    check("table.above-ascii-now", (*pctype)[0xe9] & 0x102, 0x102); // a lower-case letter
    yes("table.english", agrees(*pctype));
    yes("table.c-table-stays", ((const unsigned short *)data("_ctype"))[1 + 0xe9] == 0);
    wide("names.collate", p__wsetlocale(LC_COLLATE, L""), L"English_United States.1252");
    check("names.collate.cp", *collate, 1252);
    check("names.collate.function", p____lc_collate_cp_func(), 1252);
    yes("names.none", p__wsetlocale(LC_ALL, L"Nowhere") == 0);
    check("names.none.kept", handle[LC_CTYPE], 0x409);
    yes("names.not-ascii", p__wsetlocale(LC_ALL, L"\x0416") == 0);
    wide("names.back", p__wsetlocale(LC_ALL, L"C"), L"C");
    check("names.back.handle", handle[LC_CTYPE] | handle[LC_COLLATE], 0);
}

// A checksum of _mbcasemap.
static unsigned casemap(void) {
    const unsigned char *map = data("_mbcasemap");
    unsigned sum = 0;
    for (int c = 0; c < 256; c++)
        sum = sum * 31 + map[c];
    return sum;
}

static void page(void) {
    const unsigned char *mbctype = data("_mbctype");
    // Learn: 0 for a single-byte page; the first page is the ANSI one.
    check("page.first", p__getmbcp(), 0);
    check("page.932", p__setmbcp(932), 0);
    check("page.932.get", p__getmbcp(), 932);
    yes("page.932.lead", p__ismbblead(0x81) != 0 && p__ismbblead(0x41) == 0);
    check("page.932.length", p__mbslen((const unsigned char *)"a\x82\xa0z"), 3);
    yes("page.932.table", (mbctype[0x81 + 1] & 4) != 0); // _M1, a lead byte
    ERR("page.none", p__setmbcp(4711), -1, EINVAL);
    ERR("page.utf-8", p__setmbcp(65001), -1, EINVAL); // native run 51923981536
    check("page.none.kept", p__getmbcp(), 932);
    check("page.sbcs", p__setmbcp(0), 0);
    check("page.sbcs.get", p__getmbcp(), 0);
    check("page.sbcs.lead", p__ismbblead(0x81), 0);
    check("page.sbcs.length", p__mbslen((const unsigned char *)"a\x82\xa0z"), 4);
    // The case maps of native run 51923981536.
    check("page.oem", p__setmbcp(-2), 0);
    check("page.oem.cases", casemap(), 0xdb4d7380);
    check("page.latin-1", p__setmbcp(28591), 0);
    check("page.latin-1.get", p__getmbcp(), 0);
    check("page.latin-1.cases", casemap(), 0x25063823);
    check("page.locale", p__setmbcp(-4), 0);
    check("page.ansi", p__setmbcp(-3), 0);
    check("page.ansi.cases", casemap(), 0x91991ef3);
    check("page.ansi.get", p__getmbcp(), 0);
}

static void digits(void) {
    int dec, sign;
    char b[400];
    text("digits.ecvt", p__ecvt(3.1415926535, 10, &dec, &sign), "3141592654"); // Learn's example
    check("digits.ecvt.dec", dec * 10 + sign, 10);
    text("digits.ecvt-small", p__ecvt(-0.00125, 5, &dec, &sign), "12500");
    check("digits.ecvt-small.dec", dec, -2);
    yes("digits.ecvt-small.sign", sign != 0);
    text("digits.fcvt", p__fcvt(3.1415926535, 7, &dec, &sign), "31415927"); // Learn's example
    check("digits.fcvt.dec", dec * 10 + sign, 10);
    text("digits.fcvt-pads", p__fcvt(250.5, 3, &dec, &sign), "250500");
    check("digits.fcvt-pads.dec", dec, 3);
    yes("digits.one-buffer", p__ecvt(1.0, 3, &dec, &sign) == p__fcvt(2.0, 3, &dec, &sign));
    ERR("digits.ecvt-no-dec", p__ecvt(1.0, 3, 0, &sign) == 0, 1, EINVAL);
    ERR("digits.fcvt-no-sign", p__fcvt(1.0, 3, &dec, 0) == 0, 1, EINVAL);
    check("digits.ecvt_s", p__ecvt_s(b, sizeof b, 1.2, 5, &dec, &sign), 0);
    text("digits.ecvt_s.text", b, "12000");
    check("digits.fcvt_s", p__fcvt_s(b, sizeof b, 1.2, 5, &dec, &sign), 0);
    text("digits.fcvt_s.text", b, "120000");
    ERR("digits.ecvt_s-null", p__ecvt_s(0, 5, 1.2, 5, &dec, &sign), EINVAL, EINVAL);
    ERR("digits.fcvt_s-size", p__fcvt_s(b, 0, 1.2, 5, &dec, &sign), EINVAL, EINVAL);
    double value = -1234567890.123; // Learn's example
    static const struct { int fraction; double value; int count; const char *digits; int dec; } old[] = {
        {0, 61.5, 0, "", 3},         {0, 61.5, -4, "", 2},        {0, 0.02, 0, "", -1},     {0, 0, 0, "", 0},
        {1, 0.2, 0, "", 0},          {1, 0.8, 0, "1", 1},         {1, 61.5, 0, "62", 2},    {1, 61.5, -1, "6", 2},
        {1, 61.5, -2, "1", 3},       {1, 61.5, -30, "", 2},       {1, 0.0004, 2, "", -3},   {0, INFINITY, 6, "1#INF0", 1},
        {0, -INFINITY, 3, "1#J", 1}, {1, INFINITY, 4, "1#INF", 1}, {1, NAN, 5, "1#QNAN", 1}, {0, INFINITY, 0, "", 1},
    };
    for (int i = 0; i < (int)(sizeof old / sizeof *old); i++) {
        char name[40];
        dec = sign = 99;
        sprintf(name, "old.%s-%d", old[i].fraction ? "fcvt" : "ecvt", i);
        text(name, (old[i].fraction ? p__fcvt : p__ecvt)(old[i].value, old[i].count, &dec, &sign), old[i].digits);
        strcat(name, ".dec");
        check(name, dec, old[i].dec);
        strcpy(strchr(name, '.') + 1, "sign");
        yes(name, !!sign == !!signbit(old[i].value));
    }
    text("old.gcvt-infinity", p__gcvt(INFINITY, 9, b), "1.#INF");
    text("old.gcvt-minus-infinity", p__gcvt(-INFINITY, 3, b), "-1.#J");
    text("old.gcvt-nan", p__gcvt(NAN, 9, b), "1.#QNAN");
    text("old.gcvt-nan-0", p__gcvt(NAN, 0, b), "e+000");
    ERR("old.gcvt-negative", p__gcvt(1.5, -1, b) == 0, 1, ERANGE);
    text("digits.gcvt", p__gcvt(value, 12, b), "-1234567890.12");
    text("digits.gcvt-point-gone", p__gcvt(value * 100, 12, b), "-123456789012");
    text("digits.gcvt-exponent", p__gcvt(value * 1000, 12, b), "-1.23456789012e+012");
    text("digits.gcvt-small", p__gcvt(-0.01234567890123, 12, b), "-1.23456789012e-002");
    ERR("digits.gcvt-null", p__gcvt(1.0, 3, 0) == 0, 1, EINVAL);
    check("digits.gcvt_s", p__gcvt_s(b, sizeof b, 0.5, 4), 0);
    text("digits.gcvt_s.text", b, "0.5");
    ERR("digits.gcvt_s-null", p__gcvt_s(0, 5, 0.5, 4), EINVAL, EINVAL);
    ERR("digits.gcvt_s-digits", p__gcvt_s(b, 4, 0.5, 4), ERANGE, ERANGE); // run 52106714478
}

static void conversions(void) {
    char b[8] = "#######";
    int n = 9;
    size_t k = 9;
    check("wctomb.s", p_wctomb_s(&n, b, sizeof b, L'q'), 0);
    check("wctomb.s.n", n, 1);
    check("wctomb.s.byte", b[0], 'q');
    check("wctomb.s-query", p_wctomb_s(&n, 0, 0, L'q'), 0);
    // The other way round than Learn: a size asks for the state, its absence for
    // the length (run 52106714478); the 0 in n is inferred.
    check("wctomb.s-query.n", n, 1);
    ERR("wctomb.s-null", p_wctomb_s(&n, 0, 4, L'q'), 0, 0);
    printf("observe wctomb.s-null.n: %d\n", n);
    ERR("wctomb.s-none", p_wctomb_s(&n, b, sizeof b, 0x3042), EILSEQ, EILSEQ);
    check("wctomb.l", p__wctomb_l(b, L'w', 0), 1);
    check("wctomb.l.byte", b[0], 'w');
    check("wctomb.s-l", p__wctomb_s_l(&n, b, sizeof b, L'v', 0), 0);
    check("wctomb.s-l.n", n * 256 + b[0], 256 + 'v');
    mbstate_t state = {0};
    check("wctomb.r", p_wcrtomb_s(&k, b, sizeof b, L'u', &state), 0);
    check("wctomb.r.n", (int)k * 256 + b[0], 256 + 'u');
}

static void messages(void) {
    char **list = data("_sys_errlist");
    int *count = data("_sys_nerr");
    wchar_t w[64];
    *p__errno() = ENOENT;
    wide("text.prefix", p___wcserror(L"open"), L"open: No such file or directory\n");
    *p__errno() = ENOENT;
    wide("text.no-prefix", p___wcserror(0), L"No such file or directory\n");
    *p__errno() = EACCES;
    check("text.s", p___wcserror_s(w, 64, L"w"), 0);
    wide("text.s.text", w, L"w: Permission denied"); // no newline (run 52106714478)
    ERR("text.s-null", p___wcserror_s(0, 64, L"w"), EINVAL, EINVAL);
    check("text.count", *count, 43);
    int same = 1;
    for (int i = 0; i < *count; i++) same &= !strcmp(list[i], p_strerror(i));
    yes("text.list", same);
    text("text.list-end", list[*count], p_strerror(*count));
}

static void classes(void) {
    check("class.ascii", p___isascii('a') * 100 + p___isascii(0x80) * 10 + p___isascii(-1), 100);
    check("class.toascii", p___toascii(0x1c1), 0x41);
    int sym = 0, first = 0;
    for (const char *s = "aZ_9-$ "; *s; s++) sym = sym * 2 + !!p___iscsym(*s), first = first * 2 + !!p___iscsymf(*s);
    check("class.iscsym", sym, 0x78);
    check("class.iscsymf", first, 0x70);
    yes("class.chvalidator", p__chvalidator('x', _ALPHA) != 0 && p__chvalidator('x', _DIGIT) == 0);
    check("class.chvalidator-eof", p__chvalidator(-1, 0xffff), 0);
    yes("class.chvalidator-l", p__chvalidator_l(0, '4', _DIGIT) != 0 && p__chvalidator_l(0, '4', _UPPER) == 0);
}

static void counts(void) {
    check("count.whole", p___strncnt("four", 9), 4);
    check("count.cut", p___strncnt("four", 3), 3);
    check("count.wide", p___wcsncnt(L"seven", 9), 5);
    check("count.wide-cut", p___wcsncnt(L"seven", 2), 2);
}

static void map(void) {
    wchar_t w[16];
    FILL(w);
    // Learn's LCID ended the program on Windows (run 52106714478), so the first
    // argument is taken for a locale's name (inferred, D1418); nothing from here on
    // is confirmed. cchSrc counts characters, or is -1 for a string with its end.
    const wchar_t *us = L"en-US";
    check("map.upper", p___crtLCMapStringW(us, LCMAP_UPPERCASE, L"abc def", 7, w, 16), 7);
    wide("map.upper.text", (w[7] = 0, w), L"ABC DEF");
    check("map.lower", p___crtLCMapStringW(us, LCMAP_LOWERCASE, L"ABC", -1, w, 16), 4);
    wide("map.lower.text", w, L"abc");
    check("map.measure", p___crtLCMapStringW(us, LCMAP_LOWERCASE, L"ABC", 3, 0, 0), 3);
    check("map.short", p___crtLCMapStringW(us, LCMAP_LOWERCASE, L"ABC", 3, w, 2), 0);
}

// The blocks <malloc.h>'s _malloca makes: a marker, room for two pointers, then
// what the program uses.
static void freea(void) {
    _Alignas(16) char stack[64] = {0};
    unsigned room = 2 * sizeof(void *);
    *(unsigned *)stack = 0xCCCC;
    p__freea(stack + room);
    check("freea.stack", *(unsigned *)stack, 0xCCCC);
    char *heap = p_malloc(5000);
    *(unsigned *)heap = 0xDDDD;
    p__freea(heap + room);
    yes("freea.heap", !HeapValidate((HANDLE)p__get_heap_handle(), 0, heap));
    p__freea(0);
    yes("freea.null", 1);
}

int main(void) {
    load();
    tables();
    names();
    page();
    digits();
    conversions();
    messages();
    classes();
    counts();
    map();
    freea();
    return done();
}
