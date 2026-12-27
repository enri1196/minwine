// level: crt
//
// M11 (D1328): what Learn says of msvcrt's formatted output and input where
// Wine does otherwise, has no such function, or prints nothing to compare.
// Each check names the rule; the program prints how many it made and those
// that failed (self-checking, tests/conformance/m11_b_p19a_learn). Rules that
// Learn does not have are marked (D1328).
#define MORE \
    X(int, _snprintf, (char *, size_t, S, ...)) \
    X(int, _snprintf_c, (char *, size_t, S, ...)) \
    X(int, _snprintf_s, (char *, size_t, size_t, S, ...)) \
    X(int, _snwprintf, (wchar_t *, size_t, W, ...)) \
    X(int, _snwprintf_s, (wchar_t *, size_t, size_t, W, ...)) \
    X(int, _sprintf_l, (char *, S, _locale_t, ...)) \
    X(int, _sprintf_p_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, _sprintf_s_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, _scprintf, (S, ...)) \
    X(int, _scwprintf, (W, ...)) \
    X(int, _scprintf_p_l, (S, _locale_t, ...)) \
    X(int, _scwprintf_p_l, (W, _locale_t, ...)) \
    X(int, _vsprintf_p, (char *, size_t, S, va_list)) \
    X(int, _vswprintf_p_l, (wchar_t *, size_t, W, _locale_t, va_list)) \
    X(int, _vswprintf_l, (wchar_t *, W, _locale_t, va_list)) \
    X(int, vswprintf, (wchar_t *, W, va_list)) \
    X(int, vswprintf_s, (wchar_t *, size_t, W, va_list)) \
    X(int, _vswprintf_c, (wchar_t *, size_t, W, va_list)) \
    X(int, printf, (S, ...)) X(int, _printf_l, (S, _locale_t, ...)) X(int, _printf_p, (S, ...)) \
    X(int, _printf_p_l, (S, _locale_t, ...)) X(int, _printf_s_l, (S, _locale_t, ...)) \
    X(int, _vprintf_l, (S, _locale_t, va_list)) X(int, _vprintf_p, (S, va_list)) \
    X(int, _vprintf_p_l, (S, _locale_t, va_list)) X(int, _vprintf_s_l, (S, _locale_t, va_list)) \
    X(int, _wprintf_p, (W, ...)) X(int, _wprintf_p_l, (W, _locale_t, ...)) X(int, _wprintf_s_l, (W, _locale_t, ...)) \
    X(int, _vwprintf_p, (W, va_list)) X(int, _vwprintf_p_l, (W, _locale_t, va_list)) \
    X(int, _vwprintf_s_l, (W, _locale_t, va_list)) \
    X(int, _fprintf_p, (F *, S, ...)) X(int, _fwprintf_p, (F *, W, ...)) X(int, fwprintf, (F *, W, ...)) \
    X(int, fprintf_s, (F *, S, ...)) \
    X(int, sscanf_s, (S, S, ...)) X(int, _snscanf, (S, size_t, S, ...)) X(int, _snwscanf_s, (W, size_t, W, ...)) \
    X(int, fscanf, (F *, S, ...)) X(int, fwscanf_s, (F *, W, ...)) X(int, scanf, (S, ...))
#include "m11_b_p19a.h"

static int checks, failures;
#define IS(got, want, rule) { \
        long long got_ = (got), want_ = (want); \
        checks++; \
        if (got_ != want_) failures++, printf("WRONG: %s: %lld, not %lld\n", rule, got_, want_); \
    }
#define SAME(got, want, rule) { \
        const char *got_ = (got); \
        checks++; \
        if (strcmp(got_, want)) failures++, printf("WRONG: %s: %s, not %s\n", rule, got_, want); \
    }

#define V(name, params, call) \
    static int v_##name params { \
        va_list ap; \
        va_start(ap, f); \
        int r = p_##name call; \
        va_end(ap); \
        return r; \
    }
