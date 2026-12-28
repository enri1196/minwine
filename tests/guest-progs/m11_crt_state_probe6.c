// level: kernel32-only
// cflags: -fno-builtin
//
// The sixth round of m11_crt_state_probe (D1463): what ucrtbase.dll and msvcrt.dll do
// - with characters of two, three and four bytes in scanf's wide conversions, how much of
//   the input they take, and with a set (%[) that has a size prefix;
// - with the width and precision of %ls and %hs where characters have more bytes than one;
// - with a buffer that is too small when a character ends printf early;
// - with surrogate pairs and halves on wide streams in UTF-8 and in code page 1252;
// - in _mbsnset, _mbsnbset and their _s forms with every count, in code page 932;
// - with a month out of range in the last years;
// - with a character that the text cuts;
// - with getenv_s without a buffer.
// It only observes. Its files are its own, in the current directory, and are gone
// after it.
#define SIXTH_ROUND
#include "m11_crt_state_probe5.c"

static int to_locale(const char *locale) {
    F(const char *, setlocale, (int, const char *));
    if (!setlocale(0, locale))
        return 0;
    say("in "), say(locale), say("\n");
    return 1;
}

static int length_of(const char *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

static int scan_narrow(unsigned long long options, const char *text, const char *format, ...) {
    F(int, vsscanf, (const char *, const char *, VA));
    F(int, __stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, VA));
    F(int, _snscanf, (const char *, size_t, const char *, ...));
    VA va;
    __builtin_va_start(va, format);
    int n;
    if (ucrt)
        n = __stdio_common_vsscanf(options, text, (size_t)-1, format, 0, va);
    else {
        void *a = __builtin_va_arg(va, void *), *b = __builtin_va_arg(va, void *);
        F(int, sscanf, (const char *, const char *, ...));
        n = sscanf(text, format, a, b);
    }
    __builtin_va_end(va);
    (void)vsscanf, (void)_snscanf;
    return n;
}

static int scan_wide(unsigned long long options, const WCHAR *text, const WCHAR *format, void *a, void *b) {
    F(int, swscanf, (const WCHAR *, const WCHAR *, ...));
    F(int, __stdio_common_vswscanf, (unsigned long long, const WCHAR *, size_t, const WCHAR *, void *, VA));
    struct {
        void *a, *b;
    } args = {a, b};
    return ucrt ? __stdio_common_vswscanf(options, text, (size_t)-1, format, 0, (void *)&args) : swscanf(text, format, a, b);
}

// ----------------------------------------------------------------------- scanf

static void taken(void) {
    static const char *const locales[] = {".UTF-8", ".932", ".1252"};
    static const char *const texts[] = {"\xe2\x82\xacz1",         "\xf0\x9f\x98\x80z1", "\xc3z1", "\xc3",     "\xe2\x82", "\xe2\x82z1",
                                        "\xc3\xa9\xc3\xa9\xc3\xa9", "\x82\xa0z1",         "\x82",   "\x82 z1", "\xff\xc3\xa9z1", "\xc3 z1"};
    static const char *const forms[] = {"%lc%n", "%2lc%n", "%3lc%n", "%ls%n", "%2ls%n", "%l[^z]%n", "%*lc%n", "%lc%lc"};
    for (int l = 0; l < 3; l++) {
        if (!to_locale(locales[l]))
            continue;
        for (int t = 0; t < 12; t++)
            for (int k = 0; k < 8; k++) {
                WCHAR w[8];
                int n = -9;
                for (int i = 0; i < 8; i++)
                    w[i] = 0xEEEE;
                say("with"), bytes(texts[t], length_of(texts[t])), say("  "), say(forms[k]), say("\n");
                void *a = k == 6 ? (void *)&n : (void *)w, *b = k == 7 ? (void *)(w + 4) : (void *)&n;
                ASK("  sscanf", scan_narrow(0, texts[t], forms[k], a, b));
                w[7] = 0;
                wide(w);
                say("  takes "), number(n), say("\n");
            }
    }
}

