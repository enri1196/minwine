// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function
//
// The thirteenth round of m11_crt_state_probe (D1463): what run C26 left open. When the
// 32-bit runtimes compare for the sign alone, the letters of page 932 that are no Latin
// ones, letters whose other case has another length in UTF-8, the end of a scan for
// tokens, and NaNs. It judges nothing and prints no address.
#define THIRTEENTH_ROUND
#include "m11_crt_state_probe12.c"

static void one_difference(const char *when) {
    static const char *const names[] = {"_strnicmp", "_memicmp", "_strnicoll", "_mbsnicmp", "_mbsnbicmp", "_stricmp"};
    F(int, _strnicmp_l, (const char *, const char *, size_t, void *));
    F(int, _stricmp_l, (const char *, const char *, void *));
    F(void *, _create_locale, (int, const char *));
    say(when), put(':');
    for (int i = 0; i < 6; i++) {
        Compare f = (Compare)GetProcAddress(module, names[i]);
        put(' '), number(f("bcd", "zcd", 3));
    }
    if (_strnicmp_l && _create_locale) {
        void *c = _create_locale(0, "C");
        put(' '), number(_strnicmp_l("bcd", "zcd", 3, c)), put(' '), number(_stricmp_l("bcd", "zcd", c));
    }
    say("\n");
}

static void when_the_sign_alone(void) {
    F(char *, setlocale, (int, const char *));
    F(int, _setmbcp, (int));
    one_difference("at first");
    setlocale(0, 0);
    one_difference("after setlocale(LC_ALL, NULL)");
    setlocale(0, "C");
    one_difference("after setlocale(LC_ALL, \"C\")");
    setlocale(0, "no such one");
    one_difference("after setlocale of no locale");
    _setmbcp(932);
    one_difference("on page 932");
    _setmbcp(0);
    one_difference("on page 0");
    setlocale(4, "en-US");
    one_difference("with an English LC_NUMERIC");
    setlocale(0, "en-US");
    one_difference("in English");
    setlocale(0, "C");
    one_difference("in C again");
}

static void letters_of_932(void) {
    F(int, _setmbcp, (int));
    F(int, _mbsicmp, (const char *, const char *));
    F(int, _mbsnicmp, (const char *, const char *, size_t));
    F(int, _mbsnbicmp, (const char *, const char *, size_t));
    F(int, _mbsicoll, (const char *, const char *));
    F(char *, _mbsupr, (char *));
    F(char *, _mbslwr, (char *));
    F(int, _mbsbtype, (const char *, size_t));
    F(unsigned, _mbsnextc, (const char *));
    F(unsigned, _mbctoupper, (unsigned));
    ASK("_setmbcp(932)", _setmbcp(932));
    static const char *const pairs[][2] = {{"\x82\x60", "\x82\x81"}, {"\x83\x9f", "\x83\xbf"}, {"\x84\x40", "\x84\x70"}, {"\x84\x4f", "\x84\x80"},
                                           {"\x87\x54", "\xfa\x40"}, {"\xed\x40", "\xfa\x5c"}, {"\xfc\x4b", "\xfc\x4c"}, {"\xf0\x40", "\xf9\xfc"}};
    for (int i = 0; i < 8; i++) {
        const char *a = pairs[i][0], *b = pairs[i][1];
        say("pair "), number(i), say("\n");
        ASK("_mbsicmp", _mbsicmp(a, b));
        ASK("_mbsnicmp", _mbsnicmp(a, b, 1));
        ASK("_mbsnbicmp", _mbsnbicmp(a, b, 2));
        ASK("_mbsicoll", _mbsicoll(a, b));
        LEAVES(a, AT(_mbslwr(halves_of)));
        LEAVES(b, AT(_mbsupr(halves_of)));
        LEAVES(b, AT(_mbslwr(halves_of)));
        ASK("_mbsnextc", _mbsnextc(a));
    }
    ASK("_mbsbtype at the end", _mbsbtype("ab", 2));
    ASK("_mbsbtype behind it", _mbsbtype("ab", 3));
    ASK("_mbctoupper(12345)", _mbctoupper(0x12345));
    // Each character that _mbslwr refuses, in runs.
    say("not on the page:");
    unsigned from = 0;
    for (unsigned c = 0x8140; c <= 0xfd00; c++) {
        char s[3] = {(char)(c >> 8), (char)c, 0};
        int none = (c & 0xff) && ((c >> 8) < 0xa0 || (c >> 8) >= 0xe0) && (c >> 8) < 0xfd && !_mbslwr(s);
        if (none && !from)
            from = c;
        if (!none && from) {
            put(' '), unit(from), put('-'), unit(c - 1);
            from = 0;
        }
    }
    say("\n");
}

