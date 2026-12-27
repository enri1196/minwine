// level: crt
// link: vcruntime140_jmp
// cflags: -fms-extensions -fasynchronous-unwind-tables -Wno-deprecated-declarations
//
// M11 (D796): the ucrtbase and vcruntime140 functions God of War (2018) and
// God of War Ragnarok import that minwine lacked, each against what Learn
// documents for it, in the "C" locale and the startup multibyte code page:
//
//   _chmod            the read-only attribute follows _S_IWRITE; NULL and a
//                     missing name fail
//   _ctime64          asctime(_localtime64(t)) in asctime's buffer; a
//                     negative time is NULL without the handler (native run
//                     C11), and so is one past January 19, 3001 (C12)
//   _filelengthi64    the length, the position kept; _telli64 the position;
//   _telli64          a bad descriptor is EBADF through the handler
//   freopen,          the same FILE on a new file, the old one closed; an
//   _wfreopen         empty name and a NULL mode are EINVAL
//   _mbschr           the terminator found; NULL is EINVAL
//   _mbsnbcpy         strncpy's padding and no terminator; NULL is EINVAL
//   _mktemp_s         base, a letter from 'a', five digits; the letter
//                     advances past an existing file; bad templates
//   qsort_s           the context reaches the comparison; NULL comparison
//                     and zero width are EINVAL
//   strncat_s,        Learn's examples, _TRUNCATE and STRUNCATE, a NULL
//   wcsncat_s         source left unmodified
//   _ui64tow_s        bases, a buffer one unit short (ERANGE), a bad radix
//   _utime64          the times set; a missing file, a directory, a bad time
//   wcsrtombs         the terminator, a count limit, counting only, EILSEQ
//   wcstok            with a context and with NULL (the thread's own)
//   _wcsupr           in place; NULL is EINVAL
//   __intrinsic_setjmp,  vcruntime140's: the values returned, a longjmp
//   longjmp              through __finally blocks, longjmp(env, 0) is 1
//
// "observe" lines print what Learn leaves open (the _mktemp_s digits, the
// _mktemp_s result when all 26 names exist is not reached). Self-checking
// (D49): "FAIL <what>" for each difference, the failure count as the exit
// code. Where native runs C4, C11 and C12 (docs/m11-evidence/typed/, D1463) have it
// otherwise than Learn, it is as they have it.
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <mbstring.h>
#include <search.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/utime.h>
#include <time.h>
#include <wchar.h>
#include <windows.h>

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

#define CHECK(cond, ...)                                                                                             \
    do {                                                                                                             \
        if (!(cond))                                                                                                 \
            FAIL(__VA_ARGS__);                                                                                       \
    } while (0)

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void make_file(const char *name, const char *text) {
    FILE *f = fopen(name, "wb");
    if (!f) {
        FAIL("cannot create %s", name);
        return;
    }
    fputs(text, f);
    fclose(f);
}

static int read_file(const char *name, char *buf, size_t size) {
    FILE *f = fopen(name, "rb");
    if (!f)
        return -1;
    size_t n = fread(buf, 1, size - 1, f);
    buf[n] = 0;
    fclose(f);
    return (int)n;
}

static void test_chmod(void) {
    const char *name = "m11cg_chmod.txt";
    make_file(name, "x");
    CHECK(_chmod(name, _S_IREAD) == 0, "_chmod read-only");
    CHECK(GetFileAttributesA(name) & FILE_ATTRIBUTE_READONLY, "_chmod set FILE_ATTRIBUTE_READONLY");
    CHECK(_chmod(name, _S_IREAD | _S_IWRITE) == 0, "_chmod writable");
    CHECK(!(GetFileAttributesA(name) & FILE_ATTRIBUTE_READONLY), "_chmod cleared FILE_ATTRIBUTE_READONLY");
    errno = 0;
    CHECK(_chmod("m11cg_missing.txt", _S_IWRITE) == -1 && errno == ENOENT, "_chmod missing: ENOENT (errno %d)", errno);
    handled = 0;
    errno = 0;
    CHECK(_chmod(NULL, _S_IWRITE) == -1 && errno == EINVAL && handled == 1, "_chmod NULL: EINVAL with the handler");
    DeleteFileA(name);
}

