// level: crt
//
// M8b Task 21 phase 3 (D182): the ucrtbase exports the approved corpus
// imports that were still missing: the bounded _s string copies and
// wcstok_s, wcscoll/wcsxfrm, _sys_errlist/_sys_nerr, the restartable and
// bounded conversions, clock, _getpid, the byte swaps, _wputenv(_s)
// and vcruntime140's strrchr. One line per check; no addresses,
// times or host paths. Documented behaviour the oracle does not share,
// and D182's unverified choices, are in crt_corpus21_windows (D49).
#include <errno.h>
#include <locale.h>
#include <process.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wchar.h>
#include <windows.h>

#ifndef STRUNCATE
#define STRUNCATE 80
#endif

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

// Report a result, whether the handler ran, and errno.
static void report(const char *what, int r) {
    if (r == 0)
        printf("%s: ret 0 handler %d\n", what, handled);
    else
        printf("%s: ret %d handler %d errno %d\n", what, r, handled, errno);
    handled = 0;
    errno = 0;
}

// Only the result: whether the handler runs here differs between Learn and
// the oracle (crt_corpus21_windows checks it).
static void result(const char *what, int r) {
    printf("%s: ret %d\n", what, r);
    handled = 0;
    errno = 0;
}

static void show_wide(const char *label, const wchar_t *w) {
    printf("%s [", label);
    for (; *w; w++) printf(*w < 0x80 ? "%c" : "<%04x>", *w);
    printf("]\n");
}

static void show_bytes(const char *label, const char *s) {
    printf("%s [", label);
    for (; *s; s++) printf((unsigned char)*s < 0x80 ? "%c" : "<%02x>", (unsigned char)*s);
    printf("]\n");
}

