// level: crt
//
// M11 (D1322, D1323): msvcrt's multibyte functions on the code page it starts
// with, the system's (1252), against Wine's
// (tests/conformance/m11_b_p16_multibyte): what each _ismbb*, _ismbc*, _mbb* and
// _mbc* function says of every byte, the table _mbctype, and the _mbs*
// functions on short strings, some with bytes above 0x7F. Each function is
// called with its _l form and a NULL locale; "_l" shows a different answer.
// 1252 has no lead bytes: ucrtbase's m11_crt_slice3e has the double-byte pages,
// over the same bodies.
//
// Not here, but in m11_b_p16_learn: what Wine's msvcrt does not implement
// (_ismbb* but kana, lead and trail, _mbsncoll, _mbsnicoll, _mbsninc_l,
// _mbsstr_l, _mbsncat_s, _mbsncpy_s, the _s fills, _mbcasemap) or answers
// otherwise (_ismbcsymbol, 0x80 to 0xFF, also of _mbslwr and _mbsupr in the "C"
// locale, _TRUNCATE, what the fills return). The rest is what native run
// 51923981536 gave too (D1402).
#define MODULE L"msvcrt.dll"
typedef const unsigned char *U8;
#define BYTE_CLASS(n) X(int, _ismbb##n, (unsigned)) X(int, _ismbb##n##_l, (unsigned, _locale_t))
#define CHAR_CLASS(n) X(int, _ismbc##n, (unsigned)) X(int, _ismbc##n##_l, (unsigned, _locale_t))
#define CHAR_MAP(n) X(unsigned, _mb##n, (unsigned)) X(unsigned, _mb##n##_l, (unsigned, _locale_t))
#define NARROW_CLASSES(Y) Y(kana) Y(lead) Y(trail)
#define CLASSES(Y) \
    Y(alnum) Y(alpha) Y(digit) Y(graph) Y(legal) Y(lower) Y(print) Y(punct) Y(space) Y(upper) Y(hira) Y(kata) \
    Y(l0) Y(l1) Y(l2)
#define MAPS(Y) Y(btombc) Y(ctombb) Y(ctolower) Y(ctoupper) Y(ctohira) Y(ctokata) Y(cjistojms) Y(cjmstojis)
// A function and its form with a locale.
#define TWO(r, n, ...) X(r, n, (__VA_ARGS__)) X(r, n##_l, (__VA_ARGS__, _locale_t))
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(void, free, (void *)) \
    NARROW_CLASSES(BYTE_CLASS) \
    CLASSES(CHAR_CLASS) \
    MAPS(CHAR_MAP) \
    X(int, _mbbtype, (unsigned char, int)) \
    TWO(int, _mbsbtype, U8, size_t) \
    TWO(int, _ismbslead, U8, U8) \
    TWO(int, _ismbstrail, U8, U8) \
    TWO(size_t, _mbclen, U8) \
    TWO(void, _mbccpy, unsigned char *, U8) \
    TWO(errno_t, _mbccpy_s, unsigned char *, size_t, int *, U8) \
    TWO(size_t, _mbslen, U8) \
    TWO(size_t, _mbsnlen, U8, size_t) \
    TWO(size_t, _mbsnbcnt, U8, size_t) \
    TWO(size_t, _mbsnccnt, U8, size_t) \
    TWO(unsigned, _mbsnextc, U8) \
    TWO(unsigned char *, _mbsinc, U8) \
    TWO(unsigned char *, _mbsdec, U8, U8) \
    X(unsigned char *, _mbsninc, (U8, size_t)) \
    TWO(unsigned char *, _mbschr, U8, unsigned) \
    TWO(unsigned char *, _mbsrchr, U8, unsigned) \
    X(unsigned char *, _mbsstr, (U8, U8)) \
    TWO(unsigned char *, _mbspbrk, U8, U8) \
    TWO(unsigned char *, _mbsspnp, U8, U8) \
    TWO(size_t, _mbsspn, U8, U8) \
    TWO(size_t, _mbscspn, U8, U8) \
    TWO(int, _mbscmp, U8, U8) \
    TWO(int, _mbsicmp, U8, U8) \
    TWO(int, _mbscoll, U8, U8) \
    TWO(int, _mbsicoll, U8, U8) \
    TWO(int, _mbsncmp, U8, U8, size_t) \
    TWO(int, _mbsnicmp, U8, U8, size_t) \
    TWO(int, _mbsnbcmp, U8, U8, size_t) \
    TWO(int, _mbsnbicmp, U8, U8, size_t) \
    TWO(int, _mbsnbcoll, U8, U8, size_t) \
    TWO(int, _mbsnbicoll, U8, U8, size_t) \
    TWO(unsigned char *, _mbslwr, unsigned char *) \
    TWO(unsigned char *, _mbsupr, unsigned char *) \
    TWO(errno_t, _mbslwr_s, unsigned char *, size_t) \
    TWO(errno_t, _mbsupr_s, unsigned char *, size_t) \
    TWO(unsigned char *, _mbsrev, unsigned char *) \
    TWO(unsigned char *, _mbsset, unsigned char *, unsigned) \
    TWO(unsigned char *, _mbsnset, unsigned char *, unsigned, size_t) \
    TWO(unsigned char *, _mbsnbset, unsigned char *, unsigned, size_t) \
    X(unsigned char *, _mbscat, (unsigned char *, U8)) \
    X(unsigned char *, _mbscpy, (unsigned char *, U8)) \
    X(unsigned char *, _mbsdup, (U8)) \
    TWO(unsigned char *, _mbsncat, unsigned char *, U8, size_t) \
    TWO(unsigned char *, _mbsnbcat, unsigned char *, U8, size_t) \
    TWO(unsigned char *, _mbsncpy, unsigned char *, U8, size_t) \
    TWO(unsigned char *, _mbsnbcpy, unsigned char *, U8, size_t) \
    TWO(errno_t, _mbscat_s, unsigned char *, size_t, U8) \
    TWO(errno_t, _mbscpy_s, unsigned char *, size_t, U8) \
    TWO(errno_t, _mbsnbcat_s, unsigned char *, size_t, U8, size_t) \
    TWO(errno_t, _mbsnbcpy_s, unsigned char *, size_t, U8, size_t) \
    TWO(unsigned char *, _mbstok, unsigned char *, U8) \
    TWO(unsigned char *, _mbstok_s, unsigned char *, U8, unsigned char **) \
    X(char *, setlocale, (int, const char *))
