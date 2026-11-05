// level: crt
//
// M8b Task 19 (D178, D49): ucrtbase behaviour Microsoft documents where the
// oracle Wine (11.21) differs, and one undocumented choice, checked by the
// program itself. Prints "FAIL <check>" per failed check and exits with
// the count.
//
// - sprintf_s with output that does not fit: the buffer becomes an empty
//   string, the invalid parameter handler runs, errno is ERANGE ("sprintf_s",
//   Microsoft Learn). Wine leaves the truncated text and calls no handler.
// - rand_s(NULL) invokes the invalid parameter handler ("rand_s"). Wine
//   returns EINVAL without it.
// - _gmtime64 of a negative time invokes the handler and returns NULL with
//   EINVAL ("gmtime"). Wine returns 1969-12-31.
// - _set_new_handler, which ucrtbase exports; _callnewh calls its handler
//   ("_set_new_handler", "_callnewh"). Wine's ucrtbase lacks the export.
// - Unverified choice, not a documented difference: %c in the "C" locale
//   is "%x %X" (03/14/95 12:41:29); Wine prints C99's "%a %b %e %T %Y".
//   Recorded in D178 as awaiting a Windows observation.
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <windows.h>

static int failures, handled;
static void expect(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}
static int __cdecl new_handler(size_t n) { return n == 7; }
typedef int(__cdecl *newh_fn)(size_t);
typedef void *(__cdecl *setnewh_fn)(void *);
typedef int(__cdecl *rands_fn)(unsigned *);

int main(void) {
    HMODULE ucrt = GetModuleHandleW(L"ucrtbase.dll");
    _set_invalid_parameter_handler(handler);
    char buf[16] = "previous";
    handled = 0;
    errno = 0;
    int r = sprintf_s(buf, 4, "%s", "too long");
    expect("sprintf_s overflow result", r == -1);
    expect("sprintf_s overflow empties", buf[0] == 0);
    expect("sprintf_s overflow handler", handled == 1);
    expect("sprintf_s overflow errno", errno == ERANGE);

    rands_fn rands = (rands_fn)(void *)GetProcAddress(ucrt, "rand_s");
    handled = 0;
    expect("rand_s export", rands != NULL);
    if (rands) {
        expect("rand_s null result", rands(NULL) == EINVAL);
        expect("rand_s null handler", handled == 1);
    }

    __time64_t before = -1;
    handled = 0;
    errno = 0;
    expect("gmtime negative NULL", _gmtime64(&before) == NULL);
    expect("gmtime negative handler", handled == 1);
    expect("gmtime negative errno", errno == EINVAL);

    newh_fn callnewh = (newh_fn)(void *)GetProcAddress(ucrt, "_callnewh");
    setnewh_fn setnewh = (setnewh_fn)(void *)GetProcAddress(ucrt, "_set_new_handler");
    expect("new handler exports", callnewh && setnewh);
    if (callnewh && setnewh) {
        expect("no new handler", callnewh(7) == 0);
        expect("set new handler returns previous", setnewh((void *)new_handler) == NULL);
        expect("callnewh retries", callnewh(7) == 1);
        expect("callnewh gives up", callnewh(8) == 0);
        expect("reset new handler", setnewh(NULL) == (void *)new_handler);
    }

    __time64_t when = 795184889;
    char s[64];
    size_t n = strftime(s, sizeof s, "%c", _gmtime64(&when));
    expect("C locale %c", n == 17 && strcmp(s, "03/14/95 12:41:29") == 0);
    return failures;
}
