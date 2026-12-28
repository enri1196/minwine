// level: crt
// cflags: -Wno-deprecated-declarations
//
// M11 (D896): the mbcs family that slice 3 group 5 of the OS twins added
// with its twins, each plain function against Learn, under three
// `_setmbcp` pages: 0 (single-byte, the start), 932 (Shift JIS strings
// spelled byte by byte) and _MB_CP_ANSI; and a `_locale_t` from
// _create_locale ("C", ".1252"), whose code page wins over the `_setmbcp`
// page:
//
//   bytes       _ismbbalnum, _ismbbalpha, _ismbbblank, _ismbbgraph,
//               _ismbbprint, _ismbbpunct, _ismbbkalnum, _ismbbkana,
//               _ismbbkprint, _ismbbkpunct, _ismbbtrail, _ismbblead_l,
//               _mbbtype, __p__mbctype, __p__mbcasemap, isleadbyte
//   characters  _ismbcalnum, _ismbcalpha, _ismbcdigit, _ismbcgraph,
//               _ismbclower, _ismbcupper, _ismbcprint, _ismbcpunct,
//               _ismbcblank, _ismbcspace_l, _ismbclegal, _ismbchira,
//               _ismbckata, _ismbcsymbol, _ismbcl0, _ismbcl1, _ismbcl2,
//               _ismbslead, _ismbstrail, _mbsbtype, _mbclen, _mbccpy,
//               _mbccpy_s, _mbcjistojms, _mbcjmstojis, _mbctohira,
//               _mbctokata, _mbctolower, _mbctoupper
//   strings     _mbslen, _mbsnlen, _mbstrlen_l, _mbstrnlen, _mbsnbcnt,
//               _mbsnccnt, _mbsninc, _mbsdec, _mbsnextc, _mbsspnp,
//               _mbsnbcmp, _mbsnbicmp, _mbsncmp, _mbsnicmp, _mbsnbcoll,
//               _mbsncoll, _mbslwr, _mbsupr, _mbsset, _mbsnbset,
//               _mbsset_s, _mbscpy_s, _mbscat_s, _mbsncpy, _mbsncat,
//               _mbsnbcat, _mbsncpy_s, _mbsnbcpy_s, _mbstok, _mbstok_s,
//               _mbsdup, the `_l` forms of the D890 functions
//   r3 (D897)   the 932 double-byte classes, _mbsnccnt at a lead byte,
//               _mbbtombc, _mbctombb and their _l forms, page 0's
//               _mbsbtype, code page 1252's _SBLOW bytes
//
// The page is restored to 0 at the end.
//
// "<what>: ok" for each check that holds, "FAIL <what>" otherwise, the
// failure count as the exit code. The golden is the oracle's. With the
// argument "learn" (m11_crt_slice3e_learn, oracle = no) the
// invalid-parameter paths Learn documents run too, with the functions Wine
// 11.23 leaves unimplemented (the _ismbb classes but kana, lead and trail,
// _ismbcblank, __p__mbcasemap, _mbsncoll, _mbsnicoll, _mbsninc_l, _mbsstr_l,
// _mbstrnlen and the _mbsset_s family) and the start page (D49, D896).
#include <errno.h>
#include <limits.h>
#include <locale.h>
#include <mbctype.h>
#include <mbstring.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static int failures;