static void sets(void) {
    static const char *const forms[] = {"%h[^z]", "%[^z]",  "%l[^z]", "%w[^z]", "%h[ab]", "%hh[ab]", "%5h[^z]", "%h[a-c]",
                                        "%hs",    "%hS",    "%hC",    "%S",     "%C",     "%s",      "%c",      "%ll[ab]",
                                        "%I[ab]", "%L[ab]", "%*h[ab]"};
    static const WCHAR text[] = {'a', 'b', 'z', '1', 0};
    for (unsigned long long options = 0; options < 3; options += 2)
        for (int k = 0; k < 19; k++) {
            WCHAR f[12];
            char b[16];
            int n = -9, i = 0;
            for (; forms[k][i]; i++)
                f[i] = (WCHAR)forms[k][i];
            f[i++] = '%', f[i++] = 'n', f[i] = 0;
            say("with "), say(forms[k]), say(" and "), number((long long)options), say("\n");
            for (i = 0; i < 16; i++)
                b[i] = '#';
            ASK("  swscanf", scan_wide(options, text, f, forms[k][1] == '*' ? (void *)&n : b, &n));
            bytes(b, 10), say("  takes "), number(n), say("\n");
            for (i = 0; i < 16; i++)
                b[i] = '#';
            n = -9;
            if (k < 8) {
                ASK("  sscanf", scan_narrow(options, "abz1", forms[k], b, &n));
                bytes(b, 10);
            }
        }
}

// ---------------------------------------------------------------------- printf