static void test_ctime(void) {
    __time64_t t = 86400 * 365;
    char *r = _ctime64(&t);
    struct tm *lt = _localtime64(&t);
    char expect[32];
    strcpy(expect, asctime(lt));
    CHECK(r != NULL && strlen(r) == 25 && r[24] == '\n', "_ctime64 26 characters with the newline");
    r = _ctime64(&t);
    CHECK(r != NULL && strcmp(r, expect) == 0, "_ctime64 is asctime(_localtime64()): \"%s\" vs \"%s\"", r ? r : "(null)", expect);
    CHECK(r == asctime(lt), "_ctime64 shares asctime's buffer");
    __time64_t neg = -1;
    handled = 0;
    errno = 0;
    CHECK(_ctime64(&neg) == NULL && errno == EINVAL && handled == 0, "_ctime64 negative: NULL, EINVAL");
    handled = 0;
    errno = 0;
    CHECK(_ctime64(NULL) == NULL && errno == EINVAL && handled == 1, "_ctime64 NULL: NULL, EINVAL, handler");
    __time64_t late = 32536850400LL;
    errno = 0;
    CHECK(_ctime64(&late) == NULL && errno == EINVAL, "_ctime64 past 3001-01-19: NULL, EINVAL");

    /* D1030: the __time32_t forms. */
    __time32_t t32 = 86400 * 365;
    r = _ctime32(&t32);
    CHECK(r != NULL && strcmp(r, expect) == 0, "_ctime32 is asctime(_localtime32()): \"%s\" vs \"%s\"", r ? r : "(null)", expect);
    CHECK(r == asctime(lt), "_ctime32 shares asctime's buffer");
    __time32_t neg32 = -1;
    handled = 0;
    errno = 0;
    CHECK(_ctime32(&neg32) == NULL && errno == EINVAL && handled == 0, "_ctime32 negative: NULL, EINVAL");
    handled = 0;
    errno = 0;
    CHECK(_ctime32(NULL) == NULL && errno == EINVAL && handled == 1, "_ctime32 NULL: NULL, EINVAL, handler");
    __time32_t late32 = 2147483647;
    errno = 0;
    CHECK(_ctime32(&late32) == NULL && errno == EINVAL, "_ctime32 past 2038-01-18: NULL, EINVAL");
    __time32_t out32 = 0;
    __time64_t before = _time64(NULL);
    __time32_t now32 = _time32(&out32);
    __time64_t after = _time64(NULL);
    CHECK(now32 == out32, "_time32 returns what it stores");
    CHECK(now32 >= before && now32 <= after, "_time32 is _time64's time");
    CHECK(_time32(NULL) >= now32, "_time32(NULL)");
}

static void test_lowio(void) {
    const char *name = "m11cg_len.bin";
    int fd = _open(name, _O_CREAT | _O_TRUNC | _O_RDWR | _O_BINARY, _S_IREAD | _S_IWRITE);
    CHECK(fd >= 0, "_open %s", name);
    if (fd < 0)
        return;
    CHECK(_write(fd, "0123456789", 10) == 10, "_write");
    CHECK(_lseeki64(fd, 3, SEEK_SET) == 3, "_lseeki64");
    CHECK(_filelengthi64(fd) == 10, "_filelengthi64 is 10");
    CHECK(_telli64(fd) == 3, "_filelengthi64 kept the position; _telli64 is %lld", (long long)_telli64(fd));
    char c = 0;
    CHECK(_read(fd, &c, 1) == 1 && c == '3', "read at the kept position");
    CHECK(_telli64(fd) == 4, "_telli64 after a read");
    _close(fd);
    handled = 0;
    errno = 0;
    CHECK(_filelengthi64(fd) == -1 && errno == EBADF && handled == 1, "_filelengthi64 closed fd: EBADF, handler");
    handled = 0;
    errno = 0;
    CHECK(_telli64(-1) == -1 && errno == EBADF && handled == 1, "_telli64 -1: EBADF, handler");
    DeleteFileA(name);
}

