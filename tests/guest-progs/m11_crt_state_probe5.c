// level: kernel32-only
// cflags: -fno-builtin
//
// The fifth round of m11_crt_state_probe (D1463): what ucrtbase.dll and msvcrt.dll do
// - with a character that the locale has not, in printf, to a stream and to a string, in
//   fputwc and fputws, and in the functions that convert one character;
// - with a byte past 127 in scanf's wide conversions;
// - with getenv_s and its like without a name, and when the operating-system twins first
//   use their wide environment;
// - with a number past one byte in the multibyte functions, by code page 0 and 932;
// - with error texts in every size from 7 units, and at the end with fewer;
// - with a month out of range in years far ahead;
// - when setlocale is given another name of the locale that is there.
// It only observes. Its files are its own, in the current directory, and are gone
// after it.
#define FOURTH_ROUND
#include "m11_crt_state_probe3.c"

static const char *const in_locales[] = {"C", ".1252", ".UTF-8"};
static const WCHAR others[] = {0x20AC, 0x0436, 0xD83D};

/// Sets the locale of the program's state and of the operating system's.
static int in_locale(int i) {
    F(const char *, setlocale, (int, const char *));
    F(const char *, _o_setlocale, (int, const char *));
    if (!setlocale(0, in_locales[i]) || (_o_setlocale && !_o_setlocale(0, in_locales[i])))
        return 0;
    say("in "), say(in_locales[i]), say("\n");
    return 1;
}

static void narrow_format(const WCHAR *format) {
    say("  \"");
    for (; *format; format++)
        put(*format < 128 ? (char)*format : '*');
    say("\"\n");
}

typedef __builtin_va_list VA;

/// `format` with the arguments at `va` to `f`, by the state's or the twin's function.
static int to_stream(int twin, void *f, const WCHAR *w, const char *n, void *va) {
    if (ucrt) {
        F(int, __stdio_common_vfwprintf, (unsigned long long, void *, const WCHAR *, void *, VA));
        F(int, _o___stdio_common_vfwprintf, (unsigned long long, void *, const WCHAR *, void *, VA));
        F(int, __stdio_common_vfprintf, (unsigned long long, void *, const char *, void *, VA));
        F(int, _o___stdio_common_vfprintf, (unsigned long long, void *, const char *, void *, VA));
        if (w)
            return (twin ? _o___stdio_common_vfwprintf : __stdio_common_vfwprintf)(0, f, w, 0, va);
        return (twin ? _o___stdio_common_vfprintf : __stdio_common_vfprintf)(0, f, n, 0, va);
    }
    F(int, vfwprintf, (void *, const WCHAR *, VA));
    F(int, vfprintf, (void *, const char *, VA));
    return w ? vfwprintf(f, w, va) : vfprintf(f, n, va);
}

static const WCHAR wide_formats[][8] = {{'<', '%', 'l', 'c', '>'}, {'<', '%', 'l', 's', '>'}, {'<', '%', '5', 'l', 'c', '>'}, {'<', 0, '>'}};
static const char *const narrow_formats[] = {"<%lc>", "<%5lc>", "<%-5lc>", "<%ls>", "<%5ls>", "<%.1ls>"};