static void printed(unsigned long long options, int secure, size_t size, const char *format, void *arg) {
    F(int, __stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vsprintf_s, (unsigned long long, char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vsnprintf_s, (unsigned long long, char *, size_t, size_t, const char *, void *, VA));
    F(int, _vsnprintf, (char *, size_t, const char *, VA));
    F(int, _vsnprintf_s, (char *, size_t, size_t, const char *, VA));
    F(int, vsprintf, (char *, const char *, VA));
    struct {
        void *a, *b;
    } args = {arg, 0};
    char out[24];
    for (int i = 0; i < 24; i++)
        out[i] = '#';
    void *va = &args;
    say("  "), say(format), say(" size "), number((long long)size), say(" options "), number((long long)options), say("\n");
    if (secure == 2)
        ASK("  _TRUNCATE", ucrt ? __stdio_common_vsnprintf_s(options, out, size, (size_t)-1, format, 0, va)
                                : _vsnprintf_s(out, size, (size_t)-1, format, va));
    else if (secure)
        ASK("  _s", ucrt ? __stdio_common_vsprintf_s(options, out, size, format, 0, va) : _vsnprintf_s(out, size, size, format, va));
    else
        ASK("  plain", ucrt         ? __stdio_common_vsprintf(options, out, size, format, 0, va)
                       : size == 24 ? vsprintf(out, format, va)
                                    : _vsnprintf(out, size, format, va));
    bytes(out, 14);
}

static void widths(void) {
    static const char *const forms[] = {"<%.1ls>", "<%.2ls>", "<%.3ls>", "<%.4ls>", "<%6ls>", "<%-6ls>", "<%5.2ls>", "<%lc>", "<%5lc>"};
    static const WCHAR texts[][5] = {{0xE9, 0x20AC, 'x'}, {'a', 0xD83D, 0xDE00, 'x'}, {'a', 0xDE00, 0xD83D, 'x'}};
    static const char *const narrow[] = {"\xc3\xa9x\xc3\xa9", "x\xc3", "x\x80y", "\xe2\x82\xacx", "\xf0\x9f\x98\x80x"};
    static const char *const wide_forms_[] = {"<%hs>", "<%5hs>", "<%-5hs>", "<%.1hs>", "<%.2hs>", "<%.3hs>", "<%5.2hs>", "<%5hc>"};
    F(int, __stdio_common_vswprintf, (unsigned long long, WCHAR *, size_t, const WCHAR *, void *, VA));
    F(int, _vsnwprintf, (WCHAR *, size_t, const WCHAR *, VA));
    for (int l = 2; l >= 1; l--) {
        if (!in_locale(l))
            continue;
        for (int t = 0; t < 5; t++) {
            say("with text "), number(t), say("\n");
            for (int k = 0; k < 9 && t < 3; k++)
                if (k < 7)
                    printed(1, 0, 24, forms[k], (void *)texts[t]);
                else if (t == 0)
                    printed(1, 0, 24, forms[k], (void *)(size_t)texts[t][0]);
            for (int k = 0; k < 8; k++) {
                WCHAR f[12] = {0}, out[16];
                struct {
                    void *a, *b;
                } args = {k == 7 ? (void *)(size_t)(unsigned char)narrow[t][0] : (void *)narrow[t], 0};
                for (int i = 0; wide_forms_[k][i]; i++)
                    f[i] = (WCHAR)wide_forms_[k][i];
                for (int i = 0; i < 16; i++)
                    out[i] = '#';
                say("  "), say(wide_forms_[k]), say("\n");
                ASK("  wide", ucrt ? __stdio_common_vswprintf(1, out, 16, f, 0, (void *)&args) : _vsnwprintf(out, 16, f, (void *)&args));
                out[13] = 0;
                wide(out);
            }
        }
    }
}

static void ends_early(void) {
    static const WCHAR text[] = {'a', 'b', 0x20AC, 'c', 0};
    in_locale(0);
    for (int secure = 0; secure < 3; secure++)
        for (unsigned long long options = 0; options < (ucrt && !secure ? 3 : 1); options++)
            for (size_t size = 1; size < 25; size = size == 6 ? 24 : size + 1)
                printed(options, secure, size, "<%ls>", (void *)text);
    // A specification there is none of.
    for (int secure = 0; secure < 3; secure++)
        for (unsigned long long options = 0; options < (ucrt && !secure ? 3 : 1); options++)
            printed(options, secure, 24, "ab%y", 0);
}

// --------------------------------------------------------------------- streams

static void halves(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, ferror, (void *));
    F(int, fflush, (void *));
    F(int, setvbuf, (void *, char *, int, size_t));
    F(WCHAR, fputwc, (WCHAR, void *));
    F(WCHAR, fgetwc, (void *));
    F(int, fputws, (const WCHAR *, void *));
    F(WCHAR *, fgetws, (WCHAR *, int, void *));
    F(WCHAR, ungetwc, (WCHAR, void *));
    static const WCHAR texts[][6] = {
        {'a', 0xD83D, 0xDE00, 'b'}, {'a', 0xD83D, 'b'}, {'a', 0xDE00, 'b'}, {'a', 0xDE00, 0xD83D, 'b'}, {'a', 0xD83D, 0xD83D, 0xDE00}, {'a', 0x0436, 0x20AC, 'b'}};
    static const WCHAR string[] = {'%', 's', 0}, wide_string[] = {'%', 'l', 's', 0};
    for (int l = 2; l >= 0; l--) {
        if (!in_locale(l))
            continue;
        for (int t = 0; t < 6; t++)
            for (int k = 0; k < 5; k++) {
                struct {
                    const void *a, *b;
                } args = {texts[t], 0};
                (void)string;
                void *f = fopen(name, "w");
                say("with text "), number(t), say("\n");
                if (k == 4)
                    setvbuf(f, 0, 4, 0), say("  without a buffer\n");
                if (k == 0)
                    for (int i = 0; texts[t][i]; i++)
                        ASK("  fputwc", fputwc(texts[t][i], f));
                else if (k == 1 || k == 4)
                    ASK("  fputws", fputws(texts[t], f));
                else if (k == 2)
                    ASK("  as the format", to_stream(0, f, texts[t], 0, &args));
                else
                    ASK("  %ls", to_stream(0, f, wide_string, 0, &args));
                ASK("  fflush", fflush(f));
                say("  error "), number(ferror(f) != 0), say("\n");
                fclose(f);
                holds("  the file", name);
            }
        static const char *const in[] = {"a\xf0\x9f\x98\x80" "b", "a\xe2\x82\xac" "b", "a\xe2\x82", "a\xff" "b", "a\xc3" "b"};
        for (int t = 0; t < 5; t++) {
            WCHAR w[16];
            make(name, in[t], length_of(in[t]));
            say("reading text "), number(t), say("\n");
            void *f = fopen(name, "r");
            for (int i = 0; i < 6; i++)
                ASK("  fgetwc", fgetwc(f));
            say("  error "), number(ferror(f) != 0), say("\n");
            fclose(f);
            for (int i = 0; i < 16; i++)
                w[i] = '#';
            f = fopen(name, "r");
            ASK("  fgetws", OK(fgetws(w, 12, f)));
            w[12] = 0;
            wide(w);
            ASK("  again", OK(fgetws(w, 12, f)));
            fclose(f);
            f = fopen(name, "r");
            ASK("  ungetwc", ungetwc(0x20AC, f));
            ASK("  fgetwc", fgetwc(f));
            ASK("  ungetwc", ungetwc(0xD83D, f));
            ASK("  fgetwc", fgetwc(f));
            fclose(f);
        }
    }
}