static void secure_copies(void) {
    char d[8];
    report("strcpy_s fits", strcpy_s(d, sizeof d, "hello"));
    printf("  d [%s]\n", d);
    memcpy(d, "xxxxxxx", 8);
    report("strcpy_s exact", strcpy_s(d, 8, "1234567"));
    printf("  d [%s]\n", d);
    memcpy(d, "xxxxxxx", 8);
    report("strcpy_s too small", strcpy_s(d, 8, "12345678"));
    printf("  d[0] %d\n", d[0]);
    memcpy(d, "xxxxxxx", 8);
    report("strcpy_s NULL src", strcpy_s(d, 8, NULL));
    printf("  d[0] %d d[1] %c\n", d[0], d[1]);
    report("strcpy_s NULL dest", strcpy_s(NULL, 8, "a"));

    char c[16];
    strcpy_s(c, sizeof c, "Start");
    report("strcat_s fits", strcat_s(c, sizeof c, " End"));
    printf("  c [%s]\n", c);
    report("strcat_s too small", strcat_s(c, sizeof c, " and more"));
    printf("  c[0] %d\n", c[0]);
    strcpy_s(c, sizeof c, "abc");
    report("strcat_s NULL src", strcat_s(c, sizeof c, NULL));
    printf("  c[0] %d\n", c[0]);
    report("strcat_s NULL dest", strcat_s(NULL, 4, "z"));

    // Learn's strncpy_s example: a 10-byte destination.
    char n[10];
    report("strncpy_s howdy 4", strncpy_s(n, 10, "howdy", 4));
    printf("  n [%s]\n", n);
    report("strncpy_s howdy 5", strncpy_s(n, 10, "howdy", 5));
    printf("  n [%s]\n", n);
    report("strncpy_s howdy 6", strncpy_s(n, 10, "howdy", 6));
    printf("  n [%s]\n", n);
    result("strncpy_s too small", strncpy_s(n, 10, "Hi there!!", 10));
    printf("  n [%s]\n", n);
    report("strncpy_s truncate cut", strncpy_s(n, 10, "How do you do?", _TRUNCATE));
    printf("  n [%s]\n", n);
    report("strncpy_s truncate whole", strncpy_s(n, 10, "Howdy.", _TRUNCATE));
    printf("  n [%s]\n", n);
    report("strncpy_s count 0", strncpy_s(n, 10, "abc", 0));
    printf("  n [%s]\n", n);
    report("strncpy_s count 9 of long", strncpy_s(n, 10, "a long string here", 9));
    printf("  n [%s]\n", n);
    memcpy(n, "ppppppppp", 10);
    report("strncpy_s NULL src", strncpy_s(n, 10, NULL, 3));
    printf("  n[0] %d n[1] %c\n", n[0], n[1]);
    report("strncpy_s NULL dest", strncpy_s(NULL, 10, "a", 1));

    wchar_t w[8];
    report("wcscpy_s fits", wcscpy_s(w, 8, L"wide"));
    show_wide("  w", w);
    report("wcscpy_s too small", wcscpy_s(w, 4, L"wide"));
    printf("  w[0] %d\n", w[0]);
    wcscpy_s(w, 8, L"ab");
    report("wcscat_s fits", wcscat_s(w, 8, L"cdef"));
    show_wide("  w", w);
    result("wcscat_s too small", wcscat_s(w, 8, L"gh"));
    printf("  w[0] %d\n", w[0]);
    report("wcsncpy_s truncate", wcsncpy_s(w, 8, L"0123456789", _TRUNCATE));
    show_wide("  w", w);
    report("wcsncpy_s count", wcsncpy_s(w, 8, L"0123456789", 3));
    show_wide("  w", w);
    result("wcsncpy_s too small", wcsncpy_s(w, 8, L"0123456789", 8));
    printf("  w[0] %d\n", w[0]);
    report("wcsncpy_s truncate whole", wcsncpy_s(w, 8, L"abc", _TRUNCATE));
    show_wide("  w", w);
    w[1] = L'q';
    report("wcscpy_s NULL src", wcscpy_s(w, 8, NULL));
    printf("  w[0] %d w[1] %c\n", w[0], w[1]);
    report("wcscpy_s NULL dest", wcscpy_s(NULL, 8, L"a"));
    wcscpy_s(w, 8, L"ab");
    result("wcscat_s NULL src", wcscat_s(w, 8, NULL));
    printf("  w[0] %d\n", w[0]);
    result("wcscat_s NULL dest", wcscat_s(NULL, 8, L"a"));
    wcscpy_s(w, 8, L"ab");
    report("wcsncpy_s NULL src", wcsncpy_s(w, 8, NULL, 1));
    printf("  w[0] %d\n", w[0]);
    report("wcsncpy_s NULL dest", wcsncpy_s(NULL, 8, L"a", 1));
}

static void tokens_and_collation(void) {
    wchar_t text[] = L"A string\tof ,,tokens\nand";
    wchar_t *ctx = NULL;
    for (wchar_t *t = wcstok_s(text, L" ,\t\n", &ctx); t; t = wcstok_s(NULL, L" ,\t\n", &ctx)) show_wide("token", t);
    errno = 0;
    wchar_t *none = NULL;
    printf("wcstok_s NULL/NULL context: %s handler %d errno %d\n", wcstok_s(NULL, L" ", &none) ? "token" : "NULL",
           handled, errno);
    handled = 0;
    errno = 0;
    printf("wcstok_s NULL delimiters: %s handler %d errno %d\n", wcstok_s(text, NULL, &ctx) ? "token" : "NULL", handled,
           errno);
    handled = 0;
    errno = 0;
    printf("wcstok_s NULL context: %s handler %d errno %d\n", wcstok_s(text, L" ", NULL) ? "token" : "NULL", handled,
           errno);
    handled = 0;
    errno = 0;

    int s1 = wcscoll(L"abc", L"abd"), s2 = wcscoll(L"b", L"a"), s3 = wcscoll(L"same", L"same");
    printf("wcscoll signs %d %d %d\n", s1 < 0 ? -1 : s1 > 0, s2 < 0 ? -1 : s2 > 0, s3);
    wchar_t x[8];
    size_t len = wcsxfrm(x, L"abc", 8);
    printf("wcsxfrm len %u matches %s\n", (unsigned)len, wcscoll(x, L"abc") == 0 ? "yes" : "no");
    printf("wcsxfrm sizing %u\n", (unsigned)wcsxfrm(NULL, L"hello", 0));

    int nerr = _sys_nerr, same = 1;
    for (int i = 0; i < nerr; i++) same &= strcmp(_sys_errlist[i], strerror(i)) == 0;
    printf("_sys_nerr %d, _sys_errlist matches strerror: %s\n", nerr, same ? "yes" : "no");
    printf("_sys_errlist[2] [%s]\n", _sys_errlist[2]);
}

