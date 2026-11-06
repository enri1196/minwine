// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
// D104/D210: independent observer of UCRT cleanup, following D121's watcher
// pattern. Loaded before the dynamically loaded ucrtbase, detached after it.
#include "k32.h"
static int ready,bytes,want_sequence,sequence,failed;
__declspec(dllexport) void closure_watch_expect(int n,int seq) {ready=1;bytes=n;want_sequence=seq;}
__declspec(dllexport) void closure_watch_note(int n) {sequence=10*sequence+n;}
__declspec(dllexport) void closure_watch_fail(void) {failed=1;}
BOOL WINAPI DllMain(HINSTANCE instance,DWORD reason,LPVOID reserved) {
    (void)instance;
    if(reason!=DLL_PROCESS_DETACH||!reserved)return TRUE;
    HANDLE h=CreateFileA("closure-exit.txt",GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE,NULL,OPEN_EXISTING,0,NULL);
    char buf[16]={0};DWORD n=0;
    if(h==INVALID_HANDLE_VALUE||!ReadFile(h,buf,sizeof buf,&n,NULL))failed=1;
    if(h!=INVALID_HANDLE_VALUE)CloseHandle(h);
    if(!ready||n!=(DWORD)bytes||sequence!=want_sequence)failed=1;
    if(bytes==8) {
        const char *s="buffered";
        for(unsigned i=0;i<8;i++)if(buf[i]!=s[i])failed=1;
    }
    show("exit callback sequence",sequence);show("exit physical bytes",n);
    out(failed?"FAIL cleanup observer\n":"cleanup observer passed\n");
    // An abort with its reportfault bit cleared uses status 3. This observer
    // checks effects only; crt_wassert's existing oracle checks status 3.
    TerminateProcess(GetCurrentProcess(),failed?1:0);
    return TRUE;
}
