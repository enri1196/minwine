// level: crt
// cflags: -Wno-deprecated-declarations
//
// M11 (D865): the 33 CRT functions Microsoft's mfc140u.dll imports that
// minwine lacked (The Last of Us Part I, run r25 stopped at _recalloc),
// each against what Learn documents for it, in the "C" locale and the
// startup multibyte code page (single-byte):
//
//   _recalloc, _expand     zeroed growth, overflow ENOMEM, size 0 frees;
//                          in-place shrink, NULL EINVAL
//   _resetstkoflw          nonzero outside an overflow
//   _wcsrev, _wcsicoll, wcsspn, wcscspn, wcspbrk, _wcslwr_s, _wcsupr_s,
//   wmemcpy_s              the string and _s rules, the error tables
//   fgetws, fputws,        a binary stream's lines; NULL arguments
//   clearerr_s
//   _itow_s, _ltow_s,      bases, a buffer one unit short, a bad radix
//   _ultow_s, _wtol
//   _wmakepath_s           Learn's example, inserted separators, sizes
//   the _mbs functions,    in the single-byte code page; NULL is EINVAL
//   _ismbcspace
//
// "<what>: ok" for each check that holds, "FAIL <what>" otherwise, the
// failure count as the exit code. The golden is the oracle's.
#include <errno.h>
#include <malloc.h>
#include <mbctype.h>
#include <mbstring.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

_CRTIMP errno_t __cdecl wmemcpy_s(wchar_t *dest, size_t destSize, const wchar_t *src, size_t count);
_CRTIMP errno_t __cdecl clearerr_s(FILE *stream);
_CRTIMP int __cdecl _resetstkoflw(void);

static int failures;

