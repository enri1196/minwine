// level: crt
//
// M11 (D1271): what ucrtbase lacked, against Wine's
// (tests/conformance/m11_b_p01_ucrt): the character classes with a locale,
// rotations, intmax_t conversions, strings, _wsopen and the C++ runtime's
// plain functions. What Wine does otherwise than Microsoft Learn is in
// m11_b_p01_ucrt_learn.c. Prints results and offsets, never an address.
#define MODULE L"ucrtbase.dll"
#define CLASSES(X) \
    X(alpha) X(upper) X(lower) X(digit) X(xdigit) X(space) X(punct) X(alnum) X(print) X(graph) X(cntrl)
#define NARROW(n) X(int, _is##n##_l, (int, void *))
#define WIDE(n) X(int, _isw##n##_l, (wint_t, void *))
#define FUNCTIONS \
    CLASSES(NARROW) CLASSES(WIDE) \
    X(int, __isascii, (int)) \
    X(int, __toascii, (int)) \
    X(int, __iscsym, (int)) \
    X(int, __iscsymf, (int)) \
    X(int, __iswcsym, (wint_t)) \
    X(int, __iswcsymf, (wint_t)) \
    X(unsigned short, wctrans, (const char *)) \
    X(wint_t, towctrans, (wint_t, unsigned short)) \
    X(void *, _create_locale, (int, const char *)) \
    X(void, _free_locale, (void *)) \
    X(void *, _get_current_locale, (void)) \
    X(int, ___mb_cur_max_l_func, (void *)) \
    X(unsigned, _rotl, (unsigned, int)) \
    X(unsigned, _rotr, (unsigned, int)) \
    X(unsigned long, _lrotl, (unsigned long, int)) \
    X(unsigned long, _lrotr, (unsigned long, int)) \
    X(unsigned __int64, _rotl64, (unsigned __int64, int)) \
    X(unsigned __int64, _rotr64, (unsigned __int64, int)) \
    X(unsigned __int64, _byteswap_uint64, (unsigned __int64)) \
    X(__int64, _strtoimax_l, (const char *, char **, int, void *)) \
    X(unsigned __int64, _strtoumax_l, (const char *, char **, int, void *)) \
    X(__int64, _wcstoimax_l, (const wchar_t *, wchar_t **, int, void *)) \
    X(unsigned __int64, _wcstoumax_l, (const wchar_t *, wchar_t **, int, void *)) \
    X(__int64, wcstoimax, (const wchar_t *, wchar_t **, int)) \
    X(unsigned __int64, wcstoumax, (const wchar_t *, wchar_t **, int)) \
    X(char *, _strset, (char *, int)) \
    X(char *, _strnset, (char *, int, size_t)) \
    X(wchar_t *, wcsncat, (wchar_t *, const wchar_t *, size_t)) \
    X(size_t, __strncnt, (const char *, size_t)) \
    X(void *, _memccpy, (void *, const void *, int, size_t)) \
    X(int, memmove_s, (void *, size_t, const void *, size_t)) \
    X(int, _wsopen, (const wchar_t *, int, int, ...)) \
    X(int, _close, (int)) \
    X(int, _write, (int, const void *, unsigned)) \
    X(int, _wunlink, (const wchar_t *)) \
    X(int, _set_error_mode, (int)) \
    X(unsigned long, __threadid, (void)) \
    X(uintptr_t, __threadhandle, (void)) \
    X(void *, _set_purecall_handler, (void *)) \
    X(void *, _get_purecall_handler, (void)) \
    X(void *, set_unexpected, (void *)) \
    X(void *, _get_unexpected, (void)) \
    X(void *, _set_se_translator, (void *)) \
    X(int, __std_type_info_compare, (const void *, const void *)) \
    X(size_t, __std_type_info_hash, (const void *)) \
    X(void **, __current_exception, (void)) \
    X(void **, __current_exception_context, (void)) \
    X(void **, __pxcptinfoptrs, (void)) \
    X(int *, __processing_throw, (void)) \
    X(int *, _errno, (void)) \
    X(void *, _set_invalid_parameter_handler, (void *)) \
    X(void, free, (void *))
#include "m11_b_p01.h"
#include <fcntl.h>
#include <locale.h>
#include <share.h>
#include <sys/stat.h>

