// level: crt
// D181 bounded UCRT contracts; no math tests or sources.
#define _CRT_SECURE_NO_WARNINGS
#include <stdio.h>
#include <stdlib.h>
#include <malloc.h>
#include <stdint.h>
#include <errno.h>
#include <string.h>
#include <wchar.h>
#include <time.h>
#include <windows.h>
static int failures,handlers;
static void verify(const char *s,int yes){if(!yes){printf("FAIL %s\n",s);failures++;}}
static void __cdecl invalid(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e){(void)a;(void)b;(void)c;(void)d;(void)e;handlers++;}
static FILE *streams[24];static char *worker_text;static wchar_t *worker_wtext;
static DWORD WINAPI worker(void *unused){(void)unused;struct tm t={0};t.tm_mday=31;t.tm_mon=11;t.tm_year=124;t.tm_wday=2;worker_text=asctime(&t);worker_wtext=_wasctime(&t);return worker_text&&worker_wtext?0:1;}
int main(void){
 _set_invalid_parameter_handler(invalid);
 for(size_t a=1;a<=4096;a*=2){
  unsigned char *p=_aligned_malloc(100,a);verify("alignment",p&&((uintptr_t)p%a)==0);if(!p)continue;
  for(int i=0;i<100;i++)p[i]=(unsigned char)i;
  verify("size",_aligned_msize(p,a,0)>=100);
  unsigned char *q=_aligned_realloc(p,200,a);verify("grow",q!=0);if(!q){_aligned_free(p);continue;}
  int yes=1;for(int i=0;i<100;i++)if(q[i]!=(unsigned char)i)yes=0;verify("grow preserves",yes);
  p=_aligned_realloc(q,32,a);verify("shrink",p!=0);if(!p){_aligned_free(q);continue;}
  verify("shrink preserves",p[31]==31);verify("zero frees",_aligned_realloc(p,0,a)==0);
 }
 unsigned char *p=_aligned_offset_malloc(100,64,3);verify("offset",p&&((uintptr_t)p+3)%64==0);
 if(p){for(int i=0;i<100;i++)p[i]=0x5a;unsigned char *q=_aligned_offset_realloc(p,120,64,3);verify("offset realloc",q&&q[99]==0x5a);if(q)p=q;
  q=_aligned_offset_recalloc(p,2,100,64,3);verify("offset recalloc",q!=0);if(q){p=q;int yes=1;for(int i=120;i<200;i++)if(p[i]!=0)yes=0;verify("zero added bytes",yes);}
  errno=0;verify("overflow preserves",_aligned_offset_recalloc(p,SIZE_MAX,2,64,3)==0&&errno==ENOMEM&&p[99]==0x5a);_aligned_free(p);
 }
 p=_aligned_recalloc(0,4,16,32);verify("fresh recalloc",p!=0);if(p){int yes=1;for(int i=0;i<64;i++)if(p[i])yes=0;verify("fresh recalloc zeroed",yes);_aligned_free(p);}
 errno=123;_aligned_free(0);verify("null free errno",errno==123);
 int before=handlers;errno=0;verify("invalid alignment",_aligned_malloc(10,3)==0&&errno==EINVAL&&handlers==before+1);
 before=handlers;p=_aligned_malloc(0,16);verify("zero allocation",p!=0&&handlers==before);_aligned_free(p); // native run 51923981536
 before=handlers;verify("bad offset",_aligned_offset_malloc(10,16,10)==0&&handlers==before+1);
 before=handlers;verify("null msize",_aligned_msize(0,16,0)==SIZE_MAX&&handlers==before+1);
 before=handlers;errno=0;verify("null putenv",_putenv(0)==-1&&errno==EINVAL&&handlers==before+1);
 verify("initialize wide environment",_wgetenv(L"PATH")!=0);
 // D211: initialize the independent legacy table before the OS mutation.
 HMODULE legacy=LoadLibraryA("msvcrt.dll");char *(__cdecl *legacy_getenv)(const char*)=(void*)GetProcAddress(legacy,"getenv");
 verify("initial legacy environment",legacy_getenv&&legacy_getenv("MW_TASK21_ENV")==0);
 verify("putenv create",_putenv("MW_TASK21_ENV=one")==0&&strcmp(getenv("mw_task21_env"),"one")==0&&wcscmp(_wgetenv(L"MW_TASK21_ENV"),L"one")==0);
 verify("putenv replace",_putenv("MW_TASK21_ENV=two=three")==0&&strcmp(getenv("MW_TASK21_ENV"),"two=three")==0);
 verify("CRT ownership",legacy_getenv&&legacy_getenv("MW_TASK21_ENV")==0);
 verify("putenv remove",_putenv("MW_TASK21_ENV=")==0&&getenv("MW_TASK21_ENV")==0&&_wgetenv(L"MW_TASK21_ENV")==0);
 verify("putenv rejects malformed",_putenv("MW_TASK21_NO_EQUALS")==-1&&_putenv("=value")==-1);
 verify("default maxstdio",_getmaxstdio()==512);verify("setmaxstdio",_setmaxstdio(20)==20&&_getmaxstdio()==20);
 for(int i=0;i<18;i++)streams[i]=fopen("stdio-limit.bin","wb");
 int opened=0;for(int i=0;i<18;i++)if(streams[i])opened++;verify("maxstdio actual limit",opened==17);
 for(int i=0;i<18;i++)if(streams[i])fclose(streams[i]);verify("restore limit",_setmaxstdio(512)==512);
 before=handlers;errno=0;verify("invalid stream limit",_setmaxstdio(2)==-1&&errno==EINVAL&&handlers==before+1);
 // From 3 to 8192 (native run C13).
 verify("more streams",_setmaxstdio(600)==600&&_getmaxstdio()==600&&_setmaxstdio(512)==512);
 // Shrinking the allocation limit must not hide live high slots from closeall.
 for(int i=0;i<22;i++)streams[i]=fopen("stdio-limit.bin","wb");
 opened=0;for(int i=0;i<22;i++)if(streams[i])opened++;
 verify("open slots above small limit",opened==22);_setmaxstdio(20);
 verify("closeall reaches high live slots",_fcloseall()==22);_setmaxstdio(512);
 before=handlers;errno=0;verify("above hard stream limit",_setmaxstdio(8193)==-1&&errno==EINVAL&&handlers==before+1);

 struct tm t={55,3,2,2,0,80,3,1,0};char buf[27];wchar_t wbuf[27];
 verify("asctime secure",asctime_s(buf,26,&t)==0&&strcmp(buf,"Wed Jan  2 02:03:55 1980\n")==0);
 verify("wide asctime secure",_wasctime_s(wbuf,26,&t)==0&&wcscmp(wbuf,L"Wed Jan  2 02:03:55 1980\n")==0);
 char *text=asctime(&t);wchar_t *wtext=_wasctime(&t);verify("asctime pointers",text&&wtext&&strcmp(text,buf)==0&&wcscmp(wtext,wbuf)==0);
 HANDLE thread=CreateThread(0,0,worker,0,0,0);verify("calendar worker",thread!=0);if(thread){WaitForSingleObject(thread,INFINITE);CloseHandle(thread);verify("per-thread buffers",worker_text!=text&&worker_wtext!=wtext&&strcmp(text,buf)==0&&wcscmp(wtext,wbuf)==0);}
 before=handlers;buf[0]='x';verify("short asctime clears",asctime_s(buf,25,&t)==EINVAL&&buf[0]==0&&handlers==before+1);
 before=handlers;verify("null time",asctime_s(buf,26,0)==EINVAL&&buf[0]==0&&handlers==before+1);
 t.tm_mon=12;verify("invalid calendar field",asctime(&t)==0&&_wasctime(&t)==0);
 printf("task21 CRT failures=%d\n",failures);return failures?1:0;
}
