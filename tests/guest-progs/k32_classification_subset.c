// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables
// D177 implementation subset checks and documented negative-count D49 difference.
#include "k32.h"
static int failures;
static void expect(const char *s,int ok) { if (!ok) { out("FAIL ");out(s);out("\n");++failures; } }
static int calls;
static BOOL CALLBACK locale_cb(LPWSTR value) {
    static const WCHAR want[]=L"00000409";
    int equal=1; for (int i=0;i<9;i++) equal &= value[i]==want[i];
    expect("LCID",equal); ++calls; return FALSE;
}
__attribute__((noinline)) static void classify_to(const WCHAR *src,WORD *dst) { GetStringTypeW(1,src,1,dst); }
static int av(EXCEPTION_POINTERS *ep) { return ep->ExceptionRecord->ExceptionCode==EXCEPTION_ACCESS_VIOLATION?EXCEPTION_EXECUTE_HANDLER:EXCEPTION_CONTINUE_SEARCH; }
void entry(void) {
    WORD types[4]={0xeeee,0xeeee,0xeeee,0xeeee};
    SetLastError(0);
    expect("NULL source",!GetStringTypeW(1,NULL,1,types) && GetLastError()==ERROR_INVALID_PARAMETER);
    expect("NULL preserves output",types[0]==0xeeee);
    SetLastError(0); expect("NULL output",!GetStringTypeW(1,L"A",1,NULL) && GetLastError()==ERROR_INVALID_PARAMETER);
    WCHAR same_buffer[2]={'A',0};
    SetLastError(0); expect("same buffers",!GetStringTypeW(1,same_buffer,1,(WORD *)same_buffer) && GetLastError()==ERROR_INVALID_PARAMETER);
    expect("no output on error",same_buffer[0]=='A');
    // Microsoft documents ANY negative count; Wine 11.21 faults at -2.
    expect("negative -2",GetStringTypeW(1,L"A",-2,types) && types[0]==0x381 && types[1]==0x220 && types[2]==0xeeee);
    const UINT pages[]={932,936,949,950,1361,1200,0xffffffff};
    const BYTE bytes[]={0,0x7f,0x80,0x81,0x9f,0xa0,0xff};
    for (unsigned p=0;p<sizeof pages/sizeof pages[0];p++) for (unsigned b=0;b<sizeof bytes;b++) {
        SetLastError(0); expect("unsupported page",!IsDBCSLeadByteEx(pages[p],bytes[b]) && GetLastError()==87);
    }
    SetLastError(0x1234); expect("page 437 is single-byte and keeps LastError (Windows probe, D190)",!IsDBCSLeadByteEx(437,0x81) && GetLastError()==0x1234);
    SetLastError(0); expect("zero count",!GetStringTypeW(1,L"A",0,types) && GetLastError()==ERROR_INVALID_PARAMETER);
    SetLastError(0); expect("invalid information type",!GetStringTypeW(0,L"A",1,types) && GetLastError()==1004);
    // Windows succeeds for CTYPE2/3 (probe, D190); no data exists yet, so this stays the documented gap.
    const DWORD infos[]={CT_CTYPE2,CT_CTYPE3};
    for (unsigned i=0;i<2;i++) { SetLastError(0); expect("unsupported info",!GetStringTypeW(infos[i],L"A",1,types) && GetLastError()==120); }
    static const WCHAR outside[]={0x500,0}; types[0]=0xeeee;
    SetLastError(0); expect("outside table",!GetStringTypeW(1,outside,1,types) && GetLastError()==120 && types[0]==0xeeee);
    const DWORD flags[]={0,LCID_INSTALLED,LCID_SUPPORTED,LCID_INSTALLED|LCID_ALTERNATE_SORTS,LCID_SUPPORTED|LCID_ALTERNATE_SORTS};
    for (unsigned i=0;i<sizeof flags/sizeof flags[0];i++) { calls=0; expect("enumeration",EnumSystemLocalesW(locale_cb,flags[i]) && calls==1); }
    calls=0; expect("no alternate sort",EnumSystemLocalesW(locale_cb,LCID_ALTERNATE_SORTS) && calls==0);
    SetLastError(0); expect("NULL callback",!EnumSystemLocalesW(NULL,0) && GetLastError()==87);
    SetLastError(0); expect("bad enum flags",!EnumSystemLocalesW(locale_cb,3) && GetLastError()==1004);
    SetLastError(0); expect("unknown enum flags",!EnumSystemLocalesW(locale_cb,8) && GetLastError()==1004);
    static const char utf8[]="\xc3\xa9\xf0\x9f\x98\x80";
    static const WCHAR utf16[]={0xe9,0xd83d,0xde00,0};
    char untouched='X'; WCHAR wide_untouched='X';
    expect("UTF8 size query",MultiByteToWideChar(CP_UTF8,0,utf8,-1,NULL,0)==4);
    expect("UTF16 size query",WideCharToMultiByte(CP_UTF8,0,utf16,-1,NULL,0,NULL,NULL)==7);
    expect("UTF8 ignores zero cap output",MultiByteToWideChar(CP_UTF8,0,utf8,-1,&wide_untouched,0)==4 && wide_untouched=='X');
    expect("UTF16 ignores zero cap output",WideCharToMultiByte(CP_UTF8,0,utf16,-1,&untouched,0,NULL,NULL)==7 && untouched=='X');
    // Non-NULL inaccessible guest memory must fault in the guest, never panic in the host.
    void *page=VirtualAlloc(NULL,4096,MEM_RESERVE|MEM_COMMIT,PAGE_READWRITE);
    expect("pointer fixture",page!=NULL);
    if (page) {
        ((WCHAR *)page)[0]='A';DWORD old=0;int caught=0;
        expect("read-only fixture",VirtualProtect(page,4096,PAGE_READONLY,&old));
        __try { classify_to(L"A",(WORD *)page); } __except(av(GetExceptionInformation())) { caught=1; }
        expect("read-only output faults",caught);
        expect("no-access fixture",VirtualProtect(page,4096,PAGE_NOACCESS,&old));
        caught=0;__try { classify_to((WCHAR *)page,types); } __except(av(GetExceptionInformation())) { caught=1; }
        expect("no-access source faults",caught);
        VirtualFree(page,0,MEM_RELEASE);
    }
    show("failures",failures);ExitProcess(failures!=0);
}
