// level: crt
//
// M11 (D1271): ntdll's memory, string, character class and case functions,
// against Wine's (tests/conformance/m11_b_p01_ntdll_string). What Wine lacks
// or does otherwise than Microsoft Learn is in m11_b_p01_ntdll_learn.c.
// Prints results, units and offsets, never an address.
#define FUNCTIONS \
    X(void *, memcpy, (void *, const void *, size_t)) \
    X(void *, memmove, (void *, const void *, size_t)) \
    X(void *, memchr, (const void *, int, size_t)) \
    X(int, _memicmp, (const void *, const void *, size_t)) \
    X(void *, _memccpy, (void *, const void *, int, size_t)) \
    X(int, memcpy_s, (void *, size_t, const void *, size_t)) \
    X(int, memmove_s, (void *, size_t, const void *, size_t)) \
    X(char *, strcat, (char *, const char *)) \
    X(int, strcat_s, (char *, size_t, const char *)) \
    X(char *, strchr, (const char *, int)) \
    X(int, strcmp, (const char *, const char *)) \
    X(char *, strcpy, (char *, const char *)) \
    X(int, strcpy_s, (char *, size_t, const char *)) \
    X(size_t, strcspn, (const char *, const char *)) \
    X(size_t, strlen, (const char *)) \
    X(char *, strncat, (char *, const char *, size_t)) \
    X(int, strncat_s, (char *, size_t, const char *, size_t)) \
    X(int, strncmp, (const char *, const char *, size_t)) \
    X(char *, strncpy, (char *, const char *, size_t)) \
    X(int, strncpy_s, (char *, size_t, const char *, size_t)) \
    X(size_t, strnlen, (const char *, size_t)) \
    X(char *, strpbrk, (const char *, const char *)) \
    X(char *, strrchr, (const char *, int)) \
    X(size_t, strspn, (const char *, const char *)) \
    X(char *, strstr, (const char *, const char *)) \
    X(char *, strtok_s, (char *, const char *, char **)) \
    X(int, _stricmp, (const char *, const char *)) \
    X(int, _strcmpi, (const char *, const char *)) \
    X(int, _strnicmp, (const char *, const char *, size_t)) \
    X(char *, _strlwr, (char *)) \
    X(int, _strlwr_s, (char *, size_t)) \
    X(wchar_t *, wcscat, (wchar_t *, const wchar_t *)) \
    X(int, wcscat_s, (wchar_t *, size_t, const wchar_t *)) \
    X(wchar_t *, wcschr, (const wchar_t *, wchar_t)) \
    X(int, wcscmp, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcscpy, (wchar_t *, const wchar_t *)) \
    X(int, wcscpy_s, (wchar_t *, size_t, const wchar_t *)) \
    X(size_t, wcscspn, (const wchar_t *, const wchar_t *)) \
    X(size_t, wcslen, (const wchar_t *)) \
    X(int, wcsncat_s, (wchar_t *, size_t, const wchar_t *, size_t)) \
    X(int, wcsncmp, (const wchar_t *, const wchar_t *, size_t)) \
    X(wchar_t *, wcsncpy, (wchar_t *, const wchar_t *, size_t)) \
    X(int, wcsncpy_s, (wchar_t *, size_t, const wchar_t *, size_t)) \
    X(size_t, wcsnlen, (const wchar_t *, size_t)) \
    X(wchar_t *, wcspbrk, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcsrchr, (const wchar_t *, wchar_t)) \
    X(size_t, wcsspn, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcsstr, (const wchar_t *, const wchar_t *)) \
    X(wchar_t *, wcstok_s, (wchar_t *, const wchar_t *, wchar_t **)) \
    X(int, _wcsicmp, (const wchar_t *, const wchar_t *)) \
    X(int, _wcsnicmp, (const wchar_t *, const wchar_t *, size_t)) \
    X(wchar_t *, _wcslwr, (wchar_t *)) \
    X(int, _wcslwr_s, (wchar_t *, size_t)) \
    X(wchar_t *, _wcsupr, (wchar_t *)) \
    X(int, _wcsupr_s, (wchar_t *, size_t)) \
    X(int, isalnum, (int)) \
    X(int, isalpha, (int)) \
    X(int, iscntrl, (int)) \
    X(int, isdigit, (int)) \
    X(int, isgraph, (int)) \
    X(int, islower, (int)) \
    X(int, isprint, (int)) \
    X(int, ispunct, (int)) \
    X(int, isspace, (int)) \
    X(int, isupper, (int)) \
    X(int, isxdigit, (int)) \
    X(int, __isascii, (int)) \
    X(int, __toascii, (int)) \
    X(int, __iscsym, (int)) \
    X(int, __iscsymf, (int)) \
    X(int, iswctype, (wint_t, wctype_t)) \
    X(int, iswalnum, (wint_t)) \
    X(int, iswalpha, (wint_t)) \
    X(int, iswascii, (wint_t)) \
    X(int, iswdigit, (wint_t)) \
    X(int, iswgraph, (wint_t)) \
    X(int, iswlower, (wint_t)) \
    X(int, iswprint, (wint_t)) \
    X(int, iswspace, (wint_t)) \
    X(int, iswxdigit, (wint_t)) \
    X(int, tolower, (int)) \
    X(int, toupper, (int)) \
    X(int, _tolower, (int)) \
    X(int, _toupper, (int)) \
    X(wint_t, towlower, (wint_t)) \
    X(wint_t, towupper, (wint_t))
