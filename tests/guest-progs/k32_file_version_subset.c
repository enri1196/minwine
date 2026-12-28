// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
#include "k32.h"
#include "../fixtures/task21/resource_fixture.h"
typedef DWORD (WINAPI *SizeW)(LPCWSTR,DWORD*);
typedef DWORD (WINAPI *SizeA)(LPCSTR,DWORD*);
typedef DWORD (WINAPI *SizeExW)(DWORD,LPCWSTR,DWORD*);
typedef DWORD (WINAPI *SizeExA)(DWORD,LPCSTR,DWORD*);
typedef BOOL (WINAPI *InfoW)(LPCWSTR,DWORD,DWORD,void*);
typedef BOOL (WINAPI *InfoA)(LPCSTR,DWORD,DWORD,void*);
typedef BOOL (WINAPI *InfoExW)(DWORD,LPCWSTR,DWORD,DWORD,void*);
typedef BOOL (WINAPI *InfoExA)(DWORD,LPCSTR,DWORD,DWORD,void*);
typedef DWORD (WINAPI *FindW)(DWORD,LPCWSTR,LPCWSTR,LPCWSTR,LPWSTR,UINT*,LPWSTR,UINT*);
typedef DWORD (WINAPI *FindA)(DWORD,LPCSTR,LPCSTR,LPCSTR,LPSTR,UINT*,LPSTR,UINT*);
static unsigned char buf[256];static int failures;
static void verify(const char *s,int yes){check(s,yes);if(!yes)failures++;}
void entry(void){
 verify("generate",rf_write());HMODULE k=GetModuleHandleW(L"kernelbase.dll");
#define LOAD(T,v,s) T v=(T)GetProcAddress(k,s);verify(s,v!=0);if(!v)ExitProcess(1)
 LOAD(SizeW,sw,"GetFileVersionInfoSizeW");LOAD(SizeA,sa,"GetFileVersionInfoSizeA");LOAD(SizeExW,sew,"GetFileVersionInfoSizeExW");LOAD(SizeExA,sea,"GetFileVersionInfoSizeExA");
 LOAD(InfoW,iw,"GetFileVersionInfoW");LOAD(InfoA,ia,"GetFileVersionInfoA");LOAD(InfoExW,iew,"GetFileVersionInfoExW");LOAD(InfoExA,iea,"GetFileVersionInfoExA");LOAD(FindW,fw,"VerFindFileW");LOAD(FindA,fa,"VerFindFileA");
 // D767 and D768: the A and W sizes are both 2n + 4 for the fixture's
 // 92-byte block, as Windows answered in native runs 48496565596 and 48503769901.
 DWORD ignored=99;DWORD size=sw(L"resource-fixture.dll",&ignored);verify("size and handle",size==2*92+4&&ignored==0);
 verify("all size variants",sew(0,L"resource-fixture.dll",0)==size);
 verify("A size variants",sa("resource-fixture.dll",0)==size&&sea(2,"resource-fixture.dll",0)==size);
 // D1446: with the room the W size asks for, the ANSI strings are behind the block of the
 // W functions too: VerQueryValueA finds them there (native run B29 of the typed DLLs).
 for(unsigned i=0;i<sizeof buf;i++)buf[i]=0xa5;
 verify("info W room",size==188&&iw(L"resource-fixture.dll",0,size,buf)&&*(WORD*)buf==92&&buf[size-1]==0&&buf[size]==0xa5);
 for(unsigned i=0;i<sizeof buf;i++)buf[i]=0xa5;
 verify("info W short",size==188&&iw(L"resource-fixture.dll",0,size-1,buf)&&*(WORD*)buf==92&&buf[92]==0xa5);
 verify("info W",iw(L"resource-fixture.dll",0x12345678,sizeof buf,buf));
 verify("fixed version",*(WORD*)buf==92&&*(WORD*)(buf+2)==52&&*(DWORD*)(buf+40)==0xfeef04bd&&*(DWORD*)(buf+48)==0x10002&&*(DWORD*)(buf+52)==0x30004);
 verify("info A",ia("resource-fixture.dll",0,sizeof buf,buf));verify("info Ex W",iew(2,L"resource-fixture.dll",0,sizeof buf,buf));verify("info Ex A",iea(0,"resource-fixture.dll",0,sizeof buf,buf));
 buf[12]=0xa5;verify("truncated copy",iew(0,L"resource-fixture.dll",0,12,buf)&&buf[12]==0xa5);
 // Native run B29: ERROR_INSUFFICIENT_BUFFER, and no flag is refused.
 SetLastError(0);verify("zero length",!iw(L"resource-fixture.dll",0,0,buf)&&GetLastError()==122);
 verify("null buffer",!ia("resource-fixture.dll",0,sizeof buf,0));verify("null filename",sw(0,0)==0);
 SetLastError(0);verify("missing file",sw(L"absent-file.dll",0)==0&&GetLastError()==2);
 verify("unknown flags",sew(0x100,L"resource-fixture.dll",0)==size);
 WCHAR cur[32],dest[32];UINT cn=32,dn=32;
 verify("private file placement",fw(0,L"resource-fixture.dll",0,L"C:\\work",cur,&cn,dest,&dn)==0&&cn==8&&dn==8&&lstrcmpW(cur,L"C:\\work")==0&&lstrcmpW(dest,L"C:\\work")==0);
 cn=32;dn=32;verify("absent current file",fw(0,L"absent-file.dll",0,L"C:\\work",cur,&cn,dest,&dn)==0&&cn==1&&cur[0]==0&&dn==8);
 char ac[32],ad[32];cn=2;dn=2;verify("placement buffer sizing",fa(0,"resource-fixture.dll",0,"C:\\work",ac,&cn,ad,&dn)==4&&cn==8&&dn==8&&ac[1]==0&&ad[1]==0);
 cn=32;dn=32;verify("placement ANSI",fa(0,"resource-fixture.dll",0,"C:\\work",ac,&cn,ad,&dn)==0&&same(ac,"C:\\work")&&same(ad,"C:\\work"));
 verify("placement null length",fw(0,L"x",0,L"C:\\work",cur,0,dest,&dn)==4);
 verify("shared placement fails visibly",fw(1,L"x",0,L"C:\\work",cur,&cn,dest,&dn)==4&&GetLastError()==120);
 // Truncated/missing-resource files are actual independent file I/O.
 HANDLE f=CreateFileW(L"resource-fixture.dll",GENERIC_WRITE,0,0,CREATE_ALWAYS,0,0);DWORD written;
 WriteFile(f,rf_file,100,&written,0);CloseHandle(f);verify("truncated PE",sw(L"resource-fixture.dll",0)==0);
 rf_make();rf32(0x98+128,0);rf32(0x98+132,0);f=CreateFileW(L"resource-fixture.dll",GENERIC_WRITE,0,0,CREATE_ALWAYS,0,0);WriteFile(f,rf_file,sizeof rf_file,&written,0);CloseHandle(f);
 // D834: ERROR_RESOURCE_TYPE_NOT_FOUND, as native run 48995863837 answered.
 SetLastError(0);verify("missing resource directory",sw(L"resource-fixture.dll",0)==0&&GetLastError()==1813);
 ExitProcess(failures?1:0);
}
