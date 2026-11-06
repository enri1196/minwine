// D177 native-Windows observation probe. No CRT linked into the probe.
// Build instructions and evidence limits are in README.md.
#include <windows.h>
#include <locale.h>
#include <stddef.h>
_Static_assert(sizeof(struct lconv)==152,"x64 Windows lconv");
_Static_assert(offsetof(struct lconv,int_frac_digits)==80,"char fields");
_Static_assert(offsetof(struct lconv,_W_decimal_point)==88,"wide tail");
_Static_assert(offsetof(struct lconv,_W_negative_sign)==144,"last wide field");
static void text(const char *s) { DWORD n=0,w;while(s[n])++n;WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),s,n,&w,NULL); }
static void number(unsigned long long v) { char b[24];int n=24;do { b[--n]='0'+v%10;v/=10; } while(v);DWORD w;WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),b+n,24-n,&w,NULL); }
static void value(const char *key,unsigned long long v) { text(" ");text(key);text("=");number(v); }
static void string(const char *key,const char *s) { text(" ");text(key);text("=[");text(s?s:"NULL");text("]"); }
static void wide(const char *key,const WCHAR *s) { text(" ");text(key);text("=[");if (!s) text("NULL");else for(unsigned i=0;i<20 && s[i];++i) { if(i)text(",");number(s[i]); }text("]"); }
static DWORD exception;
static int capture(EXCEPTION_POINTERS *ep) { exception=ep->ExceptionRecord->ExceptionCode;return EXCEPTION_EXECUTE_HANDLER; }
#if defined(_MSC_VER)
#define PROBE_NOINLINE __declspec(noinline)
#else
#define PROBE_NOINLINE __attribute__((noinline))
#endif
PROBE_NOINLINE static BOOL classify(DWORD kind,const WCHAR *s,int count,WORD *out) { return GetStringTypeW(kind,s,count,out); }
static BOOL query(const char *label,DWORD kind,const WCHAR *s,int count,WORD *out) {
    BOOL result=0;exception=0;SetLastError(0x1234);
    __try { result=classify(kind,s,count,out); } __except(capture(GetExceptionInformation())) {}
    DWORD error=GetLastError();text("TYPE ");text(label);value("ok",result);value("error",error);value("exception",exception);text("\n");
    return result;
}
/* D205: sweep every BMP code unit through one CTYPE kind, one call per unit.
   Consecutive units with the same (ok, exception, mask) print as one RUN line. */
