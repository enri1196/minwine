// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D177 common API observations; golden from the approved oracle only.
#include "k32.h"
static void classify(const char *label,const WCHAR *src,int n) {
    WORD types[32]; for (int i=0;i<32;i++) types[i]=0xeeee;
    SetLastError(0x1234);
    show(label,GetStringTypeW(CT_CTYPE1,src,n,types));
    show("last error",GetLastError());
    unsigned count=n<0?lstrlenW(src)+1:(unsigned)n;
    for (unsigned i=0;i<count;i++) show("type",types[i]);
    show("tail",types[count]);
}
void entry(void) {
    static const BYTE bytes[]={0,0x7f,0x80,0x81,0x9f,0xa0,0xff};
    static const UINT pages[]={CP_ACP,CP_THREAD_ACP,1252,CP_UTF8,20127};
    for (unsigned p=0;p<sizeof pages/sizeof pages[0];p++) for (unsigned b=0;b<sizeof bytes;b++) {
        SetLastError(0x1234);show("lead",IsDBCSLeadByteEx(pages[p],bytes[b]));show("error",GetLastError());
    }
    classify("ASCII",L"Aa0F !\t\n",-1);
    static const WCHAR unicode[]={0xc9,0xe9,0xa0,0x3a9,0x416,0x4e2d,0x301,0x20ac,0};
    classify("Unicode",unicode,-1);
    static const WCHAR surrogates[]={0xd83d,0xde00,0xd800,0x41,0xdc00,0};
    classify("surrogates",surrogates,5);
    static const WCHAR embedded[]={0x41,0,0x62};
    classify("explicit NUL",embedded,3);
    WORD output=0xeeee;
    SetLastError(0);show("zero count",GetStringTypeW(1,L"A",0,&output));show("error",GetLastError());show("output",output);
    SetLastError(0);show("bad info",GetStringTypeW(0,L"A",1,&output));show("error",GetLastError());
    SetLastError(0);show("bad page",IsDBCSLeadByteEx(0xffffffff,0x81));show("error",GetLastError());
    ExitProcess(0);
}
