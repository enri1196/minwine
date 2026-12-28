// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D177: dynamically call the two CRTs; state and storage must remain independent.
#include "k32.h"
#include <locale.h>
#include <stddef.h>
_Static_assert(sizeof(struct lconv)==(sizeof(void*)==8?152:80),"Windows 7+ legacy lconv wide tail");
_Static_assert(offsetof(struct lconv,_W_negative_sign)==(sizeof(void*)==8?144:76),"wide tail offset");
typedef char *(__cdecl *set_fn)(int,const char *);
typedef struct lconv *(__cdecl *conv_fn)(void);
typedef LONGLONG (__cdecl *time_fn)(LONGLONG *);
typedef int (__cdecl *init_fn)(void);
typedef unsigned (__cdecl *cp_fn)(void);
typedef int (__cdecl *config_fn)(int);
static int failures;
static void expect(const char *s,int ok) { if (!ok) { out("FAIL ");out(s);out("\n");++failures; } }
static set_fn thread_ms,thread_us;
static init_fn thread_init;
static DWORD WINAPI change_global_locales(void *unused) {
    (void)unused;
    if(thread_init)return thread_init()!=0;
    return !thread_ms(LC_ALL,".1252") || !thread_us(LC_ALL,".1252");
}
static void change_on_other_thread(void) {
    HANDLE t=CreateThread(NULL,0,change_global_locales,NULL,0,NULL);DWORD code=99;
    if(t) { WaitForSingleObject(t,5000);GetExitCodeThread(t,&code);CloseHandle(t); }
    expect("D192 minwine contract: other thread setlocale",t && code==0);
}
// ucrtbase leaves an object that a program holds alone (native runs C11 and C14, D1463).
static void lconv_lifetime(set_fn set,conv_fn conv,int rebuilt) {
    expect("D192 set C",set(LC_ALL,"C")!=NULL);
    struct lconv *lc=conv();char fresh=lc->frac_digits;lc->frac_digits=5;
    expect("D192 caller mutation",conv()==lc && lc->frac_digits==5);
    expect("D192 query preserves mutation",set(LC_ALL,NULL)!=NULL && conv()->frac_digits==5);
    const int unrelated[]={LC_COLLATE,LC_CTYPE,LC_TIME};
    for(unsigned i=0;i<sizeof unrelated/sizeof unrelated[0];i++)
        expect("D192 unrelated category preserves mutation",set(unrelated[i],".1252")!=NULL && conv()->frac_digits==5);
    expect("D192 same locale rebuild",set(LC_ALL,"C")!=NULL && lc->frac_digits==(rebuilt?fresh:5) && conv()==lc);
    lc->frac_digits=fresh;
}
void entry(void) {
    HMODULE m=LoadLibraryW(L"msvcrt.dll"),u=LoadLibraryW(L"ucrtbase.dll");
    expect("both DLLs",m && u); if (!m || !u) ExitProcess(1);
    set_fn ms=(set_fn)(void *)GetProcAddress(m,"setlocale"),us=(set_fn)(void *)GetProcAddress(u,"setlocale");
    conv_fn mc=(conv_fn)(void *)GetProcAddress(m,"localeconv"),uc=(conv_fn)(void *)GetProcAddress(u,"localeconv");
    time_fn mt=(time_fn)(void *)GetProcAddress(m,"_time64");
    init_fn init=(init_fn)(void *)GetProcAddress(m,"__lconv_init");
    expect("exports",ms && us && mc && uc && mt && init); if (!ms || !us || !mc || !uc || !mt || !init) ExitProcess(1);
    cp_fn cp=(cp_fn)(void *)GetProcAddress(m,"___lc_codepage_func");
    init_fn maximum=(init_fn)(void *)GetProcAddress(m,"___mb_cur_max_func");
    int *maxdata=(int *)(void *)GetProcAddress(m,"__mb_cur_max");
    expect("locale accessor exports",cp && maximum && maxdata); if (!cp || !maximum || !maxdata) ExitProcess(1);
    expect("initial accessor values",cp()==0 && maximum()==1 && *maxdata==1);
    expect("initial C",same(ms(0,NULL),"C") && same(us(0,NULL),"C"));
    expect("separate objects",mc()!=uc());
    // D203: runs 42117821746 and 42215027991. No legacy UTF-8 names.
    const char *names[]={"C","", ".1252", "English_United States.1252"};
    for (unsigned i=0;i<sizeof names/sizeof names[0];i++) {
        expect("observed accepted/result",same(ms(0,names[i]),i==0?"C":"English_United States.1252"));
        expect("accessor values",cp()==(i==0?0u:1252u) && maximum()==1 && *maxdata==1);
        struct lconv *lc=mc(); expect("decimal",same(lc->decimal_point,".") && lc->_W_decimal_point[0]=='.');
        expect("UCRT stays C",same(us(0,NULL),"C"));
        if (i==0) expect("C chars",lc->frac_digits==127 && !*lc->currency_symbol);
        else expect("US convention",same(lc->currency_symbol,"$") && lc->frac_digits==2);
    }
    const char *rejected[]={".UTF-8",".UTF8",".utf8","English_United States.utf8","en-US",".65001"};
    for(unsigned i=0;i<sizeof rejected/sizeof rejected[0];i++)
        expect("observed rejected, codepage unchanged",ms(0,rejected[i])==NULL && cp()==1252);
    expect("UCRT en-US result",same(us(0,"en-US"),"en-US"));
    us(0,"C");
    ms(0,"C");struct lconv *retained=mc();
    expect("lconv init",init()==0 && (unsigned char)retained->frac_digits==255 && (unsigned char)mc()->frac_digits==255);
    ms(0,".1252");expect("legacy refreshes public object",same(retained->currency_symbol,"$") && retained->frac_digits==2);
    lconv_lifetime(ms,mc,1);lconv_lifetime(us,uc,0);
    // D192 minwine cross-thread contracts; Windows has NOT observed these.
    thread_ms=ms;thread_us=us;
    struct lconv *mlc=mc(),*ulc=uc();mlc->frac_digits=5;ulc->frac_digits=5;
    change_on_other_thread();
    expect("D192 minwine contract: separate thread objects",mlc->frac_digits==5 && ulc->frac_digits==5);
    expect("D192 minwine contract: global generation refresh",mc()==mlc && mlc->frac_digits==2);
    expect("D1463 another object after setlocale",uc()!=ulc && uc()->frac_digits==2 && ulc->frac_digits==5);
    config_fn config=(config_fn)(void *)GetProcAddress(u,"_configthreadlocale");
    expect("thread locale export",config!=NULL);if(!config)ExitProcess(1);
    us(LC_ALL,"C");config(1);ulc->frac_digits=5;
    change_on_other_thread();
    expect("D1463 a private locale keeps its object",uc()==ulc && ulc->frac_digits==5 && !*ulc->currency_symbol);
    ulc->frac_digits=127;config(2);
    expect("D1463 mode switch gives the global object",uc()!=ulc && uc()->frac_digits==2 && same(uc()->currency_symbol,"$"));
    config(1);
    expect("D1463 a snapshot keeps it",uc()->frac_digits==2 && ulc->frac_digits==127);
    us(LC_MONETARY,"C");
    expect("D1463 private setlocale",uc()->frac_digits==127);
    config(2);
    ms(LC_ALL,"C");mlc=mc();mlc->frac_digits=5;thread_init=init;
    change_on_other_thread();thread_init=NULL;
    expect("D192 minwine contract: init generation",mlc->frac_digits==5 && mc()==mlc && (unsigned char)mlc->frac_digits==255);
    us(LC_ALL,"C");
    LONGLONG output=-2,first=mt(&output),last=first;
    expect("time output",output==first && first>=1577836800LL && first<4102444800LL);
    for (int i=0;i<16;i++) { LONGLONG value=mt(NULL);expect("time bounded",value>=last && value-first<=10);last=value; }
    // Filename conversion follows msvcrt's state, with UCRT still in C.
    typedef void *(__cdecl *open_fn)(const char *,const char *);
    typedef int (__cdecl *close_fn)(void *);
    open_fn open=(open_fn)(void *)GetProcAddress(m,"fopen");close_fn close=(close_fn)(void *)GetProcAddress(m,"fclose");
    expect("file exports",open && close); if (!open || !close) ExitProcess(1);
    typedef int (__cdecl *format_fn)(char *,const char *,...);
    format_fn format=(format_fn)(void *)GetProcAddress(m,"sprintf");
    expect("formatter export",format!=NULL);if(!format)ExitProcess(1);
    char formatted[32];
    void *f;
    ms(0,".1252");expect("legacy ANSI multibyte hook",format(formatted,"%ls",L"\xe9\x20ac")==2 && same(formatted,"\xe9\x80"));
    f=open("\xe9-\x80.txt","wb");
    expect("legacy ANSI file",f && close(f)==0 && GetFileAttributesW(L"\xe9-\x20ac.txt")!=INVALID_FILE_ATTRIBUTES);DeleteFileW(L"\xe9-\x20ac.txt");
    show("failures",failures); ExitProcess(failures!=0);
}
