// level: crt
//
// M11 (D1322, D1323): msvcrt's conversions between bytes and wide characters
// against Wine's (tests/conformance/m11_b_p16_conversions), in the locales "C"
// and 1252: mblen, mbtowc, mbstowcs, wcstombs, their _s forms, mbsrtowcs_s,
// wcsrtombs_s and _mbstrlen, for room for all, too little and
// _TRUNCATE. Each is called with its _l form and a NULL locale; "_l" shows a
// different answer. U+20AC is 0x80 on 1252 and has no byte in "C"; no test uses
// a character whose nearest byte is a guess ("best fit").
//
// In m11_b_p16_learn instead: NULL and other arguments Learn calls invalid,
// _mbstrnlen, which Wine's msvcrt lacks, and where Wine departs from Learn
// (a count of 0 for mblen and mbtowc, the length of a text with a character the
// page lacks, a truncated mbsrtowcs_s).
#define MODULE L"msvcrt.dll"
#include <wchar.h>
typedef const char *S;
typedef const wchar_t *W;
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(char *, setlocale, (int, S)) \
    X(int, mblen, (S, size_t)) \
    X(int, _mblen_l, (S, size_t, _locale_t)) \
    X(int, mbtowc, (wchar_t *, S, size_t)) \
    X(int, _mbtowc_l, (wchar_t *, S, size_t, _locale_t)) \
    X(size_t, mbstowcs, (wchar_t *, S, size_t)) \
    X(size_t, _mbstowcs_l, (wchar_t *, S, size_t, _locale_t)) \
    X(size_t, wcstombs, (char *, W, size_t)) \
    X(size_t, _wcstombs_l, (char *, W, size_t, _locale_t)) \
    X(errno_t, mbstowcs_s, (size_t *, wchar_t *, size_t, S, size_t)) \
    X(errno_t, _mbstowcs_s_l, (size_t *, wchar_t *, size_t, S, size_t, _locale_t)) \
    X(errno_t, wcstombs_s, (size_t *, char *, size_t, W, size_t)) \
    X(errno_t, _wcstombs_s_l, (size_t *, char *, size_t, W, size_t, _locale_t)) \
    X(errno_t, mbsrtowcs_s, (size_t *, wchar_t *, size_t, S *, size_t, mbstate_t *)) \
    X(errno_t, wcsrtombs_s, (size_t *, char *, size_t, W *, size_t, mbstate_t *)) \
    X(size_t, _mbstrlen, (S)) \
    X(size_t, _mbstrlen_l, (S, _locale_t))
#include "m11_b_p01.h"
#include <locale.h>

static char b[2][12];
static wchar_t w[2][12];
static size_t n[2];
static int e[2];

static void fresh(void) {
    FILL(b), FILL(w), FILL(n);
    *p__errno() = 0;
}

static const char *same(long long r, long long l) {
    return r != l || n[0] != n[1] || memcmp(b[0], b[1], sizeof *b) || memcmp(w[0], w[1], sizeof *w) || e[0] != e[1]
               ? " _l DIFFERS"
               : "";
}

// Both forms, each with errno 0 before it.
#define BOTH(r, l, plain, form) \
    fresh(); \
    r = plain; \
    e[0] = *p__errno(); \
    *p__errno() = 0; \
    l = form; \
    e[1] = *p__errno();

static void one(void) {
    static const char *const texts[] = {"a", "", "\x80", "\xe9x"};
    for (int i = 0; i < 4; i++)
        for (size_t k = 1; k <= 2; k++) {
            long long r, l;
            S s = texts[i];
            BOTH(r, l, p_mblen(s, k), p__mblen_l(s, k, NULL))
            printf("mblen \"%s\" %d: %lld%s\n", bytes(s, 1), (int)k, r, same(r, l));
            BOTH(r, l, p_mbtowc(w[0], s, k), p__mbtowc_l(w[1], s, k, NULL))
            printf("mbtowc: %lld %s%s\n", r, units(w[0], 2), same(r, l));
        }
}

