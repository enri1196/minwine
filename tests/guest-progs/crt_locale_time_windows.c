// level: crt
// cflags: -fno-builtin
// D177/D49 documented Windows contracts differing from Wine 11.21.
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <stdint.h>
static int failures,handler_calls;
static void expect(const char *s,int ok) { if (!ok) { printf("FAIL %s\n",s);++failures; } }
static void __cdecl handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    (void)a;(void)b;(void)c;(void)d;(void)e;++handler_calls;
}
int main(void) {
    setlocale(LC_ALL,"C");
    struct lconv *lc=localeconv();lc->frac_digits=5;
    expect("caller mutation does not change locale",localeconv()->frac_digits==127);
    _set_invalid_parameter_handler(handler);errno=0;
    expect("invalid category handler",setlocale(99,"C")==NULL && handler_calls==1 && errno==EINVAL);
    expect("negative category",setlocale(-2,"C")==NULL && handler_calls==2);
    expect("invalid thread mode",_configthreadlocale(99)==-1 && handler_calls==3 && errno==EINVAL);
    const char *reject[]={"en-US","English_United States.1252","POSIX",".65001",".utf-8","c"};
    errno=123;
    for (unsigned i=0;i<sizeof reject/sizeof reject[0];i++) expect("D107 name restriction",setlocale(LC_ALL,reject[i])==NULL && errno==123 && handler_calls==3);
    setlocale(LC_ALL,".UTF8");
    wchar_t w[8];char b[16];
    expect("supplementary UTF8 decode",mbstowcs(w,"\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80",8)==4);
    expect("supplementary UTF8 encode",wcstombs(b,w,16)==9 && !strcmp(b,"\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80"));
    expect("overlong invalid",mbtowc(w,"\xc0\x80",2)==-1);
    expect("truncated invalid",mbtowc(w,"\xe2\x82",2)==-1);
    expect("lone surrogate invalid",wcstombs(b,L"\xd800",16)==(size_t)-1 && errno==EILSEQ);
    expect("count overflow",mbstowcs(w,"A",(size_t)INT32_MAX+1)==(size_t)-1 && handler_calls==4 && errno==EINVAL);
    expect("count overflow wide",wcstombs(b,L"A",(size_t)INT32_MAX+1)==(size_t)-1 && handler_calls==5 && errno==EINVAL);
    expect("NULL source",mbstowcs(w,NULL,8)==(size_t)-1 && handler_calls==6 && errno==EINVAL);
    setlocale(LC_ALL,"C");lc=localeconv();
    setlocale(LC_NUMERIC,".1252");expect("setlocale refreshes public numeric object",!strcmp(lc->thousands_sep,",") && !*lc->currency_symbol);
    setlocale(LC_MONETARY,".1252");expect("setlocale refreshes public monetary object",!strcmp(lc->currency_symbol,"$") && lc->frac_digits==2);
    setlocale(LC_ALL,".1252");lc=localeconv();
    expect("observed int_curr_symbol is USD without a separator (Windows probe, D190)",!strcmp(lc->int_curr_symbol,"USD") && lc->_W_int_curr_symbol[3]==0);
    _set_invalid_parameter_handler(NULL);
    printf("failures %d\n",failures);return failures!=0;
}
