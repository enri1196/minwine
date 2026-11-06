// level: crt
// cflags: -fno-builtin
// D104-D106 / D210 / D49: documented contracts and explicitly labelled local
// regression checks. No new native Windows observation or Wine golden claimed.
#define _CRT_SECURE_NO_WARNINGS
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <process.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

static int failures, global_calls, local_calls, bad_details;
static void expect(const char *s,int ok) {
    printf("%s: %s\n",s,ok?"ok":"FAIL");if(!ok)++failures;
}
static void details(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    if(a||b||c||d||e)++bad_details;
}
static void __cdecl global_handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    details(a,b,c,d,e);++global_calls;
}
static void __cdecl local_handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    details(a,b,c,d,e);++local_calls;
}
static void (__cdecl *noinfo)(void);
static _invalid_parameter_handler (__cdecl *set_local)(_invalid_parameter_handler);
static _invalid_parameter_handler (__cdecl *get_local)(void);
static int *worker_errno;
static HANDLE worker_ready,worker_release;
static DWORD WINAPI worker(void *unused) {
    (void)unused;
    // D104: a non-CRT thread has its own handler/errno and FLS cleanup too.
    if(get_local()!=NULL)return 1;
    worker_errno=_errno();*worker_errno=314;
    noinfo();SetEvent(worker_ready);
    WaitForSingleObject(worker_release,10000);return 0;
}
static unsigned __stdcall crt_worker(void *unused) { return worker(unused); }
static void __cdecl plain_worker(void *unused) { worker(unused); }
static void threads_and_handlers(HMODULE ucrt) {
    noinfo=(void (__cdecl *)(void))(void *)GetProcAddress(ucrt,"_invalid_parameter_noinfo");
    set_local=(void *)GetProcAddress(ucrt,"_set_thread_local_invalid_parameter_handler");
    get_local=(void *)GetProcAddress(ucrt,"_get_thread_local_invalid_parameter_handler");
    expect("invalid parameter exports",noinfo&&set_local&&get_local);if(!noinfo||!set_local||!get_local)return;
    _invalid_parameter_handler old=_set_invalid_parameter_handler(global_handler);
    expect("set local previous",set_local(local_handler)==NULL);
    noinfo();expect("thread handler precedes global",local_calls==1&&global_calls==0&&bad_details==0);
    expect("local getter",get_local()==local_handler);
    for(int kind=0;kind<3;kind++) {
        worker_ready=CreateEventW(NULL,TRUE,FALSE,NULL);
        worker_release=CreateEventW(NULL,TRUE,FALSE,NULL);
        expect("worker events",worker_ready&&worker_release);
        if(!worker_ready||!worker_release)continue;
        // Initialize the parent's block before the worker's; do not allocate
        // anything between join and the heap query (avoids block reuse).
        int *parent=_errno();*parent=271;
        HANDLE t=kind==2?(HANDLE)_beginthread(plain_worker,0,NULL):kind==1?(HANDLE)_beginthreadex(NULL,0,crt_worker,NULL,0,NULL):CreateThread(NULL,0,worker,NULL,0,NULL);
        if(kind==2&&t==(HANDLE)(uintptr_t)-1)t=NULL;
        if(kind==2&&t) {
            // _endthread owns the original handle. Join through a duplicate
            // while the worker is still blocked on worker_release.
            HANDLE joined=NULL;
            expect("duplicate beginthread handle",DuplicateHandle(GetCurrentProcess(),t,GetCurrentProcess(),&joined,0,FALSE,DUPLICATE_SAME_ACCESS));
            t=joined;
        }
        expect("thread created",t!=NULL);
        if(t) {
            DWORD ready=WaitForSingleObject(worker_ready,10000);
            expect("worker ready",ready==WAIT_OBJECT_0);
            if(ready!=WAIT_OBJECT_0) {SetEvent(worker_release);CloseHandle(t);continue;}
            // Local implementation check only: D104's errno is at offset zero
            // in our PTD allocation. This is not a Windows PTD ABI assertion.
            SIZE_T alive=HeapSize(GetProcessHeap(),0,worker_errno);
            int isolated=worker_errno!=parent&&*parent==271&&*worker_errno==314;
            SetEvent(worker_release);
            DWORD waited=WaitForSingleObject(t,10000);
            SIZE_T freed=HeapSize(GetProcessHeap(),0,worker_errno);
            DWORD code=99;GetExitCodeThread(t,&code);
            expect("per-thread errno isolated",isolated);
            expect("local PTD alive before exit",alive!=(SIZE_T)-1);
            expect("local FLS frees PTD after join",waited==WAIT_OBJECT_0&&code==0&&freed==(SIZE_T)-1);
            CloseHandle(t);
        }
        CloseHandle(worker_ready);CloseHandle(worker_release);
    }
    expect("worker uses global handler",global_calls==3&&local_calls==1&&bad_details==0);
    expect("clear local previous",set_local(NULL)==local_handler);
    noinfo();expect("global fallback",global_calls==4&&bad_details==0);
    _set_invalid_parameter_handler(old);
}
static void environment(HMODULE ucrt) {
    int (__cdecl *init)(void)=(void *)GetProcAddress(ucrt,"_initialize_wide_environment");
    wchar_t **(__cdecl *initial)(void)=(void *)GetProcAddress(ucrt,"_get_initial_wide_environment");
    wchar_t ***(__cdecl *table)(void)=(void *)GetProcAddress(ucrt,"__p__wenviron");
    expect("wide environment exports",init&&initial&&table);if(!init||!initial||!table)return;
    // D104: build from an OS variable before the first wide initialization.
    expect("environment fixture",SetEnvironmentVariableW(L"MW_CLOSURE_WIDE",L"wide-value"));
    expect("wide init",init()==0);
    wchar_t **p=*table();int found=0;
    if(p)for(unsigned i=0;p[i];i++)if(!wcscmp(p[i],L"MW_CLOSURE_WIDE=wide-value"))found=1;
    expect("wide table includes OS entry",found);
    expect("wide initial getter",initial()==p);
    expect("wide init idempotent",init()==0&&*table()==p);
    expect("wide lookup case insensitive",_wgetenv(L"mw_closure_wide")&&wcscmp(_wgetenv(L"mw_closure_wide"),L"wide-value")==0);
    SetEnvironmentVariableW(L"MW_CLOSURE_WIDE",NULL);
    // Mutation of initial snapshots and OS synchronization are D181 gaps;
    // deliberately do not assert an invented Windows result for them.
}
static void descriptors(void) {
    _invalid_parameter_handler old=_set_invalid_parameter_handler(global_handler);
    int fd=_open("closure-io.txt",_O_CREAT|_O_TRUNC|_O_RDWR|_O_TEXT,_S_IREAD|_S_IWRITE);
    expect("descriptor fixture",fd>=0);if(fd<0)return;
    expect("text write returns source count",_write(fd,"A\nB\r\nC\032tail",11)==11);
    expect("commit",_commit(fd)==0);
    // Independent Win32 handle verifies physical bytes, not a CRT buffer.
    HANDLE h=CreateFileA("closure-io.txt",GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_WRITE,NULL,OPEN_EXISTING,0,NULL);
    char physical[32]={0};DWORD got=0;
    expect("independent readback",h!=INVALID_HANDLE_VALUE&&ReadFile(h,physical,sizeof physical,&got,NULL));
    expect("text physical CRLF",got==13&&!memcmp(physical,"A\r\nB\r\r\nC\032tail",13));
    if(h!=INVALID_HANDLE_VALUE)CloseHandle(h);
    expect("seek set",_lseeki64(fd,0,SEEK_SET)==0);
    char text[32]={0};int n=_read(fd,text,sizeof text);
    expect("text CRLF and CtrlZ",n==6&&!memcmp(text,"A\nB\r\nC",6));
    expect("text EOF persists",_read(fd,text,sizeof text)==0);
    expect("seek clears EOF",_lseeki64(fd,0,SEEK_SET)==0&&_read(fd,text,1)==1&&text[0]=='A');
    expect("seek current",_lseeki64(fd,1,SEEK_CUR)==2);
    expect("seek end",_lseeki64(fd,-1,SEEK_END)==12);
    expect("regular file is not tty",_isatty(fd)==0);
    const int modes[]={_O_U8TEXT,_O_U16TEXT,_O_WTEXT};
    for(unsigned i=0;i<3;i++) {
        // D105's declared partial result, not a claim about Windows support.
        errno=0;expect("local Unicode mode remains EINVAL",_setmode(fd,modes[i])==-1&&errno==EINVAL);
    }
    expect("switch binary",_setmode(fd,_O_BINARY)==_O_TEXT);
    expect("binary seek",_lseeki64(fd,0,SEEK_SET)==0);
    n=_read(fd,text,sizeof text);expect("binary preserves bytes",n==13&&!memcmp(text,physical,13));
    expect("zero byte read/write",_read(fd,NULL,0)==0&&_write(fd,NULL,0)==0);
    expect("close",_close(fd)==0);
    int before=global_calls;errno=0;
    expect("closed read EBADF",_read(fd,text,1)==-1&&errno==EBADF&&global_calls==before+1);
    before=global_calls;errno=0;
    expect("closed write EBADF",_write(fd,"x",1)==-1&&errno==EBADF&&global_calls==before+1);
    before=global_calls;errno=0;
    expect("closed seek EBADF",_lseeki64(fd,0,SEEK_SET)==-1&&errno==EBADF&&global_calls==before+1);
    before=global_calls;errno=0;
    expect("closed commit EBADF",_commit(fd)==-1&&errno==EBADF&&global_calls==before+1);
    before=global_calls;errno=0;
    expect("closed close EBADF",_close(fd)==-1&&errno==EBADF&&global_calls==before+1);
    before=global_calls;errno=0;
    expect("invalid isatty EBADF",_isatty(-1)==0&&errno==EBADF&&global_calls==before+1);
    for(int i=0;i<3;i++) {
        intptr_t raw=_get_osfhandle(i);
        expect("standard handle tty agrees with Win32 type",(_isatty(i)!=0)==(GetFileType((HANDLE)raw)==FILE_TYPE_CHAR));
    }
    // Character-device availability is host dependent; no fake console result.
    remove("closure-io.txt");_set_invalid_parameter_handler(old);
}
static int fp_format(unsigned long long options,char *b,size_t size,const char *fmt,...) {
    va_list ap;va_start(ap,fmt);
    int r=__stdio_common_vsprintf(options,b,size,fmt,NULL,ap);
    va_end(ap);return r;
}
static void floating_format(void) {
    // D106: invoke the DLL engine directly, not mingw's formatter.
    char b[128];
    const char *want="0|2|1.25|8.0e+00|12.5";
    int r=fp_format(0x22,b,sizeof b,"%.0f|%.0f|%.2f|%.1e|%.3g",0.5,2.5,1.25,8.0,12.5);
    expect("D106 UCRT standard rounding integration",r==(int)strlen(want)&&!strcmp(b,want));
    r=fp_format(0x2,b,sizeof b,"%.0f|%.0f",0.5,2.5);
    expect("D106 UCRT legacy tie integration",r==3&&!strcmp(b,"1|3"));
}
// Opt-in failing contract reproductions (D210): intentionally not conformance
// cases. The default case tests only existing behavior. Run these separately
// with --new-handler-contract or --putenv-os-contract; keep the bugs open.
static int new_calls;
static int __cdecl rejecting_new_handler(size_t n) {(void)n;++new_calls;return 0;}
static int new_handler_contract(HMODULE ucrt) {
    int (__cdecl *mode)(int)=(void *)GetProcAddress(ucrt,"_set_new_mode");
    void *(__cdecl *handler)(void *)=(void *)GetProcAddress(ucrt,"_set_new_handler");
    void *(__cdecl *allocate)(size_t)=(void *)GetProcAddress(ucrt,"malloc");
    expect("new-handler exports",mode&&handler&&allocate);if(!mode||!handler||!allocate)return 1;
    void *old=handler((void *)rejecting_new_handler);int previous=mode(1);
    volatile size_t impossible=(size_t)-1;errno=0;
    void *p=allocate(impossible);int saved=errno;
    mode(previous);handler(old);
    printf("allocation_is_null=%d errno=%d handler_calls=%d\n",p==NULL,saved,new_calls);
    expect("D104 allocation failure ENOMEM",p==NULL&&saved==ENOMEM);
    expect("D104 failed malloc calls new handler",new_calls==1);
    free(p);return failures!=0;
}
int main(int argc,char **argv) {
    HMODULE ucrt=GetModuleHandleW(L"ucrtbase.dll");
    if(argc==2&&!strcmp(argv[1],"--new-handler-contract"))return new_handler_contract(ucrt);
    if(argc==2&&!strcmp(argv[1],"--putenv-os-contract")) {
        char value[32];SetEnvironmentVariableA("MW_CLOSURE_PUTENV",NULL);
        expect("D104 putenv updates CRT",_putenv("MW_CLOSURE_PUTENV=value")==0);
        DWORD n=GetEnvironmentVariableA("MW_CLOSURE_PUTENV",value,sizeof value);
        expect("D104 putenv synchronizes OS",n==5&&!strcmp(value,"value"));
        return failures!=0;
    }
    // Test this before a worker or wide CRT call can initialize the wide table.
    environment(ucrt);threads_and_handlers(ucrt);descriptors();floating_format();
    printf("closure failures=%d\n",failures);return failures!=0;
}
