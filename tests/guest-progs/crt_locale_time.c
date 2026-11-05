// level: crt
// cflags: -fno-builtin
// D177: deterministic locale/conversion and bounded live UTC checks.
#include <locale.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <errno.h>
#include <ctype.h>
#include <windows.h>
_Static_assert(sizeof(struct lconv) == 152, "Windows lconv size");
_Static_assert(offsetof(struct lconv, int_frac_digits) == 80, "char fields");
_Static_assert(offsetof(struct lconv, _W_decimal_point) == 88, "wide fields");
_Static_assert(offsetof(struct lconv, _W_negative_sign) == 144, "last field");
static int failures;
static void expect(const char *s, int ok) { printf("%s %s\n",s,ok?"yes":"FAIL"); failures += !ok; }
static DWORD WINAPI thread_locale(void *unused) {
    (void)unused;
    if (_configthreadlocale(0)!=_DISABLE_PER_THREAD_LOCALE) return 1;
    if (!setlocale(LC_ALL,".1252")) return 2;
    if (_configthreadlocale(_ENABLE_PER_THREAD_LOCALE)!=_DISABLE_PER_THREAD_LOCALE) return 3;
    if (!setlocale(LC_ALL,"C")) return 4;
    if (strcmp(setlocale(LC_CTYPE,NULL),"C")) return 5;
    if (_configthreadlocale(_DISABLE_PER_THREAD_LOCALE)!=_ENABLE_PER_THREAD_LOCALE) return 6;
    if (!strcmp(setlocale(LC_CTYPE,NULL),"C")) return 7;
    return 0;
}
int main(void) {
    expect("initial C",!strcmp(setlocale(LC_ALL,NULL),"C"));
    expect("C locale accessors",___lc_codepage_func()==0 && ___mb_cur_max_func()==1);
    struct lconv *lc=localeconv();
    expect("C lconv",lc && !strcmp(lc->decimal_point,".") && !*lc->thousands_sep && !*lc->currency_symbol && lc->int_frac_digits==127);
    expect("C wide tail",lc->_W_decimal_point && lc->_W_decimal_point[0]=='.' && lc->_W_decimal_point[1]==0 && lc->_W_negative_sign && !*lc->_W_negative_sign);
    /* lconv caller mutations are checked separately (D49). */
    wchar_t w[16]={0}; char b[32]={0};
    expect("C byte identity",mbtowc(w,"\x80",1)==1 && w[0]==0x80);
    const char *names[]={"", ".1252", ".UTF-8", ".UTF8", ".utf8"};
    for (unsigned i=0;i<5;i++) {
        expect("set accepted",setlocale(LC_ALL,names[i])!=NULL);
        expect("locale accessors",___lc_codepage_func()==(i<2?1252u:65001u) && ___mb_cur_max_func()==(i<2?1:4));
        lc=localeconv();
        expect("US lconv",lc && !strcmp(lc->decimal_point,".") && !strcmp(lc->thousands_sep,",") && lc->grouping[0]==3 && !lc->grouping[1] && !strcmp(lc->currency_symbol,"$") && lc->frac_digits==2);
        expect("US wide tail",lc->_W_currency_symbol[0]=='$' && lc->_W_negative_sign[0]=='-');
        if (i<2) {
            expect("1252 conversion",mbtowc(w,"\x80",1)==1 && w[0]==0x20ac && wctomb(b,0x20ac)==1 && (unsigned char)b[0]==0x80);
            expect("1252 classification",isalpha(0xe9)!=0 && toupper(0xe9)==0xc9);
        } else {
            expect("UTF8 conversion",mbstowcs(w,"\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80",16)==4 && w[0]==0xe9 && w[1]==0x20ac && w[2]==0xd83d && w[3]==0xde00);
            expect("UTF8 BMP roundtrip",wcstombs(b,L"\x00e9\x20ac",32)==5 && !strcmp(b,"\xc3\xa9\xe2\x82\xac"));
        }
    }
    setlocale(LC_ALL,"C"); setlocale(LC_NUMERIC,".1252");
    lc=localeconv();
    expect("category isolation",!strcmp(lc->thousands_sep,",") && !*lc->currency_symbol && lc->frac_digits==127 && !strcmp(setlocale(LC_CTYPE,NULL),"C"));
    expect("mixed query",strstr(setlocale(LC_ALL,NULL),"LC_NUMERIC=")!=NULL);
    setlocale(LC_ALL,"C");
    HANDLE thread=CreateThread(NULL,0,thread_locale,NULL,0,NULL); DWORD code=99;
    if (thread) { WaitForSingleObject(thread,5000);GetExitCodeThread(thread,&code);CloseHandle(thread); }
    expect("global and per-thread",code==0 && strcmp(setlocale(LC_CTYPE,NULL),"C")!=0);
    _configthreadlocale(_ENABLE_PER_THREAD_LOCALE); setlocale(LC_ALL,"C");
    expect("main private C",!strcmp(setlocale(LC_CTYPE,NULL),"C"));
    _configthreadlocale(_DISABLE_PER_THREAD_LOCALE);
    expect("rejoin global",strcmp(setlocale(LC_CTYPE,NULL),"C")!=0);
    setlocale(LC_ALL,".UTF8");
    FILE *f=fopen("\xc3\xa9-\xe2\x82\xac.txt","wb");
    expect("UTF8 filename",f && fclose(f)==0 && GetFileAttributesW(L"\x00e9-\x20ac.txt")!=INVALID_FILE_ATTRIBUTES);
    DeleteFileW(L"\x00e9-\x20ac.txt");
    setlocale(LC_ALL,".1252");
    f=fopen("\xe9-\x80.txt","wb");
    expect("ANSI filename",f && fclose(f)==0 && GetFileAttributesW(L"\x00e9-\x20ac.txt")!=INVALID_FILE_ATTRIBUTES);
    DeleteFileW(L"\x00e9-\x20ac.txt");
    setlocale(LC_ALL,"C");
    __time64_t output=-2, first=_time64(&output), last=first;
    expect("time64 optional output",first==output && first>=1577836800LL && first<4102444800LL);
    for (int i=0;i<32;i++) { __time64_t current=_time64(NULL); if (current<last || current-first>10) failures++; last=current; }
    expect("time64 bounded live",last>=first && last-first<=10);
    printf("failures %d\n",failures); return failures != 0;
}
