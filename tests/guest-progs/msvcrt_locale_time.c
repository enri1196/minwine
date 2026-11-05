// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D177: dynamically call the two CRTs; state and storage must remain independent.
#include "k32.h"
#include <locale.h>
#include <stddef.h>
_Static_assert(sizeof(struct lconv)==152,"Windows 7+ legacy lconv wide tail");
_Static_assert(offsetof(struct lconv,_W_negative_sign)==144,"wide tail offset");
typedef char *(__cdecl *set_fn)(int,const char *);
typedef struct lconv *(__cdecl *conv_fn)(void);
typedef LONGLONG (__cdecl *time_fn)(LONGLONG *);
typedef int (__cdecl *init_fn)(void);
typedef unsigned (__cdecl *cp_fn)(void);
static int failures;
static void expect(const char *s,int ok) { if (!ok) { out("FAIL ");out(s);out("\n");++failures; } }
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
    const char *names[]={"C","", ".1252", ".UTF-8", ".UTF8", ".utf8"};
    for (unsigned i=0;i<sizeof names/sizeof names[0];i++) {
        expect("accepted",ms(0,names[i])!=NULL);
        expect("accessor values",cp()==(i==0?0u:i<3?1252u:65001u) && maximum()==(i<3?1:4) && *maxdata==(i<3?1:4));
        struct lconv *lc=mc(); expect("decimal",same(lc->decimal_point,".") && lc->_W_decimal_point[0]=='.');
        expect("UCRT stays C",same(us(0,NULL),"C"));
        if (i==0) expect("C chars",lc->frac_digits==127 && !*lc->currency_symbol);
        else expect("US convention",same(lc->currency_symbol,"$") && lc->frac_digits==2);
    }
    expect("other names rejected",ms(0,"en-US")==NULL && ms(0,".65001")==NULL);
    ms(0,"C");struct lconv *retained=mc();
    expect("lconv init",init()==0 && (unsigned char)retained->frac_digits==255 && (unsigned char)mc()->frac_digits==255);
    ms(0,".1252");expect("legacy refreshes public object",same(retained->currency_symbol,"$") && retained->frac_digits==2);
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
    ms(0,".UTF8");expect("legacy UTF8 multibyte hook",format(formatted,"%ls",L"\xe9\x20ac")==5 && same(formatted,"\xc3\xa9\xe2\x82\xac"));
    void *f=open("\xc3\xa9-\xe2\x82\xac.txt","wb");
    expect("legacy UTF8 file",f && close(f)==0 && GetFileAttributesW(L"\xe9-\x20ac.txt")!=INVALID_FILE_ATTRIBUTES);DeleteFileW(L"\xe9-\x20ac.txt");
    ms(0,".1252");expect("legacy ANSI multibyte hook",format(formatted,"%ls",L"\xe9\x20ac")==2 && same(formatted,"\xe9\x80"));
    f=open("\xe9-\x80.txt","wb");
    expect("legacy ANSI file",f && close(f)==0 && GetFileAttributesW(L"\xe9-\x20ac.txt")!=INVALID_FILE_ATTRIBUTES);DeleteFileW(L"\xe9-\x20ac.txt");
    show("failures",failures); ExitProcess(failures!=0);
}
