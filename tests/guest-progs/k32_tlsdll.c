// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M4 exit criterion: a DLL with a DllMain and a TLS callback, imported by
// k32_dllmain.exe. Its TLS block is static TLS (the loader allocates it
// before the exe starts), and its callback runs before its DllMain.

#include "k32.h"

static __thread int counter = 42;

static void reason(const char *who, DWORD r, void *reserved) {
    out(who);
    out(" reason ");
    dec(r);
    out(reserved ? " reserved=set\n" : " reserved=null\n");
}

static void NTAPI callback(PVOID module, DWORD r, PVOID reserved) {
    reason("tlsdll: tls callback", r, reserved);
    check("tlsdll: callback module is ours", module == GetModuleHandleA("k32_tlsdll.dll"));
}

K32_TLS_DIRECTORY(callback);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    reason("tlsdll: DllMain", r, reserved);
    if (r == DLL_PROCESS_ATTACH) {
        check("tlsdll: instance is ours", instance == GetModuleHandleA("k32_tlsdll.dll"));
        out("tlsdll: counter at attach ");
        dec(counter);
        out("\n");
    }
    return TRUE;
}

__declspec(dllexport) int tlsdll_next(void) {
    return counter++;
}