#include "m11_b_p01.h"

// Every pair of these goes through the comparisons and searches: equal,
// prefixes of each other, different in case only, in one letter, in one
// above 0x7F, and by punctuation between the two cases.
#define TEXTS(T) T(""), T("k"), T("K"), T("km"), T("kM"), T("mk"), T("kmk"), T("k_"), T("k\xe9"), T("kmkmk")
enum { TEXT_COUNT = 10 };
#define NARROW(s) s
#define WIDE_(s) L##s
#define WIDE(s) WIDE_(s)
static const char *const narrow[] = {TEXTS(NARROW)};
static const wchar_t *const wide[] = {TEXTS(WIDE)};

// One line for each first text: `expr` for every second one.
#define ROWS(name, format, expr) \
    for (int i = 0; i < TEXT_COUNT; i++) { \
        printf("%s %d:", name, i); \
        for (int j = 0; j < TEXT_COUNT; j++) \
            printf(format, expr); \
        printf("\n"); \
    }

static void compared(void) {
#define A narrow[i], narrow[j]
#define W wide[i], wide[j]
    ROWS("strcmp", " %d", p_strcmp(A))
    ROWS("strncmp 1", " %d", SIGN(p_strncmp(A, 1)))
    ROWS("strncmp 2", " %d", SIGN(p_strncmp(A, 2)))
    ROWS("_stricmp", " %d", SIGN(p__stricmp(A)))
    ROWS("_strcmpi", " %d", SIGN(p__strcmpi(A)))
    ROWS("_strnicmp 2", " %d", SIGN(p__strnicmp(A, 2)))
    ROWS("wcscmp", " %d", SIGN(p_wcscmp(W)))
    ROWS("wcsncmp 2", " %d", SIGN(p_wcsncmp(W, 2)))
    ROWS("_wcsicmp", " %d", SIGN(p__wcsicmp(W)))
    ROWS("_wcsnicmp 2", " %d", SIGN(p__wcsnicmp(W, 2)))
    printf("count 0: %d %d %d %d %d\n", p_strncmp("k", "m", 0), p__strnicmp("k", "m", 0), p_wcsncmp(L"k", L"m", 0),
           p__wcsnicmp(L"k", L"m", 0), p__memicmp("k", "m", 0));
    // _memicmp goes on past a NUL.
    static const char x[] = "Km\0kM", y[] = "kM\0Kn";
    for (int n = 0; n <= 5; n++)
        printf("_memicmp %d: %d\n", n, SIGN(p__memicmp(x, y, n)));
}