static void lengths_in_utf8(void) {
    F(char *, _strlwr, (char *));
    F(char *, _strupr, (char *));
    F(int, _strlwr_s, (char *, size_t));
    F(int, _strupr_s, (char *, size_t));
    F(char *, _mbslwr, (char *));
    F(int, _mbslwr_s, (char *, size_t));
    F(int, _setmbcp, (int));
    if (!to_locale(".UTF8"))
        return;
    // U+023A, U+2C65, U+0130, U+0131, U+1E9E, U+212A, U+00FF, U+10400.
    static const char *const texts[] = {"A\xc8\xbaz", "A\xe2\xb1\xa5z", "A\xc4\xb0z", "A\xc4\xb1z", "A\xe1\xba\x9ez", "A\xe2\x84\xaaz", "A\xc3\xbfz", "A\xf0\x90\x90\x80z"};
    for (int page = 0; page < 2; page++) {
        if (page)
            ASK("_setmbcp(65001)", _setmbcp(65001));
        for (int i = 0; i < 8; i++) {
            const char *t = texts[i];
            int n = length_of(t) + 1;
            say("text "), number(i), say("\n");
            if (!page) {
                LEAVES(t, AT(_strlwr(halves_of)));
                LEAVES(t, AT(_strupr(halves_of)));
                LEAVES(t, _strlwr_s(halves_of, 20));
                LEAVES(t, _strlwr_s(halves_of, (size_t)n));
                LEAVES(t, _strupr_s(halves_of, (size_t)n));
            }
            LEAVES(t, AT(_mbslwr(halves_of)));
            LEAVES(t, _mbslwr_s(halves_of, (size_t)n));
        }
        LEAVES("aB\xc3zZ", AT(_mbslwr(halves_of)));
    }
}

static void ends_of_tokens(void) {
    F(char *, strtok, (char *, const char *));
    F(WCHAR *, wcstok_s, (WCHAR *, const WCHAR *, WCHAR **));
    F(char *, strtok_s, (char *, const char *, char **));
    F(char *, _mbstok_s, (char *, const char *, char **));
    F(char *, _mbstok, (char *, const char *));
    static WCHAR wide[8];
    WCHAR *w = 0;
    char *c = 0;
    ASK("strtok", strtok((put_in(",,"), halves_of), ",") != 0);
    halves_of[2] = 'x', halves_of[3] = 0;
    ASK("strtok goes on", AT(strtok(0, ",")));
    ASK("_mbstok", _mbstok((put_in(",,"), halves_of), ",") != 0);
    halves_of[2] = 'x', halves_of[3] = 0;
    ASK("_mbstok goes on", AT(_mbstok(0, ",")));
    if (strtok_s) {
        ASK("strtok_s", strtok_s((put_in(",,"), halves_of), ",", &c) != 0);
        ASK("strtok_s context", AT(c));
        ASK("strtok_s goes on", strtok_s(0, ",", &c) != 0);
        ASK("_mbstok_s", _mbstok_s((put_in(",,"), halves_of), ",", &c) != 0);
        ASK("_mbstok_s context", AT(c));
        ASK("_mbstok_s goes on", _mbstok_s(0, ",", &c) != 0);
        wide[0] = ',', wide[1] = 0;
        ASK("wcstok_s", wcstok_s(wide, L",", &w) != 0);
        ASK("wcstok_s context", w ? w - wide : -1);
        ASK("wcstok_s goes on", wcstok_s(0, L",", &w) != 0);
    }
    ASK("strtok of a", AT(strtok((put_in("a"), halves_of), ",")));
    ASK("strtok then", AT(strtok(0, ",")));
    halves_of[1] = 'x', halves_of[2] = 0;
    ASK("strtok goes on behind it", AT(strtok(0, ",")));
}

static void nans(void) {
    F(double, strtod, (const char *, char **));
    F(double, wcstod, (const WCHAR *, WCHAR **));
    F(double, atof, (const char *));
    F(float, strtof, (const char *, char **));
    F(int, _atodbl, (double *, const char *));
    F(int, _atoflt, (float *, const char *));
    F(int, _atoldbl, (void *, const char *));
    static const char *const texts[] = {"nan", "-nan", "nan(ind)", "-nan(ind)", "nan(snan)", "-nan(snan)", "nan(7)", "nan(", "inf", "-1e-400", "1e400", "-0"};
    static const WCHAR *const wides[] = {L"nan", L"-nan", L"nan(ind)", L"-nan(ind)", L"nan(snan)", L"-nan(snan)", L"nan(7)", L"nan(", L"inf", L"-1e-400", L"1e400", L"-0"};
    for (int i = 0; i < 12; i++) {
        double d;
        float f = 0;
        unsigned char l[10];
        say(texts[i]), say("\n");
        d = strtod(texts[i], 0), bytes((const char *)&d, 8);
        d = wcstod(wides[i], 0), bytes((const char *)&d, 8);
        d = atof(texts[i]), bytes((const char *)&d, 8);
        if (strtof)
            f = strtof(texts[i], 0), bytes((const char *)&f, 4);
        ASK("_atodbl", _atodbl(&d, texts[i]));
        bytes((const char *)&d, 8);
        ASK("_atoflt", _atoflt(&f, texts[i]));
        bytes((const char *)&f, 4);
        ASK("_atoldbl", _atoldbl(l, texts[i]));
        bytes((const char *)l, 10);
    }
}

#ifndef FOURTEENTH_ROUND
void entry(void) {
    be_the_child();
    static const PART parts[] = {when_the_sign_alone, letters_of_932, lengths_in_utf8, ends_of_tokens, nans};
    in_children(parts, 5, 12);
}
#endif