static int invalid;

static void __cdecl on_invalid(const wchar_t *e, const wchar_t *f, const wchar_t *g, unsigned l, uintptr_t r) {
    invalid++;
}

// What the call left: errno and how often the handler ran.
static const char *left(void) {
    static char ring[4][24];
    static int at;
    char *out = ring[at++ & 3];
    sprintf(out, "errno %d handler %d", *p__errno(), invalid);
    *p__errno() = 0;
    invalid = 0;
    return out;
}

static void classes(void) {
    void *c = p__create_locale(LC_ALL, "C");
    printf("locale: %d %d %d\n", c != NULL, p____mb_cur_max_l_func(c), p____mb_cur_max_l_func(NULL));
#define ONE(n) \
    { \
        unsigned h = 0, w = 0; \
        for (int i = -1; i < 256; i++) \
            h = h * 31 + !!p__is##n##_l(i, c) + 3 * !!p__is##n##_l(i, NULL); \
        for (int i = 0; i < 128; i++) \
            w = w * 31 + !!p__isw##n##_l((wint_t)i, c); \
        printf(#n ": %08x %08x eof %d\n", h, w, !!p__isw##n##_l(0xffff, NULL)); \
    }
    CLASSES(ONE)
    printf("symbols:");
    for (const char *s = "a_9Z -\x7f"; *s; s++)
        printf(" %d%d%d%d", !!p___iscsym(*s), !!p___iscsymf(*s), !!p___iswcsym(*s), !!p___iswcsymf(*s));
    printf("\nascii: %d %d %d %d %x\n", p___isascii(0), !!p___isascii(127), p___isascii(128), p___isascii(-1),
           p___toascii(0x1c1));
    unsigned short up = p_wctrans("toupper"), low = p_wctrans("tolower");
    printf("wctrans: %d %d %d | %x %x %x\n", up, low, p_wctrans("other"), p_towctrans('q', up), p_towctrans('Q', low),
           p_towctrans(0xe9, up));
    p__free_locale(c);
    void *now = p__get_current_locale();
    printf("current: %d %d\n", now != NULL, p__isalpha_l('a', now) != 0);
    p__free_locale(now);
}

static void numbers(void) {
    printf("rot: %x %x %x %x\n", p__rotl(0x80000001, 4), p__rotl(0x12345678, -8), p__rotr(0x80000001, 4),
           p__rotr(1, 33));
    printf("lrot: %lx %lx\n", p__lrotl(0x80000001, 1), p__lrotr(1, 1));
    printf("rot64: %llx %llx %llx\n", (long long)p__rotl64(0x8000000000000001ull, 4),
           (long long)p__rotr64(0x8000000000000001ull, 68), (long long)p__rotl64(1, -1));
    printf("swap: %llx\n", (long long)p__byteswap_uint64(0x0102030405060708ull));
    char *e;
    wchar_t *f;
    static const char s[] = " -0x7fZ", big[] = "99999999999999999999";
    static const wchar_t w[] = L"-12.", wide_big[] = L"-99999999999999999999";
    printf("_strtoimax_l: %lld", (long long)p__strtoimax_l(s, &e, 0, NULL));
    printf(" end %d %s", OFF(e, s), left());
    printf(" | %llx", (long long)p__strtoimax_l(big, NULL, 10, NULL));
    printf(" %s\n", left());
    printf("_strtoumax_l: %llx", (long long)p__strtoumax_l(big, &e, 10, NULL));
    printf(" end %d %s\n", OFF(e, big), left());
    printf("wcstoimax: %lld", (long long)p_wcstoimax(w, &f, 10));
    printf(" end %d %s", OFF(f, w), left());
    printf(" | %llx", (long long)p__wcstoimax_l(wide_big, NULL, 10, NULL));
    printf(" %s\n", left());
    printf("wcstoumax: %llx", (long long)p_wcstoumax(w, &f, 10));
    printf(" end %d %s", OFF(f, w), left());
    printf(" | %llx", (long long)p__wcstoumax_l(wide_big + 1, NULL, 10, NULL));
    printf(" %s\n", left());
}

static void strings(void) {
    char b[10] = "hello";
    wchar_t w[10] = L"ab";
    p__strnset(b, 'x', 2);
    printf("_strnset: %s", bytes(b, 7));
    p__strnset(b, 'y', 99);
    printf(" %s", bytes(b, 7));
    printf(" | _strset: %d %s\n", p__strset(b, 'z') == b, bytes(b, 7));
    printf("wcsncat: %d %s", p_wcsncat(w, L"cdef", 2) == w, units(w, 6));
    printf(" %s\n", units(p_wcsncat(w, L"g", 9), 6));
    printf("counts: %d %d\n", (int)p___strncnt("abc", 2), (int)p___strncnt("abc", 9));
    FILL(b);
    printf("_memccpy: %d %s", OFF((char *)p__memccpy(b, "abcd", 'c', 4), b), bytes(b, 5));
    printf(" none %d %s\n", OFF((char *)p__memccpy(b, "wxyz", 'c', 2), b), bytes(b, 3));
    memcpy(b, "012345", 7);
    printf("memmove_s: %d %s", p_memmove_s(b + 1, 9, b, 5), bytes(b, 7));
    printf(" %s", left());
    printf(" | small %d", p_memmove_s(b, 2, "xyz", 3));
    printf(" %s %s", bytes(b, 3), left());
    printf(" | null %d", p_memmove_s(b, 9, NULL, 3));
    printf(" %s | none %d\n", left(), p_memmove_s(NULL, 0, NULL, 0));
}

static void files(void) {
    static const wchar_t name[] = L"m11_b_p01_ucrt.tmp";
    int fd = p__wsopen(name, _O_CREAT | _O_TRUNC | _O_RDWR, _SH_DENYRW, _S_IREAD | _S_IWRITE);
    printf("_wsopen: %d write %d", fd >= 0, p__write(fd, "abc", 3));
    int again = p__wsopen(name, _O_RDONLY, _SH_DENYNO);
    printf(" shared %d %s", again >= 0, left());
    p__close(fd);
    printf(" unlink %d", p__wunlink(name));
    fd = p__wsopen(name, _O_RDONLY, _SH_DENYNO);
    printf(" missing %d %s", fd, left());
    fd = p__wsopen(NULL, _O_RDONLY, _SH_DENYNO);
    printf(" null %d %s\n", fd, left());
}

static void __cdecl handler(void) {
}

static void runtime(void) {
    printf("_set_error_mode: %d", p__set_error_mode(3));
    printf(" %d", p__set_error_mode(1));
    printf(" %d %d\n", p__set_error_mode(3), p__set_error_mode(0));
    printf("thread: %d %d\n", p___threadid() == GetCurrentThreadId(), p___threadhandle() == (uintptr_t)GetCurrentThread());
    printf("purecall: %d %d", p__get_purecall_handler() == NULL, p__set_purecall_handler(handler) == NULL);
    printf(" %d", p__get_purecall_handler() == handler);
    printf(" %d\n", p__set_purecall_handler(NULL) == handler);
    p_set_unexpected(handler);
    printf("unexpected: %d", p__get_unexpected() == handler);
    // What _get_unexpected gives then is in m11_b_p01_ucrt_learn.
    printf(" %d\n", p_set_unexpected(NULL) == handler);
    printf("translator: %d", p__set_se_translator(handler) == NULL);
    printf(" %d\n", p__set_se_translator(NULL) == handler);
    // __std_type_info_data: a cached name's pointer, then the raw name.
    struct {
        void *undecorated;
        char name[16];
    } a = {NULL, ".?AVA@@"}, b = {NULL, ".?AVB@@"}, c = {NULL, ".?AVA@@"};
    printf("type_info: %d %d %d", p___std_type_info_compare(&a, &b), p___std_type_info_compare(&b, &a),
           p___std_type_info_compare(&a, &c));
    printf(" %d %d\n", p___std_type_info_hash(&a) == p___std_type_info_hash(&c),
           p___std_type_info_hash(&a) == p___std_type_info_hash(&b));
    printf("exception: %d %d %d %d\n", *p___current_exception() == NULL, *p___current_exception_context() == NULL,
           *p___pxcptinfoptrs() == NULL, *p___processing_throw());
}

int main(void) {
    load();
    if (missing)
        return 100;
    p__set_invalid_parameter_handler(on_invalid);
    classes();
    numbers();
    strings();
    files();
    runtime();
    return 0;
}