static void searched(void) {
    ROWS("strspn", " %d", (int)p_strspn(A))
    ROWS("strcspn", " %d", (int)p_strcspn(A))
    ROWS("strpbrk", " %d", OFF(p_strpbrk(A), narrow[i]))
    ROWS("wcsspn", " %d", (int)p_wcsspn(W))
    ROWS("wcscspn", " %d", (int)p_wcscspn(W))
    ROWS("wcspbrk", " %d", OFF(p_wcspbrk(W), wide[i]))
    // An empty text in an empty text is in m11_b_p01_ntdll_learn.c.
    ROWS("strstr", " %d", i + j ? OFF(p_strstr(A), narrow[i]) : -2)
    ROWS("wcsstr", " %d", i + j ? OFF(p_wcsstr(W), wide[i]) : -2)
    static const unsigned char units_[] = {0, 'k', 'K', 'm', '_', 0xe9};
    for (int i = 0; i < TEXT_COUNT; i++) {
        printf("characters %d: %d %d", i, (int)p_strlen(narrow[i]), (int)p_wcslen(wide[i]));
        for (int n = 0; n < 6; n++)
            printf(" %d%d", (int)p_strnlen(narrow[i], n), (int)p_wcsnlen(wide[i], n));
        for (int k = 0; k < 6; k++) {
            int c = units_[k];
            printf(" | %d %d %d", OFF(p_strchr(narrow[i], c), narrow[i]), OFF(p_strrchr(narrow[i], c), narrow[i]),
                   OFF((const char *)p_memchr(narrow[i], c, strlen(narrow[i])), narrow[i]));
            printf(" %d %d", OFF(p_wcschr(wide[i], c), wide[i]), OFF(p_wcsrchr(wide[i], c), wide[i]));
        }
        printf("\n");
    }
    // The character argument is an int of which the byte counts.
    printf("high bits: %d %d\n", OFF(p_strchr("km", 0x700 + 'm'), "km") != -1, p_memchr("km", 0x700 + 'm', 2) != NULL);
}

static void copied(void) {
    char b[12];
    wchar_t w[12];
    for (int from = 0; from < 3; from++)
        for (int to = 0; to < 3; to++) {
            memcpy(b, "0123456789", 11);
            printf("memmove %d %d: %d", from, to, OFF((char *)p_memmove(b + to, b + from, 5), b));
            printf(" %s\n", b);
        }
    FILL(b);
    printf("memcpy: %d", p_memcpy(b, "wxyz", 3) == b);
    printf(" %s\n", bytes(b, 5));
    for (int n = 0; n < 5; n++) {
        FILL(b);
        printf("_memccpy %d: %d", n, OFF((char *)p__memccpy(b, "wxyz", 'y', n), b));
        printf(" %s\n", bytes(b, 5));
    }
    for (int i = 0; i < TEXT_COUNT; i++) {
        FILL(b), FILL(w);
        printf("copy %d: %d %d", i, p_strcpy(b, narrow[i]) == b, p_wcscpy(w, wide[i]) == w);
        printf(" %s %s", bytes(b, 7), units(w, 7));
        printf(" append %d %d", p_strcat(b, "+\xff") == b, p_wcscat(w, L"+\xff") == w);
        printf(" %s %s\n", bytes(b, 9), units(w, 9));
    }
    for (int n = 0; n < 7; n++) {
        FILL(b), FILL(w);
        printf("count %d: %d %d", n, p_strncpy(b, "pqrs", n) == b, p_wcsncpy(w, L"pqrs", n) == w);
        printf(" %s %s", bytes(b, 8), units(w, 8));
        FILL(b);
        b[1] = 0;
        printf(" %d %s\n", p_strncat(b, "pqrs", n) == b, bytes(b, 8));
    }
}

