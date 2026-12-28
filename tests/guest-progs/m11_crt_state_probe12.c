// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function
//
// The twelfth round of m11_crt_state_probe (D1463): what the random calls of run C25 left
// open. The texts of all errors, what a comparison's value is beside its sign, infinities
// with leading zeros, overflow in a scan, halves of characters on page 932, and case on a
// page of UTF-8. It judges nothing and prints no address.
#define TWELFTH_ROUND
#include "m11_crt_state_probe11.c"

static void the_error_texts(void) {
    F(char *, strerror, (int));
    F(WCHAR *, _wcserror, (int));
    for (int e = -2; e < 160; e++) {
        number(e), say(" "), show(strerror(e), length_of(strerror(e))), say("\n");
        const char *s = strerror(e);
        const WCHAR *w = _wcserror(e);
        int k = 0;
        while (s[k] && w[k] == (unsigned char)s[k])
            k++;
        if (s[k] || w[k])
            say("  the wide one differs\n");
    }
}

typedef int(__cdecl *Compare)(const void *, const void *, size_t);

static void compared(const char *of, const char *name) {
    HANDLE m = LoadLibraryA(of);
    Compare f = (Compare)GetProcAddress(m, name);
    say(of), put(' '), say(name);
    if (!f) {
        say(" is not there\n");
        return;
    }
    static const char a[] = "a\0\0\0bcdefghijklmnopqrstuvwxyz0123456789", b[] = "\xe1\0\0\0bcdefghijklmnopqrstuvwxyz0123456789";
    static const WCHAR x[] = L"\x61\x3000z", y[] = L"\x61\x0131z";
    put(' '), number(f(a, b, 1)), put(' '), number(f(b, a, 1)), put(' '), number(f(a, b, 9));
    put(' '), number(f(a + 1, a + 4, 9)), put(' '), number(f(b + 20, b + 9, 20));
    put(' '), number(f(x, y, 3)), put(' '), number(f(y, x, 6)), put(' '), number(f(a, a, 9)), say("\n");
}

static void values_of_comparisons(void) {
    static const char *const dlls[] = {"ucrtbase.dll", "msvcrt.dll", "vcruntime140.dll", "ntdll.dll"};
    static const char *const names[] = {"memcmp",    "strncmp",    "wcsncmp",   "_strnicmp",  "_memicmp",
                                        "_wcsnicmp", "_strnicoll", "_strncoll", "_wcsnicoll", "_wcsncoll",
                                        "_mbsncmp",  "_mbsnbcmp",  "_mbsnicmp", "_mbsnbicmp", "strcmp",
                                        "wcscmp",    "_stricmp",   "_wcsicmp",  "strcoll",    "wcscoll",
                                        "_mbscmp",   "_mbsicmp",   "_stricoll", "_wcsicoll"};
    for (int i = 0; i < 24; i++)
        for (int d = 0; d < 4; d++)
            compared(dlls[d], names[i]);
}

static void formatted(const char *format, unsigned long long bits, unsigned long long options) {
    F(int, __stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, void *));
    F(int, _vsnprintf, (char *, size_t, const char *, void *));
    unsigned long long arg[2] = {bits, 0};
    char text[80];
    int n = __stdio_common_vsprintf ? __stdio_common_vsprintf(options, text, sizeof text, format, 0, arg)
                                    : _vsnprintf(text, sizeof text, format, arg);
    say(format), put(' '), number((long long)options), say(" = "), number(n), put(' ');
    show(text, n < 0 ? 0 : n), say("\n");
}

static void infinities(void) {
    static const unsigned long long values[] = {0x7ff0000000000000, 0xfff0000000000000, 0x7ff8000000000000,
                                                0xfff8000000000000, 0x7ff0000000000001, 0x7fffffffffffffff};
    static const char *const formats[] = {"[%f]",    "[%09f]",  "[%-09f]", "[%+09f]", "[% 09.3e]", "[%09g]",
                                          "[%#09G]", "[%012a]", "[%012A]", "[%9.2f]", "[%09.0f]",  "[%0+12.2E]"};
    static const unsigned long long options[] = {0, 8, 0x24};
    for (int o = 0; o < 3; o++)
        for (int v = 0; v < 6; v++)
            for (int f = 0; f < 12; f++)
                formatted(formats[f], values[v], options[o]);
}

