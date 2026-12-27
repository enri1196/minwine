// level: crt
//
// M11 (D1322, D1323): msvcrt's character classes and case functions, narrow
// and wide, over every byte and every Latin-1 character, in the "C" locale and
// in code page 1252's, against Wine's (tests/conformance/m11_b_p16_classes).
// Of the results only zero or not is shown, which is all Learn gives. A set is
// printed as ranges of its members, EOF (-1, WEOF) as "eof".
//
// Not here, because Wine's answers are not Windows': the characters in `apart`,
// byte 0x88 of the narrow classes, the upper case of U+00FF, and EOF to tolower
// and toupper. They are in m11_b_p16_learn. The rest is what native run
// 51923981536 gave too (D1332).
#define MODULE L"msvcrt.dll"
#define NARROW(Y) Y(alpha) Y(upper) Y(lower) Y(digit) Y(xdigit) Y(space) Y(punct) Y(alnum) Y(print) Y(graph) Y(cntrl)
#define CLASS(c) \
    X(int, is##c, (int)) \
    X(int, _isw##c##_l, (wint_t, _locale_t))
#define FUNCTIONS \
    NARROW(CLASS) \
    X(int, iswalpha, (wint_t)) \
    X(int, iswupper, (wint_t)) \
    X(int, iswlower, (wint_t)) \
    X(int, iswdigit, (wint_t)) \
    X(int, iswxdigit, (wint_t)) \
    X(int, iswspace, (wint_t)) \
    X(int, iswpunct, (wint_t)) \
    X(int, iswalnum, (wint_t)) \
    X(int, iswgraph, (wint_t)) \
    X(int, iswcntrl, (wint_t)) \
    X(int, _isalpha_l, (int, _locale_t)) \
    X(int, _isupper_l, (int, _locale_t)) \
    X(int, _islower_l, (int, _locale_t)) \
    X(int, _isdigit_l, (int, _locale_t)) \
    X(int, _isxdigit_l, (int, _locale_t)) \
    X(int, _isspace_l, (int, _locale_t)) \
    X(int, _isalnum_l, (int, _locale_t)) \
    X(int, _isprint_l, (int, _locale_t)) \
    X(int, _isgraph_l, (int, _locale_t)) \
    X(int, _iscntrl_l, (int, _locale_t)) \
    X(int, _isctype, (int, int)) \
    X(int, _isctype_l, (int, int, _locale_t)) \
    X(int, iswctype, (wint_t, wctype_t)) \
    X(int, is_wctype, (wint_t, wctype_t)) \
    X(int, _iswctype_l, (wint_t, wctype_t, _locale_t)) \
    X(int, isleadbyte, (int)) \
    X(int, _isleadbyte_l, (int, _locale_t)) \
    X(int, iswascii, (wint_t)) \
    X(int, tolower, (int)) \
    X(int, toupper, (int)) \
    X(int, _tolower, (int)) \
    X(int, _toupper, (int)) \
    X(int, _tolower_l, (int, _locale_t)) \
    X(int, _toupper_l, (int, _locale_t)) \
    X(wint_t, towlower, (wint_t)) \
    X(wint_t, towupper, (wint_t)) \
    X(wint_t, _towlower_l, (wint_t, _locale_t)) \
    X(wint_t, _towupper_l, (wint_t, _locale_t)) \
    X(char *, setlocale, (int, const char *))
#include <locale.h>
#include <wctype.h>
#undef isalpha
#undef isupper
#undef islower
#undef isdigit
#undef isxdigit
#undef isspace
#undef ispunct
#undef isalnum
#undef isprint
#undef isgraph
#undef iscntrl
#include "m11_b_p01.h"

static const wchar_t apart[] = L"\t\u00aa\u00ad\u00b2\u00b3\u00b5\u00b9\u00ba";

// The members among 0 to last, but for `apart`, of what `in` says.
typedef int (*Test)(int c, int which);
static int narrow(int c, int which);
static void set(const char *name, Test in, int which, int last) {
    printf("%s:", name);
    if (in(-1, which))
        printf(" eof");
    for (int c = 0, from = -1; c <= last + 1; c++) {
        int is = c <= last && in(c, which) && !(c && wcschr(apart, (wchar_t)c)) && !(c == 0x88 && in == narrow);
        if (is && from < 0)
            from = c;
        if (!is && from >= 0) {
            printf(from == c - 1 ? " %x" : " %x-%x", from, c - 1);
            from = -1;
        }
    }
    printf("\n");
}

// The classes as masks (ctype.h's _UPPER to _HEX, _ALPHA), in NARROW's order.
static const int masks[] = {_ALPHA, _UPPER, _LOWER, _DIGIT, _HEX, _SPACE, _PUNCT, _ALPHA | _DIGIT,
                            _BLANK | _PUNCT | _ALPHA | _DIGIT, _PUNCT | _ALPHA | _DIGIT, _CONTROL};
static const char *const names[] = {
#define Y(c) #c,
    NARROW(Y)
#undef Y
};

static int narrow(int c, int which) {
    int k = 0;
#define Y(n) \
    if (which == k++) \
        return p_is##n(c) != 0;
    NARROW(Y)
#undef Y
    return 0;
}

static int wide_l(int c, int which) {
    int k = 0;
#define Y(n) \
    if (which == k++) \
        return p__isw##n##_l((wint_t)c, NULL) != 0;
    NARROW(Y)
#undef Y
    return 0;
}

static int wide(int c, int which) {
    switch (which) {
    case 0: return p_iswalpha((wint_t)c) != 0;
    case 1: return p_iswupper((wint_t)c) != 0;
    case 2: return p_iswlower((wint_t)c) != 0;
    case 3: return p_iswdigit((wint_t)c) != 0;
    case 4: return p_iswxdigit((wint_t)c) != 0;
    case 5: return p_iswspace((wint_t)c) != 0;
    case 6: return p_iswpunct((wint_t)c) != 0;
    case 7: return p_iswalnum((wint_t)c) != 0;
    case 9: return p_iswgraph((wint_t)c) != 0;
    case 10: return p_iswcntrl((wint_t)c) != 0;
    }
    // Windows' msvcrt has _iswprint_l but no iswprint.
    return wide_l(c, which);
}

static int narrow_l(int c, int which) {
    switch (which) {
    case 0: return p__isalpha_l(c, NULL) != 0;
    case 1: return p__isupper_l(c, NULL) != 0;
    case 2: return p__islower_l(c, NULL) != 0;
    case 3: return p__isdigit_l(c, NULL) != 0;
    case 4: return p__isxdigit_l(c, NULL) != 0;
    case 5: return p__isspace_l(c, NULL) != 0;
    case 7: return p__isalnum_l(c, NULL) != 0;
    case 8: return p__isprint_l(c, NULL) != 0;
    case 9: return p__isgraph_l(c, NULL) != 0;
    case 10: return p__iscntrl_l(c, NULL) != 0;
    }
    // msvcrt has no _ispunct_l.
    return narrow(c, which);
}

static int ascii(int c, int which) {
    return p_iswascii((wint_t)c) != 0;
}

static int lead(int c, int which) {
    return c >= 0 && (p_isleadbyte(c) || p__isleadbyte_l(c, NULL));
}

// How many characters two functions disagree about.
static int differ(Test a, Test b, int which) {
    int n = 0;
    for (int c = -1; c < 256; c++)
        n += a(c, which) != b(c, which);
    return n;
}

static int by_mask(int c, int which) {
    return p__isctype(c, masks[which]) != 0;
}

static int by_mask_l(int c, int which) {
    return p__isctype_l(c, masks[which], NULL) != 0;
}

static int wide_by_mask(int c, int which) {
    wint_t w = (wint_t)c;
    wctype_t m = (wctype_t)masks[which];
    int is = p_iswctype(w, m) != 0;
    // The three names are one function: a difference shows as a member.
    return is + 2 * ((p_is_wctype(w, m) != 0) != is) + 4 * ((p__iswctype_l(w, m, NULL) != 0) != is);
}

static void classes(void) {
    for (int k = 0; k < 11; k++) {
        printf("is");
        set(names[k], narrow, k, 255);
        printf("  _l %d by mask %d %d\n", differ(narrow, narrow_l, k), differ(narrow, by_mask, k),
               differ(narrow, by_mask_l, k));
    }
    set("lead bytes", lead, 0, 255);
}

static void wide_classes(void) {
    for (int k = 0; k < 11; k++) {
        printf("isw");
        set(names[k], wide, k, 255);
        printf("  _l %d by mask %d\n", differ(wide, wide_l, k), differ(wide, wide_by_mask, k));
    }
    set("iswascii", ascii, 0, 0x100);
}

// What a case function changes: runs of characters moved by the same distance.
typedef int (*Map)(int c);
static int wide_upper(int c);
static int wide_upper_l(int c);
static void moves(const char *name, Map map, int last) {
    int from = 0, by = 0;
    printf("%s:", name);
    for (int c = 0; c <= last + 1; c++) {
        int not_here = (c && wcschr(apart, (wchar_t)c)) || (c == 0xff && (map == wide_upper || map == wide_upper_l));
        int d = c <= last && !not_here ? map(c) - c : 0;
        if (d == by)
            continue;
        if (by)
            printf(from == c - 1 ? " %x" : " %x-%x", from, c - 1), printf("%+d", by);
        from = c;
        by = d;
    }
    printf("\n");
}

static int lower(int c) { return p_tolower(c); }
static int upper(int c) { return p_toupper(c); }
static int lower_l(int c) { return p__tolower_l(c, NULL); }
static int upper_l(int c) { return p__toupper_l(c, NULL); }
static int wide_lower(int c) { return p_towlower((wint_t)c); }
static int wide_upper(int c) { return p_towupper((wint_t)c); }
static int wide_lower_l(int c) { return p__towlower_l((wint_t)c, NULL); }
static int wide_upper_l(int c) { return p__towupper_l((wint_t)c, NULL); }

static void cases(int wide_last) {
    moves("tolower", lower, 255);
    moves("_tolower_l", lower_l, 255);
    moves("toupper", upper, 255);
    moves("_toupper_l", upper_l, 255);
    moves("towlower", wide_lower, wide_last);
    moves("_towlower_l", wide_lower_l, wide_last);
    moves("towupper", wide_upper, wide_last);
    moves("_towupper_l", wide_upper_l, wide_last);
}

int main(void) {
    (void)bytes, (void)units;
    load();
    if (missing)
        return 100;
    printf("C locale\n");
    classes();
    wide_classes();
    cases(255);
    // _tolower and _toupper take a letter of the other case (Learn).
    printf("_tolower:");
    for (int c = 'A'; c <= 'Z'; c++)
        printf("%c", p__tolower(c));
    printf(" _toupper:");
    for (int c = 'a'; c <= 'z'; c++)
        printf("%c", p__toupper(c));
    printf("\ncode page 1252: %d\n", p_setlocale(LC_CTYPE, ".1252") != NULL);
    classes();
    wide_classes();
    cases(255);
    printf("back to C: %s\n", p_setlocale(LC_CTYPE, "C"));
    printf("isalpha(0xe9): %d\n", p_isalpha(0xe9) != 0);
    return 0;
}