static void test_freopen(void) {
    char buf[32];
    FILE *f = fopen("m11cg_a.txt", "w");
    CHECK(f != NULL, "fopen m11cg_a.txt");
    if (!f)
        return;
    fputs("one", f);
    FILE *r = freopen("m11cg_b.txt", "w", f);
    CHECK(r == f, "freopen returns the same FILE");
    if (r) {
        fputs("two", r);
        fclose(r);
    }
    CHECK(read_file("m11cg_a.txt", buf, sizeof buf) == 3 && strcmp(buf, "one") == 0, "freopen flushed and closed the old file");
    CHECK(read_file("m11cg_b.txt", buf, sizeof buf) == 3 && strcmp(buf, "two") == 0, "freopen wrote the new file");

    f = _wfopen(L"m11cg_a.txt", L"r");
    CHECK(f != NULL, "_wfopen m11cg_a.txt");
    if (f) {
        r = _wfreopen(L"m11cg_b.txt", L"r", f);
        CHECK(r == f, "_wfreopen returns the same FILE");
        CHECK(r && fgets(buf, sizeof buf, r) && strcmp(buf, "two") == 0, "_wfreopen reads the new file");
        if (r)
            fclose(r);
    }

    f = fopen("m11cg_a.txt", "r");
    if (f) {
        handled = 0;
        errno = 0;
        CHECK(freopen("", "r", f) == NULL && errno == EINVAL && handled == 0, "freopen empty name: NULL, EINVAL");
        handled = 0;
        errno = 0;
        CHECK(freopen("m11cg_b.txt", NULL, f) == NULL && errno == EINVAL && handled == 1,
              "freopen NULL mode: NULL, EINVAL, handler");
        errno = 0;
        CHECK(freopen("m11cg_missing.txt", "r", f) == NULL && errno == ENOENT, "freopen missing file: NULL, ENOENT");
    }
    DeleteFileA("m11cg_a.txt");
    DeleteFileA("m11cg_b.txt");
}

static void test_mbs(void) {
    const unsigned char s[] = "abcabc";
    CHECK(_mbschr(s, 'c') == s + 2, "_mbschr finds the first 'c'");
    CHECK(_mbschr(s, 0) == s + 6, "_mbschr finds the terminator");
    CHECK(_mbschr(s, 'z') == NULL, "_mbschr missing is NULL");
    handled = 0;
    errno = 0;
    CHECK(_mbschr(NULL, 'a') == NULL && errno == EINVAL && handled == 1, "_mbschr NULL: NULL, EINVAL, handler");

    unsigned char d[8];
    memset(d, 'X', sizeof d);
    CHECK(_mbsnbcpy(d, (const unsigned char *)"ab", 5) == d, "_mbsnbcpy returns the destination");
    CHECK(memcmp(d, "ab\0\0\0XXX", 8) == 0, "_mbsnbcpy pads with NULs up to the count");
    memset(d, 'X', sizeof d);
    _mbsnbcpy(d, (const unsigned char *)"abcdef", 3);
    CHECK(memcmp(d, "abcXXXXX", 8) == 0, "_mbsnbcpy does not terminate a cut string");
    handled = 0;
    errno = 0;
    CHECK(_mbsnbcpy(NULL, s, 1) == NULL && errno == EINVAL && handled == 1, "_mbsnbcpy NULL: NULL, EINVAL, handler");
}