V(_vsprintf_p, (char *b, size_t n, S f, ...), (b, n, f, ap))
V(_vswprintf_p_l, (wchar_t *b, size_t n, W f, ...), (b, n, f, NULL, ap))
V(_vswprintf_l, (wchar_t *b, W f, ...), (b, f, NULL, ap))
V(vswprintf, (wchar_t *b, W f, ...), (b, f, ap))
V(vswprintf_s, (wchar_t *b, size_t n, W f, ...), (b, n, f, ap))
V(_vswprintf_c, (wchar_t *b, size_t n, W f, ...), (b, n, f, ap))
V(_vprintf_l, (S f, ...), (f, NULL, ap))
V(_vprintf_p, (S f, ...), (f, ap))
V(_vprintf_p_l, (S f, ...), (f, NULL, ap))
V(_vprintf_s_l, (S f, ...), (f, NULL, ap))
V(_vwprintf_p, (W f, ...), (f, ap))
V(_vwprintf_p_l, (W f, ...), (f, NULL, ap))
V(_vwprintf_s_l, (W f, ...), (f, NULL, ap))

static char b[32];
static wchar_t w[32];

static void room(void) {
    // "_snprintf": "If len < count, len characters are stored, a null-terminator
    // is appended, and len is returned. If len = count, no null-terminator is
    // appended. If len > count, count characters are stored, no
    // null-terminator, and a negative value is returned."
    FILL(b);
    IS(p__snprintf(b, 6, "%s", "abcde"), 5, "_snprintf, len < count");
    SAME(bytes(b, 7), "abcde\\00#", "_snprintf, len < count");
    FILL(b);
    IS(p__snprintf(b, 5, "%s", "abcde"), 5, "_snprintf, len = count");
    SAME(bytes(b, 7), "abcde##", "_snprintf, len = count");
    FILL(b);
    IS(p__snprintf(b, 4, "%s", "abcde") < 0, 1, "_snprintf, len > count");
    SAME(bytes(b, 6), "abcd##", "_snprintf, len > count");
    FILL(w);
    IS(p__snwprintf(w, 4, L"%s", L"abcde") < 0, 1, "_snwprintf, len > count");
    SAME(units(w, 6), "abcd\\2323\\2323", "_snwprintf, len > count");
    IS(p__snwprintf(NULL, 0, L"%d", 1234), 4, "_snwprintf, no buffer: the length");
    // "_snprintf_s": a count that fits; a truncated copy with _TRUNCATE or a
    // smaller count, -1; "if ... count is not _TRUNCATE" and the buffer is too
    // small, the string is emptied and errno is ERANGE.
    FILL(b);
    IS(p__snprintf_s(b, 5, _TRUNCATE, "%s", "abcdefg"), -1, "_snprintf_s, _TRUNCATE");
    SAME(b, "abcd", "_snprintf_s, _TRUNCATE");
    IS(p__snprintf_s(b, 32, 3, "%s", "abcdefg"), -1, "_snprintf_s, a smaller count");
    SAME(b, "abc", "_snprintf_s, a smaller count");
    IS(ERR(p__snprintf_s(b, 5, 6, "%s", "abcdefg")), -1, "_snprintf_s, no room");
    IS(b[0], 0, "_snprintf_s, no room: empty");
    SAME(errname(), "ERANGE", "_snprintf_s, no room");
    IS(p__snwprintf_s(w, 5, _TRUNCATE, L"%s", L"abcdefg"), -1, "_snwprintf_s, _TRUNCATE");
    SAME(units(w, 5), "abcd\\0000", "_snwprintf_s, _TRUNCATE");
    IS(ERR(p__sprintf_s_l(b, 5, "%d", NULL, 12345)), -1, "_sprintf_s_l, no room");
    IS(b[0], 0, "_sprintf_s_l, no room: empty");
    SAME(errname(), "ERANGE", "_sprintf_s_l, no room");
    IS(v_vswprintf_s(w, 6, L"%d", 12345), 5, "vswprintf_s, just enough");
    SAME(units(w, 6), "12345\\0000", "vswprintf_s, just enough");
    // vswprintf has no count here (<wchar.h> of these headers), nor has
    // _vswprintf_l, whose header has one; _vswprintf_c has, and what it could not
    // finish ends in the last unit (run 52106714478), not in the first as
    // _swprintf_c's does (run 51923981536).
    IS(v_vswprintf(w, L"%d-%s", 7, L"x"), 3, "vswprintf");
    SAME(units(w, 4), "7-x\\0000", "vswprintf");
    FILL(w);
    IS(v__vswprintf_c(w, 4, L"%s", L"abcdefg") < 0, 1, "_vswprintf_c, no room");
    SAME(units(w, 5), "abc\\0000\\2323", "_vswprintf_c, no room");
    FILL(w);
    IS(v__vswprintf_l(w, L"%d-%s", 7, L"x"), 3, "_vswprintf_l");
    SAME(units(w, 5), "7-x\\0000\\2323", "_vswprintf_l");
    // Nothing to write to, or nothing to format: "-1, errno is EINVAL".
    IS(ERR(p__snprintf(NULL, 5, "x")), -1, "_snprintf, NULL with a count");
    SAME(errname(), "EINVAL", "_snprintf, NULL with a count");
    IS(ERR(p__snprintf_c(b, 5, NULL)), -1, "_snprintf_c, no format");
    SAME(errname(), "EINVAL", "_snprintf_c, no format");
    IS(ERR(p__sprintf_l(NULL, "x", NULL)), -1, "_sprintf_l, no buffer");
    SAME(errname(), "EINVAL", "_sprintf_l, no buffer");
    IS(ERR(p__scprintf(NULL)), -1, "_scprintf, no format");
    SAME(errname(), "EINVAL", "_scprintf, no format");
    IS(ERR(p__scwprintf(NULL)), -1, "_scwprintf, no format");
    SAME(errname(), "EINVAL", "_scwprintf, no format");
}

