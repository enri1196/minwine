// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function
//
// The fourteenth round of m11_crt_state_probe (D1463): what runs C24 to C27 left open. By
// what the multibyte functions map a single byte's case, halves of characters that the
// random calls seldom had, and scans of numbers that end early. It judges nothing and
// prints no address.
#define FOURTEENTH_ROUND
#include "m11_crt_state_probe13.c"

// What `f` makes of each byte from 0x80 that it changes.
static void changes(const char *what, unsigned(__cdecl *f)(unsigned)) {
    say(what), put(':');
    for (unsigned c = 0x80; c < 0x100; c++) {
        unsigned r = f(c);
        if (r != c)
            put(' '), unit(c << 8 | (r & 0xff));
    }
    say("\n");
}

static void cases_now(const char *when) {
    F(unsigned, _mbctolower, (unsigned));
    F(unsigned, _mbctoupper, (unsigned));
    F(char *, _mbslwr, (char *));
    F(char *, _mbsupr, (char *));
    F(int, _mbsicmp, (const char *, const char *));
    F(int, _mbsnbicmp, (const char *, const char *, size_t));
    F(int, _ismbcupper, (unsigned));
    F(int, _ismbclower, (unsigned));
    F(int, _getmbcp, (void));
    say(when), say("\n");
    ASK("_getmbcp", _getmbcp());
    changes("_mbctolower", _mbctolower);
    changes("_mbctoupper", _mbctoupper);
    LEAVES("A\xc8\xe8\x8a\x9az", AT(_mbslwr(halves_of)));
    LEAVES("A\xc8\xe8\x8a\x9az", AT(_mbsupr(halves_of)));
    ASK("_mbsicmp", _mbsicmp("\xc8", "\xe8"));
    ASK("_mbsnbicmp", _mbsnbicmp("\xc8", "\xe8", 1));
    ASK("_ismbcupper", _ismbcupper(0xc8));
    ASK("_ismbclower", _ismbclower(0xe8));
}

static void case_by_page(void) {
    F(char *, setlocale, (int, const char *));
    F(int, _setmbcp, (int));
    F(void *, _create_locale, (int, const char *));
    F(unsigned, _mbctolower_l, (unsigned, void *));
    F(char *, _mbslwr_l, (char *, void *));
    cases_now("at first");
    if (_create_locale && _mbslwr_l) {
        void *english = _create_locale(0, "en-US"), *c = _create_locale(0, "C");
        ASK("_mbctolower_l in English", _mbctolower_l(0xc8, english));
        ASK("_mbctolower_l in C", _mbctolower_l(0xc8, c));
        LEAVES("A\xc8z", AT(_mbslwr_l(halves_of, english)));
        LEAVES("A\xc8z", AT(_mbslwr_l(halves_of, c)));
        _setmbcp(0);
        ASK("_mbctolower_l in English, page 0", _mbctolower_l(0xc8, english));
        ASK("_mbctolower_l in C, page 0", _mbctolower_l(0xc8, c));
        LEAVES("A\xc8z", AT(_mbslwr_l(halves_of, english)));
        void *later = _create_locale(0, "C");
        ASK("_mbctolower_l in a C of page 0", _mbctolower_l(0xc8, later));
    }
    _setmbcp(0);
    cases_now("page 0");
    setlocale(0, "en-US");
    cases_now("page 0 in English");
    _setmbcp(932);
    cases_now("page 932 in English");
    _setmbcp(-3);
    cases_now("the ANSI page in English");
    setlocale(0, "C");
    cases_now("the ANSI page");
    _setmbcp(437);
    cases_now("page 437");
}