static void restartable(void) {
    mbstate_t st;
    wchar_t wc = 0;
    memset(&st, 0, sizeof st);
    printf("C mbrtowc A %d wc %d\n", (int)mbrtowc(&wc, "A", 1, &st), wc);
    printf("C mbrtowc NUL %d\n", (int)mbrtowc(&wc, "", 1, &st));
    printf("C mbrtowc high byte %d wc %d\n", (int)mbrtowc(&wc, "\xe9", 1, &st), wc);
    printf("C mbrtowc NULL src %d\n", (int)mbrtowc(&wc, NULL, 5, &st));
    printf("C mbrlen %d\n", (int)mbrlen("xy", 2, NULL));
    char out[8] = {0};
    printf("C wcrtomb %d [%c]\n", (int)wcrtomb(out, L'Q', &st), out[0]);

    printf("1252 %s\n", setlocale(LC_ALL, ".1252") ? "set" : "unset");
    printf("1252 mbrtowc 0x80 %d wc %04x\n", (int)mbrtowc(&wc, "\x80", 1, &st), wc);
    memset(out, 0, sizeof out);
    printf("1252 wcrtomb euro %d byte %02x\n", (int)wcrtomb(out, 0x20ac, &st), (unsigned char)out[0]);
    errno = 0;
    printf("1252 wcrtomb U+263A %d errno %d\n", (int)wcrtomb(out, 0x263a, &st), errno);
    errno = 0;

    printf("UTF-8 %s\n", setlocale(LC_ALL, ".UTF-8") ? "set" : "unset");
    memset(&st, 0, sizeof st);
    printf("UTF-8 mbrtowc whole %d wc %04x\n", (int)mbrtowc(&wc, "\xc3\xa9z", 3, &st), wc);
    memset(out, 0, sizeof out);
    printf("UTF-8 wcrtomb euro %d", (int)wcrtomb(out, 0x20ac, NULL));
    show_bytes("", out);
    printf("UTF-8 wcrtomb NULL dest %d\n", (int)wcrtomb(NULL, L'x', NULL));
    setlocale(LC_ALL, "C");
}

static void bounded(void) {
    size_t r = 99;
    wchar_t w[6];
    report("mbstowcs_s sizing", mbstowcs_s(&r, NULL, 0, "hello", 0));
    printf("  r %u\n", (unsigned)r);
    report("mbstowcs_s fits", mbstowcs_s(&r, w, 6, "hello", _TRUNCATE));
    printf("  r %u", (unsigned)r);
    show_wide(" w", w);
    report("mbstowcs_s truncate", mbstowcs_s(&r, w, 6, "hello world", _TRUNCATE));
    printf("  r %u", (unsigned)r);
    show_wide(" w", w);
    report("mbstowcs_s count", mbstowcs_s(&r, w, 6, "hello world", 3));
    printf("  r %u", (unsigned)r);
    show_wide(" w", w);
    r = 99;
    report("mbstowcs_s too small", mbstowcs_s(&r, w, 6, "hello world", 11));
    printf("  w[0] %d\n", w[0]);
    report("mbstowcs_s NULL src", mbstowcs_s(&r, w, 6, NULL, 1));
    report("mbstowcs_s NULL dest with size", mbstowcs_s(&r, NULL, 6, "a", 1));

    char m[6];
    report("wcstombs_s sizing", wcstombs_s(&r, NULL, 0, L"hello", 0));
    printf("  r %u\n", (unsigned)r);
    report("wcstombs_s fits", wcstombs_s(&r, m, 6, L"hello", _TRUNCATE));
    printf("  r %u m [%s]\n", (unsigned)r, m);
    report("wcstombs_s truncate", wcstombs_s(&r, m, 6, L"hello world", _TRUNCATE));
    printf("  r %u m [%s]\n", (unsigned)r, m);
    report("wcstombs_s count", wcstombs_s(&r, m, 6, L"hello world", 2));
    printf("  r %u m [%s]\n", (unsigned)r, m);
    report("wcstombs_s too small", wcstombs_s(&r, m, 6, L"hello world", 11));
    printf("  m[0] %d\n", m[0]);
    report("wcstombs_s NULL src", wcstombs_s(&r, m, 6, NULL, 1));

    setlocale(LC_ALL, ".UTF-8");
    char u[8];
    report("UTF-8 wcstombs_s euro", wcstombs_s(&r, u, 8, L"\x20ac!", _TRUNCATE));
    printf("  r %u", (unsigned)r);
    show_bytes(" u", u);
    report("UTF-8 mbstowcs_s euro", mbstowcs_s(&r, w, 6, "\xe2\x82\xac!", _TRUNCATE));
    printf("  r %u", (unsigned)r);
    show_wide(" w", w);
    setlocale(LC_ALL, "C");
}