// The secure copies: every size with every count, and what they leave up to
// the terminator.
static void secured(void) {
    char b[12];
    wchar_t w[12];
    for (int size = 0; size < 6; size++) {
#define TEXT_N(call) (FILL(b), b[0] = '0', b[1] = 0, call), b
#define TEXT_W(call) (FILL(w), w[0] = '0', w[1] = 0, call), units(w, (int)wcslen(w))
        printf("size %d: %d %s", size, TEXT_N(p_strcpy_s(b, size, "pqr")));
        printf(" %d %s\n", TEXT_W(p_wcscpy_s(w, size, L"pqr")));
        // m11_b_p01_ntdll_learn.c has a count of 0, one past the text, and an
        // appending call whose text has no terminator within the size.
        for (int count = 1; size && count < 4; count++) {
            printf("size %d count %d: %d %s", size, count, TEXT_N(p_strncpy_s(b, size, "pqr", count)));
            printf(" %d %s\n", TEXT_W(p_wcsncpy_s(w, size, L"pqr", count)));
        }
        if (size > 1) {
            printf("append size %d: %d %s", size, TEXT_N(p_strcat_s(b, size, "pqr")));
            printf(" %d %s\n", TEXT_W(p_wcscat_s(w, size, L"pqr")));
        }
        for (int count = 1; size > 1 && count < 4; count++) {
            printf("append size %d count %d: %d %s", size, count, TEXT_N(p_strncat_s(b, size, "pqr", count)));
            printf(" %d %s\n", TEXT_W(p_wcsncat_s(w, size, L"pqr", count)));
        }
        FILL(b);
        printf("memory size %d: %d %s", size, p_memcpy_s(b, size, "pqr", 3), bytes(b, 5));
        FILL(b);
        printf(" %d %s\n", p_memmove_s(b, size, "pqr", 3), bytes(b, 5));
    }
    printf("null: %d %d %d %d", p_strcpy_s(NULL, 4, "p"), p_strcat_s(NULL, 4, "p"), p_strncpy_s(NULL, 4, "p", 1),
           p_strncat_s(NULL, 4, "p", 1));
    printf(" %d %d %d", p_wcscpy_s(NULL, 4, L"p"), p_wcscat_s(NULL, 4, L"p"), p_wcsncpy_s(NULL, 4, L"p", 1));
    printf(" %d %d", p_memcpy_s(NULL, 4, "p", 1), p_memmove_s(NULL, 4, "p", 1));
    printf(" from %d %d", p_strcpy_s(b, 4, NULL), p_wcscpy_s(w, 4, NULL));
    printf(" %d %d none %d %d\n", p_memcpy_s(b, 4, NULL, 1), p_memmove_s(b, 4, NULL, 1), p_memcpy_s(NULL, 0, NULL, 0),
           p_memmove_s(NULL, 0, NULL, 0));
}

static void tokens(void) {
    static const char *const text[] = {"", ";", "one", "one;two", ";;one: two;", ":;:"};
    for (int i = 0; i < 6; i++) {
        char b[16], *c = NULL;
        wchar_t w[16], *d = NULL;
        int n = 0;
        for (n = 0; text[i][n]; n++)
            w[n] = text[i][n];
        w[n] = 0;
        strcpy(b, text[i]);
        printf("tokens %d:", i);
        for (char *t = p_strtok_s(b, ";:", &c); t; t = p_strtok_s(NULL, ";:", &c))
            printf(" %d '%s' %d", OFF(t, b), t, OFF(c, b));
        printf(" left %s |", bytes(b, n));
        for (wchar_t *t = p_wcstok_s(w, L";:", &d); t; t = p_wcstok_s(NULL, L";:", &d))
            printf(" %d '%s' %d", OFF(t, w), units(t, (int)wcslen(t)), OFF(d, w));
        printf(" left %s\n", units(w, n));
    }
}