static void to_streams(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, ferror, (void *));
    F(int, setvbuf, (void *, char *, int, size_t));
    F(WCHAR, fputwc, (WCHAR, void *));
    F(int, fputws, (const WCHAR *, void *));
    F(WCHAR, _o_fputwc, (WCHAR, void *));
    F(int, _o_fputws, (const WCHAR *, void *));
    for (int l = 0; l < 3; l++) {
        if (!in_locale(l))
            continue;
        for (int c = 0; c < 3; c++)
            for (int twin = 0; twin <= ucrt; twin++) {
                WCHAR chars[] = {'x', others[c], 'y', 0};
                say(twin ? "the twin with " : "with "), unit(others[c]), say("\n");
                for (int k = 0; k < 13; k++) {
                    WCHAR w[8] = {0};
                    int is_wide = k < 5;
                    int form = k == 4 ? 0 : k;
                    struct {
                        void *a, *b;
                    } args = {(void *)(size_t)others[c], 0};
                    void *f = fopen(name, "w");
                    if (k == 4)
                        setvbuf(f, 0, 4, 0), say("  without a buffer\n");
                    if (is_wide) {
                        for (int i = 0; i < 7; i++)
                            w[i] = wide_formats[form][i];
                        if (form == 3)
                            w[1] = others[c], w[2] = '>';
                        if (form == 1)
                            args.a = chars;
                        narrow_format(w);
                        ASK("  vfwprintf", to_stream(twin, f, w, 0, &args));
                    } else if (k < 11) {
                        if (k - 5 > 2)
                            args.a = chars;
                        say("  "), say(narrow_formats[k - 5]), say("\n");
                        ASK("  vfprintf", to_stream(twin, f, 0, narrow_formats[k - 5], &args));
                    } else if (k == 11)
                        ASK("  fputwc", (twin ? _o_fputwc : fputwc)(others[c], f));
                    else
                        ASK("  fputws", (twin ? _o_fputws : fputws)(chars, f));
                    say("  error "), number(ferror(f) != 0), say("\n");
                    fclose(f);
                    holds("  the file", name);
                }
            }
    }
}