// "printf_p Positional Parameters": %n$ takes the n-th argument, which may be
// used again; "*n$" is a width or precision; positions in one conversion mean
// positions in all.
static void positions(void) {
    IS(p__sprintf_p_l(b, 32, "%2$s=%1$d (%1$x)", NULL, 255, "n"), 10, "_sprintf_p_l");
    SAME(b, "n=255 (ff)", "_sprintf_p_l");
    IS(v__vsprintf_p(b, 32, "%1$*2$d|%3$.*4$f", 7, 4, 2.5, 3), 10, "_vsprintf_p, width and precision");
    SAME(b, "   7|2.500", "_vsprintf_p, width and precision");
    IS(v__vswprintf_p_l(w, 32, L"%3$c%2$c%1$c", 'a', 'b', 'c'), 3, "_vswprintf_p_l");
    SAME(units(w, 4), "cba\\0000", "_vswprintf_p_l");
    IS(p__scprintf_p_l("%2$s%2$s%1$d", NULL, 5, "ab"), 5, "_scprintf_p_l");
    IS(p__scwprintf_p_l(L"%2$s%2$s%1$d", NULL, 5, L"ab"), 5, "_scwprintf_p_l");
    IS(ERR(p__sprintf_p_l(b, 32, "%1$d %d", NULL, 1, 2)), -1, "_sprintf_p_l, mixed");
    SAME(errname(), "EINVAL", "_sprintf_p_l, mixed");
}

static void lines(void) {
    F *out = p_freopen("lines", "w", STD(1));
    IS(out == STD(1), 1, "freopen gives the same stream");
    IS(p__printf_l("a%d\n", NULL, 1), 3, "_printf_l");
    IS(v__vprintf_l("a%d\n", 2), 3, "_vprintf_l");
    IS(p__printf_p("%2$s%1$d\n", 3, "a"), 3, "_printf_p");
    IS(v__vprintf_p("%2$s%1$d\n", 4, "a"), 3, "_vprintf_p");
    IS(p__printf_p_l("%2$s%1$d\n", NULL, 5, "a"), 3, "_printf_p_l");
    IS(v__vprintf_p_l("%2$s%1$d\n", 6, "a"), 3, "_vprintf_p_l");
    IS(p__printf_s_l("a%d\n", NULL, 7), 3, "_printf_s_l");
    IS(v__vprintf_s_l("a%d\n", 8), 3, "_vprintf_s_l");
    IS(p__wprintf_p(L"%2$s%1$d\n", 9, L"w"), 3, "_wprintf_p");
    IS(v__vwprintf_p(L"%2$s%1$d\n", 1, L"w"), 3, "_vwprintf_p");
    IS(p__wprintf_p_l(L"%2$s%1$d\n", NULL, 2, L"w"), 3, "_wprintf_p_l");
    IS(v__vwprintf_p_l(L"%2$s%1$d\n", 3, L"w"), 3, "_vwprintf_p_l");
    IS(p__wprintf_s_l(L"w%d\n", NULL, 4), 3, "_wprintf_s_l");
    IS(v__vwprintf_s_l(L"w%d\n", 5), 3, "_vwprintf_s_l");
    IS(p__fprintf_p(out, "%2$d%1$d\n", 2, 1), 3, "_fprintf_p");
    IS(p__fwprintf_p(out, L"%2$d%1$d\n", 4, 3), 3, "_fwprintf_p");
    IS(p_fflush(out), 0, "fflush");
    SAME(file("lines"),
         "a1\\0d\\0aa2\\0d\\0aa3\\0d\\0aa4\\0d\\0aa5\\0d\\0aa6\\0d\\0aa7\\0d\\0aa8\\0d\\0aw9\\0d\\0aw1\\0d\\0aw2\\0d\\0aw3\\0d\\0a"
         "w4\\0d\\0aw5\\0d\\0a12\\0d\\0a34\\0d\\0a",
         "the lines written");
    // "If an output error occurs, a negative value"; no format: EINVAL.
    IS(ERR(p_printf(NULL)), -1, "printf, no format");
    SAME(errname(), "EINVAL", "printf, no format");
    IS(ERR(p_fprintf_s(NULL, "x")), -1, "fprintf_s, no stream");
    SAME(errname(), "EINVAL", "fprintf_s, no stream");
    IS(p_freopen("lines", "r", STD(1)) == STD(1), 1, "freopen to read");
    IS(p_printf("x") < 0, 1, "printf to a stream only read");
    // A character the locale's code page has not (the "C" locale's: none above
    // U+00FF) cannot be written to a text stream, but the call does not fail (run
    // 52106714478).
    p_freopen("lines", "w", STD(1));
    IS(ERR(p_fwprintf(STD(1), L"%c", 0x3b1)) < 0, 0, "fwprintf, not in the code page");
    SAME(errname(), "EILSEQ", "fwprintf, not in the code page");
    p_freopen("NUL", "w", STD(1));
    DeleteFileA("lines");
}