static void check(int ok, const char *what) {
    if (ok)
        printf("%s: ok\n", what);
    else {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// Learn's checks Wine 11 does not pass (D49): only with the argument
/// "learn", in the self-checking case m11_mfc_crt_learn.
static int learn;
#define LEARN_CHECK(cond, what)                                                                                      \
    do {                                                                                                             \
        if (learn)                                                                                                   \
            check((cond), (what));                                                                                   \
    } while (0)

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

/// Reset the handler count and errno before a call that should fail.
static void arm(void) {
    handled = 0;
    errno = 0;
}

static int all_zero(const unsigned char *p, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (p[i])
            return 0;
    return 1;
}

static void test_heap(void) {
    unsigned char *p = calloc(4, 4);
    memset(p, 0xab, 16);
    p = _recalloc(p, 16, 4);
    check(p != NULL && _msize(p) == 64, "_recalloc grows to count * size");
    check(p != NULL && p[0] == 0xab && p[15] == 0xab && all_zero(p + 16, 48), "_recalloc keeps the old bytes, zeroes the rest");
    unsigned char *q = _recalloc(p, 2, 4);
    check(q != NULL && _msize(q) == 8 && q[0] == 0xab, "_recalloc shrinks");
    p = q;
    arm();
    check(_recalloc(p, SIZE_MAX, 2) == NULL && errno == ENOMEM && handled == 0, "_recalloc overflow: NULL, ENOMEM, no handler");
    check(_msize(p) == 8, "_recalloc overflow leaves the block");
    check(_recalloc(p, 0, 4) == NULL, "_recalloc size 0 frees: NULL");
    q = _recalloc(NULL, 3, 5);
    check(q != NULL && _msize(q) == 15 && all_zero(q, 15), "_recalloc NULL is calloc");
    free(q);

    p = malloc(256);
    q = _expand(p, 64);
    check(q == p && _msize(q) >= 64, "_expand shrinks in place");
    free(p);
    arm();
    LEARN_CHECK(_expand(NULL, 16) == NULL && errno == EINVAL && handled == 1, "_expand NULL: NULL, EINVAL, handler");
    p = malloc(16);
    arm();
    LEARN_CHECK(_expand(p, (size_t)-1) == NULL && errno == ENOMEM, "_expand above _HEAP_MAXREQ: NULL, ENOMEM");
    check(_msize(p) == 16, "_expand failure leaves the block");
    free(p);

    check(_resetstkoflw() != 0, "_resetstkoflw outside an overflow");
}

static void test_wide_strings(void) {
    wchar_t r[] = L"abcde";
    check(_wcsrev(r) == r && wcscmp(r, L"edcba") == 0, "_wcsrev");
    wchar_t e[] = L"";
    check(_wcsrev(e) == e && e[0] == 0, "_wcsrev empty");
    check(_wcsicoll(L"Hello", L"hELLO") == 0, "_wcsicoll equal ignoring case");
    check(_wcsicoll(L"apple", L"BANANA") < 0 && _wcsicoll(L"cherry", L"BANANA") > 0, "_wcsicoll order");
    arm();
    LEARN_CHECK(_wcsicoll(NULL, L"a") == _NLSCMPERROR && errno == EINVAL && handled == 1, "_wcsicoll NULL: _NLSCMPERROR, EINVAL, handler");
    check(wcsspn(L"cabbage", L"abc") == 5, "wcsspn Learn's example");
    check(wcsspn(L"xyz", L"abc") == 0 && wcsspn(L"", L"abc") == 0, "wcsspn none");
    check(wcscspn(L"xyzbxz", L"abc") == 3 && wcscspn(L"xyz", L"abc") == 3, "wcscspn");
    const wchar_t *s = L"This is a test";
    check(wcspbrk(s, L"a") == s + 8 && wcspbrk(s, L"q") == NULL, "wcspbrk");

    wchar_t w[16] = L"MiXeD 12 z";
    check(_wcslwr_s(w, 16) == 0 && wcscmp(w, L"mixed 12 z") == 0, "_wcslwr_s");
    check(_wcsupr_s(w, 11) == 0 && wcscmp(w, L"MIXED 12 Z") == 0, "_wcsupr_s with the exact size");
    arm();
    int rc = _wcslwr_s(w, 10);
    check(rc == EINVAL && errno == EINVAL && w[0] == 0, "_wcslwr_s size below the length: EINVAL, cleared");
    LEARN_CHECK(handled == 1, "_wcslwr_s size below the length: handler");
    arm();
    rc = _wcsupr_s(NULL, 4);
    check(rc == EINVAL && errno == EINVAL, "_wcsupr_s NULL: EINVAL");
    LEARN_CHECK(handled == 1, "_wcsupr_s NULL: handler");

    wchar_t d[8];
    wmemset(d, L'x', 8);
    check(wmemcpy_s(d, 8, L"abcd", 4) == 0 && wmemcmp(d, L"abcdxxxx", 8) == 0, "wmemcpy_s copies count units");
    check(wmemcpy_s(d, 8, NULL, 0) == 0 && d[0] == L'a', "wmemcpy_s count 0: nothing");
    arm();
    check(wmemcpy_s(d, 3, L"abcd", 4) == ERANGE && errno == ERANGE && handled == 1, "wmemcpy_s too small: ERANGE, handler");
    check(d[0] == 0 && d[2] == 0 && d[3] == L'd', "wmemcpy_s too small zeroes destSize units");
    wmemset(d, L'x', 8);
    arm();
    check(wmemcpy_s(d, 8, NULL, 2) == EINVAL && errno == EINVAL && handled == 1 && d[0] == 0 && d[7] == 0,
          "wmemcpy_s NULL source: EINVAL, zeroed");
    arm();
    check(wmemcpy_s(NULL, 8, L"a", 1) == EINVAL && errno == EINVAL && handled == 1, "wmemcpy_s NULL destination: EINVAL");
}

static void test_stdio(void) {
    const char *name = "m11mc_wide.bin";
    FILE *f = fopen(name, "wb");
    check(f != NULL, "fopen for writing");
    if (!f)
        return;
    check(fputws(L"one\ntwo", f) >= 0, "fputws");
    fclose(f);
    f = fopen(name, "rb");
    check(f != NULL, "fopen for reading");
    if (!f)
        return;
    wchar_t line[16];
    check(fgetws(line, 16, f) == line && wcscmp(line, L"one\n") == 0, "fgetws through the newline");
    check(fgetws(line, 3, f) == line && wcscmp(line, L"tw") == 0, "fgetws numChars - 1 characters");
    check(fgetws(line, 16, f) == line && wcscmp(line, L"o") == 0, "fgetws to the end");
    check(fgetws(line, 16, f) == NULL && feof(f), "fgetws at the end: NULL");
    check(clearerr_s(f) == 0 && !feof(f), "clearerr_s clears the end-of-file indicator");
    arm();
    LEARN_CHECK(fgetws(NULL, 16, f) == NULL && errno == EINVAL && handled == 1, "fgetws NULL buffer: NULL, EINVAL, handler");
    arm();
    // 0 is no error for fgets (native run 51923981536); taken to be so for fgetws (D1328).
    errno = 0;
    LEARN_CHECK(fgetws(line, 0, f) == NULL && errno == 0 && handled == 0, "fgetws numChars 0: NULL, no error");
    fclose(f);
    remove(name);
    arm();
    LEARN_CHECK(fputws(NULL, stdout) == EOF && errno == EINVAL && handled == 1, "fputws NULL string: EOF, EINVAL, handler");
    arm();
    LEARN_CHECK(fputws(L"x", NULL) == EOF && errno == EINVAL && handled == 1, "fputws NULL stream: EOF, EINVAL, handler");
    arm();
    check(clearerr_s(NULL) == EINVAL && errno == EINVAL && handled == 1, "clearerr_s NULL: EINVAL, handler");
}

static void test_convert(void) {
    wchar_t b[40];
    check(_itow_s(-12345, b, 40, 10) == 0 && wcscmp(b, L"-12345") == 0, "_itow_s negative in base 10");
    check(_itow_s(-1, b, 40, 16) == 0 && wcscmp(b, L"ffffffff") == 0, "_itow_s negative in base 16 is unsigned");
    check(_ltow_s(2147483647, b, 40, 2) == 0 && wcslen(b) == 31, "_ltow_s base 2");
    check(_ultow_s(4294967295u, b, 40, 36) == 0 && wcscmp(b, L"1z141z3") == 0, "_ultow_s base 36");
    arm();
    b[0] = L'?';
    check(_itow_s(-100, b, 4, 10) == ERANGE && b[0] == 0 && errno == ERANGE && handled == 1,
          "_itow_s one unit short: ERANGE, empty, handler");
    check(_itow_s(-100, b, 5, 10) == 0 && wcscmp(b, L"-100") == 0, "_itow_s exact size");
    arm();
    check(_ultow_s(5, b, 40, 37) == EINVAL && b[0] == 0 && errno == EINVAL, "_ultow_s radix 37: EINVAL, empty");
    LEARN_CHECK(handled == 1, "_ultow_s radix 37: handler");
    arm();
    check(_ltow_s(5, NULL, 40, 10) == EINVAL && handled == 1, "_ltow_s NULL buffer: EINVAL");
    check(_wtol(L"  -42abc") == -42, "_wtol");
    errno = 0;
    check(_wtol(L"99999999999") == 2147483647 && errno == ERANGE, "_wtol saturates with ERANGE");
}

static void test_makepath(void) {
    wchar_t p[260];
    check(_wmakepath_s(p, 260, L"c", L"\\sample\\crt\\", L"crt_makepath_s", L"c") == 0 &&
              wcscmp(p, L"c:\\sample\\crt\\crt_makepath_s.c") == 0,
          "_wmakepath_s Learn's example");
    check(_wmakepath_s(p, 260, L"d:", L"dir", L"name", L".txt") == 0 && wcscmp(p, L"d:dir\\name.txt") == 0,
          "_wmakepath_s colon, separator and dot");
    check(_wmakepath_s(p, 260, NULL, L"a/b/", L"f", NULL) == 0 && wcscmp(p, L"a/b/f") == 0, "_wmakepath_s NULL parts");
    check(_wmakepath_s(p, 260, L"", L"", L"", L"") == 0 && p[0] == 0, "_wmakepath_s empty parts");
    check(_wmakepath_s(p, 8, L"c", L"d", L"f", L"e") == 0 && wcscmp(p, L"c:d\\f.e") == 0, "_wmakepath_s exact size");
    arm();
    check(_wmakepath_s(NULL, 260, L"c", NULL, NULL, NULL) == EINVAL && errno == EINVAL, "_wmakepath_s NULL path: EINVAL");
    LEARN_CHECK(handled == 1, "_wmakepath_s NULL path: handler");
    p[0] = L'?';
    arm();
    check(_wmakepath_s(p, 0, L"c", NULL, NULL, NULL) == EINVAL && errno == EINVAL && p[0] == L'?',
          "_wmakepath_s size 0: EINVAL, unchanged");
    LEARN_CHECK(handled == 1, "_wmakepath_s size 0: handler");
    p[0] = L'?';
    arm();
    check(_wmakepath_s(p, 7, L"c", L"d", L"f", L"e") == ERANGE && errno == ERANGE && p[0] == 0,
          "_wmakepath_s one unit short: ERANGE, empty");
    LEARN_CHECK(handled == 1, "_wmakepath_s one unit short: handler");
}

static void test_mbs(void) {
    const unsigned char *s = (const unsigned char *)"This is a test";
    check(_mbspbrk(s, (const unsigned char *)"a") == s + 8, "_mbspbrk");
    check(_mbspbrk(s, (const unsigned char *)"q") == NULL, "_mbspbrk none");
    check(_mbsspn((const unsigned char *)"cabbage", (const unsigned char *)"abc") == 5, "_mbsspn Learn's example");
    check(_mbscspn((const unsigned char *)"xyzbxz", (const unsigned char *)"abc") == 3, "_mbscspn");
    check(_mbscspn((const unsigned char *)"xyz", (const unsigned char *)"abc") == 3, "_mbscspn none");
    const unsigned char *t = (const unsigned char *)"abcabc";
    check(_mbsrchr(t, 'b') == t + 4 && _mbsrchr(t, 0) == t + 6 && _mbsrchr(t, 'z') == NULL, "_mbsrchr");
    check(_mbsstr(s, (const unsigned char *)"is a") == s + 5 && _mbsstr(s, (const unsigned char *)"") == s, "_mbsstr");
    check(_mbsstr(s, (const unsigned char *)"zz") == NULL, "_mbsstr none");
    check(_mbscmp((const unsigned char *)"abc", (const unsigned char *)"abc") == 0, "_mbscmp equal");
    check(_mbscmp((const unsigned char *)"abc", (const unsigned char *)"abd") < 0, "_mbscmp less");
    check(_mbscmp((const unsigned char *)"abc", (const unsigned char *)"ab") > 0, "_mbscmp longer is greater");
    check(_mbscmp((const unsigned char *)"ABC", (const unsigned char *)"abc") < 0, "_mbscmp is case-sensitive");
    check(_mbsicmp((const unsigned char *)"ABC", (const unsigned char *)"abc") == 0, "_mbsicmp equal ignoring case");
    check(_mbsicmp((const unsigned char *)"ABCDE", (const unsigned char *)"ABCD^") > 0, "_mbsicmp folds to lowercase");
    check(_mbscoll((const unsigned char *)"a", (const unsigned char *)"b") < 0 && _mbscoll((const unsigned char *)"b", (const unsigned char *)"b") == 0,
          "_mbscoll");
    check(_mbsicoll((const unsigned char *)"Hello", (const unsigned char *)"hELLO") == 0, "_mbsicoll");
    unsigned char r[] = "abcde";
    check(_mbsrev(r) == r && strcmp((char *)r, "edcba") == 0, "_mbsrev");
    unsigned char m[16] = "MiXeD 12 z";
    check(_mbslwr_s(m, 16) == 0 && strcmp((char *)m, "mixed 12 z") == 0, "_mbslwr_s");
    check(_mbsupr_s(m, 11) == 0 && strcmp((char *)m, "MIXED 12 Z") == 0, "_mbsupr_s with the exact size");
    arm();
    check(_mbslwr_s(m, 10) == EINVAL && errno == EINVAL && handled == 1, "_mbslwr_s size below the length: EINVAL, handler");
    check(_mbsinc(t) == t + 1, "_mbsinc single byte");
    check(_ismbcspace(' ') && _ismbcspace('\t') && _ismbcspace('\r'), "_ismbcspace white space");
    check(!_ismbcspace('a') && !_ismbcspace(0) && !_ismbcspace(0x8140), "_ismbcspace others");

    arm();
    LEARN_CHECK(_mbspbrk(NULL, s) == NULL && errno == EINVAL && handled == 1, "_mbspbrk NULL: NULL, EINVAL, handler");
    arm();
    check(_mbsspn(s, NULL) == 0 && errno == EINVAL && handled == 1, "_mbsspn NULL: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbscspn(NULL, s) == 0 && errno == EINVAL && handled == 1, "_mbscspn NULL: 0, EINVAL, handler");
    arm();
    check(_mbsrchr(NULL, 'a') == NULL && errno == EINVAL && handled == 1, "_mbsrchr NULL: NULL, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbsstr(s, NULL) == NULL && errno == EINVAL && handled == 1, "_mbsstr NULL: NULL, EINVAL, handler");
    arm();
    check(_mbscmp(NULL, s) == _NLSCMPERROR && errno == EINVAL && handled == 1, "_mbscmp NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    check(_mbsicmp(s, NULL) == _NLSCMPERROR && errno == EINVAL && handled == 1, "_mbsicmp NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    LEARN_CHECK(_mbscoll(NULL, s) == _NLSCMPERROR && errno == EINVAL && handled == 1, "_mbscoll NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    check(_mbsicoll(NULL, s) == _NLSCMPERROR && errno == EINVAL && handled == 1,
          "_mbsicoll NULL: _NLSCMPERROR, EINVAL, handler");
    arm();
    check(_mbsrev(NULL) == NULL && errno == EINVAL && handled == 1, "_mbsrev NULL: NULL, EINVAL, handler");
    arm();
    check(_mbsupr_s(NULL, 4) == EINVAL && errno == EINVAL && handled == 1, "_mbsupr_s NULL: EINVAL, handler");
}

int main(int argc, char **argv) {
    learn = argc > 1 && strcmp(argv[1], "learn") == 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    test_heap();
    test_wide_strings();
    test_stdio();
    test_convert();
    test_makepath();
    test_mbs();
    printf("failures: %d\n", failures);
    return failures;
}