static void bmp_sweep(DWORD kind,const char *label) {
    unsigned start=0;BOOL run_ok=0;DWORD run_exc=0;WORD run_mask=0;
    for(unsigned u=0;u<=0xffff;u++) {
        WCHAR c=(WCHAR)u;WORD m=0;BOOL r=0;exception=0;
        __try { r=classify(kind,&c,1,&m); } __except(capture(GetExceptionInformation())) {}
        BOOL ok=exception?0:r;WORD mask=ok?m:0;DWORD exc=exception;
        if(u==0) { run_ok=ok;run_exc=exc;run_mask=mask; }
        else if(ok!=run_ok||exc!=run_exc||mask!=run_mask) {
            text(label);text(" RUN");value("from",start);value("to",u-1);value("ok",run_ok);value("exception",run_exc);value("mask",run_mask);text("\n");
            start=u;run_ok=ok;run_exc=exc;run_mask=mask;
        }
    }
    text(label);text(" RUN");value("from",start);value("to",0xffff);value("ok",run_ok);value("exception",run_exc);value("mask",run_mask);text("\n");
}
static void classification(void) {
    static const WCHAR samples[]={0,9,10,32,33,36,48,65,97,0x7f,0x80,0x81,0x9f,0xa0,0xc9,0xe9,0x152,0x301,0x3a9,0x416,0x20ac,0x4e2d,0xd83d,0xde00,0xd800,0xdc00};
    WORD output[32];BOOL ok=GetStringTypeW(1,samples,sizeof samples/sizeof samples[0],output);
    text("CLASS");value("ok",ok);text("\n");
    if(ok)for(unsigned i=0;i<sizeof samples/sizeof samples[0];i++){text("UNIT");value("u",samples[i]);value("mask",output[i]);text("\n");}
    query("negative2",1,L"A",-2,output);
    query("zero",1,L"A",0,output);
    query("null_source",1,NULL,1,output);
    query("null_output",1,L"A",1,NULL);
    WCHAR same[2]={'A',0};query("same",1,same,1,(WORD *)same);
    query("bad_info",0,L"A",1,output);
    query("ctype2",2,L"A",1,output);query("ctype3",4,L"A",1,output);
    for(unsigned kind=2;kind<=4;kind+=2) {
        const char *label=kind==2?"CTYPE2":"CTYPE3";
        if(query(label,kind,samples,sizeof samples/sizeof samples[0],output))
            for(unsigned i=0;i<sizeof samples/sizeof samples[0];i++) {
                text(label);value("u",samples[i]);value("mask",output[i]);text("\n");
            }
    }
    bmp_sweep(2,"CTYPE2");bmp_sweep(4,"CTYPE3");
    static const UINT pages[]={0,1,2,3,1252,65001,20127,437,932,936,949,950,1361,1200,0xffffffff};
    static const BYTE bytes[]={0,0x7f,0x80,0x81,0x9f,0xa0,0xdf,0xe0,0xfc,0xfd,0xfe,0xff};
    for(unsigned p=0;p<sizeof pages/sizeof pages[0];p++)for(unsigned b=0;b<sizeof bytes;b++) {
        SetLastError(0x1234);BOOL lead=IsDBCSLeadByteEx(pages[p],bytes[b]);DWORD error=GetLastError();
        text("LEAD");value("cp",pages[p]);value("byte",bytes[b]);value("lead",lead);value("error",error);text("\n");
    }
    static const UINT dbcs_pages[]={932,936,949,950,1361};
    for(unsigned p=0;p<sizeof dbcs_pages/sizeof dbcs_pages[0];p++)for(unsigned b=0;b<256;b++) {
        SetLastError(0x1234);BOOL lead=IsDBCSLeadByteEx(dbcs_pages[p],(BYTE)b);DWORD error=GetLastError();
        text("LEADALL");value("cp",dbcs_pages[p]);value("byte",b);value("lead",lead);value("error",error);text("\n");
    }
}
typedef char *(__cdecl *set_fn)(int,const char *);
typedef struct lconv *(__cdecl *conv_fn)(void);
typedef unsigned (__cdecl *cp_fn)(void);
typedef LONGLONG (__cdecl *time_fn)(LONGLONG *);
typedef int *(__cdecl *errno_fn)(void);
typedef void (__cdecl *handler_fn)(const WCHAR *,const WCHAR *,const WCHAR *,unsigned,ULONG_PTR);
typedef handler_fn (__cdecl *install_fn)(handler_fn);
static unsigned calls;
static void __cdecl handler(const WCHAR *a,const WCHAR *b,const WCHAR *c,unsigned d,ULONG_PTR e) { (void)a;(void)b;(void)c;(void)d;(void)e;++calls; }
static void crt(const WCHAR *dll,const char *label) {
    HMODULE m=LoadLibraryW(dll);text("CRT ");text(label);value("loaded",m!=NULL);text("\n");if(!m)return;
    set_fn set=(set_fn)(void *)GetProcAddress(m,"setlocale");conv_fn conv=(conv_fn)(void *)GetProcAddress(m,"localeconv");
    cp_fn cp=(cp_fn)(void *)GetProcAddress(m,"___lc_codepage_func");time_fn time=(time_fn)(void *)GetProcAddress(m,"_time64");
    errno_fn err=(errno_fn)(void *)GetProcAddress(m,"_errno");
    value("setlocale",set!=NULL);value("localeconv",conv!=NULL);value("time64",time!=NULL);text("\n");
    if(!set || !conv)return;
    static const char *names[]={"C","",".1252",".UTF-8",".UTF8",".utf8","English_United States.1252","English_United States.utf8","en-US",".65001"};
    for(unsigned i=0;i<sizeof names/sizeof names[0];i++) {
        char *name=set(0,names[i]);text("LOCALE ");text(label);string("input",names[i]);string("result",name);if(cp)value("cp",cp());text("\n");
        if(!name)continue;
        struct lconv *lc=conv();text("LCONV");string("decimal",lc->decimal_point);string("thousands",lc->thousands_sep);string("international",lc->int_curr_symbol);string("currency",lc->currency_symbol);string("mon_decimal",lc->mon_decimal_point);string("mon_thousands",lc->mon_thousands_sep);string("positive",lc->positive_sign);string("negative",lc->negative_sign);
        value("group0",(BYTE)lc->grouping[0]);value("mongroup0",(BYTE)lc->mon_grouping[0]);
        const unsigned char *fields=(const unsigned char *)&lc->int_frac_digits;
        text(" chars=[");for(unsigned k=0;k<8;k++){if(k)text(",");number(fields[k]);}text("]");
        wide("Wdecimal",lc->_W_decimal_point);wide("Winternational",lc->_W_int_curr_symbol);wide("Wcurrency",lc->_W_currency_symbol);text("\n");
    }
    set(0,"C");struct lconv *lc=conv();lc->frac_digits=5;value("caller_mutation_after_next_call",(BYTE)conv()->frac_digits);text("\n");
    install_fn install=(install_fn)(void *)GetProcAddress(m,"_set_invalid_parameter_handler");
    if(install && err) { handler_fn old=install(handler);calls=0;*err()=0;char *bad=set(99,"C");text("INVALID_CATEGORY");value("null",bad==NULL);value("calls",calls);value("errno",*err());text("\n");install(old); }
    if(time) { LONGLONG out=-2,first=time(&out),next=time(NULL);text("TIME");value("output_equal",first==out);value("plausible",first>=1577836800LL && first<4102444800LL);value("bounded",next>=first && next-first<=10);text("\n"); }
    // Leave modules loaded: native CRT teardown need not define probe observations.
}
/* D207: wcsxfrm collation keys under the explicit English-US collation locale. */
typedef size_t (__cdecl *xfrm_fn)(WCHAR *,const WCHAR *,size_t);
static void hex16(unsigned v) { char b[5];static const char d[]="0123456789abcdef";for(int k=3;k>=0;k--){b[k]=d[v&15];v>>=4;}b[4]=0;text(b); }
static void transform_sweep(void) {
    static const WCHAR *const inputs[]={L"",L"a",L"A",L"b",L"B",L"apple",L"Apple",L"apples",L"banana",L"Banana",L"cafe",L"caf\x00e9",L"cafe\x0301",L"\x00e9t\x00e9",L"zebra",L"1",L"10",L"2",L"-",L"_",L" ",L"a b",L"ab",L"\x00df",L"ss",L"\x00c6",L"AE",L"\x0391",L"\x03b1",L"\x0416",L"\x0436",L"\x4e2d",L"\x6587",L"\x3042",L"\x30a2",L"\xff21",L"\x2460",L"!",L"\x20ac",L"$"};
    HMODULE m=LoadLibraryW(L"ucrtbase.dll");
    if(!m) { text("XFRM loaded=0\n"); return; }
    set_fn set=(set_fn)(void *)GetProcAddress(m,"setlocale");
    xfrm_fn xfrm=(xfrm_fn)(void *)GetProcAddress(m,"wcsxfrm");
    if(!set||!xfrm) { text("XFRM available=0\n"); return; }
    text("XFRM"); value("collate_set",set(1,"English_United States.1252")!=NULL); value("count",sizeof inputs/sizeof inputs[0]); text("\n");
    for(unsigned i=0;i<sizeof inputs/sizeof inputs[0];i++) {
        WCHAR key[64];size_t required=xfrm(NULL,inputs[i],0);
        for(unsigned k=0;k<64;k++) key[k]=0xa5a5;
        size_t ret=xfrm(key,inputs[i],64);
        text("XFRM i=");number(i);text(" input=[");
        for(unsigned k=0;inputs[i][k];k++) { if(k)text(","); hex16(inputs[i][k]); }
        text("]");value("required",required);value("ret",ret);text(" key=[");
        for(unsigned k=0;k<ret&&k<64;k++) { if(k)text(","); hex16(key[k]); }
        text("]\n");
    }
}
/* D213: CompareStringW under en-US for the D212 pairs and related cases; r is 1 (less), 2 (equal) or 3 (greater). */
static void compare_pairs(void) {
    static const WCHAR *const left[]={L"a",L"A",L"a",L"\x00df",L"\x00c6",L"_",L"_",L"\x3042",L"-",L"a",L"co-op",L"cote",L"e\x0301",L"b"};
    static const WCHAR *const right[]={L"A",L"a",L"b",L"ss",L"AE",L"!",L"$",L"\x30a2",L"_",L"\x00e1",L"coop",L"c\x00f4te",L"\x00e9",L"a"};
    for(unsigned i=0;i<sizeof left/sizeof left[0];i++) {
        int r=CompareStringW(0x0409,0,left[i],-1,right[i],-1);  /* LCID en-US */
        text("CMP i=");number(i);value("r",r);text("\n");
    }
}
/* D213: one wcsxfrm call per BMP code unit under the English-US collation locale (count 1 string). */
static void xfrm_bmp_sweep(void) {
    HMODULE m=LoadLibraryW(L"ucrtbase.dll");
    if(!m) { text("WSX loaded=0\n"); return; }
    set_fn set=(set_fn)(void *)GetProcAddress(m,"setlocale");
    xfrm_fn xfrm=(xfrm_fn)(void *)GetProcAddress(m,"wcsxfrm");
    if(!set||!xfrm) { text("WSX available=0\n"); return; }
    set(1,"English_United States.1252");
    for(unsigned u=0;u<=0xffff;u++) {
        WCHAR s[2]={(WCHAR)u,0};WCHAR key[64];
        size_t required=xfrm(NULL,s,0);
        for(unsigned k=0;k<64;k++) key[k]=0xa5a5;
        size_t ret=xfrm(key,s,64);
        text("WSX u=");hex16(u);value("req",required);value("ret",ret);text(" key=[");
        for(unsigned k=0;k<ret&&k<64;k++) { if(k)text(","); hex16(key[k]); }
        text("]\n");
    }
}
void probe_entry(void) {
    text("INFO format=1 native Windows locale/classification/time probe\n");value("ACP",GetACP());text("\n");
    classification();crt(L"ucrtbase.dll","ucrtbase");crt(L"msvcrt.dll","msvcrt");transform_sweep();compare_pairs();xfrm_bmp_sweep();text("END\n");ExitProcess(0);
}