static void test_mktemp(void) {
    char t[] = "m11cgXXXXXX";
    CHECK(_mktemp_s(t, sizeof t) == 0, "_mktemp_s");
    CHECK(strncmp(t, "m11cga", 6) == 0, "_mktemp_s first letter 'a': %s", t);
    int digits = 1;
    for (int i = 6; i < 11; i++)
        digits &= t[i] >= '0' && t[i] <= '9';
    CHECK(digits && t[11] == 0, "_mktemp_s five digits: %s", t);
    printf("observe _mktemp_s %s, thread id %lu\n", t, GetCurrentThreadId());
    make_file(t, "");
    char u[] = "m11cgXXXXXX";
    CHECK(_mktemp_s(u, sizeof u) == 0 && strncmp(u, "m11cgb", 6) == 0 && strcmp(u + 6, t + 6) == 0,
          "_mktemp_s next letter past an existing file: %s", u);
    DeleteFileA(t);

    char bad[] = "m11cgXXXX";
    handled = 0;
    errno = 0;
    CHECK(_mktemp_s(bad, sizeof bad) == EINVAL && bad[0] == 0 && errno == EINVAL && handled == 1,
          "_mktemp_s too few X: EINVAL, empty string, handler");
    char small[] = "XXXXXX";
    handled = 0;
    CHECK(_mktemp_s(small, 6) == EINVAL && small[0] == 0 && handled == 1, "_mktemp_s size at the X count: EINVAL");
    handled = 0;
    CHECK(_mktemp_s(NULL, 12) == EINVAL && handled == 1, "_mktemp_s NULL: EINVAL, handler");
}

struct sort_ctx {
    int direction;
    int calls;
};

static int __cdecl by_context(void *ctx, const void *a, const void *b) {
    struct sort_ctx *c = ctx;
    c->calls++;
    int x = *(const int *)a, y = *(const int *)b;
    return c->direction * ((x > y) - (x < y));
}

static void test_qsort_s(void) {
    int v[] = {5, 3, 9, 1, 7, 3, 0, 8};
    struct sort_ctx c = {-1, 0};
    qsort_s(v, 8, sizeof v[0], by_context, &c);
    int sorted = 1;
    for (int i = 1; i < 8; i++)
        sorted &= v[i - 1] >= v[i];
    CHECK(sorted && c.calls > 0, "qsort_s sorts by the context's direction");
    handled = 0;
    errno = 0;
    qsort_s(v, 8, sizeof v[0], NULL, &c);
    CHECK(errno == EINVAL && handled == 1, "qsort_s NULL comparison: EINVAL, handler");
    handled = 0;
    errno = 0;
    qsort_s(v, 8, 0, by_context, &c);
    CHECK(errno == EINVAL && handled == 1, "qsort_s zero width: EINVAL, handler");
    handled = 0;
    qsort_s(NULL, 0, sizeof v[0], by_context, &c);
    CHECK(handled == 0, "qsort_s NULL base with no elements is valid");
}

static void ncat(const char *init, const char *src, size_t count, int want_ret, const char *want) {
    char d[10];
    strcpy(d, init);
    handled = 0;
    int r = strncat_s(d, sizeof d, src, count);
    CHECK(r == want_ret && strcmp(d, want) == 0, "strncat_s(\"%s\", \"%s\", %lld) = %d \"%s\", want %d \"%s\"", init, src,
          (long long)count, r, d, want_ret, want);
}

static void test_ncat(void) {
    ncat("hi ", "there", 4, 0, "hi ther");
    ncat("hi ", "there", 5, 0, "hi there");
    ncat("hi ", "there", 6, 0, "hi there");
    ncat("hello ", "there", 4, ERANGE, "");
    CHECK(handled == 1, "strncat_s too small calls the handler");
    ncat("hello ", "there", _TRUNCATE, STRUNCATE, "hello the");
    ncat("hello ", "!", _TRUNCATE, 0, "hello !");
    char d[10] = "keep";
    handled = 0;
    CHECK(strncat_s(d, sizeof d, NULL, 1) == EINVAL && d[0] == 0 && handled == 1,
          "strncat_s NULL source: EINVAL, cleared"); // native run C13
    strcpy_s(d, sizeof d, "keep");
    handled = 0;
    CHECK(strncat_s(d, 0, "x", 1) == EINVAL && strcmp(d, "keep") == 0 && handled == 1, "strncat_s size 0: EINVAL");

    wchar_t w[8] = L"ab";
    CHECK(wcsncat_s(w, 8, L"cdefgh", 3) == 0 && wcscmp(w, L"abcde") == 0, "wcsncat_s appends 3");
    CHECK(wcsncat_s(w, 8, L"xyz", _TRUNCATE) == STRUNCATE && wcscmp(w, L"abcdexy") == 0, "wcsncat_s _TRUNCATE");
    handled = 0;
    CHECK(wcsncat_s(w, 8, L"q", 1) == ERANGE && w[0] == 0 && handled == 1, "wcsncat_s full: ERANGE, cleared");
}

