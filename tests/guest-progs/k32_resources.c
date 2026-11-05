// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
#define _WIN32_WINNT 0x0A00
#include "k32.h"
#include "../fixtures/task21/resource_fixture.h"
static int failures;
static void verify(const char *s,int yes){check(s,yes);if(!yes)failures++;}
static unsigned types,names,languages;
static HMODULE fixture;
static BOOL CALLBACK type_w(HMODULE h,LPWSTR t,LONG_PTR p){verify("type W callback",h==fixture&&p==77&&(IS_INTRESOURCE(t)||lstrcmpW(t,L"CUSTOM")==0));types++;return TRUE;}
static BOOL CALLBACK type_a(HMODULE h,LPSTR t,LONG_PTR p){verify("type A callback",h==fixture&&p==77&&(IS_INTRESOURCE(t)||lstrcmpA(t,"CUSTOM")==0));types++;return TRUE;}
static BOOL CALLBACK name_w(HMODULE h,LPCWSTR t,LPWSTR n,LONG_PTR p){verify("name W callback",h==fixture&&(ULONG_PTR)t==10&&p==77&&(IS_INTRESOURCE(n)||lstrcmpW(n,L"CAF\xC9")==0));names++;return TRUE;}
static BOOL CALLBACK name_a(HMODULE h,LPCSTR t,LPSTR n,LONG_PTR p){verify("name A callback",h==fixture&&(ULONG_PTR)t==10&&p==77&&(IS_INTRESOURCE(n)||lstrcmpA(n,"CAF\xC9")==0));names++;return TRUE;}
static BOOL CALLBACK lang_w(HMODULE h,LPCWSTR t,LPCWSTR n,WORD l,LONG_PTR p){verify("language W callback",h==fixture&&(ULONG_PTR)t==10&&n==MAKEINTRESOURCEW(101)&&p==77&&(l==0x409||l==0x410));languages++;return TRUE;}
static BOOL CALLBACK lang_a(HMODULE h,LPCSTR t,LPCSTR n,WORD l,LONG_PTR p){verify("language A callback",h==fixture&&(ULONG_PTR)t==10&&n==MAKEINTRESOURCEA(101)&&p==77&&(l==0x409||l==0x410));languages++;return TRUE;}
static BOOL CALLBACK stop(HMODULE h,LPWSTR t,LONG_PTR p){(void)h;(void)t;(void)p;types++;return FALSE;}
static BOOL CALLBACK named_a(HMODULE h,LPCSTR t,LPSTR n,LONG_PTR p){(void)h;(void)p;verify("named ANSI callback input",lstrcmpA(t,"CUSTOM")==0&&lstrcmpA(n,"NAMED")==0);return TRUE;}
void entry(void){
    verify("generate fixture",rf_write());fixture=LoadLibraryW(L"C:\\work\\resource-fixture.dll");verify("load fixture",fixture!=0);
    if(!fixture)ExitProcess(1);
    HRSRC en=FindResourceExW(fixture,MAKEINTRESOURCEW(10),MAKEINTRESOURCEW(101),0x409);
    HRSRC it=FindResourceExA(fixture,RT_RCDATA,MAKEINTRESOURCEA(101),0x410);
    verify("explicit languages",en&&it&&en!=it);
    verify("resource sizes",SizeofResource(fixture,en)==5&&SizeofResource(fixture,it)==7);
    const char *a=LockResource(LoadResource(fixture,en)),*b=LockResource(LoadResource(fixture,it));
    verify("resource bytes",a&&b&&a[0]=='h'&&a[4]=='o'&&b[0]=='c'&&b[6]=='!');
    verify("repeat loading same data",LockResource(LoadResource(fixture,en))==a);
    verify("FreeResource obsolete",!FreeResource((HGLOBAL)a)&&a[0]=='h');
    verify("name and type W",FindResourceW(fixture,L"NAMED",L"CUSTOM")!=0);
    verify("name and type A",FindResourceA(fixture,"NAMED","CUSTOM")!=0);
    verify("CP1252 name",FindResourceA(fixture,"CAF\xC9",RT_RCDATA)!=0);
    verify("decimal identifiers",FindResourceW(fixture,L"#101",L"#10")==en);
    verify("zero size",SizeofResource(fixture,FindResourceW(fixture,MAKEINTRESOURCEW(102),MAKEINTRESOURCEW(10)))==0);
    SetLastError(0);verify("missing type",!FindResourceW(fixture,L"NAMED",L"ABSENT")&&GetLastError()==ERROR_RESOURCE_TYPE_NOT_FOUND);
    SetLastError(0);verify("missing name",!FindResourceW(fixture,MAKEINTRESOURCEW(999),MAKEINTRESOURCEW(10))&&GetLastError()==ERROR_RESOURCE_NAME_NOT_FOUND);
    verify("enum types W",EnumResourceTypesW(fixture,type_w,77));verify("enum types A",EnumResourceTypesA(fixture,type_a,77));
    verify("enum types Ex W",EnumResourceTypesExW(fixture,type_w,77,RESOURCE_ENUM_LN,0));verify("enum types Ex A",EnumResourceTypesExA(fixture,type_a,77,RESOURCE_ENUM_LN|RESOURCE_ENUM_VALIDATE,0));
    verify("type count",types==12);
    verify("enum names W",EnumResourceNamesW(fixture,MAKEINTRESOURCEW(10),name_w,77));verify("enum names A",EnumResourceNamesA(fixture,RT_RCDATA,name_a,77));
    verify("enum names Ex W",EnumResourceNamesExW(fixture,MAKEINTRESOURCEW(10),name_w,77,RESOURCE_ENUM_LN,0));verify("enum names Ex A",EnumResourceNamesExA(fixture,RT_RCDATA,name_a,77,RESOURCE_ENUM_LN,0));verify("name count",names==12);
    verify("enum named ANSI type",EnumResourceNamesExA(fixture,"CUSTOM",named_a,0,RESOURCE_ENUM_LN,0));
    verify("enum languages W",EnumResourceLanguagesW(fixture,MAKEINTRESOURCEW(10),MAKEINTRESOURCEW(101),lang_w,77));verify("enum languages A",EnumResourceLanguagesA(fixture,RT_RCDATA,MAKEINTRESOURCEA(101),lang_a,77));
    verify("enum languages Ex W",EnumResourceLanguagesExW(fixture,MAKEINTRESOURCEW(10),MAKEINTRESOURCEW(101),lang_w,77,RESOURCE_ENUM_LN,0));verify("enum languages Ex A",EnumResourceLanguagesExA(fixture,RT_RCDATA,MAKEINTRESOURCEA(101),lang_a,77,RESOURCE_ENUM_LN,0));verify("language count",languages==8);
    types=0;EnumResourceTypesW(fixture,stop,0);verify("callback stops enumeration",types==1);
    verify("unload fixture",FreeLibrary(fixture));
    ExitProcess(failures?1:0);
}
