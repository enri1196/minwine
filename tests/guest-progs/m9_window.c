// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// Original SDL-free Windows fixture. Runs unchanged on native Windows.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
static volatile LONG failed;
static DWORD owner;
static unsigned creates, destroys, nonclient_destroys, customs, closes;
static HINSTANCE instance;
static const WCHAR class_name[]=L"MinwineM9Window04";
static void out(const char *s) {DWORD n=0;unsigned len=0;while(s[len])len++;WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),s,len,&n,0);}
static void require(int yes,const char *what) {if(!yes){InterlockedExchange(&failed,1);out(what);out("\n");}}
static LRESULT CALLBACK wndproc(HWND h,UINT m,WPARAM w,LPARAM l) {
    require(GetCurrentThreadId()==owner,"callback owner");
    if(m==WM_NCCREATE) {
        const CREATESTRUCTW *cs=(const CREATESTRUCTW *)l;
        require(cs && cs->hInstance==instance,"CREATESTRUCT instance");
        if((uintptr_t)cs->lpCreateParams==1)return FALSE;
        SetWindowLongPtrW(h,GWLP_USERDATA,(LONG_PTR)cs->lpCreateParams);
        require(GetClassLongPtrW(h,GCLP_WNDPROC)==(ULONG_PTR)wndproc,"class proc");
        return (uintptr_t)cs->lpCreateParams==4?DefWindowProcW(h,m,w,l):TRUE;
    }
    if(m==WM_CREATE) {creates++;return GetWindowLongPtrW(h,GWLP_USERDATA)==2?-1:0;}
    if(m==WM_DESTROY) {destroys++;return 0;}
    if(m==WM_NCDESTROY) {nonclient_destroys++;return 0;}
    if(m==WM_APP+1) {require(w==0x1234567887654321ULL && (uint64_t)l==0xfedcba9876543210ULL,"message arguments");customs++;return (LRESULT)0xfedcba9b89abcdefULL;}
    if(m==WM_CLOSE) {closes++;if(w==1) {DestroyWindow(h);PostQuitMessage(37);}return 0;}
    return DefWindowProcW(h,m,w,l);
}
static DWORD WINAPI other_queue(void *unused) {
    (void)unused; MSG m;
    require(!PeekMessageW(&m,0,WM_APP+10,WM_APP+10,PM_NOREMOVE),"second queue empty");
    require(PostMessageW(0,WM_APP+10,55,66),"second queue post");
    require(PeekMessageW(&m,(HWND)-1,WM_APP+10,WM_APP+10,PM_REMOVE) && m.hwnd==0 && m.wParam==55,"second queue retrieve");
    PostQuitMessage(91);
    require(GetMessageW(&m,0,WM_APP+99,WM_APP+99)==0 && m.wParam==91,"second queue quit");
    return 0;
}
static HWND create(uintptr_t mode,DWORD style) {
    return CreateWindowExW(0,class_name,L"minwine M9 Task 04 — SDL Wayland",style,100,100,640,400,0,0,instance,(void *)mode);
}
void entry(void) {
    owner=GetCurrentThreadId();instance=GetModuleHandleW(0);
    WNDCLASSEXW wc={0};wc.cbSize=sizeof(wc);wc.lpfnWndProc=wndproc;wc.hInstance=instance;wc.lpszClassName=class_name;wc.cbWndExtra=16;
    ATOM atom=RegisterClassExW(&wc);require(atom!=0,"register");
    require(!RegisterClassExW(&wc) && GetLastError()==ERROR_CLASS_ALREADY_EXISTS,"duplicate class");
    require(!create(1,0),"reject NCCREATE");
    require(!create(2,0),"reject CREATE");
    unsigned d=destroys,n=nonclient_destroys;
    HWND h=create(3,WS_OVERLAPPEDWINDOW);require(h!=0,"create window");
    if(!h) {out("m9 window: FAIL (native window unavailable)\n");ExitProcess(1);}
    require(creates==2,"create notifications");
    require(GetWindowLongPtrW(h,GWLP_USERDATA)==3,"window data");
    require(GetClassLongPtrW(h,GCW_ATOM)==atom,"class atom");
    require(GetClassLongW(h,GCL_STYLE)==0,"class style");
    require((GetWindowLongW(h,GWL_STYLE)&WS_OVERLAPPEDWINDOW)==WS_OVERLAPPEDWINDOW,"window style");
    SetWindowLongW(h,4,0x12345678);require(GetWindowLongW(h,4)==0x12345678,"window extra DWORD");
    SetWindowLongPtrW(h,8,(LONG_PTR)0xfedcba9b89abcdefULL);
    require((uint64_t)GetWindowLongPtrW(h,8)==0xfedcba9b89abcdefULL,"window extra pointer");
    require(!UnregisterClassW(class_name,instance) && GetLastError()==ERROR_CLASS_HAS_WINDOWS,"live class unregister");
    SetLastError(0);ShowWindow(h,SW_SHOW);require(GetLastError()==0,"initial presentation");
    const char *line=GetCommandLineA();int capture=0;
    for(const char *p=line;*p;p++)if(p[0]=='-' && p[1]=='-' && p[2]=='c')capture=1;
    Sleep(capture?8000:1500); // Give the compositor time to map and capture a real presented buffer.
    MSG m;
    require(PostMessageW(h,WM_APP+1,0x1234567887654321ULL,(LPARAM)0xfedcba9876543210ULL),"post window");
    require(PeekMessageW(&m,h,WM_APP+1,WM_APP+1,PM_NOREMOVE),"peek no remove");
    require(PeekMessageW(&m,h,WM_APP+1,WM_APP+1,PM_REMOVE),"peek remove");
    require((uint64_t)DispatchMessageW(&m)==0xfedcba9b89abcdefULL,"full width dispatch");
    require(!TranslateMessage(&m),"translate custom");
    require(!PeekMessageW(&m,h,WM_APP+1,WM_APP+1,PM_REMOVE),"removed once");
    require(PostMessageW(0,WM_APP+2,7,8),"post thread");
    require(PeekMessageW(&m,(HWND)-1,WM_APP+2,WM_APP+2,PM_REMOVE) && !m.hwnd && m.wParam==7,"thread only filter");
    require(DispatchMessageW(&m)==0,"thread dispatch");
    HANDLE t=CreateThread(0,0,other_queue,0,0,0);require(t!=0,"second thread");
    if(t){require(WaitForSingleObject(t,5000)==WAIT_OBJECT_0,"second thread wait");CloseHandle(t);}
    PostMessageW(h,WM_CLOSE,0,0);
    require(PeekMessageW(&m,h,WM_CLOSE,WM_CLOSE,PM_REMOVE),"close request");DispatchMessageW(&m);
    require(closes==1 && GetWindowLongPtrW(h,GWLP_USERDATA)==3,"close can be ignored");
    PostMessageW(h,WM_CLOSE,1,0);
    require(PeekMessageW(&m,h,WM_CLOSE,WM_CLOSE,PM_REMOVE),"close accepted");DispatchMessageW(&m);
    require(customs==1 && destroys==d+1 && nonclient_destroys==n+1,"destroy notifications");
    /* Windows queues messages for other windows of this thread (a window the system
       creates on show, for example). They survive DestroyWindow of this window and
       hold back WM_QUIT, which is returned only once no other message is pending.
       Remove them here, stopping at a quit or after 64 messages. */
    for(int k=0;k<64;k++){if(!PeekMessageW(&m,0,0,0,PM_NOREMOVE)||m.message==WM_QUIT)break;PeekMessageW(&m,0,0,0,PM_REMOVE);}
    require(GetMessageW(&m,0,WM_APP+99,WM_APP+99)==0 && m.message==WM_QUIT && m.wParam==37,"quit code and filter bypass");
    require(GetMessageW(&m,h,0,0)==-1,"stale HWND GetMessage");
    require(!PostMessageW(h,WM_APP,0,0),"stale HWND post");
    HWND h2=create(4,0);require(h2!=0,"default NCCREATE and window reuse");
    DefWindowProcW(h2,WM_CLOSE,0,0);
    require(!PostMessageW(h2,WM_APP,0,0),"default close destroys");
    require(!PeekMessageW(&m,0,WM_QUIT,WM_QUIT,PM_REMOVE),"default close does not quit");
    require(UnregisterClassW(class_name,instance),"unregister");
    atom=RegisterClassExW(&wc);require(atom!=0,"class reuse");require(UnregisterClassW(class_name,instance),"unregister reused class");
    out(failed?"m9 window: FAIL\n":"m9 window: pass\n");ExitProcess(failed?1:0);
}