static void test_ui64tow(void) {
    wchar_t b[24];
    CHECK(_ui64tow_s(18446744073709551615ULL, b, 21, 10) == 0 && wcscmp(b, L"18446744073709551615") == 0,
          "_ui64tow_s UINT64_MAX in base 10");
    CHECK(_ui64tow_s(0xfedcba9876543210ULL, b, 24, 16) == 0 && wcscmp(b, L"fedcba9876543210") == 0, "_ui64tow_s base 16");
    CHECK(_ui64tow_s(0, b, 2, 2) == 0 && wcscmp(b, L"0") == 0, "_ui64tow_s zero");
    handled = 0;
    b[0] = L'?';
    CHECK(_ui64tow_s(18446744073709551615ULL, b, 20, 10) == ERANGE && b[0] == 0 && handled == 1,
          "_ui64tow_s one unit short: ERANGE, empty, handler");
    handled = 0;
    CHECK(_ui64tow_s(5, b, 24, 1) == EINVAL && b[0] == 0 && handled == 1, "_ui64tow_s radix 1: EINVAL");
}

static void test_utime(void) {
    const char *name = "m11cg_time.txt";
    make_file(name, "t");
    struct __utimbuf64 ut = {1000000000, 1000000000};
    CHECK(_utime64(name, &ut) == 0, "_utime64");
    struct _stat64 st;
    CHECK(_stat64(name, &st) == 0 && st.st_mtime == 1000000000, "_utime64 set the modification time (%lld)",
          (long long)st.st_mtime);
    CHECK(_utime64(name, NULL) == 0 && _stat64(name, &st) == 0 && st.st_mtime > 1700000000, "_utime64 NULL is now");
    errno = 0;
    CHECK(_utime64("m11cg_missing.txt", &ut) == -1 && errno == ENOENT, "_utime64 missing: ENOENT (errno %d)", errno);
    CreateDirectoryA("m11cg_dir", NULL);
    errno = 0;
    CHECK(_utime64("m11cg_dir", &ut) == -1 && errno == EACCES, "_utime64 directory: EACCES (errno %d)", errno);
    RemoveDirectoryA("m11cg_dir");
    struct __utimbuf64 bad = {-5, 1000000000};
    handled = 0;
    errno = 0;
    CHECK(_utime64(name, &bad) == -1 && errno == EINVAL && handled == 0, "_utime64 negative time: EINVAL");
    handled = 0;
    CHECK(_utime64(NULL, &ut) == -1 && handled == 1, "_utime64 NULL name: handler");
    DeleteFileA(name);
}

static void test_wcsrtombs(void) {
    const wchar_t src[] = L"hello";
    const wchar_t *p = src;
    char buf[16];
    mbstate_t st;
    memset(&st, 0, sizeof st);
    CHECK(wcsrtombs(buf, &p, sizeof buf, &st) == 5 && p == NULL && strcmp(buf, "hello") == 0,
          "wcsrtombs converts and sets *src to NULL");
    p = src;
    memset(buf, 'X', sizeof buf);
    CHECK(wcsrtombs(buf, &p, 3, &st) == 3 && p == src + 3 && memcmp(buf, "helX", 4) == 0,
          "wcsrtombs stops at the count, *src at the next character");
    p = src;
    CHECK(wcsrtombs(NULL, &p, 0, NULL) == 5 && p == src, "wcsrtombs NULL destination counts");
    const wchar_t bad[] = L"a\x20ac";
    p = bad;
    errno = 0;
    CHECK(wcsrtombs(buf, &p, sizeof buf, NULL) == (size_t)-1 && errno == EILSEQ && p == bad + 1,
          "wcsrtombs EILSEQ in the C locale, *src at the character");
}