// ------------------------------------------------------------------- multibyte

static void counts(void) {
    F(int, _setmbcp, (int));
    F(unsigned char *, _mbsnset, (unsigned char *, unsigned, size_t));
    F(unsigned char *, _mbsnbset, (unsigned char *, unsigned, size_t));
    F(int, _mbsset_s, (unsigned char *, size_t, unsigned));
    F(int, _mbsnset_s, (unsigned char *, size_t, unsigned, size_t));
    F(int, _mbsnbset_s, (unsigned char *, size_t, unsigned, size_t));
    static const unsigned with[] = {'*', 0x815C, 0x81, 0x8120, 0x4142, 0x8100, 0};
    static const unsigned char given[][8] = {{'a', 0x81, 0x5C, 'b', 0x81, 0x5C, 0}, {0x81, 0x5C, 'a', 0x81, 0x5C, 'b', '\\', 0}};
    _setmbcp(932);
    for (int t = 0; t < 2; t++)
        for (int k = 0; k < 7; k++) {
            say("text "), number(t), say(" with "), number(with[k]), say("\n");
            for (int f = 0; f < 5; f++)
                for (size_t n = 0; n < (f == 4 ? 1 : 9); n++) {
                    unsigned char b[10];
                    for (int i = 0; i < 10; i++)
                        b[i] = i < 8 ? given[t][i] : '#';
                    say("  count "), number((long long)n), say("\n");
                    if (f == 0)
                        ASK("  _mbsnset", OK(_mbsnset(b, with[k], n)));
                    else if (f == 1)
                        ASK("  _mbsnbset", OK(_mbsnbset(b, with[k], n)));
                    else if (f == 2 && _mbsnset_s)
                        ASK("  _mbsnset_s", _mbsnset_s(b, 10, with[k], n));
                    else if (f == 3 && _mbsnbset_s)
                        ASK("  _mbsnbset_s", _mbsnbset_s(b, 10, with[k], n));
                    else if (f == 4 && _mbsset_s)
                        ASK("  _mbsset_s", _mbsset_s(b, 10, with[k]));
                    bytes((char *)b, 10);
                }
        }
    // A text that ends in a lead byte.
    for (int k = 0; k < 2; k++)
        for (size_t n = 1; n < 4; n++) {
            unsigned char b[10] = {'a', 0x81, 0, '#', '#', '#', '#', '#', '#', '#'};
            say("cut, count "), number((long long)n), say(" with "), number(with[k]), say("\n");
            ASK("  _mbsnset", OK(_mbsnset(b, with[k], n)));
            bytes((char *)b, 10);
        }
    _setmbcp(0);
}

// ----------------------------------------------------------------------- times

static void last_years(void) {
    F(long long, _mkgmtime64, (TM *));
    F(long long, _mktime64, (TM *));
    F(int, _mktime32, (TM *));
    F(int, _mkgmtime32, (TM *));
    static const int years[] = {1099, 1100, 1101, 1102, 1103, 136, 137, 138, 139, 140, 141, 69, 70, 71};
    static const int months[] = {-26, -14, -12, -1, 11, 12, 14, 26};
    for (int i = 0; i < 14; i++)
        for (int m = 0; m < 8; m++) {
            const TM given = {0, 0, 0, 2, months[m], years[i]};
            TM t = given;
            say("from"), a_time(&t);
            for (int k = 0; k < 4; k++) {
                t = given;
                if (k == 0 && (i < 5 || i > 10))
                    ASK("_mktime64", _mktime64(&t));
                else if (k == 1 && (i < 5 || i > 10) && _mkgmtime64)
                    ASK("_mkgmtime64", _mkgmtime64(&t));
                else if (k == 2 && i > 4 && _mktime32)
                    ASK("_mktime32", _mktime32(&t));
                else if (k == 3 && i > 4 && _mkgmtime32)
                    ASK("_mkgmtime32", _mkgmtime32(&t));
                else
                    continue;
                a_time(&t);
            }
        }
}

