// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
#include "k32.h"
#include "../fixtures/task21/resource_fixture.h"
typedef DWORD (WINAPI *Find)(void*,ULONG_PTR*,ULONG,void**);
typedef DWORD (WINAPI *Message)(void*,ULONG,ULONG,ULONG,void**);
static int failures;
static void verify(const char *s,int yes){check(s,yes);if(!yes)failures++;}
void entry(void){
 verify("fixture",rf_write());HMODULE n=GetModuleHandleW(L"ntdll.dll");Find find=(Find)GetProcAddress(n,"LdrFindResource_U");Message message=(Message)GetProcAddress(n,"RtlFindMessage");
 verify("exports",find&&message);if(!find||!message)ExitProcess(1);
 unsigned char *image=VirtualAlloc(0,8192,MEM_COMMIT|MEM_RESERVE,PAGE_READWRITE);verify("image",image!=0);if(!image)ExitProcess(1);
 for(unsigned i=0;i<512;i++)image[i]=rf_file[i];for(unsigned i=512;i<4096;i++)image[4096+i-512]=rf_file[i];
 unsigned root=4096;unsigned rc=*(DWORD*)(image+root+20+8)&0x7fffffff;
 *(DWORD*)(image+root+rc+16+8)=1; /* RCDATA ID101 -> message-table name 1. */
 ULONG_PTR info[3]={10,1,0x409};void *entry=0;verify("find table slot",find(image,info,3,&entry)==0);if(!entry)ExitProcess(1);
 *(DWORD*)entry=0x1c00;*(DWORD*)((char*)entry+4)=36;unsigned char *data=image+0x1c00;
 *(DWORD*)data=1;*(DWORD*)(data+4)=1000;*(DWORD*)(data+8)=1001;*(DWORD*)(data+12)=16;
 *(WORD*)(data+16)=12;*(WORD*)(data+18)=1;*(WORD*)(data+20)='A';*(WORD*)(data+22)='B';*(WORD*)(data+24)=0;
 *(WORD*)(data+28)=8;*(WORD*)(data+30)=0;data[32]='o';data[33]='k';data[34]=0;
 void *outp=0;verify("unicode entry",message(image,10,0x409,1000,&outp)==0&&outp==data+16&&*(WORD*)((char*)outp+2)==1);
 verify("ANSI entry",message(image,10,0x409,1001,&outp)==0&&outp==data+28&&((char*)outp)[4]=='o');
 verify("missing message",message(image,10,0x409,999,&outp)==0xc0000109);
 verify("null output",message(image,10,0x409,1000,0)==0xc000000d);
 *(WORD*)(data+16)=3;verify("bad entry length",message(image,10,0x409,1001,&outp)==0xc000007b);
 *(WORD*)(data+16)=12;*(DWORD*)(data+12)=35;verify("truncated entry header",message(image,10,0x409,1000,&outp)==0xc000007b);
 *(DWORD*)(data+12)=16;*(DWORD*)data=0xffffffff;verify("bad block count",message(image,10,0x409,1000,&outp)==0xc000007b);
 VirtualFree(image,0,MEM_RELEASE);ExitProcess(failures?1:0);
}
