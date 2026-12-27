// level: crt
//
// M8b Task 21 phase 3 (D182, D49): documented ucrtbase behaviour that the
// oracle Wine does not share, and D182's explicitly unverified choices.
// Self-checking: every line says what it checks and the program exits 1 if
// any check fails.
//
// Microsoft Learn (D182's sources) / oracle observation (2026-11-05):
// - strcat_s on a destination unterminated within its size: EINVAL,
//   cleared (native run C13; Wine: ERANGE);
// - strncpy_s/wcsncpy_s/wcscat_s with a destination too small, and
//   wcscat_s with a NULL argument: the invalid-parameter handler runs
//   (Wine: it does not);
// - mbrtowc/mbrlen in UTF-8: an incomplete prefix is (size_t)-2 and the
//   character completes in the state; a stray continuation byte is
//   (size_t)-1 with EILSEQ (Wine: 2 then U+FFFD; 0x80 accepted);
// - mbstowcs_s with an invalid character: EILSEQ, *ret 0, empty output
//   (Wine: returns 0 with *ret (size_t)-1);
// - _sys_errlist[ERANGE] is Windows' "Result too large" (Wine: the host's).
// D204 / run-42213276670-crt-unverified supplies the single-wchar replacement,
// lone-surrogate, secure count/error, and truncation byte observations below.
// Size-0 string-copy choices above remain unverified (not conversion APIs).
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
    check("strcat_s unterminated: EINVAL, handler, cleared", r == EINVAL && errno == EINVAL && handled == 1 && c[0] == 0 && c[1] == 'u');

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
    check("UTF-8 mbrlen count 0: 0", h == 0); // native run C11

    size_t ret = 99;
    r = mbstowcs_s(&ret, w, 6, "a\x80", _TRUNCATE);
    check("UTF-8 mbstowcs_s invalid: EILSEQ, *ret 0, empty, no handler",
          r == EILSEQ && errno == EILSEQ && ret == 0 && w[0] == 0 && handled == 0);
    ret = 99;
    r = mbstowcs_s(&ret, w, 6, "hello world", 11);
    check("run 42213276670: mbstowcs_s too small stores 0 in *ret", r == ERANGE && ret == 0);

    char u[4];
    r = wcstombs_s(&ret, u, 4, L"a\x20ac", _TRUNCATE);
    check("D204 wcstombs_s terminates within a full byte capacity", r == STRUNCATE && ret == 4 && memcmp(u, "a\xe2\x82\0", 4) == 0);
    ret = 99;
    r = wcstombs_s(&ret, u, 4, L"\xd800x", _TRUNCATE);
    check("UTF-8 wcstombs_s lone surrogate: EILSEQ, *ret 0, empty", r == EILSEQ && ret == 0 && u[0] == 0);

    char out[8] = {0};
    memset(&st, 0, sizeof st);
    size_t hi = wcrtomb(out, 0xd83d, &st);
    mbstate_t initial; memset(&initial,0,sizeof initial);
    check("run 42213276670: lone high surrogate EILSEQ, initial state",
          hi == (size_t)-1 && errno == EILSEQ && !memcmp(&st,&initial,sizeof st));
    size_t bad = wcrtomb(out, 0xde00, &st);
    check("UTF-8 wcrtomb lone low surrogate: -1 EILSEQ", bad == (size_t)-1 && errno == EILSEQ);
    wc=0;
    size_t big = mbrtowc(&wc, "\xf0\x9f", 2, &st);
    check("run 42213276670: split non-BMP prefix",big==(size_t)-2 && memcmp(&st,&initial,sizeof st)!=0);
    big=mbrtowc(&wc,"\x98\x80",2,&st);
    check("run 42213276670: split non-BMP replacement",big==2 && wc==0xfffd && !memcmp(&st,&initial,sizeof st));
    check("run 42213276670: mbtowc non-BMP replacement",mbtowc(&wc,"\xf0\x9f\x98\x80",4)==4 && wc==0xfffd);
    check("run 42213276670: mbtowc NULL output",mbtowc(NULL,"\xf0\x9f\x98\x80",4)==4);

    const char *input="A\xc3\xa9\xf0\x9f\x98\x80" "B";
    const wchar_t wide[]={'A',0xe9,0xd83d,0xde00,'B',0};
    wchar_t wide_out[10];char byte_out[14];
    const size_t wcaps[]={3,2,8},bcaps[]={6,3,12};
    const size_t wcounts[]={3,2,6},bcounts[]={4,3,9};
    const wchar_t *wexpected[]={L"A\xe9",L"A",wide};
    const char *bexpected[]={"A\xc3\xa9","A\xc3",input};
    for(unsigned i=0;i<3;i++) {
        memset(wide_out,0xa5,sizeof wide_out);memset(byte_out,0xa5,sizeof byte_out);
        r=mbstowcs_s(&ret,wide_out,wcaps[i],input,_TRUNCATE);
        // Pair-boundary return 0 is OPEN: preserve existing return policy;
        // assert observed output/count/guards without endorsing that policy.
        check("run 42213276670: mbstowcs_s boundary output/count",ret==wcounts[i] &&
              !memcmp(wide_out,wexpected[i],ret*sizeof(wchar_t)) && wide_out[wcaps[i]]==0xa5a5 &&
              (i==0 || r==(i==1?STRUNCATE:0)));
        r=wcstombs_s(&ret,byte_out,bcaps[i],wide,_TRUNCATE);
        check("run 42213276670: wcstombs_s boundary output/count",ret==bcounts[i] &&
              !memcmp(byte_out,bexpected[i],ret) && (unsigned char)byte_out[bcaps[i]]==0xa5 &&
              (i==0 || r==(i==1?STRUNCATE:0)));
    }
    for(unsigned i=0;i<4;i++) {
        ret=(size_t)-777;handled=0;errno=0;
        r=mbstowcs_s(&ret,i==0?NULL:wide_out,i==0?1:i==1?0:i==2?1:8,i==3?"\xff":input,32);
        check("run 42213276670: mbstowcs_s failure count/handler",r==(i<2?EINVAL:i==2?ERANGE:EILSEQ) &&
              errno==r && handled==(i==3?0:1) && ret==(i<2?(size_t)-777:0));
        ret=(size_t)-777;
        r=wcstombs_s(&ret,i==0?NULL:byte_out,i==0?1:i==1?0:i==2?1:12,i==3?L"\xd800":wide,32);
        check("run 42213276670: wcstombs_s failure count/handler",r==(i<2?EINVAL:i==2?ERANGE:EILSEQ) &&
              errno==r && handled==(i==3?0:1) && ret==(i<2?(size_t)-777:0));
    }
    setlocale(LC_ALL, "C");
    return failed;
}