// Every class function for every byte; the wide ones for some above.
static void classes(void) {
    for (int c = 0; c < 256; c++) {
        printf("class %02x: %x %x %x %x %x %x %x %x %x %x %x |", c, p_isalnum(c), p_isalpha(c), p_iscntrl(c),
               p_isdigit(c), p_isgraph(c), p_islower(c), p_isprint(c), p_ispunct(c), p_isspace(c), p_isupper(c),
               p_isxdigit(c));
        // Numbers and letters without a capital in Latin-1, and the soft
        // hyphen, are in m11_b_p01_ntdll_learn.c.
        int apart = c == 0xaa || c == 0xad || c == 0xb2 || c == 0xb3 || c == 0xb5 || c == 0xb9 || c == 0xba;
        if (!apart)
            printf(" %x %x %x %x %x %x %x %x", p_iswalnum(c), p_iswalpha(c), p_iswdigit(c), p_iswgraph(c), p_iswlower(c),
               p_iswprint(c), p_iswspace(c), p_iswxdigit(c));
        // And iswctype of C1 controls.
        if (!apart && (c < 0x80 || c > 0x9f))
            printf(" %x", p_iswctype(c, 0xffff));
        printf(" | %d%d%d %x", !!p___iscsym(c), !!p___iscsymf(c), !!p___isascii(c), p___toascii(c));
        printf(" %d\n", !!p_iswascii(c));
    }
    static const unsigned short above[] = {0x100, 0x3b1, 0x661, 0x2003, 0x4e00, 0xfffe};
    for (int i = 0; i < 6; i++)
        printf("class %04x: %x %x %x %x\n", above[i], p_iswctype(above[i], 0xffff), p_iswspace(above[i]),
               p_iswdigit(above[i]), p_iswascii(above[i]));
    printf("class -1: %x %x %x %x\n", p_isalnum(-1), p_iscntrl(-1), p_ispunct(-1), p_isspace(-1));
}

static void cases(void) {
    printf("tolower:");
    for (int c = 0; c < 256; c++)
        if (p_tolower(c) != c)
            printf(" %x>%x", c, p_tolower(c));
    printf("\ntoupper:");
    for (int c = 0; c < 256; c++)
        if (p_toupper(c) != c)
            printf(" %x>%x", c, p_toupper(c));
    printf("\n_tolower: %x _toupper: %x\n", p__tolower('H'), p__toupper('h'));
    printf("towlower:");
    for (int c = 0; c < 0x500; c++)
        if (p_towlower(c) != c)
            printf(" %x>%x", c, p_towlower(c));
    // Above, the letters depend on the version of Unicode
    // (m11_b_p01_ntdll_learn.c).
    printf("\ntowupper:");
    for (int c = 0; c < 0x180; c++)
        if (p_towupper(c) != c)
            printf(" %x>%x", c, p_towupper(c));
    // Letters, their neighbours, and letters above 0x7F.
    char b[12];
    wchar_t w[12];
    strcpy(b, "@AZ[`az{\xc9\xe9");
    printf("\n_strlwr: %d %s\n", p__strlwr(b) == b, bytes(b, 11));
    strcpy(b, "HhG");
    printf("_strlwr_s: %d %s null %d\n", p__strlwr_s(b, 4), bytes(b, 4), p__strlwr_s(NULL, 4));
    wcscpy(w, L"@AZ[`az{\xc9\x416");
    printf("_wcslwr: %d %s\n", p__wcslwr(w) == w, units(w, 11));
    wcscpy(w, L"@AZ[`az{\xe9\x436");
    printf("_wcsupr: %d %s\n", p__wcsupr(w) == w, units(w, 11));
    wcscpy(w, L"HhG");
    printf("_wcslwr_s: %d %s null %d", p__wcslwr_s(w, 4), units(w, 4), p__wcslwr_s(NULL, 4));
    printf(" _wcsupr_s: %d %s null %d\n", p__wcsupr_s(w, 4), units(w, 4), p__wcsupr_s(NULL, 4));
}

int main(void) {
    load();
    if (missing)
        return 100;
    compared();
    searched();
    copied();
    secured();
    tokens();
    classes();
    cases();
    return 0;
}