// ------------------------------------------------------------------ characters

static void cut(void) {
    F(int, mbtowc, (WCHAR *, const char *, size_t));
    F(int, mblen, (const char *, size_t));
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(int, mbstowcs_s, (size_t *, WCHAR *, size_t, const char *, size_t));
    F(size_t, mbrtowc, (WCHAR *, const char *, size_t, void *));
    static const char *const texts[] = {"\xc3", "\xe2\x82", "\xe2\x82\xac", "\xc3z", "\xe2z", "\xe2\x82z", "\xf0\x9f\x98", "\xf0\x9f\x98\x80", "\x80", "\xc0\x80", "\xed\xa0\xbd", "\xf5\x80\x80\x80"};
    for (int l = 1; l < 3; l++) {
        if (!in_locale(l))
            continue;
        for (int t = 0; t < 12; t++) {
            say("text "), bytes(texts[t], length_of(texts[t]));
            for (size_t n = 0; n < 6; n++) {
                WCHAR to = 0xEEEE;
                say("  max "), number((long long)n), say("\n");
                ASK("  mbtowc", mbtowc(&to, texts[t], n));
                say("  "), unit(to), say("\n");
                ASK("  mblen", mblen(texts[t], n));
            }
            WCHAR w[8] = {'#', '#', '#', '#', '#', '#', '#', 0};
            size_t got = 99;
            ASK("  mbstowcs", mbstowcs(w, texts[t], 6));
            wide(w);
            ASK("  mbstowcs measures", mbstowcs(0, texts[t], 0));
            if (mbstowcs_s) {
                ASK("  mbstowcs_s", mbstowcs_s(&got, w, 6, texts[t], (size_t)-1));
                say("  gives "), number((long long)got), say("\n");
            }
            if (mbrtowc) {
                unsigned state[2] = {0};
                WCHAR to = 0xEEEE;
                ASK("  mbrtowc", mbrtowc(&to, texts[t], (size_t)length_of(texts[t]), state));
                say("  "), unit(to), say("\n");
            }
        }
    }
}

static void without_a_buffer(void) {
    F(int, getenv_s, (size_t *, char *, size_t, const char *));
    F(int, _wgetenv_s, (size_t *, WCHAR *, size_t, const WCHAR *));
    F(int, _putenv, (const char *));
    static const WCHAR abc[] = {'M', '1', '1', 'X', 0};
    _putenv("M11X=value");
    char b[8] = "######";
    WCHAR w[8] = {'#', '#'};
    for (int buffer = 0; buffer < 2; buffer++)
        for (int size = 0; size < 7; size += 3)
            for (int named = 0; named < 3; named++) {
                size_t n = 99;
                say(buffer ? "a buffer" : "no buffer"), say(" of "), number(size), say(named == 2 ? " none such" : named ? " a name" : " no name"), say("\n");
                b[0] = '#', w[0] = '#';
                if (getenv_s) {
                    ASK("  getenv_s", getenv_s(&n, buffer ? b : 0, (size_t)size, named == 2 ? "M11Y" : named ? "M11X" : 0));
                    say("  n "), number((long long)n), bytes(b, 2);
                }
                n = 99;
                ASK("  _wgetenv_s", _wgetenv_s(&n, buffer ? w : 0, (size_t)size, named == 2 ? abc + 1 : named ? abc : 0));
                say("  n "), number((long long)n), put(' '), unit(w[0]), say("\n");
            }
    ASK("getenv_s without n", _wgetenv_s(0, w, 8, abc));
    _putenv("M11X=");
}

void sixth_round(void) {
    static const PART parts[] = {taken, sets, widths, ends_early, halves, counts, last_years, cut, without_a_buffer};
    in_children(parts, 9, 9);
}

#ifndef SEVENTH_ROUND
void entry(void) { sixth_round(); }
#endif