static void small(void) {
    clock_t c0 = clock();
    Sleep(120);
    clock_t c1 = clock();
    printf("clock nonnegative %s advanced %s\n", c0 >= 0 ? "yes" : "no",
           c1 - c0 >= 80 && c1 - c0 < 10000 ? "yes" : "no");
    printf("_getpid matches GetCurrentProcessId: %s\n", (DWORD)_getpid() == GetCurrentProcessId() ? "yes" : "no");
    // The compiler expands the byte swaps inline; call the exports themselves.
    HMODULE ucrt = GetModuleHandleA("ucrtbase.dll");
    unsigned short(__cdecl * bs16)(unsigned short) =
        ucrt ? (unsigned short(__cdecl *)(unsigned short))GetProcAddress(ucrt, "_byteswap_ushort") : NULL;
    unsigned long(__cdecl * bs32)(unsigned long) =
        ucrt ? (unsigned long(__cdecl *)(unsigned long))GetProcAddress(ucrt, "_byteswap_ulong") : NULL;
    if (bs16 && bs32)
        printf("_byteswap_ushort %04x _byteswap_ulong %08lx\n", bs16(0x1234), bs32(0x12345678UL));
    else
        printf("_byteswap exports missing\n");

    report("_wputenv set", _wputenv(L"T21_WIDE=abc"));
    const wchar_t *v = _wgetenv(L"T21_WIDE");
    show_wide("  _wgetenv", v ? v : L"(none)");
    const char *n = getenv("T21_WIDE");
    printf("  getenv [%s]\n", n ? n : "(none)");
    report("_wputenv_s replace", _wputenv_s(L"T21_WIDE", L"xyz"));
    v = _wgetenv(L"T21_WIDE");
    show_wide("  _wgetenv", v ? v : L"(none)");
    n = getenv("T21_WIDE");
    printf("  getenv [%s]\n", n ? n : "(none)");
    report("_wputenv_s remove", _wputenv_s(L"T21_WIDE", L""));
    printf("  removed %s %s\n", _wgetenv(L"T21_WIDE") ? "no" : "yes", getenv("T21_WIDE") ? "no" : "yes");
    report("_wputenv_s NULL name", _wputenv_s(NULL, L"x"));

    HMODULE vc = LoadLibraryA("vcruntime140.dll");
    char *(__cdecl *rchr)(const char *, int) = vc ? (char *(__cdecl *)(const char *, int))GetProcAddress(vc, "strrchr") : NULL;
    const char *path = "a/b/c.txt";
    printf("vcruntime140 strrchr %s\n", rchr ? (rchr(path, '/') == path + 3 ? "found last" : "wrong") : "missing");
}

int main(void) {
    _set_invalid_parameter_handler(handler);
    secure_copies();
    tokens_and_collation();
    restartable();
    bounded();
    small();
    return 0;
}
