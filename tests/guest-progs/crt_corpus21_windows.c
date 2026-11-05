// level: crt
//
// M8b Task 21 phase 3 (D182, D49): documented ucrtbase behaviour that the
// oracle Wine does not share, and D182's explicitly unverified choices.
// Self-checking: every line says what it checks and the program exits 1 if
// any check fails.
//
// Microsoft Learn (D182's sources) / oracle observation (2026-11-05):
// - strcat_s on a destination unterminated within its size: EINVAL,
//   unchanged (Wine: ERANGE, cleared);
// - strncpy_s/wcsncpy_s/wcscat_s with a destination too small, and
//   wcscat_s with a NULL argument: the invalid-parameter handler runs
//   (Wine: it does not);
// - mbrtowc/mbrlen in UTF-8: an incomplete prefix is (size_t)-2 and the
//   character completes in the state; a stray continuation byte is
//   (size_t)-1 with EILSEQ (Wine: 2 then U+FFFD; 0x80 accepted);
// - mbstowcs_s with an invalid character: EILSEQ, *ret 0, empty output
//   (Wine: returns 0 with *ret (size_t)-1);
// - _sys_errlist[ERANGE] is Windows' "Result too large" (Wine: the host's).
// Choices (not Windows observations): strcpy_s/strcat_s/strncpy_s with size
// 0 are EINVAL and write nothing; wcstombs_s with _TRUNCATE stores only
// whole characters; a failing mbstowcs_s/wcstombs_s stores 0 in *ret;
// wcrtomb in UTF-8 holds a high surrogate for its low half.
#include <errno.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#ifndef STRUNCATE
#define STRUNCATE 80
#endif

static int handled, failed;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed |= !ok;
    handled = 0;
    errno = 0;
}

int main(void) {
    _set_invalid_parameter_handler(handler);

    char c[8];
    memset(c, 'u', sizeof c);
    int r = strcat_s(c, sizeof c, "z");
    check("strcat_s unterminated: EINVAL, handler, unchanged", r == EINVAL && errno == EINVAL && handled == 1 && c[0] == 'u');

    char n[10];
    r = strncpy_s(n, 10, "Hi there!!", 10);
    check("strncpy_s too small: ERANGE, handler, cleared", r == ERANGE && errno == ERANGE && handled == 1 && n[0] == 0);
    wchar_t w[8];
    r = wcsncpy_s(w, 8, L"0123456789", 8);
    check("wcsncpy_s too small: ERANGE, handler, cleared", r == ERANGE && errno == ERANGE && handled == 1 && w[0] == 0);
    wcscpy_s(w, 8, L"abcdef");
    r = wcscat_s(w, 8, L"gh");
    check("wcscat_s too small: ERANGE, handler, cleared", r == ERANGE && errno == ERANGE && handled == 1 && w[0] == 0);
    wcscpy_s(w, 8, L"ab");
    r = wcscat_s(w, 8, NULL);
    check("wcscat_s NULL src: EINVAL, handler, cleared", r == EINVAL && errno == EINVAL && handled == 1 && w[0] == 0);
    r = wcscat_s(NULL, 8, L"a");
    check("wcscat_s NULL dest: EINVAL, handler", r == EINVAL && errno == EINVAL && handled == 1);

    memcpy(c, "keep", 5);
    r = strcpy_s(c, 0, "x");
    int r2 = strcat_s(c, 0, "x"), r3 = strncpy_s(c, 0, "x", 1);
    check("choice: size 0 is EINVAL and writes nothing",
          r == EINVAL && r2 == EINVAL && r3 == EINVAL && handled == 3 && strcmp(c, "keep") == 0);

    check("_sys_errlist[ERANGE] is Result too large", strcmp(_sys_errlist[ERANGE], "Result too large") == 0);

    if (!setlocale(LC_ALL, ".UTF-8")) {
        check("UTF-8 locale", 0);
        return 1;
    }
    mbstate_t st;
    memset(&st, 0, sizeof st);
    wchar_t wc = 0;
    const char euro[] = "\xe2\x82\xac";
    size_t a = mbrtowc(&wc, euro, 1, &st), b = mbrtowc(&wc, euro + 1, 1, &st);
    check("UTF-8 mbrtowc: no character stored for a prefix", wc == 0);
    size_t d = mbrtowc(&wc, euro + 2, 1, &st);
    check("UTF-8 mbrtowc stepwise: -2, -2, 1 and U+20AC", a == (size_t)-2 && b == (size_t)-2 && d == 1 && wc == 0x20ac);
    size_t e = mbrtowc(&wc, "\x80", 1, &st);
    check("UTF-8 mbrtowc stray continuation: -1 EILSEQ", e == (size_t)-1 && errno == EILSEQ);
    memset(&st, 0, sizeof st);
    size_t f = mbrlen("\xe2\x82", 2, &st), g = mbrlen("\xac", 1, &st);
    check("UTF-8 mbrlen: -2 for a prefix, then 1", f == (size_t)-2 && g == 1);
    memset(&st, 0, sizeof st);
    size_t h = mbrlen("\xc3", 0, &st);
    check("UTF-8 mbrlen count 0: -2", h == (size_t)-2);

    size_t ret = 99;
    r = mbstowcs_s(&ret, w, 6, "a\x80", _TRUNCATE);
    check("UTF-8 mbstowcs_s invalid: EILSEQ, *ret 0, empty, no handler",
          r == EILSEQ && errno == EILSEQ && ret == 0 && w[0] == 0 && handled == 0);
    ret = 99;
    r = mbstowcs_s(&ret, w, 6, "hello world", 11);
    check("choice: mbstowcs_s too small stores 0 in *ret", r == ERANGE && ret == 0);

    char u[4];
    r = wcstombs_s(&ret, u, 4, L"a\x20ac", _TRUNCATE);
    check("choice: wcstombs_s _TRUNCATE keeps whole characters", r == STRUNCATE && ret == 2 && strcmp(u, "a") == 0);
    ret = 99;
    r = wcstombs_s(&ret, u, 4, L"\xd800x", _TRUNCATE);
    check("UTF-8 wcstombs_s lone surrogate: EILSEQ, *ret 0, empty", r == EILSEQ && ret == 0 && u[0] == 0);

    char out[8] = {0};
    memset(&st, 0, sizeof st);
    size_t hi = wcrtomb(out, 0xd83d, &st), lo = wcrtomb(out, 0xde00, &st);
    check("choice: UTF-8 wcrtomb pair: 0 then 4 bytes F0 9F 98 80",
          hi == 0 && lo == 4 && memcmp(out, "\xf0\x9f\x98\x80", 4) == 0);
    size_t bad = wcrtomb(out, 0xde00, &st);
    check("UTF-8 wcrtomb lone low surrogate: -1 EILSEQ", bad == (size_t)-1 && errno == EILSEQ);
    size_t big = mbrtowc(&wc, "\xf0\x9f\x98\x80", 4, &st);
    check("choice: UTF-8 mbrtowc of a non-BMP character: -1 EILSEQ", big == (size_t)-1 && errno == EILSEQ);
    setlocale(LC_ALL, "C");
    return failed;
}