static void overflows(void) {
    static const char *const texts[] = {"4294967296",
                                        "-2147483649",
                                        "9223372036854775807",
                                        "9223372036854775808",
                                        "-9223372036854775809",
                                        "18446744073709551616",
                                        "123456789012345678901234567890",
                                        "1e39",
                                        "1e400",
                                        "-1e400",
                                        "1e-400",
                                        "1e-46",
                                        "1e-310",
                                        "nan",
                                        "-nan",
                                        "nan(ind)",
                                        "nan(snan)",
                                        "inf"};
    static const char *const formats[] = {"%d", "%*d", "%hd", "%hhd", "%u", "%x", "%lld", "%*lld", "%llu", "%i", "%p", "%f", "%lf", "%*lf", "%Lf"};
    for (int t = 0; t < 18; t++)
        for (int f = 0; f < 15; f++) {
            unsigned long long value = 0x3333333333333333;
            seed();
            int r = scan_narrow(0, texts[t], formats[f], &value);
            F(int *, _errno, (void));
            int e = *_errno();
            say(texts[t]), put(' '), say(formats[f]), say(" = "), number(r), put(' '), number(e);
            put(' ');
            for (int i = 48; i >= 0; i -= 16)
                unit((unsigned)(value >> i) & 0xffff);
            say(" ("), number(calls), say(")\n");
        }
}

static char halves_of[40];
static void put_in(const char *s) {
    for (int i = 0; i < 40; i++)
        halves_of[i] = '#';
    for (int i = 0; (halves_of[i] = s[i]) != 0; i++)
        ;
}