static void check(int ok, const char *what) {
    if (ok)
        printf("%s: ok\n", what);
    else {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// The invalid-parameter paths: only with the argument "learn", in the
/// self-checking case m11_crt_slice3e_learn.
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

#define U(s) ((const unsigned char *)(s))

static _locale_t c_loc, ansi;

// Shift JIS: U+3042 HIRAGANA A is 0x82A0, U+30A2 KATAKANA A 0x8341, U+3000
// IDEOGRAPHIC SPACE 0x8140, U+FF71 HALFWIDTH KATAKANA A 0xB1.
static const unsigned char sjis[] = {'a', 0x82, 0xa0, 'b', 0x83, 0x41, 'c', 0};

static void single_byte(void) {
    // Native r1 (D890): 0 at start; Wine starts at its ANSI code page.
    LEARN_CHECK(_getmbcp() == 0, "page 0 at start");
    check(!_ismbblead(0x81) && !_ismbbtrail(0x40) && !_ismbbkana(0xb1), "page 0: no lead, trail or kana bytes");
    check(_mbclen(sjis + 1) == 1 && _mbslen(sjis) == 7, "page 0: _mbclen, _mbslen count bytes");
    check(_mbsnbcnt(sjis, 2) == 2 && _mbsnccnt(sjis, 3) == 3, "page 0: _mbsnbcnt, _mbsnccnt");
    check(_mbsninc(sjis, 2) == sjis + 2 && _mbsnextc(sjis + 1) == 0x82, "page 0: _mbsninc, _mbsnextc");
    check(_mbsdec(sjis, sjis + 3) == sjis + 2, "page 0: _mbsdec");
    check(_ismbcalpha('A') && _ismbcdigit('7') && !_ismbcdigit('a') && _ismbclower('a') && _ismbcupper('Z'),
          "page 0: _ismbcalpha, _ismbcdigit, _ismbclower, _ismbcupper");
    LEARN_CHECK(_ismbbalnum('7') && _ismbbalpha('q') && !_ismbbalpha('7') && _ismbbpunct('!') && _ismbbgraph('!') &&
              !_ismbbgraph(' ') && _ismbbprint(' '),
                "page 0: _ismbbalnum, _ismbbalpha, _ismbbpunct, _ismbbgraph, _ismbbprint");
    LEARN_CHECK(_ismbbblank(' ') && _ismbbblank('\t') && !_ismbbblank('a') && _ismbcblank('\t'), "page 0: _ismbbblank, _ismbcblank");
    check(_mbbtype('a', 0) == _MBC_SINGLE && _mbbtype(0x81, 0) == _MBC_ILLEGAL, "page 0: _mbbtype");
    // D897: a page without lead bytes has only single bytes (r3
    // mbcs-0-mbsbtype-pair-trail result=0).
    check(_mbsbtype(sjis, 2) == _MBC_SINGLE && _mbsbtype(U("\x82"), 1) == _MBC_SINGLE, "page 0: _mbsbtype single");
    check(_mbbtombc('A') == 'A' && _mbctombb(0x8260) == 0x8260, "page 0: _mbbtombc, _mbctombb return c");
    check(!_ismbclegal(0x8140) && !_ismbchira(0x82a0) && !_ismbcl0(0x8140), "page 0: the 932 ranges are 0");
    check(_mbcjistojms(0x2121) == 0x2121 && _mbctohira(0x8341) == 0x8341, "page 0: the 932 conversions return c");
    unsigned char *t = _mbctype;
    check(t != NULL && !(t[1 + 0x81] & _M1) && !(t[1 + 0x40] & _M2), "page 0: __p__mbctype has no lead or trail bytes");
    LEARN_CHECK(__p__mbcasemap() != NULL, "__p__mbcasemap");
}

static void kanji_bytes(void) {
    check(_ismbblead(0x81) && _ismbblead(0x9f) && _ismbblead(0xe0) && _ismbblead(0xfc), "932: lead bytes");
    check(!_ismbblead(0x80) && !_ismbblead(0xa0) && !_ismbblead(0xfd) && !_ismbblead('A'), "932: not lead bytes");
    check(_ismbbtrail(0x40) && _ismbbtrail(0x7e) && _ismbbtrail(0x80) && _ismbbtrail(0xfc), "932: trail bytes");
    check(!_ismbbtrail(0x3f) && !_ismbbtrail(0x7f) && !_ismbbtrail(0xfd), "932: not trail bytes");
    check(_ismbbkana(0xa1) && _ismbbkana(0xb1) && _ismbbkana(0xdf) && !_ismbbkana(0xa0) && !_ismbbkana(0xe0),
          "932: _ismbbkana 0xA1 to 0xDF");
    LEARN_CHECK(_ismbbkalnum(0xb1) && !_ismbbkalnum('a') && _ismbbkpunct(0xa1) && !_ismbbkpunct(0xb1),
                "932: _ismbbkalnum, _ismbbkpunct");
    LEARN_CHECK(_ismbbkprint(0xa1) && _ismbbkprint(0xb1) && !_ismbbkprint('a'), "932: _ismbbkprint");
    LEARN_CHECK(_ismbbalpha(0xb1) && _ismbbalnum(0xb1) && _ismbbgraph(0xb1) && _ismbbprint(0xa1) && _ismbbpunct(0xa1),
                "932: the katakana bytes classify");
    check(_ismbcalpha(0xb1) && _ismbcpunct(0xa1) && _ismbcprint(0xb1) && _ismbcgraph(0xa1),
          "932: single-byte katakana through _ismbc");
    unsigned char *t = _mbctype;
    check((t[1 + 0x81] & _M1) && (t[1 + 0x40] & _M2) && (t[1 + 0xb1] & _MS) && (t[1 + 0xa1] & _MP) &&
              !(t[1 + 'a'] & (_M1 | _MS | _MP)),
          "932: __p__mbctype bits");
    check(_mbbtype('a', 0) == _MBC_SINGLE && _mbbtype(0x81, 0) == _MBC_LEAD && _mbbtype(0x40, 1) == _MBC_TRAIL &&
              _mbbtype(0x7f, 1) == _MBC_ILLEGAL && _mbbtype(0xfd, 0) == _MBC_ILLEGAL,
          "932: _mbbtype");
    // Learn's table: 0xA1 to 0xDF are single bytes; Wine 11.23 calls them
    // illegal.
    LEARN_CHECK(_mbbtype(0xb1, 0) == _MBC_SINGLE && _mbbtype(0xa1, 0) == _MBC_SINGLE, "932: _mbbtype katakana single");
    check(!isleadbyte(0x81), "932: isleadbyte reads LC_CTYPE, not _setmbcp");
}

static void kanji_characters(void) {
    check(_ismbclegal(0x8140) && _ismbclegal(0x82a0) && !_ismbclegal(0x817f) && !_ismbclegal(0x8130) &&
              !_ismbclegal(0xa040),
          "932: _ismbclegal");
    check(_ismbchira(0x82a0) && !_ismbchira(0x8341) && _ismbckata(0x8341) && !_ismbckata(0x82a0), "932: _ismbchira, _ismbckata");
    check(!_ismbcsymbol(0x82a0) && !_ismbcsymbol('a'), "932: _ismbcsymbol outside its range");
    // Learn: 0x8141 to 0x81AC; Wine 11.23 answers 0.
    LEARN_CHECK(_ismbcsymbol(0x8141) && _ismbcsymbol(0x81ac), "932: _ismbcsymbol");
    check(_ismbcl0(0x8140) && !_ismbcl0(0x889f) && _ismbcl1(0x889f) && _ismbcl2(0x989f) && !_ismbcl2(0x889f),
          "932: _ismbcl0, _ismbcl1, _ismbcl2");
    check(_mbsbtype(sjis, 0) == _MBC_SINGLE && _mbsbtype(sjis, 1) == _MBC_LEAD && _mbsbtype(sjis, 2) == _MBC_TRAIL &&
              _mbsbtype(sjis, 3) == _MBC_SINGLE && _mbsbtype(sjis, 8) == _MBC_ILLEGAL,
          "932: _mbsbtype");
    check(_ismbslead(sjis, sjis + 1) == -1 && _ismbslead(sjis, sjis) == 0 && _ismbslead(sjis, sjis + 2) == 0,
          "932: _ismbslead");
    check(_ismbstrail(sjis, sjis + 2) == -1 && _ismbstrail(sjis, sjis + 1) == 0 && _ismbstrail(sjis, sjis + 3) == 0,
          "932: _ismbstrail");
    check(_mbclen(sjis + 1) == 2 && _mbclen(sjis) == 1, "932: _mbclen");
    unsigned char b[4] = {0};
    _mbccpy(b, sjis + 1);
    check(b[0] == 0x82 && b[1] == 0xa0, "932: _mbccpy");
    int n = 0;
    memset(b, 'z', sizeof b);
    check(_mbccpy_s(b, 4, &n, sjis + 1) == 0 && n == 2 && b[0] == 0x82 && b[1] == 0xa0 && b[2] == 'z', "932: _mbccpy_s double");
    check(_mbccpy_s(b, 4, &n, sjis) == 0 && n == 1 && b[0] == 'a', "932: _mbccpy_s single");
    check(_mbccpy_s(b, 4, NULL, sjis + 3) == 0 && b[0] == 'b', "932: _mbccpy_s NULL pCopied");
    check(_mbcjistojms(0x2121) == 0x8140 && _mbcjistojms(0x2422) == 0x82a0 && _mbcjistojms(0x2522) == 0x8341,
          "932: _mbcjistojms");
    check(_mbcjmstojis(0x8140) == 0x2121 && _mbcjmstojis(0x82a0) == 0x2422 && _mbcjmstojis(0x8341) == 0x2522,
          "932: _mbcjmstojis");
    arm();
    check(_mbcjistojms(0x2020) == 0, "932: _mbcjistojms outside JIS: 0");
    arm();
    // Learn: EILSEQ; Wine 11.23 leaves errno.
    LEARN_CHECK(_mbcjistojms(0x2020) == 0 && errno == EILSEQ, "932: _mbcjistojms outside JIS: EILSEQ");
    check(_mbctohira(0x8341) == 0x82a0 && _mbctohira(0x8394) == 0x8394 && _mbctohira('a') == 'a', "932: _mbctohira");
    check(_mbctokata(0x82a0) == 0x8341 && _mbctokata(0x82f1) == 0x8393 && _mbctokata('a') == 'a', "932: _mbctokata");
    check(_mbctolower('A') == 'a' && _mbctoupper('z') == 'Z' && _mbctolower(0xb1) == 0xb1, "932: _mbctolower, _mbctoupper");
    check(!_ismbcalnum('!') && _ismbcalnum('a') && _ismbcspace_l(' ', NULL) && !_ismbcspace_l('a', NULL),
          "932: _ismbcalnum, _ismbcspace_l");
}

static void kanji_strings(void) {
    check(_mbslen(sjis) == 5 && _mbsnlen(sjis, 100) == 5, "932: _mbslen, _mbsnlen");
    check(_mbsnbcnt(sjis, 2) == 3 && _mbsnbcnt(sjis, 4) == 6 && _mbsnbcnt(sjis, 100) == 7, "932: _mbsnbcnt");
    check(_mbsnccnt(sjis, 3) == 2 && _mbsnccnt(sjis, 7) == 5, "932: _mbsnccnt");
    check(_mbsninc(sjis, 2) == sjis + 3 && _mbsninc(sjis, 100) == sjis + 7, "932: _mbsninc");
    check(_mbsdec(sjis, sjis + 3) == sjis + 1 && _mbsdec(sjis, sjis + 1) == sjis && _mbsdec(sjis, sjis) == NULL, "932: _mbsdec");
    check(_mbsnextc(sjis + 1) == 0x82a0 && _mbsnextc(sjis) == 'a', "932: _mbsnextc");
    const unsigned char *sp = U("\x82\xa0\x82\xa0" "x");
    check(_mbsspnp(sp, U("\x82\xa0")) == sp + 4 && _mbsspnp(U("\x82\xa0"), U("\x82\xa0")) == NULL, "932: _mbsspnp");

    const unsigned char *a = U("a\x82\xa0" "b"), *b = U("a\x82\xa0" "c");
    check(_mbsncmp(a, b, 2) == 0 && _mbsncmp(a, b, 3) < 0 && _mbsnbcmp(a, b, 3) == 0 && _mbsnbcmp(a, b, 4) < 0,
          "932: _mbsncmp, _mbsnbcmp");
    check(_mbsnicmp(U("A\x82\xa0" "B"), U("a\x82\xa0" "b"), 3) == 0 && _mbsnbicmp(U("AB"), U("ab"), 2) == 0,
          "932: _mbsnicmp, _mbsnbicmp");
    check(_mbsncmp(a, b, 0) == 0 && _mbsnbcoll(a, b, 3) == 0 && _mbsnbcoll(a, b, 4) < 0, "932: _mbsnbcoll");
    LEARN_CHECK(_mbsncoll(a, b, 2) == 0 && _mbsncoll(a, b, 3) < 0 && _mbsnicoll(U("A\x82\xa0"), a, 2) == 0,
                "932: _mbsncoll, _mbsnicoll");

    unsigned char s[16];
    strcpy((char *)s, "aB\x82\xa0" "c");
    check(_mbsupr(s) == s && !strcmp((char *)s, "AB\x82\xa0" "C"), "932: _mbsupr keeps double-byte characters");
    check(_mbslwr(s) == s && !strcmp((char *)s, "ab\x82\xa0" "c"), "932: _mbslwr");
    strcpy((char *)s, "abcd");
    check(_mbsset(s, 0x82a0) == s && !memcmp(s, "\x82\xa0\x82\xa0", 5), "932: _mbsset double-byte");
    strcpy((char *)s, "abcd");
    unsigned char *r = _mbsnbset(s, '*', 2);
    check(!strcmp((char *)s, "**cd"), "932: _mbsnbset");
    // Learn: the string comes back; Wine 11.23 returns another pointer.
    LEARN_CHECK(r == s, "932: _mbsnbset returns the string");
    strcpy((char *)s, "abcd");
    LEARN_CHECK(_mbsset_s(s, sizeof s, 'x') == 0 && !strcmp((char *)s, "xxxx"), "932: _mbsset_s");

    unsigned char d[16];
    check(_mbscpy_s(d, sizeof d, sjis) == 0 && !strcmp((char *)d, (const char *)sjis), "932: _mbscpy_s");
    check(_mbscat_s(d, sizeof d, U("z")) == 0 && _mbslen(d) == 6, "932: _mbscat_s");
    memset(d, 'z', sizeof d);
    check(_mbsncpy(d, sjis, 2) == d && !memcmp(d, "a\x82\xa0" "z", 4), "932: _mbsncpy two characters, no terminator");
    check(_mbsncpy_s(d, sizeof d, sjis, 2) == 0 && !strcmp((char *)d, "a\x82\xa0"), "932: _mbsncpy_s");
    check(_mbsnbcpy_s(d, sizeof d, sjis, 3) == 0 && !strcmp((char *)d, "a\x82\xa0"), "932: _mbsnbcpy_s");
    strcpy((char *)d, "x");
    check(_mbsncat(d, sjis + 1, 2) == d && !strcmp((char *)d, "x\x82\xa0" "b"), "932: _mbsncat");
    strcpy((char *)d, "x");
    check(_mbsnbcat(d, sjis + 1, 3) == d && !strcmp((char *)d, "x\x82\xa0" "b"), "932: _mbsnbcat");

    unsigned char tk[] = {',', 'a', 0x81, 0x40, 'b', ',', 'c', 0x81, ',', 0};
    const unsigned char *delim = U("\x81\x40,");
    unsigned char *p = _mbstok(tk, delim);
    check(p == tk + 1 && !strcmp((char *)p, "a"), "932: _mbstok first token");
    p = _mbstok(NULL, delim);
    check(p == tk + 4 && !strcmp((char *)p, "b"), "932: _mbstok after a double-byte delimiter");
    p = _mbstok(NULL, delim);
    check(p == tk + 6 && p[0] == 'c', "932: _mbstok a trail byte equal to a delimiter is not one");
    check(_mbstok(NULL, delim) == NULL, "932: _mbstok end");
    unsigned char tk2[] = "x y", *ctx = NULL;
    p = _mbstok_s(tk2, U(" "), &ctx);
    check(p == tk2 && !strcmp((char *)p, "x") && ctx == tk2 + 2, "932: _mbstok_s");

    unsigned char *dup = _mbsdup(sjis);
    check(dup != NULL && !strcmp((char *)dup, (const char *)sjis), "_mbsdup");
    free(dup);
}

// D897: native run r3 of m11_os_twins_probe3 (GitHub run 49779783655):
// the double-byte classes (mbcs-932-ismbc*), a lead byte at the count's
// end (mbcs-932-mbsnccnt-lead-last) and the 932 tables of _mbbtombc and
// _mbctombb (mbctombb-932-*; Learn: c when it cannot be converted).
static void kanji_r3(void) {
    check(_ismbcalpha(0x8260) && _ismbcupper(0x8260) && !_ismbclower(0x8260), "932: fullwidth A is an upper letter");
    check(_ismbclower(0x8281) && _ismbcdigit(0x824f) && !_ismbcdigit(0x8260), "932: fullwidth a, 0");
    // Wine 11.23 departs from r3 here.
    LEARN_CHECK(_ismbcpunct(0x8141) && _ismbcprint(0x8140) && !_ismbcgraph(0x8140) && _ismbcsymbol(0x8141),
                "932: the ideographic comma and space");
    check(_ismbcspace(0x8140) && !_ismbcspace(0x8141), "932: _ismbcspace of the ideographic space");
    check(_ismbcalpha(0x82a0) && _ismbcalpha(0x889f) && !_ismbcalpha(0x8140), "932: kana and kanji are letters");
    check(_mbsnccnt(U("a\x82\x60"), 2) == 1, "932: _mbsnccnt counts no lead byte at the end");
    check(_mbbtombc('A') == 0x8260 && _mbbtombc(' ') == 0x8140 && _mbbtombc('0') == 0x824f && _mbbtombc(0xb1) == 0x8341,
          "932: _mbbtombc");
    check(_mbbtombc(0x7f) == 0x7f && _mbbtombc(0xe0) == 0xe0, "932: _mbbtombc outside its bytes: c");
    check(_mbctombb(0x8260) == 'A' && _mbctombb(0x8140) == ' ' && _mbctombb(0x8341) == 0xb1, "932: _mbctombb");
    check(_mbctombb(0x889f) == 0x889f, "932: _mbctombb of a kanji: c");
    check(_mbbtombc_l('A', c_loc) == 'A' && _mbctombb_l(0x8260, NULL) == 'A', "932: _mbbtombc_l, _mbctombb_l");
}

static void locales(void) {
    // A passed locale's code page wins over the _setmbcp page (932 here).
    check(!_ismbblead_l(0x81, c_loc) && !_ismbblead_l(0x81, ansi) && _ismbblead_l(0x81, NULL), "_ismbblead_l");
    check(_mbslen_l(sjis, c_loc) == 7 && _mbslen_l(sjis, NULL) == 5, "_mbslen_l");
    check(_mbschr_l(sjis, 0xa0, ansi) == sjis + 2 && _mbschr_l(sjis, 0xa0, NULL) == NULL, "_mbschr_l");
    check(_mbsinc_l(sjis + 1, c_loc) == sjis + 2 && _mbsinc_l(sjis + 1, NULL) == sjis + 3, "_mbsinc_l");
    check(_mbclen_l(sjis + 1, ansi) == 1 && _mbsnbcnt_l(sjis, 2, ansi) == 2, "_mbclen_l, _mbsnbcnt_l");
    check(_ismbbkana_l(0xb1, ansi) == 0 && _ismbbkana_l(0xb1, NULL) != 0, "_ismbbkana_l");
    check(_mbcjistojms_l(0x2121, c_loc) == 0x2121 && _mbcjistojms_l(0x2121, NULL) == 0x8140, "_mbcjistojms_l");
    check(_mbscmp_l(U("a"), U("b"), ansi) < 0 && _mbsicmp_l(U("A"), U("a"), c_loc) == 0, "_mbscmp_l, _mbsicmp_l");
    check(_mbsrchr_l(sjis, 'c', NULL) == sjis + 6, "_mbsrchr_l");
    LEARN_CHECK(_mbsstr_l(sjis, U("b"), ansi) == sjis + 3 && _mbsninc_l(sjis, 2, ansi) == sjis + 2, "_mbsstr_l, _mbsninc_l");
    // _mbstrlen and its forms read LC_CTYPE, not _setmbcp (Learn).
    check(_mbstrlen_l((const char *)sjis, c_loc) == 7, "_mbstrlen_l bytes in C");
    LEARN_CHECK(_mbstrnlen((const char *)sjis, 3) == 3 && _mbstrnlen("ab", 10) == 2 && _mbstrnlen_l("abc", 2, ansi) == 2, "_mbstrnlen, _mbstrnlen_l");
}

static void bad_arguments(void) {
    arm();
    LEARN_CHECK(_mbsdec(NULL, sjis) == NULL && errno == EINVAL && handled == 1, "_mbsdec NULL: NULL, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbsnextc(NULL) == 0 && errno == EINVAL && handled == 1, "_mbsnextc NULL: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbsbtype(NULL, 0) == _MBC_ILLEGAL && errno == EINVAL && handled == 1,
                "_mbsbtype NULL: _MBC_ILLEGAL, EINVAL, handler");
    arm();
    LEARN_CHECK(_ismbslead(NULL, sjis) == 0 && errno == EINVAL && handled == 1, "_ismbslead NULL: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_ismbstrail(sjis, NULL) == 0 && errno == EINVAL && handled == 1, "_ismbstrail NULL: 0, EINVAL, handler");
    int n = 7;
    unsigned char b[4];
    arm();
    LEARN_CHECK(_mbccpy_s(NULL, 4, &n, sjis) == EINVAL && errno == EINVAL && handled == 1,
                "_mbccpy_s NULL dest: EINVAL, handler");
    arm();
    LEARN_CHECK(_mbccpy_s(b, 1, &n, sjis + 1) == EINVAL && errno == EINVAL && handled == 1,
                "_mbccpy_s two bytes into one: EINVAL, handler");
    arm();
    LEARN_CHECK(_mbccpy_s(b, 4, &n, U("\x82")) == EILSEQ && errno == EILSEQ && n == 1 && b[0] == 0 && handled == 0,
                "_mbccpy_s lead byte then 0: EILSEQ, 0 copied");
    arm();
    LEARN_CHECK(_mbsnbcmp(NULL, sjis, 1) == _NLSCMPERROR && errno == EINVAL && handled == 1,
                "_mbsnbcmp NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbsncoll(sjis, NULL, 1) == _NLSCMPERROR && errno == EINVAL && handled == 1,
                "_mbsncoll NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbstok(b, NULL) == NULL && errno == EINVAL && handled == 1, "_mbstok NULL delimiters: NULL, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbsset(NULL, 'x') == NULL && errno == EINVAL && handled == 1, "_mbsset NULL: NULL, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbslwr(NULL) == NULL && handled == 0, "_mbslwr NULL: NULL, no handler (C11)");
    arm();
    LEARN_CHECK(_mbsspnp(NULL, sjis) == NULL && errno == EINVAL && handled == 1, "_mbsspnp NULL: NULL, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbsninc(NULL, 1) == NULL && errno == 0 && handled == 0, "_mbsninc NULL: NULL, no error");
    arm();
    LEARN_CHECK(_mbstrnlen(NULL, 1) == (size_t)-1 && errno == EINVAL && handled == 1, "_mbstrnlen NULL: -1, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbstrnlen("a", (size_t)INT_MAX + 1) == (size_t)-1 && errno == EINVAL && handled == 1,
                "_mbstrnlen count above INT_MAX: -1, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbscpy_s(NULL, 4, sjis) == EINVAL && errno == EINVAL && handled == 1, "_mbscpy_s NULL: EINVAL, handler");
    unsigned char small[3];
    arm();
    LEARN_CHECK(_mbscpy_s(small, sizeof small, sjis) == ERANGE && errno == ERANGE && small[0] == 0 && handled == 1,
                "_mbscpy_s too small: ERANGE, emptied, handler");
    arm();
    LEARN_CHECK(_mbsset_s(NULL, 4, 'x') == EINVAL && errno == EINVAL && handled == 1, "_mbsset_s NULL: EINVAL, handler");
}

int main(int argc, char **argv) {
    learn = argc > 1 && strcmp(argv[1], "learn") == 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    c_loc = _create_locale(LC_ALL, "C");
    ansi = _create_locale(LC_ALL, ".1252");
    check(c_loc && ansi, "_create_locale C, .1252");
    if (!(c_loc && ansi))
        return 1;
    single_byte();
    check(_setmbcp(932) == 0 && _getmbcp() == 932, "_setmbcp 932");
    kanji_bytes();
    kanji_characters();
    kanji_strings();
    kanji_r3();
    locales();
    bad_arguments();
    // Native runs 52256522220 and 52258090154 (docs/m11-evidence/typed): a page of single
    // bytes is no multibyte page, so it is 0.
    check(_setmbcp(_MB_CP_ANSI) == 0 && _getmbcp() == 0, "_setmbcp _MB_CP_ANSI: the ANSI code page");
    check(!_ismbblead(0x81) && _mbslen(sjis) == 7 && !(_mbctype[1 + 0x81] & _M1), "_MB_CP_ANSI: single-byte");
    // D897: code page 1252's lowercase letters without an uppercase byte
    // are _SBLOW and map to themselves (r3 mbcs-1252-mbctype,
    // mbcs-1252-mbcasemap).
    // Wine 11.23 has no __p__mbcasemap.
    if (learn && GetACP() == 1252) {
        unsigned char *m = __p__mbcasemap();
        LEARN_CHECK((_mbctype[1 + 0xdf] & _SBLOW) && (_mbctype[1 + 0xaa] & _SBLOW) && m && m[0xdf] == 0xdf &&
                        m[0x9f] == 0xff && m[0xff] == 0x9f,
                    "1252: _SBLOW of 0xDF and 0xAA, the case map");
    }
    check(_setmbcp(0) == 0, "_setmbcp 0");
    // _MB_CP_SBCS reads back 0 as at start (r1, D890); Wine 11.23 20127.
    LEARN_CHECK(_getmbcp() == 0, "_setmbcp 0 restores");
    _free_locale(c_loc);
    _free_locale(ansi);
    printf("failures: %d\n", failures);
    return failures;
}
