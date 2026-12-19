// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// M11, D993: CloseWindow minimizes a window and keeps it (Learn's contract);
// a handle that is no window fails with ERROR_INVALID_WINDOW_HANDLE
// (inferred: no native run observes it). God of War Ragnarok's PS PC SDK
// packer resolves CloseWindow. Self-checking; runs unchanged on Windows.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
static volatile LONG failed;
static void out(const char *s) {DWORD n=0;unsigned len=0;while(s[len])len++;WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),s,len,&n,0);}
static void require(int yes,const char *what) {out(what);out(yes?": yes\n":": NO\n");if(!yes)InterlockedExchange(&failed,1);}
static unsigned closes, destroys;
static LRESULT CALLBACK wndproc(HWND h,UINT m,WPARAM w,LPARAM l) {
    if(m==WM_CLOSE)closes++;
    if(m==WM_DESTROY)destroys++;
    return DefWindowProcW(h,m,w,l);
}
void entry(void) {
    HINSTANCE instance=GetModuleHandleW(0);
    WNDCLASSEXW wc={0};wc.cbSize=sizeof(wc);wc.lpfnWndProc=wndproc;wc.hInstance=instance;wc.lpszClassName=L"MinwineM11CloseWindow";
    require(RegisterClassExW(&wc)!=0,"register");
    HWND h=CreateWindowExW(0,wc.lpszClassName,L"minwine M11 CloseWindow",WS_OVERLAPPEDWINDOW|WS_VISIBLE,100,100,320,200,0,0,instance,0);
    require(h!=0,"create");
    if(!h){out("m11 closewindow: FAIL (no window)\n");ExitProcess(1);}
    require(!IsIconic(h),"not minimized before");
    require(CloseWindow(h)!=0,"close-window true");
    require(IsIconic(h)!=0,"minimized after");
    require(IsWindow(h)!=0,"window kept");
    require(closes==0 && destroys==0,"no WM_CLOSE or WM_DESTROY");
    require(CloseWindow(h)!=0,"again true");
    require(IsIconic(h)!=0,"still minimized");
    SetLastError(0);
    require(!CloseWindow(0),"null false");
    require(GetLastError()==ERROR_INVALID_WINDOW_HANDLE,"null invalid window handle");
    require(DestroyWindow(h)!=0,"destroy");
    SetLastError(0);
    require(!CloseWindow(h),"destroyed false");
    require(GetLastError()==ERROR_INVALID_WINDOW_HANDLE,"destroyed invalid window handle");
    out(failed?"m11 closewindow: FAIL\n":"m11 closewindow: pass\n");ExitProcess(failed?1:0);
}
