// level: crt
//
// M11 (D1191): the string and memory functions msvcrt exports besides the ones
// D178 and D738 added, against Wine's (tests/conformance/m11_b_p16_strings).
// What Wine lacks or does otherwise than Microsoft Learn is in
// m11_b_p16_learn.c. Prints results, units and offsets, never an address.
#define MODULE L"msvcrt.dll"
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(void, free, (void *)) \
    X(void *, _memccpy, (void *, const void *, int, size_t)) \
    X(int, _memicmp, (const void *, const void *, size_t)) \
    X(int, _memicmp_l, (const void *, const void *, size_t, _locale_t)) \
    X(int, _strcmpi, (const char *, const char *)) \
    X(int, _strcoll_l, (const char *, const char *, _locale_t)) \
    X(int, _stricmp_l, (const char *, const char *, _locale_t)) \
    X(int, _stricoll, (const char *, const char *)) \
    X(int, _stricoll_l, (const char *, const char *, _locale_t)) \
    X(int, _strncoll, (const char *, const char *, size_t)) \
    X(int, _strncoll_l, (const char *, const char *, size_t, _locale_t)) \
    X(int, _strnicmp_l, (const char *, const char *, size_t, _locale_t)) \
    X(int, _strnicoll, (const char *, const char *, size_t)) \
    X(int, _strnicoll_l, (const char *, const char *, size_t, _locale_t)) \
    X(char *, _strerror, (const char *)) \
    X(int, _strerror_s, (char *, size_t, const char *)) \
    X(char *, _strlwr, (char *)) \
    X(char *, _strlwr_l, (char *, _locale_t)) \
    X(int, _strlwr_s, (char *, size_t)) \
    X(int, _strlwr_s_l, (char *, size_t, _locale_t)) \
    X(char *, _strupr, (char *)) \
    X(char *, _strupr_l, (char *, _locale_t)) \
    X(int, _strupr_s, (char *, size_t)) \
    X(int, _strupr_s_l, (char *, size_t, _locale_t)) \
    X(char *, _strnset, (char *, int, size_t)) \
    X(int, _strnset_s, (char *, size_t, int, size_t)) \
    X(char *, _strset, (char *, int)) \
    X(int, _strset_s, (char *, size_t, int)) \
    X(char *, _strrev, (char *)) \
    X(size_t, _strxfrm_l, (char *, const char *, size_t, _locale_t)) \
    X(void, _swab, (char *, char *, int)) \
    X(int, _wcscoll_l, (const wchar_t *, const wchar_t *, _locale_t)) \
    X(wchar_t *, _wcsdup, (const wchar_t *)) \
    X(wchar_t *, _wcserror, (int)) \
    X(int, _wcserror_s, (wchar_t *, size_t, int)) \
    X(int, _wcsicmp, (const wchar_t *, const wchar_t *)) \
    X(int, _wcsicmp_l, (const wchar_t *, const wchar_t *, _locale_t)) \
    X(int, _wcsicoll, (const wchar_t *, const wchar_t *)) \
    X(int, _wcsicoll_l, (const wchar_t *, const wchar_t *, _locale_t)) \
    X(wchar_t *, _wcslwr, (wchar_t *)) \
    X(wchar_t *, _wcslwr_l, (wchar_t *, _locale_t)) \
    X(int, _wcslwr_s, (wchar_t *, size_t)) \
    X(int, _wcslwr_s_l, (wchar_t *, size_t, _locale_t)) \
    X(wchar_t *, _wcsupr, (wchar_t *)) \
    X(wchar_t *, _wcsupr_l, (wchar_t *, _locale_t)) \
    X(int, _wcsupr_s, (wchar_t *, size_t)) \
    X(int, _wcsupr_s_l, (wchar_t *, size_t, _locale_t)) \
    X(int, _wcsncoll, (const wchar_t *, const wchar_t *, size_t)) \
    X(int, _wcsncoll_l, (const wchar_t *, const wchar_t *, size_t, _locale_t)) \
    X(int, _wcsnicmp_l, (const wchar_t *, const wchar_t *, size_t, _locale_t)) \
    X(int, _wcsnicoll, (const wchar_t *, const wchar_t *, size_t)) \
    X(int, _wcsnicoll_l, (const wchar_t *, const wchar_t *, size_t, _locale_t)) \
    X(wchar_t *, _wcsnset, (wchar_t *, wchar_t, size_t)) \
    X(int, _wcsnset_s, (wchar_t *, size_t, wchar_t, size_t)) \
    X(wchar_t *, _wcsset, (wchar_t *, wchar_t)) \
    X(int, _wcsset_s, (wchar_t *, size_t, wchar_t)) \
    X(wchar_t *, _wcsrev, (wchar_t *)) \
    X(size_t, _wcsxfrm_l, (wchar_t *, const wchar_t *, size_t, _locale_t)) \
    X(int, strcat_s, (char *, size_t, const char *)) \
    X(int, strcpy_s, (char *, size_t, const char *)) \
    X(char *, strncat, (char *, const char *, size_t)) \
    X(int, strncat_s, (char *, size_t, const char *, size_t)) \
    X(int, strncpy_s, (char *, size_t, const char *, size_t)) \
    X(char *, strtok_s, (char *, const char *, char **)) \
    X(size_t, strxfrm, (char *, const char *, size_t)) \
    X(wchar_t *, wcscat, (wchar_t *, const wchar_t *)) \
    X(int, wcscat_s, (wchar_t *, size_t, const wchar_t *)) \
    X(wchar_t *, wcschr, (const wchar_t *, wchar_t)) \
    X(int, wcscoll, (const wchar_t *, const wchar_t *)) \
    X(int, wcscpy_s, (wchar_t *, size_t, const wchar_t *)) \
    X(size_t, wcscspn, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcsncat, (wchar_t *, const wchar_t *, size_t)) \
    X(int, wcsncat_s, (wchar_t *, size_t, const wchar_t *, size_t)) \
    X(wchar_t *, wcsncpy, (wchar_t *, const wchar_t *, size_t)) \
    X(int, wcsncpy_s, (wchar_t *, size_t, const wchar_t *, size_t)) \
    X(wchar_t *, wcspbrk, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcsrchr, (const wchar_t *, wchar_t)) \
    X(size_t, wcsspn, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcstok, (wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcstok_s, (wchar_t *, const wchar_t *, wchar_t **)) \
    X(size_t, wcsxfrm, (wchar_t *, const wchar_t *, size_t))
#include "m11_b_p01.h"

// Each call that can fail prints its result and what it left in errno.
static int errno_after(void) {
    int e = *p__errno();
    *p__errno() = 0;
    return e;
}
#define TEXT_IN(b, s) (FILL(b), strcpy(b, s))
#define WIDE_IN(w, s) (FILL(w), wcscpy(w, s))

static void compared(void) {
    // Pairs that differ in case, in length, past the counted part, and not.
    static const struct { const char *a, *b; const wchar_t *wa, *wb; } t[] = {
        {"harbour", "harbour", L"harbour", L"harbour"}, {"Harbour", "hARBOUR", L"Harbour", L"hARBOUR"},
        {"harbour", "harp", L"harbour", L"harp"},       {"har", "harbour", L"har", L"harbour"},
        {"", "harbour", L"", L"harbour"},               {"HARVEST", "harbour", L"HARVEST", L"harbour"},
    };
    for (int i = 0; i < (int)(sizeof(t) / sizeof(*t)); i++) {
        const char *a = t[i].a, *b = t[i].b;
        const wchar_t *wa = t[i].wa, *wb = t[i].wb;
        printf("case-blind %d: %d %d %d %d", i, SIGN(p__strcmpi(a, b)), SIGN(p__stricmp_l(a, b, NULL)),
               SIGN(p__stricoll(a, b)), SIGN(p__stricoll_l(a, b, NULL)));
        printf(" 3: %d %d %d", SIGN(p__strnicmp_l(a, b, 3, NULL)), SIGN(p__strnicoll(a, b, 3)),
               SIGN(p__strnicoll_l(a, b, 3, NULL)));
        printf(" wide: %d %d %d %d", SIGN(p__wcsicmp(wa, wb)), SIGN(p__wcsicmp_l(wa, wb, NULL)),
               SIGN(p__wcsicoll(wa, wb)), SIGN(p__wcsicoll_l(wa, wb, NULL)));
        printf(" 3: %d %d %d\n", SIGN(p__wcsnicmp_l(wa, wb, 3, NULL)), SIGN(p__wcsnicoll(wa, wb, 3)),
               SIGN(p__wcsnicoll_l(wa, wb, 3, NULL)));
        printf("collated %d: %d %d %d wide %d %d %d %d\n", i, SIGN(p__strcoll_l(a, b, NULL)),
               SIGN(p__strncoll(a, b, 4)), SIGN(p__strncoll_l(a, b, 4, NULL)), SIGN(p_wcscoll(wa, wb)),
               SIGN(p__wcscoll_l(wa, wb, NULL)), SIGN(p__wcsncoll(wa, wb, 4)), SIGN(p__wcsncoll_l(wa, wb, 4, NULL)));
    }
    static const char x[] = "Tin\0PAN", y[] = "tIN\0pad";
    for (int n = 0; n <= 7; n += 6)
        printf("_memicmp %d: %d %d\n", n, SIGN(p__memicmp(x, y, n)), SIGN(p__memicmp_l(x, y, n, NULL)));
    printf("_memicmp 7: %d\n", SIGN(p__memicmp(x, y, 7)));
}

static void searched(void) {
    static const wchar_t s[] = L"seven sevens";
    printf("wcschr: %d %d %d %d\n", OFF(p_wcschr(s, 'v'), s), OFF(p_wcschr(s, ' '), s), OFF(p_wcschr(s, 0), s),
           OFF(p_wcschr(s, 'S'), s));
    printf("wcsrchr: %d %d %d %d\n", OFF(p_wcsrchr(s, 'v'), s), OFF(p_wcsrchr(s, ' '), s), OFF(p_wcsrchr(s, 0), s),
           OFF(p_wcsrchr(s, 'z'), s));
    printf("wcsspn: %d %d %d\n", (int)p_wcsspn(s, L"nevs"), (int)p_wcsspn(s, L""), (int)p_wcsspn(s, L" ensv"));
    printf("wcscspn: %d %d %d\n", (int)p_wcscspn(s, L"n "), (int)p_wcscspn(s, L""), (int)p_wcscspn(s, L"s"));
    printf("wcspbrk: %d %d %d\n", OFF(p_wcspbrk(s, L"n "), s), OFF(p_wcspbrk(s, L""), s), OFF(p_wcspbrk(s, L"xyz"), s));
}

static void copied(void) {
    char b[16];
    wchar_t w[16];
    TEXT_IN(b, "oat");
    p_strncat(b, "meal", 2);
    printf("strncat: %s", bytes(b, 7));
    p_strncat(b, "s", 9);
    printf(" %s\n", bytes(b, 8));
    WIDE_IN(w, L"oat");
    p_wcsncat(w, L"meal", 2);
    printf("wcsncat: %s", units(w, 7));
    p_wcscat(w, L"!");
    printf(" wcscat: %s\n", units(w, 8));
    FILL(w);
    p_wcsncpy(w, L"rye", 6);
    printf("wcsncpy: %s", units(w, 7));
    p_wcsncpy(w, L"barley", 3);
    printf(" %s\n", units(w, 7));
    FILL(b);
    char *end = p__memccpy(b, "wheat field", 't', 11);
    printf("_memccpy: %d %s\n", OFF(end, b), bytes(b, 7));
    end = p__memccpy(b, "corn", 'z', 3);
    printf("_memccpy none: %d %s\n", OFF(end, b), bytes(b, 5));
    FILL(b);
    p__swab("abcdef", b, 6);
    printf("_swab: %s\n", bytes(b, 7));
    wchar_t *copy = p__wcsdup(L"spelt");
    printf("_wcsdup: %s %d\n", units(copy, 6), p__wcsdup(NULL) == NULL);
    p_free(copy);
    TEXT_IN(b, "stressed");
    printf("_strrev: %s", p__strrev(b));
    TEXT_IN(b, "abc");
    printf(" %s", p__strrev(b));
    b[0] = 0;
    printf(" [%s]\n", p__strrev(b));
    WIDE_IN(w, L"drawer");
    p__wcsrev(w);
    printf("_wcsrev: %s\n", units(w, 7));
}

static void filled(void) {
    char b[8];
    wchar_t w[8];
    TEXT_IN(b, "melon");
    printf("_strset: %s", bytes(p__strset(b, '*'), 7));
    TEXT_IN(b, "melon");
    printf(" _strnset: %s", bytes(p__strnset(b, '-', 2), 7));
    printf(" %s\n", bytes(p__strnset(b, '+', 7), 7));
    WIDE_IN(w, L"melon");
    printf("_wcsset: %s", units(p__wcsset(w, '*'), 7));
    WIDE_IN(w, L"melon");
    printf(" _wcsnset: %s\n", units(p__wcsnset(w, '-', 2), 7));
    TEXT_IN(b, "plum");
    printf("_strset_s: %d", p__strset_s(b, 8, '.'));
    printf(" %s", bytes(b, 5));
    TEXT_IN(b, "plum");
    printf(" _strnset_s: %d", p__strnset_s(b, 8, '.', 3));
    printf(" %s\n", bytes(b, 5));
    WIDE_IN(w, L"plum");
    printf("_wcsset_s: %d", p__wcsset_s(w, 8, '.'));
    printf(" %s", units(w, 5));
    WIDE_IN(w, L"plum");
    printf(" _wcsnset_s: %d", p__wcsnset_s(w, 8, '.', 3));
    printf(" %s\n", units(w, 5));
}

// Each _s copy with room, without, with a NULL source and with no buffer.
static void secured(void) {
    char b[8];
    wchar_t w[8];
    errno_after();
#define ONE(name, ...) ONE_(name, __VA_ARGS__)
#define ONE_(name, reset, call, shown) \
    do { \
        reset; \
        int r_ = call; \
        printf("%s: %d errno %d %s\n", name, r_, errno_after(), shown); \
    } while (0)
#define N(call) TEXT_IN(b, "ab"), call, bytes(b, 7)
#define W(call) WIDE_IN(w, L"ab"), call, units(w, 7)
    ONE("strcpy_s", N(p_strcpy_s(b, 5, "wxyz")));
    ONE("strcpy_s small", N(p_strcpy_s(b, 4, "wxyz")));
    ONE("strcpy_s source", N(p_strcpy_s(b, 4, NULL)));
    ONE("strcpy_s buffer", N(p_strcpy_s(NULL, 4, "w")));
    ONE("strcpy_s size", N(p_strcpy_s(b, 0, "w")));
    ONE("strcat_s", N(p_strcat_s(b, 5, "wx")));
    ONE("strcat_s small", N(p_strcat_s(b, 4, "wx")));
    ONE("strcat_s source", N(p_strcat_s(b, 4, NULL)));
    ONE("strncpy_s", N(p_strncpy_s(b, 4, "wxyz", 3)));
    ONE("strncpy_s small", N(p_strncpy_s(b, 3, "wxyz", 3)));
    ONE("strncpy_s truncate", N(p_strncpy_s(b, 3, "wxyz", _TRUNCATE)));
    ONE("strncat_s", N(p_strncat_s(b, 5, "wxyz", 2)));
    ONE("strncat_s small", N(p_strncat_s(b, 4, "wxyz", 2)));
    ONE("strncat_s truncate", N(p_strncat_s(b, 4, "wxyz", _TRUNCATE)));
    ONE("wcscpy_s", W(p_wcscpy_s(w, 5, L"wxyz")));
    ONE("wcscpy_s small", W(p_wcscpy_s(w, 4, L"wxyz")));
    ONE("wcscpy_s source", W(p_wcscpy_s(w, 4, NULL)));
    ONE("wcscat_s", W(p_wcscat_s(w, 5, L"wx")));
    ONE("wcscat_s small", W(p_wcscat_s(w, 4, L"wx")));
    ONE("wcsncpy_s", W(p_wcsncpy_s(w, 4, L"wxyz", 3)));
    ONE("wcsncpy_s small", W(p_wcsncpy_s(w, 3, L"wxyz", 3)));
    ONE("wcsncpy_s truncate", W(p_wcsncpy_s(w, 3, L"wxyz", _TRUNCATE)));
    ONE("wcsncat_s", W(p_wcsncat_s(w, 5, L"wxyz", 2)));
    ONE("wcsncat_s small", W(p_wcsncat_s(w, 4, L"wxyz", 2)));
}

static void tokens(void) {
    char b[24], *at = NULL;
    wchar_t w[24], *wat = NULL;
    strcpy(b, ";red;;green, blue");
    for (char *t = p_strtok_s(b, ";, ", &at); t; t = p_strtok_s(NULL, ";, ", &at))
        printf("strtok_s: %d %s\n", OFF(t, b), t);
    wcscpy(w, L";red;;green, blue");
    for (wchar_t *t = p_wcstok_s(w, L";, ", &wat); t; t = p_wcstok_s(NULL, L";, ", &wat))
        printf("wcstok_s: %d %s\n", OFF(t, w), units(t, (int)wcslen(t)));
    // msvcrt's wcstok has two arguments and keeps the position itself; the
    // context form does not disturb it.
    wchar_t v[] = L"one two";
    wcscpy(w, L"mars/venus/saturn");
    wat = NULL;
    printf("wcstok: %d", OFF(p_wcstok(w, L"/"), w));
    p_wcstok_s(v, L" ", &wat);
    printf(" %d", OFF(p_wcstok(NULL, L"/"), w));
    printf(" %d", OFF(p_wcstok(NULL, L"/"), w));
    printf(" %d\n", OFF(p_wcstok(NULL, L"/"), w));
}

static void cased(void) {
    char b[12];
    wchar_t w[12];
#define LOW "@AZ[`az{Qq"
#define CASE(f, call) printf("%s %s;", f, (TEXT_IN(b, LOW), call, bytes(b, 11)))
#define WCASE(f, call) printf("%s %s;", f, (WIDE_IN(w, L"@AZ[`az{Qq"), call, units(w, 11)))
    CASE("_strlwr", p__strlwr(b));
    CASE("_l", p__strlwr_l(b, NULL));
    CASE("_s", p__strlwr_s(b, 11));
    CASE("_s_l", p__strlwr_s_l(b, 11, NULL));
    printf("\n");
    CASE("_strupr", p__strupr(b));
    CASE("_l", p__strupr_l(b, NULL));
    CASE("_s", p__strupr_s(b, 11));
    CASE("_s_l", p__strupr_s_l(b, 11, NULL));
    printf("\n");
    WCASE("_wcslwr", p__wcslwr(w));
    WCASE("_l", p__wcslwr_l(w, NULL));
    WCASE("_s", p__wcslwr_s(w, 11));
    WCASE("_s_l", p__wcslwr_s_l(w, 11, NULL));
    printf("\n");
    WCASE("_wcsupr", p__wcsupr(w));
    WCASE("_l", p__wcsupr_l(w, NULL));
    WCASE("_s", p__wcsupr_s(w, 11));
    WCASE("_s_l", p__wcsupr_s_l(w, 11, NULL));
    printf("\n");
}

static void transformed(void) {
    char b[8];
    wchar_t w[8];
    FILL(b);
    FILL(w);
    printf("strxfrm: %d", (int)p_strxfrm(NULL, "fig", 0));
    printf(" %d %s", (int)p_strxfrm(b, "fig", 8), bytes(b, 5));
    printf(" %d", (int)p__strxfrm_l(NULL, "figs", 0, NULL));
    printf(" wcsxfrm: %d", (int)p_wcsxfrm(NULL, L"fig", 0));
    printf(" %d %s", (int)p_wcsxfrm(w, L"fig", 8), units(w, 5));
    printf(" %d\n", (int)p__wcsxfrm_l(NULL, L"figs", 0, NULL));
}

static void messages(void) {
    char b[64];
    wchar_t w[64];
    static const int numbers[] = {0, 1, 2, 13, 22, 34, 42, 999, -1};
    for (int i = 0; i < 9; i++) {
        const wchar_t *m = p__wcserror(numbers[i]);
        printf("_wcserror %d: %s", numbers[i], units(m, (int)wcslen(m)));
        FILL(w);
        printf(" _s %d", p__wcserror_s(w, 64, numbers[i]));
        printf(" %s\n", units(w, (int)wcslen(w)));
    }
    *p__errno() = 13;
    printf("_strerror: %s", bytes(p__strerror("reading"), 27));
    printf(" none %s\n", bytes(p__strerror(NULL), 18));
    FILL(b);
    printf("_strerror_s: %d", p__strerror_s(b, 64, "writing"));
    printf(" %s\n", bytes(b, (int)strlen(b)));
}

int main(void) {
    load();
    if (missing)
        return 100;
    compared();
    searched();
    copied();
    filled();
    secured();
    tokens();
    cased();
    transformed();
    messages();
    return 0;
}