/// What a call answers and leaves in the buffer.
#define LEAVES(text, call) \
    do { \
        put_in(text); \
        ASK(#call, call); \
        bytes(halves_of, 12); \
    } while (0)
#define AT(p) place((const char *)(p))
static long long place(const char *p) {
    return !p ? -1 : p >= halves_of && p < halves_of + sizeof halves_of ? p - halves_of : -2;
}

/// Strings of page 932 that end in half a character, and characters it has not.
static void half_characters(void) {
    F(int, _setmbcp, (int));
    F(size_t, _mbslen, (const char *));
    F(char *, _mbslwr, (char *));
    F(int, _mbslwr_s, (char *, size_t));
    F(char *, _mbsupr, (char *));
    F(char *, _mbsrev, (char *));
    F(int, _mbsbtype, (const char *, size_t));
    F(int, _mbscpy_s, (char *, size_t, const char *));
    F(int, _mbscat_s, (char *, size_t, const char *));
    F(int, _mbsnbcpy_s, (char *, size_t, const char *, size_t));
    F(int, _mbsnbcat_s, (char *, size_t, const char *, size_t));
    F(int, _mbsncpy_s, (char *, size_t, const char *, size_t));
    F(int, _mbsncat_s, (char *, size_t, const char *, size_t));
    F(char *, _mbsnbcat, (char *, const char *, size_t));
    F(char *, _mbsncat, (char *, const char *, size_t));
    F(char *, _mbsnbcpy, (char *, const char *, size_t));
    F(char *, _mbsncpy, (char *, const char *, size_t));
    F(char *, _mbstok, (char *, const char *));
    F(char *, _mbsstr, (const char *, const char *));
    F(char *, _mbschr, (const char *, unsigned));
    F(char *, _mbsrchr, (const char *, unsigned));
    F(int, _mbsicmp, (const char *, const char *));
    F(int, _mbscmp, (const char *, const char *));
    F(int, _mbsnicmp, (const char *, const char *, size_t));
    F(int, _mbsnbicmp, (const char *, const char *, size_t));
    F(int, _mbscoll, (const char *, const char *));
    F(int, _mbsicoll, (const char *, const char *));
    F(int, _mbsnbcoll, (const char *, const char *, size_t));
    F(int, _mbsncoll, (const char *, const char *, size_t));
    F(unsigned, _mbctolower, (unsigned));
    F(unsigned, _mbctoupper, (unsigned));
    F(size_t, _mbsspn, (const char *, const char *));
    F(size_t, _mbscspn, (const char *, const char *));
    ASK("_setmbcp(932)", _setmbcp(932));
    // A half at the end, a character without a second byte of the page, and wide letters.
    static const char *const texts[] = {"aB\x82", "aB\x82\x2fzZ", "aB\x82\x60zZ", "aB\x82\x81zZ", "\x82", "aB\x81\xadzZ", "\xb1zZ", ""};
    for (int i = 0; i < 8; i++) {
        say("text "), number(i), say("\n");
        const char *t = texts[i];
        LEAVES(t, AT(_mbslwr(halves_of)));
        LEAVES(t, AT(_mbsupr(halves_of)));
        LEAVES(t, _mbslwr_s(halves_of, 20));
        LEAVES(t, AT(_mbsrev(halves_of)));
        LEAVES(t, (int)_mbslen(halves_of));
        LEAVES(t, _mbsbtype(halves_of, 2));
        LEAVES(t, _mbsbtype(halves_of, 9));
        LEAVES("pQ", _mbscpy_s(halves_of, 20, t));
        LEAVES("pQ", _mbscpy_s(halves_of, 3, t));
        LEAVES("pQ", _mbscat_s(halves_of, 20, t));
        LEAVES(t, _mbscat_s(halves_of, 20, "xyz"));
        LEAVES("pQ", _mbsnbcpy_s(halves_of, 20, t, 3));
        LEAVES("pQ", _mbsnbcpy_s(halves_of, 20, t, 9));
        LEAVES("pQ", _mbsnbcpy_s(halves_of, 3, t, (size_t)-1));
        LEAVES("pQ", _mbsnbcpy_s(halves_of, 4, t, (size_t)-1));
        LEAVES("pQ", _mbsncpy_s(halves_of, 20, t, 3));
        LEAVES("pQ", _mbsncpy_s(halves_of, 4, t, (size_t)-1));
        LEAVES("pQ", _mbsnbcat_s(halves_of, 20, t, 3));
        LEAVES(t, _mbsnbcat_s(halves_of, 20, "xyz", 2));
        LEAVES("pQ", _mbsncat_s(halves_of, 20, t, 3));
        LEAVES(t, _mbsncat_s(halves_of, 20, "xyz", 2));
        LEAVES("pQ", _mbsncat_s(halves_of, 6, t, (size_t)-1));
        LEAVES("pQrstuvw", AT(_mbsnbcpy(halves_of, t, 7)));
        LEAVES("pQrstuvw", AT(_mbsnbcpy(halves_of, t, 3)));
        LEAVES("pQrstuvw", AT(_mbsncpy(halves_of, t, 7)));
        LEAVES("pQrstuvw", AT(_mbsncpy(halves_of, t, 3)));
        LEAVES("pQ", AT(_mbsnbcat(halves_of, t, 3)));
        LEAVES("pQ", AT(_mbsncat(halves_of, t, 3)));
        LEAVES(t, AT(_mbsnbcat(halves_of, "xyz", 2)));
        LEAVES(t, AT(_mbsncat(halves_of, "xyz", 2)));
        LEAVES(t, AT(_mbstok(halves_of, "z\x82\x60")));
        LEAVES(t, AT(_mbstok(halves_of, "z\x82")));
        LEAVES(t, AT(_mbstok(0, "z")));
        LEAVES(t, AT(_mbsstr(halves_of, "z")));
        LEAVES(t, AT(_mbsstr(halves_of, "\x82")));
        LEAVES(t, AT(_mbschr(halves_of, 'z')));
        LEAVES(t, AT(_mbsrchr(halves_of, 'q')));
        LEAVES(t, AT(_mbsrchr(halves_of, 'a')));
        LEAVES(t, (int)_mbsspn(halves_of, "aB\x82"));
        LEAVES(t, (int)_mbscspn(halves_of, "z\x82"));
        for (int j = 0; j < 8; j++) {
            say("against "), number(j), say("\n");
            const char *u = texts[j];
            ASK("_mbscmp", _mbscmp(t, u));
            ASK("_mbsicmp", _mbsicmp(t, u));
            ASK("_mbsnicmp 9", _mbsnicmp(t, u, 9));
            ASK("_mbsnicmp 2", _mbsnicmp(t, u, 2));
            ASK("_mbsnbicmp 9", _mbsnbicmp(t, u, 9));
            ASK("_mbsnbicmp 3", _mbsnbicmp(t, u, 3));
            ASK("_mbscoll", _mbscoll(t, u));
            ASK("_mbsicoll", _mbsicoll(t, u));
            ASK("_mbsnbcoll 3", _mbsnbcoll(t, u, 3));
            ASK("_mbsnbcoll 0", _mbsnbcoll(t, u, 0));
            ASK("_mbsncoll 3", _mbsncoll(t, u, 3));
        }
    }
    say("other cases of page 932:");
    for (unsigned c = 0x8140; c < 0xfd00; c++) {
        unsigned lower = _mbctolower(c), upper = _mbctoupper(c);
        if (lower != c)
            put(' '), unit(c), put('>'), unit(lower);
        if (upper != c)
            put(' '), unit(c), put('<'), unit(upper);
    }
    say("\n");
    // Only -1, 0 and 1 matter here; each pair once.
    static const char *const order[] = {" ", "!", "-", "'", "_", "/", ":", "0", "9", "a", "A", "b", "Z", "\xb1", "\xb2", "\x81\x40", "\x81\x5b",
                                        "\x82\x4f", "\x82\x60", "\x82\x81", "\x82\xa0", "\x82\xa2", "\x83\x41", "\x83\x43", "\x88\x9f", "\x98\x9f"};
    for (int i = 0; i < 26; i++) {
        say("order "), number(i), put(':');
        for (int j = 0; j < 26; j++) {
            int c = _mbscoll(order[i], order[j]), n = _mbsicoll(order[i], order[j]);
            put(' '), put(c < 0 ? '<' : c > 0 ? '>' : '='), put(n < 0 ? '<' : n > 0 ? '>' : '=');
        }
        say("\n");
    }
}

static void upper_half(const char *locale) {
    F(int, towlower, (int));
    F(int, towupper, (int));
    F(int, _wcsicmp, (const WCHAR *, const WCHAR *));
    F(int, _wcsnicmp, (const WCHAR *, const WCHAR *, size_t));
    if (!to_locale(locale))
        return;
    say("lower and upper:");
    for (int c = 0x80; c < 0x250; c++) {
        int l = towlower(c) & 0xffff, u = towupper(c) & 0xffff;
        if (l != c)
            put(' '), unit((unsigned)c), put('>'), unit((unsigned)l);
        if (u != c)
            put(' '), unit((unsigned)c), put('<'), unit((unsigned)u);
    }
    say("\nwithout case:");
    for (int c = 0x80; c < 0x250; c++) {
        WCHAR one[2] = {(WCHAR)c, 0}, none[2] = {0};
        int v = _wcsicmp(one, none), n = _wcsnicmp(one, none, 1);
        if (v != c || n != c)
            put(' '), unit((unsigned)c), put('='), unit((unsigned)v & 0xffff), put('/'), unit((unsigned)n & 0xffff);
    }
    say("\n");
}
static void case_in_utf8(void) { upper_half(".UTF8"); }
static void case_in_1252(void) { upper_half(".1252"); }
static void case_in_english(void) { upper_half("en-US.UTF-8"); }

/// Bytes that are no UTF-8, in place.
static void bad_utf8(void) {
    F(char *, _strlwr, (char *));
    F(char *, _strupr, (char *));
    F(int, _strlwr_s, (char *, size_t));
    F(int, _strupr_s, (char *, size_t));
    F(size_t, strxfrm, (char *, const char *, size_t));
    F(size_t, wcsxfrm, (WCHAR *, const WCHAR *, size_t));
    F(int, strcoll, (const char *, const char *));
    F(int, _strncoll, (const char *, const char *, size_t));
    static const char *const locales[] = {"C", ".UTF8", ".1252"};
    for (int l = 0; l < 3; l++) {
        if (!to_locale(locales[l]))
            continue;
        static const char *const texts[] = {"aB\xc3\x84zZ", "aB\xc3zZ", "aB\xc3", "\xc3", "aB"};
        for (int i = 0; i < 5; i++) {
            const char *t = texts[i];
            say("text "), number(i), say("\n");
            LEAVES(t, AT(_strlwr(halves_of)));
            LEAVES(t, AT(_strupr(halves_of)));
            LEAVES(t, _strlwr_s(halves_of, 20));
            LEAVES(t, _strupr_s(halves_of, 20));
            LEAVES(t, _strupr_s(halves_of, 2));
            LEAVES("pQ", (int)strxfrm(halves_of, t, 12));
            LEAVES("pQ", (int)strxfrm(halves_of, t, 2));
            LEAVES("pQ", (int)strxfrm(0, t, 0));
            ASK("strcoll with nothing", strcoll(t, ""));
            ASK("strcoll of nothing", strcoll("", t));
            ASK("_strncoll with nothing", _strncoll(t, "", 5));
            ASK("_strncoll none", _strncoll(t, "a", 0));
        }
        for (int size = 0; size < 24; size += size < 14 ? 1 : 5) {
            put_in("pQrstuvwxyz");
            ASK("wcsxfrm", (int)wcsxfrm((WCHAR *)halves_of, L"a-B", (size_t)size));
            bytes(halves_of, 12);
        }
    }
}

#ifndef THIRTEENTH_ROUND
void entry(void) {
    be_the_child();
    static const PART parts[] = {the_error_texts, values_of_comparisons, infinities,      overflows, half_characters,
                                 case_in_utf8,    case_in_1252,          case_in_english, bad_utf8};
    in_children(parts, 9, 11);
}
#endif