static void scans(void) {
    int i = 7, j = 7;
    char s[8], t[8];
    // "EOF for ... the end of the string ... before the first conversion".
    IS(p__snscanf("   ", 3, "%d", &i), EOF, "_snscanf, only white space");
    IS(p_sscanf_s("", "%d", &i), EOF, "sscanf_s, nothing");
    // "scanf_s": "When a token is too large to fit, nothing is written to the
    // buffer unless there's a width specification". msvcrt empties it (run
    // 52106714478).
    FILL(s), FILL(t);
    IS(p_sscanf_s("1 toolong 2", "%d %s %d", &i, s, 4u, &j), 1, "sscanf_s, a small buffer");
    IS(i, 1, "sscanf_s, before the small buffer");
    IS(s[0], 0, "sscanf_s, the small buffer");
    IS(j, 7, "sscanf_s, after the small buffer");
    IS(p_sscanf_s("abc", "%3c", s, 2u), 0, "sscanf_s, a small buffer for %c");
    FILL(w);
    IS(p__snwscanf_s(L"abc def", 7, L"%s %s", w, 4u, w + 8, 3u), 1, "_snwscanf_s, a small buffer");
    SAME(units(w, 4), "abc\\0000", "_snwscanf_s, one that fits");
    IS(w[8], 0, "_snwscanf_s, the small buffer");
    // A count that includes the NUL makes it a character of the text (run
    // 52106714478, m11_b_p19a_scanf).
    FILL(s);
    IS(p__snscanf("zy", 3, "%s", s), 1, "_snscanf, the NUL counted");
    SAME(bytes(s, 5), "zy\\00\\00#", "_snscanf, the NUL counted");
    // The program crashed on Windows somewhere from here on: not confirmed.
    IS(ERR(p_sscanf_s(NULL, "%d", &i)), EOF, "sscanf_s, no string");
    SAME(errname(), "EINVAL", "sscanf_s, no string");
    IS(ERR(p_scanf(NULL)), EOF, "scanf, no format");
    SAME(errname(), "EINVAL", "scanf, no format");
    IS(ERR(p_fscanf(NULL, "%d", &i)), EOF, "fscanf, no stream");
    SAME(errname(), "EINVAL", "fscanf, no stream");
    TEXT_FILE("text", "  toolong 5");
    F *f = p_fopen("text", "r");
    FILL(w);
    IS(p_fwscanf_s(f, L"%s", w, 4u), 0, "fwscanf_s, a small buffer");
    IS(w[0], 0, "fwscanf_s, the small buffer");
    p_fclose(f);
    TEXT_FILE("text", " \r\n ");
    f = p_fopen("text", "r");
    IS(p_fscanf(f, "%d", &i), EOF, "fscanf, only white space");
    p_fclose(f);
    DeleteFileA("text");
}

int main(void) {
    if (!begin(L"learn")) return end(1);
    room();
    positions();
    lines();
    scans();
    printf("%d checks, %d failures\n", checks, failures);
    return end(failures != 0);
}