#include "m11_b_p01.h"
#include <locale.h>

#define B(s) ((const unsigned char *)(s))

// The bytes `in` says yes to, as ranges.
static void set(const char *name, int (*in)(unsigned c, int which), int which, unsigned last) {
    printf("%s:", name);
    int from = -1;
    for (unsigned c = 0; c <= last + 1; c++) {
        int is = c <= last && in(c, which);
        if (is && from < 0)
            from = c;
        if (!is && from >= 0) {
            printf(from == (int)c - 1 ? " %x" : " %x-%x", from, c - 1);
            from = -1;
        }
    }
    printf("\n");
}

// Where Wine answers from its own reading of 1252 in every locale, and a tab
// that it prints: m11_b_p16_learn has these.
static int apart(unsigned c) {
    return c == '\t' || (c >= 0x80 && c <= 0xff);
}

static int is_class(unsigned c, int which) {
    int k = 0, r = 0, l = 0;
    if (which >= 3 && apart(c))
        return 0;
#define Y(n) \
    if (which == k++) \
        r = p__ismbb##n(c) != 0, l = p__ismbb##n##_l(c, NULL) != 0;
    NARROW_CLASSES(Y)
#undef Y
#define Y(n) \
    if (which == k++) \
        r = p__ismbc##n(c) != 0, l = p__ismbc##n##_l(c, NULL) != 0;
    CLASSES(Y)
#undef Y
    if (r != l)
        printf(" _l(%x)", c);
    return r;
}

static void classes(void) {
    static const char *const names[] = {
#define Y(n) "_ismbb" #n,
        NARROW_CLASSES(Y)
#undef Y
#define Y(n) "_ismbc" #n,
        CLASSES(Y)
#undef Y
    };
    // No character of two bytes has a class here.
    for (int k = 0; k < (int)(sizeof names / sizeof *names); k++)
        set(names[k], is_class, k, k < 3 ? 0xff : 0xffff);
}

static int type_is(unsigned c, int which) {
    return p__mbbtype((unsigned char)c, which & 1) == (which >> 1) - 1;
}

static int table_has(unsigned c, int bit) {
    return (((const unsigned char *)GetProcAddress(LoadLibraryW(MODULE), "_mbctype"))[c] & bit) != 0;
}

