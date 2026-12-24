// level: crt
// output: dll
// link: user32
//
// The module of the global hooks in hooks.c, m10_gl_exports.c and
// m10_exports_probe.c (D1094): Windows refuses a global hook whose module is the
// program's exe. The procedure hands each call to the one the program names; in
// another process, which has named none, it only passes the call on.
#include <windows.h>

static HOOKPROC to;

__declspec(dllexport) void hook_forward(HOOKPROC proc) { to = proc; }

__declspec(dllexport) LRESULT CALLBACK hook_proc(int code, WPARAM wp, LPARAM lp) {
    return to ? to(code, wp, lp) : CallNextHookEx(0, code, wp, lp);
}

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID r) {
    (void)h;
    (void)reason;
    (void)r;
    return TRUE;
}