static void test_wcstok(void) {
    wchar_t s[] = L"  a,b;;c ";
    wchar_t *ctx = NULL;
    wchar_t *t1 = wcstok(s, L" ,;", &ctx);
    wchar_t *t2 = wcstok(NULL, L" ,;", &ctx);
    wchar_t *t3 = wcstok(NULL, L" ,;", &ctx);
    wchar_t *t4 = wcstok(NULL, L" ,;", &ctx);
    CHECK(t1 && t2 && t3 && !t4 && wcscmp(t1, L"a") == 0 && wcscmp(t2, L"b") == 0 && wcscmp(t3, L"c") == 0,
          "wcstok with a context");
    wchar_t s2[] = L"x y";
    t1 = wcstok(s2, L" ", NULL);
    t2 = wcstok(NULL, L" ", NULL);
    t3 = wcstok(NULL, L" ", NULL);
    CHECK(t1 && t2 && !t3 && wcscmp(t1, L"x") == 0 && wcscmp(t2, L"y") == 0, "wcstok with a NULL context");
}

static void test_wcsupr(void) {
    wchar_t s[] = L"MiXeD 123 abc_z`{";
    CHECK(_wcsupr(s) == s && wcscmp(s, L"MIXED 123 ABC_Z`{") == 0, "_wcsupr in place");
    handled = 0;
    errno = 0;
    CHECK(_wcsupr(NULL) == NULL && errno == EINVAL && handled == 1, "_wcsupr NULL: NULL, EINVAL, handler");
}

// vcruntime140's setjmp and longjmp, as MSVC's <setjmp.h> names them on
// x64 (D80, D796): the frame argument is the caller's, as mingw's setjmp
// passes it to ntdll's _setjmp.
__declspec(dllimport) int __cdecl __intrinsic_setjmp(jmp_buf, void *) __attribute__((returns_twice));
#define VC_SETJMP(env) __intrinsic_setjmp((env), __builtin_frame_address(0))
typedef void(__cdecl *longjmp_fn)(jmp_buf, int);
static longjmp_fn vc_longjmp;
static jmp_buf env;
static volatile int finallies;

__attribute__((noinline)) static void dive(int n) {
    __try {
        if (n == 0)
            vc_longjmp(env, 7);
        dive(n - 1);
    } __finally {
        if (AbnormalTermination())
            finallies++;
    }
}

__attribute__((noinline)) static void jump(int v) {
    vc_longjmp(env, v);
}

static void test_jmp(void) {
    vc_longjmp = (longjmp_fn)(void *)GetProcAddress(GetModuleHandleA("vcruntime140.dll"), "longjmp");
    CHECK(vc_longjmp != NULL, "vcruntime140 exports longjmp");
    if (!vc_longjmp)
        return;
    volatile int count = 0;
    int r = VC_SETJMP(env);
    count++;
    if (r == 0)
        jump(5);
    else if (r == 5)
        jump(0);
    CHECK(r == 1 && count == 3, "__intrinsic_setjmp returned %d after %d returns (want 1 after 3)", r, count);
    r = VC_SETJMP(env);
    if (r == 0)
        dive(3);
    CHECK(r == 7 && finallies == 4, "longjmp through 4 __finally blocks: r=%d finallies=%d", r, finallies);
}

int main(void) {
    _set_invalid_parameter_handler(handler);
    test_chmod();
    test_ctime();
    test_lowio();
    test_freopen();
    test_mbs();
    test_mktemp();
    test_qsort_s();
    test_ncat();
    test_ui64tow();
    test_utime();
    test_wcsrtombs();
    test_wcstok();
    test_wcsupr();
    test_jmp();
    printf("%d failures\n", failures);
    return failures;
}
