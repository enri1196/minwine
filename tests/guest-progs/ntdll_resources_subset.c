// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
#include "k32.h"
#include "../fixtures/task21/resource_fixture.h"
typedef DWORD (WINAPI *Find)(void*,ULONG_PTR*,ULONG,void**);
typedef DWORD (WINAPI *FindEx)(ULONG,void*,ULONG_PTR*,ULONG,void**);
typedef DWORD (WINAPI *Access)(void*,void*,void**,ULONG*);
typedef DWORD (WINAPI *Enum)(void*,ULONG_PTR*,ULONG,ULONG*,void*);
typedef struct {ULONG_PTR type,name,lang;void *data;ULONG size,reserved;} Item;
static int failures;
static void verify(const char *s,int yes){check(s,yes);if(!yes)failures++;}
void entry(void){
    verify("generate",rf_write());HMODULE h=LoadLibraryW(L"C:\\work\\resource-fixture.dll"),nt=GetModuleHandleW(L"ntdll.dll");
    Find find=(Find)GetProcAddress(nt,"LdrFindResource_U"),dir=(Find)GetProcAddress(nt,"LdrFindResourceDirectory_U");
    FindEx ex=(FindEx)GetProcAddress(nt,"LdrFindResourceEx_U");Access access=(Access)GetProcAddress(nt,"LdrAccessResource");Enum enumerate=(Enum)GetProcAddress(nt,"LdrEnumResources");
    verify("exports",h&&find&&dir&&ex&&access&&enumerate);if(!h||!find||!dir||!ex||!access||!enumerate)ExitProcess(1);
    ULONG_PTR info[3]={10,101,0x409};void *entry=0,*data=0;ULONG size=0;
    verify("find",find(h,info,3,&entry)==0&&entry);verify("find Ex",ex(0,h,info,3,&data)==0&&data==entry);
    verify("access",access(h,entry,&data,&size)==0&&size==5&&((char*)data)[4]=='o');
    verify("optional outputs",access(h,entry,0,0)==0);
    verify("directory levels",dir(h,info,0,&data)==0&&dir(h,info,1,&data)==0&&dir(h,info,2,&data)==0);
    verify("invalid level",find(h,info,4,&data)==0xc000000d);verify("null output",find(h,info,3,0)==0xc000000d);
    verify("null info",find(h,0,3,&data)==0xc000000d);verify("null module",find(0,info,3,&data)==0xc000000d);
    info[2]=0x411;verify("missing language",find(h,info,3,&data)==0xc0000204);info[2]=0x409;
    ULONG count=0;verify("enumerate size",enumerate(h,0,0,&count,0)==0xc0000004&&count==6);
    Item items[7];count=1;items[1].reserved=0x12345678;verify("enumeration truncation",enumerate(h,0,0,&count,items)==0xc0000004&&count==6&&items[1].reserved==0x12345678);
    count=7;verify("enumerate all",enumerate(h,0,0,&count,items)==0&&count==6);
    count=7;verify("enumerate filter",enumerate(h,info,2,&count,items)==0&&count==2&&items[0].size==5&&items[1].size==7);
    verify("invalid count",enumerate(h,0,0,0,0)==0xc000000d);
    verify("null resource handle",LoadResource(h,0)==0&&SizeofResource(h,0)==0);verify("null lock",LockResource(0)==0);
    verify("invalid decimal ID",FindResourceW(h,L"#70000",MAKEINTRESOURCEW(10))==0);
    verify("invalid enum callback",!EnumResourceTypesW(h,0,0));
    // Map generated PE bytes as an image in private memory, then corrupt only
    // directory offsets/lengths. Tests are local D181 choices, not observations.
    unsigned char *image=VirtualAlloc(0,8192,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE);
    verify("allocate malformed image",image!=0);
    if(image){
      for(unsigned i=0;i<512;i++)image[i]=rf_file[i];for(unsigned i=512;i<4096;i++)image[4096+i-512]=rf_file[i];
      void *r=0;verify("synthetic valid image",find(image,info,3,&r)==0);
      *(DWORD*)(image+4096+20+8)=0x8fffffff;verify("bad child offset",find(image,info,3,&r)==0xc000007b);
      for(unsigned i=512;i<4096;i++)image[4096+i-512]=rf_file[i];
      verify("find before corrupt data",find(image,info,3,&r)==0);
      *(DWORD*)r=8191;*(DWORD*)((char*)r+4)=8;verify("payload past image",access(image,r,&data,&size)==0xc000007b);
      VirtualFree(image,0,MEM_RELEASE);
    }
    FreeLibrary(h);ExitProcess(failures?1:0);
}