static void to_strings(void) {
    F(int, _vsnprintf, (char *, size_t, const char *, VA));
    F(int, _vsnwprintf, (WCHAR *, size_t, const WCHAR *, VA));
    F(int, vsprintf_s, (char *, size_t, const char *, VA));
    F(int, __stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vsprintf_s, (unsigned long long, char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vswprintf, (unsigned long long, WCHAR *, size_t, const WCHAR *, void *, VA));
    static const WCHAR forms[][8] = {{'<', '%', 'h', 'c', '>'}, {'<', '%', 'h', 's', '>'}, {'<', '%', '5', 'h', 'c', '>'}};
    for (int l = 0; l < 3; l++) {
        if (!in_locale(l))
            continue;
        for (int c = 0; c < 3; c++) {
            WCHAR chars[] = {'x', others[c], 'y', 0};
            say("with "), unit(others[c]), say("\n");
            for (int k = 0; k < 6; k++) {
                struct {
                    void *a, *b;
                } args = {k > 2 ? (void *)chars : (void *)(size_t)others[c], 0};
                char out[16] = "###############";
                say("  "), say(narrow_formats[k]), say("\n");
                ASK("  vsprintf", ucrt ? __stdio_common_vsprintf(1, out, 16, narrow_formats[k], 0, (void *)&args)
                                       : _vsnprintf(out, 16, narrow_formats[k], (void *)&args));
                bytes(out, 12);
                for (int i = 0; i < 16; i++)
                    out[i] = '#';
                if (ucrt || vsprintf_s)
                    ASK("  vsprintf_s", ucrt ? __stdio_common_vsprintf_s(0, out, 16, narrow_formats[k], 0, (void *)&args)
                                         : vsprintf_s(out, 16, narrow_formats[k], (void *)&args));
                bytes(out, 12);
            }
        }
        static const char *const texts[] = {"x\x80y", "x\xe4y", "x\xc3"};
        for (int c = 0; c < 3; c++)
            for (int k = 0; k < 3; k++) {
                struct {
                    void *a, *b;
                } args = {k == 1 ? (void *)texts[c] : (void *)(size_t)(unsigned char)texts[c][1], 0};
                WCHAR out[16];
                for (int i = 0; i < 16; i++)
                    out[i] = '#';
                say("  with "), unit((unsigned char)texts[c][1]), narrow_format(forms[k]);
                ASK("  vswprintf", ucrt ? __stdio_common_vswprintf(1, out, 16, forms[k], 0, (void *)&args)
                                        : _vsnwprintf(out, 16, forms[k], (void *)&args));
                out[8] = 0;
                wide(out);
            }
    }
}

static void to_scan(void) {
    F(int, sscanf, (const char *, const char *, ...));
    F(int, swscanf, (const WCHAR *, const WCHAR *, ...));
    F(int, __stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vswscanf, (unsigned long long, const WCHAR *, size_t, const WCHAR *, void *, VA));
    static const char *const texts[] = {"\x80\xe4z", "\xc3\xa9z", "\xff z"};
    static const char *const forms[] = {"%lc", "%2lc", "%ls", "%l[^z]"};
    static const WCHAR wide_texts[][4] = {{0x80, 0xe4, 'z'}, {0x20AC, 0x0436, 'z'}, {'a', 0x0436, 'z'}};
    static const WCHAR wide_forms[][8] = {{'%', 'h', 'c'}, {'%', '2', 'h', 'c'}, {'%', 'h', 's'}, {'%', 'h', '[', '^', 'z', ']'}};
    for (int l = 0; l < 3; l++) {
        if (!in_locale(l))
            continue;
        for (int t = 0; t < 3; t++)
            for (int k = 0; k < 4; k++) {
                WCHAR w[8];
                char b[16];
                struct {
                    void *a, *b;
                } args = {w, 0};
                for (int i = 0; i < 16; i++)
                    w[i / 2] = 0xEEEE, b[i] = '#';
                bytes(texts[t], 3), say("  "), say(forms[k]), say("\n");
                ASK("  sscanf", ucrt ? __stdio_common_vsscanf(0, texts[t], (size_t)-1, forms[k], 0, (void *)&args)
                                     : sscanf(texts[t], forms[k], w));
                w[7] = 0;
                wide(w);
                args.a = b;
                wide(wide_texts[t]), narrow_format(wide_forms[k]);
                ASK("  swscanf", ucrt ? __stdio_common_vswscanf(0, wide_texts[t], (size_t)-1, wide_forms[k], 0, (void *)&args)
                                      : swscanf(wide_texts[t], wide_forms[k], b));
                bytes(b, 8);
            }
    }
}

static void one_character(void) {
    F(int, wctob, (WCHAR));
    F(WCHAR, btowc, (int));
    F(int, wctomb, (char *, WCHAR));
    F(int, wctomb_s, (int *, char *, size_t, WCHAR));
    F(size_t, wcrtomb, (char *, WCHAR, void *));
    F(int, wcrtomb_s, (size_t *, char *, size_t, WCHAR, void *));
    F(int, mbtowc, (WCHAR *, const char *, size_t));
    static const WCHAR chars[] = {'a', 0x80, 0xE9, 0x20AC, 0x0436, 0xD83D, 0, 0xFF, 0xFFFF};
    static const int single[] = {'a', 0x80, 0x81, 0xE4, 0xFF, 0, -1, 256};
    for (int l = 0; l < 3; l++) {
        if (!in_locale(l))
            continue;
        for (int c = 0; c < 9; c++) {
            say("character "), unit(chars[c]), say("\n");
            char b[8] = "#######";
            if (wctob)
                ASK("  wctob", wctob(chars[c]));
            ASK("  wctomb", wctomb(b, chars[c]));
            bytes(b, 5);
            for (int size = 0; size < 5; size += size + 1) {
                int got = 99;
                size_t n = 99;
                say("  size "), number(size), say("\n");
                for (int i = 0; i < 8; i++)
                    b[i] = '#';
                if (wctomb_s) {
                    ASK("  wctomb_s", wctomb_s(&got, b, (size_t)size, chars[c]));
                    say("  gives "), number(got), bytes(b, 5);
                }
                for (int i = 0; i < 8; i++)
                    b[i] = '#';
                if (wcrtomb_s) {
                    ASK("  wcrtomb_s", wcrtomb_s(&n, b, (size_t)size, chars[c], 0));
                    say("  gives "), number((long long)n), bytes(b, 5);
                }
            }
            if (wcrtomb)
                ASK("  wcrtomb", wcrtomb(b, chars[c], 0));
        }
        for (int c = 0; c < 8; c++) {
            char from[2] = {(char)single[c], 0};
            WCHAR to = 0xEEEE;
            say("byte "), number(single[c]), say("\n");
            if (btowc)
                ASK("  btowc", btowc(single[c]));
            ASK("  mbtowc", mbtowc(&to, from, 1));
            say("  "), unit(to), say("\n");
        }
    }
}

static void without_a_name(void) {
    F(int, getenv_s, (size_t *, char *, size_t, const char *));
    F(int, _wgetenv_s, (size_t *, WCHAR *, size_t, const WCHAR *));
    F(int, _dupenv_s, (char **, size_t *, const char *));
    F(int, _wdupenv_s, (WCHAR **, size_t *, const WCHAR *));
    F(char *, getenv, (const char *));
    F(WCHAR *, _wgetenv, (const WCHAR *));
    static const WCHAR no_text[] = {0};
    char b[32] = "#######";
    WCHAR w[32] = {'#', '#'};
    char *p = (char *)1;
    WCHAR *q = (WCHAR *)1;
    for (int size = 0; size < 9; size += 8) {
        size_t n = 99;
        say("size "), number(size), say("\n");
        if (getenv_s) {
            ASK("getenv_s of NULL", getenv_s(&n, b, (size_t)size, 0));
            say("  n "), number((long long)n), bytes(b, 2);
        }
        n = 99, b[0] = '#';
        if (getenv_s) {
            ASK("getenv_s of no letter", getenv_s(&n, b, (size_t)size, ""));
            say("  n "), number((long long)n), bytes(b, 2);
        }
        n = 99;
        ASK("_wgetenv_s of NULL", _wgetenv_s(&n, w, (size_t)size, 0));
        say("  n "), number((long long)n), put(' '), unit(w[0]), say("\n");
        n = 99, w[0] = '#';
        ASK("_wgetenv_s of no letter", _wgetenv_s(&n, w, (size_t)size, no_text));
        say("  n "), number((long long)n), put(' '), unit(w[0]), say("\n");
    }
    size_t n = 99;
    if (_dupenv_s) {
        ASK("_dupenv_s of NULL", _dupenv_s(&p, &n, 0));
        say("  n "), number((long long)n), say(p ? " kept\n" : " NULL\n");
        n = 99, q = (WCHAR *)1;
        ASK("_wdupenv_s of NULL", _wdupenv_s(&q, &n, 0));
        say("  n "), number((long long)n), say(q ? " kept\n" : " NULL\n");
    }
    ASK("getenv of NULL", OK(getenv(0)));
    ASK("_wgetenv of NULL", OK(_wgetenv(0)));
}

/// The rows of m11_os_twins that Windows does not meet, one by one: the twins' wide
/// environment is first used here.
static void first_use(void) {
    F(int, _putenv, (const char *));
    F(int, _o__putenv, (const char *));
    F(WCHAR *, _o__wgetenv, (const WCHAR *));
    F(char *, _o_getenv, (const char *));
    F(WCHAR *, _wgetenv, (const WCHAR *));
    static const WCHAR a[] = {'M', 'W', 'O', 'S', 'A', 0}, b[] = {'M', 'W', 'O', 'S', 'B', 0}, c[] = {'M', 'W', 'O', 'S', 'C', 0};
    ASK("_putenv A", _putenv("MWOSA=a"));
    ASK("_o__putenv B", _o__putenv("MWOSB=b"));
    SetEnvironmentVariableA("MWOSC", "c");
    ASK("_o__wgetenv A", OK(_o__wgetenv(a)));
    ASK("_o__wgetenv C", OK(_o__wgetenv(c)));
    ASK("_o__wgetenv B", OK(_o__wgetenv(b)));
    ASK("_o_getenv A", OK(_o_getenv("MWOSA")));
    ASK("_o_getenv B", OK(_o_getenv("MWOSB")));
    ASK("_o_getenv C", OK(_o_getenv("MWOSC")));
    ASK("_wgetenv A", OK(_wgetenv(a)));
    ASK("_wgetenv B", OK(_wgetenv(b)));
    ASK("_wgetenv C", OK(_wgetenv(c)));
}

static void multibyte(void) {
    F(int, _setmbcp, (int));
    F(unsigned char *, _mbschr, (const unsigned char *, unsigned));
    F(unsigned char *, _mbsrchr, (const unsigned char *, unsigned));
    F(unsigned char *, _mbsset, (unsigned char *, unsigned));
    F(unsigned char *, _mbsnset, (unsigned char *, unsigned, size_t));
    F(unsigned char *, _mbsnbset, (unsigned char *, unsigned, size_t));
    F(int, _mbsset_s, (unsigned char *, size_t, unsigned));
    F(int, _mbsnbset_s, (unsigned char *, size_t, unsigned, size_t));
    static const unsigned with[] = {0x5C, 0x815C, 0x15C, 0x8100, 0x100, 0x81, 0x1815C, 0};
    static const unsigned char given[] = {'a', 0x81, 0x5C, 'b', 0x81, 0x5C, '\\', 0};
    for (int page = 0; page < 933; page += 932) {
        _setmbcp(page);
        for (int k = 0; k < 8; k++) {
            say("in page "), number(page), say(" with "), number(with[k]), say("\n");
            const unsigned char *found;
            ASK("  _mbschr", OK(found = _mbschr(given, with[k])));
            say("  at "), number(found ? found - given : -1), say("\n");
            ASK("  _mbsrchr", OK(found = _mbsrchr(given, with[k])));
            say("  at "), number(found ? found - given : -1), say("\n");
            for (int f = 0; f < 5; f++) {
                unsigned char b[10];
                for (int i = 0; i < 10; i++)
                    b[i] = i < 8 ? given[i] : '#';
                if (f == 0)
                    ASK("  _mbsset", OK(_mbsset(b, with[k])));
                else if (f == 1)
                    ASK("  _mbsnset 2", OK(_mbsnset(b, with[k], 2)));
                else if (f == 2)
                    ASK("  _mbsnbset 3", OK(_mbsnbset(b, with[k], 3)));
                else if (f == 3 && _mbsset_s)
                    ASK("  _mbsset_s", _mbsset_s(b, 10, with[k]));
                else if (_mbsnbset_s)
                    ASK("  _mbsnbset_s 3", _mbsnbset_s(b, 10, with[k], 3));
                bytes((char *)b, 10);
            }
        }
    }
    _setmbcp(0);
}

static void a_text(const char *b, int units) {
    say("  ");
    for (int i = 0; i < 48; i++)
        put(b[i * units] >= ' ' ? b[i * units] : b[i * units] ? '~' : '.');
    say("\n");
}

static void error_text(size_t n, const char *prefix, const WCHAR *wide_prefix) {
    F(int, _strerror_s, (char *, size_t, const char *));
    F(int, __wcserror_s, (WCHAR *, size_t, const WCHAR *));
    F(int, _wcserror_s, (WCHAR *, size_t, int));
    F(int *, _errno, (void));
    char b[256];
    for (int i = 0; i < 256; i++)
        b[i] = '#';
    say("size "), number((long long)n), say(" with \""), say(prefix), say("\"\n");
    seed(), *_errno() = 2;
    answer("_strerror_s", _strerror_s(b, n, prefix)), a_text(b, 1);
    for (int i = 0; i < 256; i++)
        b[i] = '#';
    seed(), *_errno() = 2;
    answer("__wcserror_s", __wcserror_s((WCHAR *)b, n, wide_prefix)), a_text(b, 2);
    if (prefix)
        return;
    for (int i = 0; i < 256; i++)
        b[i] = '#';
    seed();
    answer("_wcserror_s", _wcserror_s((WCHAR *)b, n, 2)), a_text(b, 2);
}

static void error_texts(void) {
    static const char *const prefixes[] = {0, "", "a", "abc", "abcdefghijklmnopqrstuvwxyz0123456"};
    static const size_t sizes[] = {7, 8, 9, 10, 11, 12, 13, 25, 26, 27, 28, 29, 30, 38, 39, 40, 41, 42, 68, 100};
    for (int p = 0; p < 5; p++)
        for (int i = 0; i < 20; i++) {
            WCHAR w[40] = {0};
            for (int k = 0; prefixes[p] && prefixes[p][k]; k++)
                w[k] = (WCHAR)prefixes[p][k];
            error_text(sizes[i], prefixes[p], prefixes[p] ? w : 0);
        }
    F(const char *, _strerror, (const char *));
    F(const WCHAR *, __wcserror, (const WCHAR *));
    F(int *, _errno, (void));
    static const WCHAR a[] = {'a', 0};
    *_errno() = 2;
    say(dll), put(' '), say(_strerror(0)), say(_strerror("")), say(_strerror("a")), wide(__wcserror(a));
}

/// Of sizes below 7: the first that ends the program is the last line.
static void short_texts(void) {
    static const WCHAR a[] = {'a', 0};
    for (size_t n = 7; n > 0; n--)
        error_text(n, 0, 0);
    for (size_t n = 7; n > 0; n--)
        error_text(n, "a", a);
}

static void shorter_text(void) {
    static const WCHAR none[] = {0};
    for (size_t n = 7; n > 0; n--)
        error_text(n, "", none);
}

static void far_years(void) {
    F(long long, _mkgmtime64, (TM *));
    F(long long, _mktime64, (TM *));
    static const int years[] = {1102, 1103, 1104, 1105, 1200, 1999, 68, 67, -1};
    for (int i = 0; i < 9; i++)
        for (int mon = -14; mon < 15; mon += 28) {
            const TM given = {0, 0, 0, 1, mon, years[i]};
            TM t = given;
            say("from"), a_time(&t);
            ASK("_mktime64", _mktime64(&t));
            a_time(&t);
            t = given;
            if (_mkgmtime64)
                ASK("_mkgmtime64", _mkgmtime64(&t));
            a_time(&t);
        }
}

static void same_locale(void) {
    F(const char *, setlocale, (int, const char *));
    F(WCHAR **, ___lc_locale_name_func, (void));
    static const char *const pairs[][2] = {
        {"english", ""},         {"", "english"},           {".UTF-8", "american.utf8"},    {"american.utf8", ".UTF-8"},
        {"en-US", "english"},    {"english", "en-US"},      {"en-US", "EN-us"},             {"en-US.utf8", ".UTF-8"},
        {"en_US.utf8", "en-US.utf8"}, {"en_US", "en-US"},   {"", ".1252"},                  {"usa", "USA"},
    };
    for (int i = 0; ___lc_locale_name_func && i < 12; i++) {
        setlocale(0, "C");
        for (int k = 0; k < 2; k++) {
            const char *is = setlocale(0, pairs[i][k]);
            put('"'), say(pairs[i][k]), say("\" is "), say(is), put(' ');
            for (const WCHAR *w = is ? ___lc_locale_name_func()[2] : 0; w && *w; w++)
                put((char)*w);
            say("\n");
        }
        // Of one category.
        setlocale(0, "C"), setlocale(4, pairs[i][0]);
        say("  numbers "), say(setlocale(4, pairs[i][1])), put(' ');
        for (const WCHAR *w = ___lc_locale_name_func()[4]; w && *w; w++)
            put((char)*w);
        say("\n");
    }
    setlocale(0, "C");
}

static void last_twins(void) {
    F(void, _o__set_invalid_parameter_handler, (void *));
    F(char *, _o__getdcwd, (int, char *, int));
    F(char *, _getdcwd, (int, char *, int));
    F(char *, _o__ultoa, (unsigned long, char *, int));
    F(WCHAR *, _o__ultow, (unsigned long, WCHAR *, int));
    _o__set_invalid_parameter_handler(os_counting);
    char dir[300], t[80];
    WCHAR tw[80];
    OS("_o__getdcwd of drive 27", OK(_o__getdcwd(27, dir, 300)));
    say("  its handler ran "), number(handled), say(" times\n");
    ASK("_getdcwd of drive 27", OK(_getdcwd(27, dir, 300)));
    say("  its handler ran "), number(calls), say(" times\n");
    OS("_o__ultoa radix 37", OK(_o__ultoa(1234, t, 37)));
    OS("_o__ultow radix 37", OK(_o__ultow(1234, tw, 37)));
}

void fifth_round(void) {
    static const PART parts[] = {to_streams, to_strings,  to_scan,     one_character, without_a_name, multibyte, error_texts,
                                 far_years,  same_locale, short_texts, shorter_text,  first_use,      last_twins};
    in_children(parts, 13, 11);
}

#ifndef SIXTH_ROUND
void entry(void) { fifth_round(); }
#endif