static void many(void) {
    static const char text[] = "a\xe9\x80z";
    static const wchar_t wide[] = L"a\xe9yz", euro[] = L"q\x20ac" L"r";
    long long r, l;
    BOTH(r, l, p_mbstowcs(NULL, text, 0), p__mbstowcs_l(NULL, text, 9, NULL))
    printf("mbstowcs length %lld%s\n", r, same(r, l));
    BOTH(r, l, p_wcstombs(NULL, wide, 0), p__wcstombs_l(NULL, wide, 9, NULL))
    printf("wcstombs length %lld%s\n", r, same(r, l));
    BOTH(r, l, p_wcstombs(b[0], euro, 9), p__wcstombs_l(b[1], euro, 9, NULL))
    printf("wcstombs U+20AC: %d errno %d%s\n", (int)r, e[0], same(r, l));
    for (size_t k = 0; k <= 6; k++) {
        BOTH(r, l, p_mbstowcs(w[0], text, k), p__mbstowcs_l(w[1], text, k, NULL))
        printf("mbstowcs %d: %lld %s%s\n", (int)k, r, units(w[0], 7), same(r, l));
        BOTH(r, l, p_wcstombs(b[0], wide, k), p__wcstombs_l(b[1], wide, k, NULL))
        printf("wcstombs: %lld %s%s\n", r, bytes(b[0], 7), same(r, l));
    }
    BOTH(r, l, p__mbstrlen(text), p__mbstrlen_l(text, NULL))
    printf("_mbstrlen: %lld%s\n", r, same(r, l));
    BOTH(r, l, p__mbstrlen(""), p__mbstrlen_l("", NULL))
    printf("_mbstrlen \"\": %lld%s\n", r, same(r, l));
}

static void secure(void) {
    // Room and count, both of characters; the text has four.
    static const struct {
        size_t room, count;
    } sizes[] = {{5, 4}, {9, 9}, {5, _TRUNCATE}, {3, 2}, {3, _TRUNCATE}, {1, 0}, {9, 2}};
    static const char text[] = "ab\xe9z";
    static const wchar_t wide[] = L"ab\xe9z";
    for (int i = 0; i < (int)(sizeof sizes / sizeof *sizes); i++) {
        size_t room = sizes[i].room, count = sizes[i].count;
        long long r, l;
        mbstate_t st = {0};
        BOTH(r, l, p_mbstowcs_s(&n[0], w[0], room, text, count), p__mbstowcs_s_l(&n[1], w[1], room, text, count, NULL))
        printf("mbstowcs_s %d %d: %lld n %d %s%s\n", (int)room, (int)count, r, (int)n[0], units(w[0], 6), same(r, l));
        BOTH(r, l, p_wcstombs_s(&n[0], b[0], room, wide, count), p__wcstombs_s_l(&n[1], b[1], room, wide, count, NULL))
        printf("wcstombs_s: %lld n %d %s%s\n", r, (int)n[0], bytes(b[0], 6), same(r, l));
        if (room == 3 && count == _TRUNCATE)
            continue;
        S s = text;
        fresh();
        r = p_mbsrtowcs_s(&n[0], w[0], room, &s, count, &st);
        printf("mbsrtowcs_s: %lld n %d %s source %d\n", r, (int)n[0], units(w[0], 6), OFF(s, text));
        W v = wide;
        fresh();
        r = p_wcsrtombs_s(&n[0], b[0], room, &v, count, &st);
        printf("wcsrtombs_s: %lld n %d %s source %d\n", r, (int)n[0], bytes(b[0], 6), v ? (int)(v - wide) : -1);
    }
    long long r, l;
    BOTH(r, l, p_mbstowcs_s(&n[0], NULL, 0, text, 0), p__mbstowcs_s_l(&n[1], NULL, 0, text, 0, NULL))
    printf("mbstowcs_s length: %lld n %d%s\n", r, (int)n[0], same(r, l));
    BOTH(r, l, p_wcstombs_s(&n[0], NULL, 0, wide, 0), p__wcstombs_s_l(&n[1], NULL, 0, wide, 0, NULL))
    printf("wcstombs_s length: %lld n %d%s\n", r, (int)n[0], same(r, l));
    // The count is optional.
    printf("no count: %d", p_mbstowcs_s(NULL, w[0], 9, text, 4));
    printf(" %d\n", p_wcstombs_s(NULL, b[0], 9, wide, 4));
}

int main(void) {
    load();
    if (missing)
        return 100;
    for (int k = 0; k < 2; k++) {
        printf("locale %s\n", p_setlocale(LC_CTYPE, k ? ".1252" : "C") ? k ? "1252" : "C" : "none");
        one();
        many();
        secure();
    }
    return 0;
}