static void more_halves(void) {
    F(int, _setmbcp, (int));
    F(char *, _mbsspnp, (const char *, const char *));
    F(char *, _mbspbrk, (const char *, const char *));
    F(size_t, _mbsspn, (const char *, const char *));
    F(char *, _mbsstr, (const char *, const char *));
    F(int, _mbscoll, (const char *, const char *));
    F(int, _mbsicoll, (const char *, const char *));
    F(int, _mbsicmp, (const char *, const char *));
    F(int, _mbsnbicoll, (const char *, const char *, size_t));
    F(int, _mbsncpy_s, (char *, size_t, const char *, size_t));
    F(int, _mbsncat_s, (char *, size_t, const char *, size_t));
    _setmbcp(932);
    static const char *const texts[] = {"ab\x82", "\x82", "ab", "b\x82", "ab\x82\x60"};
    static const char *const sets[] = {"ab", "a", "", "q\x82", "\x82", "\x82\x60", "b\x82"};
    for (int t = 0; t < 5; t++)
        for (int s = 0; s < 7; s++) {
            say("text "), number(t), say(" set "), number(s), say("\n");
            put_in(texts[t]);
            ASK("_mbsspn", _mbsspn(halves_of, sets[s]));
            ASK("_mbsspnp", AT(_mbsspnp(halves_of, sets[s])));
            ASK("_mbspbrk", AT(_mbspbrk(halves_of, sets[s])));
            ASK("_mbsstr", AT(_mbsstr(halves_of, sets[s])));
        }
    static const char *const odd[] = {"\x80", "\xa0", "\xfd", "\xfe", "\xff", "\xa1", "\x85\x40", "\xf0\x40"};
    for (int i = 0; i < 8; i++) {
        say("odd "), number(i), say("\n");
        ASK("_mbscoll", _mbscoll(odd[i], "a"));
        ASK("_mbsicoll", _mbsicoll("a", odd[i]));
        ASK("_mbsicmp", _mbsicmp(odd[i], "a"));
        ASK("_mbsnbicoll", _mbsnbicoll(odd[i], "a", 2));
    }
    if (_mbsncpy_s)
        for (int n = 0; n < 5; n++) {
            say("count "), number(n), say("\n");
            LEAVES("", _mbsncpy_s(halves_of, 12, "ab\x82", (size_t)n));
            LEAVES("x", _mbsncat_s(halves_of, 12, "ab\x82", (size_t)n));
            LEAVES("x\x82", _mbsncat_s(halves_of, 12, "ab\x82", (size_t)n));
        }
}

static void early_ends(void) {
    static const char *const texts[] = {"-1", "4.9e-324", "90E\n 0.1", "1e400-1", "0e", "0e+", "0x", "0x1p", "1.e5x", ".e5", "0Z", "1e+7"};
    static const WCHAR *const wides[] = {L"-1", L"4.9e-324", L"90E\n 0.1", L"1e400-1", L"0e", L"0e+", L"0x", L"0x1p", L"1.e5x", L".e5", L"0Z", L"1e+7"};
    static const char *const formats[] = {"%*3s,", "%*4g%3s", "%e%3s", "%*lf%3s", "%4le%3s", "%g"};
    static const WCHAR *const wide_formats[] = {L"%*3s,", L"%*4g%3hs", L"%e%3hs", L"%*lf%3hs", L"%4le%3hs", L"%g"};
    for (int wide = 0; wide < 2; wide++)
        for (int t = 0; t < 12; t++)
            for (int f = 0; f < 6; f++) {
                char a[16], b[16];
                for (int i = 0; i < 16; i++)
                    a[i] = b[i] = '#';
                seed();
                int r = wide ? scan_wide(0, wides[t], wide_formats[f], a, b) : scan_narrow(0, texts[t], formats[f], a, b);
                F(int *, _errno, (void));
                int e = *_errno();
                say(wide ? "wide " : "narrow "), number(t), put(' '), say(formats[f]), say(" = "), number(r), put(' '), number(e), say("\n");
                bytes(a, 8), bytes(b, 4);
            }
}

#ifndef FIFTEENTH_ROUND
void entry(void) {
    be_the_child();
    static const PART parts[] = {case_by_page, more_halves, early_ends};
    in_children(parts, 3, 12);
}
#endif
