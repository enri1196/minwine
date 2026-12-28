// level: crt
// cflags: -fno-builtin
// D49 self-checks: D191/D192 observe caller mutation surviving localeconv,
// superseding D177's reading of Learn's copied-values contract. D177 requires
// relevant setlocale calls to refresh retained pointers. D193 amends UCRT names;
// D203 results/codepages: runs 42117821746 and 42215027991 (Server 2025).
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
    expect("set C",setlocale(LC_ALL,"C")!=NULL);
    struct lconv *lc=localeconv();char fresh=lc->frac_digits;lc->frac_digits=5;
    expect("D191 caller mutation survives localeconv",localeconv()==lc && lc->frac_digits==5);
    expect("query keeps caller mutation",setlocale(LC_ALL,NULL)!=NULL && localeconv()->frac_digits==5);
    const int unrelated[]={LC_COLLATE,LC_CTYPE,LC_TIME};
    for (unsigned i=0;i<sizeof unrelated/sizeof unrelated[0];i++)
        expect("unrelated category keeps caller mutation",setlocale(unrelated[i],".1252")!=NULL && localeconv()->frac_digits==5);
    // Native run C14.
    expect("\"C\" keeps its object as the caller left it",setlocale(LC_ALL,"C")!=NULL && lc->frac_digits==5 && localeconv()==lc);
    lc->frac_digits=fresh;
    _set_invalid_parameter_handler(handler);errno=0;
    expect("invalid category handler",setlocale(99,"C")==NULL && handler_calls==1 && errno==EINVAL);
    expect("negative category",setlocale(-2,"C")==NULL && handler_calls==2);
    expect("invalid thread mode",_configthreadlocale(99)==-1 && handler_calls==3 && errno==EINVAL);
    // Every LOCALE input/result/cp in both native runs; queries remain unverified.
    const char *accept[]={"C","",".1252",".UTF-8",".UTF8",".utf8","English_United States.1252","English_United States.utf8","en-US",".65001"};
    const char *results[]={"C","English_United States.1252","English_United States.1252","English_United States.utf8","English_United States.utf8","English_United States.utf8","English_United States.1252","English_United States.utf8","en-US","English_United States.utf8"};
    const unsigned cps[]={0,1252,1252,65001,65001,65001,1252,65001,1252,65001};
    for (unsigned i=0;i<sizeof accept/sizeof accept[0];i++) {
        const char *result=setlocale(LC_ALL,accept[i]);
        expect("D203 UCRT observed result",result && !strcmp(result,results[i]));
        expect("D203 UCRT observed codepage",___lc_codepage_func()==cps[i]);
    }
    const char *reject[]={"POSIX",".UTF-16","c"}; // .utf-8 is one (native run C11)
    errno=123;
    for (unsigned i=0;i<sizeof reject/sizeof reject[0];i++) expect("D107 name restriction",setlocale(LC_ALL,reject[i])==NULL && errno==123 && handler_calls==3);
    setlocale(LC_ALL,".UTF8");
    wchar_t w[8];char b[16];
    expect("supplementary UTF8 decode",mbstowcs(w,"\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80",8)==4);
    expect("supplementary UTF8 encode",wcstombs(b,w,16)==9 && !strcmp(b,"\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80"));
    expect("overlong invalid",mbtowc(w,"\xc0\x80",2)==-1);
    expect("truncated invalid",mbtowc(w,"\xe2\x82",2)==-1);
    expect("lone surrogate invalid",wcstombs(b,L"\xd800",16)==(size_t)-1 && errno==EILSEQ);
    // Native run C14.
    expect("a count past INT_MAX",mbstowcs(w,"A",(size_t)INT32_MAX+1)==1 && handler_calls==3);
    expect("a count past INT_MAX, wide",wcstombs(b,L"A",(size_t)INT32_MAX+1)==1 && handler_calls==3);
    expect("NULL source",mbstowcs(w,NULL,8)==(size_t)-1 && handler_calls==4 && errno==EINVAL);
    setlocale(LC_ALL,"C");lc=localeconv();
    expect("numeric locale accepted",setlocale(LC_NUMERIC,".1252")!=NULL);
    // "C"'s object stays as it was (native run C14); D192 had it refreshed.
    struct lconv *numeric=localeconv();
    expect("other numbers have an object of their own",numeric!=lc && !strcmp(numeric->thousands_sep,",") && !*numeric->currency_symbol && !*lc->thousands_sep);
    setlocale(LC_MONETARY,".1252");lc=localeconv();
    expect("other money has an object of its own",lc!=numeric && !strcmp(lc->currency_symbol,"$") && lc->frac_digits==2);
    setlocale(LC_ALL,".1252");lc=localeconv();
    expect("observed int_curr_symbol is USD without a separator (Windows probe, D191)",!strcmp(lc->int_curr_symbol,"USD") && lc->_W_int_curr_symbol[3]==0);
    _set_invalid_parameter_handler(NULL);
    printf("failures %d\n",failures);return failures!=0;
}