static void maps(void) {
#define Y(n) \
    printf("_mb" #n ":"); \
    for (unsigned c = 0; c < 0x10000; c++) { \
        if (apart(c)) \
            continue; \
        unsigned v = p__mb##n(c); \
        if (v != c) \
            printf(" %x>%x", c, v); \
        if (p__mb##n##_l(c, NULL) != v) \
            printf(" _l(%x)", c); \
    } \
    printf("\n");
    MAPS(Y)
#undef Y
}

static void tables(void) {
    // _MS, _MP, _M1, _M2, _SBUP and _SBLOW by index, one more than the byte.
    for (int bit = 1; bit < 0x100; bit <<= 1) {
        char name[20];
        sprintf(name, "_mbctype %x", bit);
        set(name, table_has, bit, 256);
    }
    set("_mbbtype single", type_is, 2, 0xff);
    set("_mbbtype lead", type_is, 4, 0xff);
    set("_mbbtype trail", type_is, 5, 0xff);
}

static const char *what;
static void show(const char *name, long long v, long long l) {
    printf(" %s %lld", name, v);
    if (v != l)
        printf(" _l %lld", l);
}

#define I(n, ...) show(#n, (long long)p__mbs##n(__VA_ARGS__), (long long)p__mbs##n##_l(__VA_ARGS__, NULL));
#define P(n, ...) show(#n, OFF(p__mbs##n(__VA_ARGS__), s), OFF(p__mbs##n##_l(__VA_ARGS__, NULL), s));
#define C(n, ...) show(#n, SIGN(p__mbs##n(__VA_ARGS__)), SIGN(p__mbs##n##_l(__VA_ARGS__, NULL)));

static void look(void) {
    static const char *const texts[] = {"", "a", "banana", "Caf\xe9 \xc9t\xe9", "\x81\x40\x82\xa0z", "a,b;c"};
    static const char *const sets[] = {"", "a", "ban", "\xe9 ", "\xa0\x40", ";,"};
    for (int i = 0; i < 6; i++) {
        U8 s = B(texts[i]);
        size_t n = strlen(texts[i]);
        printf("\"%s\":", bytes(s, (int)n));
        I(len, s) I(nlen, s, 3) I(nlen, s, n) I(nlen, s, 100) I(nbcnt, s, 2) I(nbcnt, s, 100) I(nccnt, s, 2)
        I(nccnt, s, 100) I(nextc, s) P(inc, s) P(dec, s, s) P(dec, s, s + n) P(chr, s, 'a') P(chr, s, 0) P(chr, s, 0xe9)
        P(rchr, s, 'a') P(rchr, s, 0)
        for (size_t k = 0; k <= n; k += 2)
            I(btype, s, k)
        printf(" ninc %d %d", OFF(p__mbsninc(s, 2), s), OFF(p__mbsninc(s, 100), s));
        show("_mbclen", p__mbclen(s), p__mbclen_l(s, NULL));
        show("_ismbslead", p__ismbslead(s, s + n), p__ismbslead_l(s, s + n, NULL));
        show("_ismbstrail", p__ismbstrail(s, s + n), p__ismbstrail_l(s, s + n, NULL));
        printf("\n");
        for (int k = 0; k < 6; k++) {
            U8 t = B(sets[k]);
            printf("  \"%s\":", bytes(t, (int)strlen(sets[k])));
            I(spn, s, t) I(cspn, s, t) P(pbrk, s, t) P(spnp, s, t)
            printf(" str %d", OFF(p__mbsstr(s, t), s));
        }
        printf("\n");
    }
}

static void compare(void) {
    static const char *const texts[] = {"", "a", "A", "ab", "AB", "b", "\xe9", "\xc9", "\x81\x40", "_"};
    for (int i = 0; i < 10; i++)
        for (int k = 0; k < 10; k++) {
            U8 a = B(texts[i]), b = B(texts[k]);
            printf("\"%s\" \"%s\":", bytes(a, (int)strlen(texts[i])), bytes(b, (int)strlen(texts[k])));
            C(cmp, a, b) C(icmp, a, b) C(ncmp, a, b, 1) C(ncmp, a, b, 2) C(nicmp, a, b, 1) C(nbcmp, a, b, 1)
            C(nbcmp, a, b, 9) C(nbicmp, a, b, 1) C(nbicmp, a, b, 9) C(ncmp, a, b, 0) C(nbicmp, a, b, 0)
            printf("\n");
        }
    // The collating forms, on letters that byte order and a dictionary order alike.
    U8 a = B("abc"), b = B("abd");
    C(coll, a, b) C(coll, a, a) C(icoll, a, B("ABC")) C(icoll, b, a) C(nbcoll, a, b, 2) C(nbcoll, a, b, 3)
    C(nbicoll, a, B("ABD"), 2) C(nbicoll, a, B("ABD"), 3) C(nbcoll, a, b, 0)
    printf("\n");
}

// A function that writes: the buffer after it, and what it returned.
static unsigned char s[24], t[24];
#define FRESH(init) memset(s, '#', sizeof s), memcpy(s, init, sizeof init), memset(t, '#', sizeof t), memcpy(t, init, sizeof init)
#define DONE(name, r, l) \
    printf("%s %s: %d \"%s\"%s\n", what, name, r, bytes(s, 14), r != l || memcmp(s, t, sizeof s) ? " _l DIFFERS" : "");
#define W(n, init, ...) \
    { \
        FRESH(init); \
        int r = OFF(p__mbs##n(s, ##__VA_ARGS__), s), l = OFF(p__mbs##n##_l(t, ##__VA_ARGS__, NULL), t); \
        DONE(#n, r, l) \
    }
#define E(n, init, ...) \
    { \
        FRESH(init); \
        *p__errno() = 0; \
        int r = p__mbs##n(s, __VA_ARGS__), l = p__mbs##n##_l(t, __VA_ARGS__, NULL); \
        DONE(#n, r, l) \
    }

static void change(void) {
    what = "case";
    W(lwr, "ABC xyz_") W(upr, "ABC xyz_") W(lwr, "") E(lwr_s, "AbC", 4) E(upr_s, "AbC", 4) E(upr_s, "AbC", 9)
    what = "turned";
    W(rev, "") W(rev, "a") W(rev, "abcd") W(rev, "\x81\x40z")
    what = "filled";
    W(set, "abcd", 'x') W(set, "", 'x') W(set, "ab", 0xe9)
    FRESH("abcd"), p__mbsnset(s, 'x', 2), p__mbsnset_l(t, 'x', 9, NULL);
    printf("filled nset: %s %s\n", bytes(s, 5), bytes(t, 5));
    FRESH("abcd"), p__mbsnbset(s, 'x', 2), p__mbsnbset_l(t, 'x', 9, NULL);
    printf("filled nbset: %s %s\n", bytes(s, 5), bytes(t, 5));
    what = "put behind";
    W(ncat, "ab", B("cdef"), 2) W(ncat, "ab", B("cdef"), 9) W(ncat, "ab", B("cdef"), 0) W(nbcat, "ab", B("cdef"), 2)
    W(nbcat, "ab", B("cdef"), 9) W(nbcat, "", B("\x81\x40"), 1)
    E(cat_s, "ab", 5, B("cd")) E(nbcat_s, "ab", 9, B("cdef"), 2)
    what = "copied";
    W(ncpy, "", B("cdef"), 2) W(ncpy, "", B("cd"), 5) W(ncpy, "", B("cd"), 0) W(nbcpy, "", B("cdef"), 2)
    W(nbcpy, "", B("cd"), 5) W(nbcpy, "", B("\x81\x40z"), 1)
    E(cpy_s, "", 3, B("cd")) E(nbcpy_s, "", 9, B("cdef"), 2)
    FRESH("ab");
    int r = OFF(p__mbscat(s, B("cd")), s), l = OFF(p__mbscpy(t, B("abcd")), t);
    DONE("cat and cpy", r, l)
    unsigned char *copy = p__mbsdup(B("abc"));
    printf("_mbsdup \"%s\"\n", bytes(copy, 4));
    p_free(copy);
    FRESH("ab");
    p__mbccpy(s, B("\x81\x40")), p__mbccpy_l(t, B("\x81\x40"), NULL);
    DONE("_mbccpy", 0, 0)
    int n = -1, nl = -1;
    FRESH("ab");
    r = p__mbccpy_s(s, 1, &n, B("xy")), l = p__mbccpy_s_l(t, 1, &nl, B("xy"), NULL);
    DONE("_mbccpy_s", r, l)
    printf("%d %d\n", n, nl);
}

static void tokens(void) {
    static const char text[] = ",a, bc;;\xe9";
    unsigned char *next = NULL, *next_l = NULL;
    printf("tokens:");
    FRESH(text);
    for (unsigned char *p = p__mbstok(s, B(", ")); p; p = p__mbstok(NULL, B(", ;")))
        printf(" [%s]", bytes(p, (int)strlen((char *)p)));
    printf(" |");
    for (unsigned char *p = p__mbstok_l(t, B(", "), NULL); p; p = p__mbstok_l(NULL, B(", ;"), NULL))
        printf(" [%s]", bytes(p, (int)strlen((char *)p)));
    printf(" |");
    FRESH(text);
    for (unsigned char *p = p__mbstok_s(s, B(", "), &next); p; p = p__mbstok_s(NULL, B(", ;"), &next))
        printf(" [%s]", bytes(p, (int)strlen((char *)p)));
    printf(" |");
    for (unsigned char *p = p__mbstok_s_l(t, B(", "), &next_l, NULL); p; p = p__mbstok_s_l(NULL, B(", ;"), &next_l, NULL))
        printf(" [%s]", bytes(p, (int)strlen((char *)p)));
    printf("\n");
}

int main(void) {
    (void)units;
    load();
    if (missing)
        return 100;
    tables();
    for (int k = 0; k < 2; k++) {
        printf("locale %s\n", p_setlocale(LC_CTYPE, k ? ".1252" : "C") ? k ? "1252" : "C" : "none");
        classes();
        maps();
        what = "case";
        if (k) {
            W(lwr, "Z\xc9\xe9") W(upr, "z\xc9\xe9")
        }
        C(icmp, B("\xc9"), B("\xe9"))
        printf("\n");
    }
    p_setlocale(LC_CTYPE, "C");
    look();
    compare();
    change();
    tokens();
    return 0;
}
