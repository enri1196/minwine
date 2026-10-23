// level: kernel32-only
// link: k32_tlsdll
// cflags: -ffreestanding -fno-builtin
//
// M4 exit criterion: a DLL with DllMain and a TLS callback loads correctly.
// k32_tlsdll.dll is a static import (its TLS callback and DllMain run
// before this exe's own TLS callback and entry point); k32_dyndll.dll is
// loaded and freed at run time, with reference counting. At exit the DLLs
// that are still loaded see DLL_PROCESS_DETACH. Windows then calls this
// exe's TLS callback with DLL_PROCESS_DETACH too, but Wine does not, so
// the callback prints only at attach.

#include "k32.h"

__declspec(dllimport) int tlsdll_next(void);

static __thread int exe_counter = 100;

static void NTAPI callback(PVOID module, DWORD r, PVOID reserved) {
    if (r != DLL_PROCESS_ATTACH)
        return;
    out("exe: tls callback reason ");
    dec(r);
    out(reserved ? " reserved=set\n" : " reserved=null\n");
    check("exe: callback module is ours", module == GetModuleHandleA(0));
}

K32_TLS_DIRECTORY(callback);

void entry(void) {
    out("exe: entry\n");
    out("exe: tlsdll_next ");
    dec(tlsdll_next());
    out(" ");
    dec(tlsdll_next());
    out("\n");
    out("exe: own counter ");
    dec(exe_counter++);
    out(" ");
    dec(exe_counter);
    out("\n");

    HMODULE a = LoadLibraryA("k32_dyndll.dll");
    check("exe: LoadLibrary", a != 0);
    HMODULE b = LoadLibraryA("K32_DYNDLL");
    check("exe: second LoadLibrary is the same module", a == b);
    int (*add)(int, int) = (int (*)(int, int))GetProcAddress(a, "dyn_add");
    int *value = (int *)GetProcAddress(a, "dyn_value");
    if (add && value) {
        out("exe: dyn_add(1, 2) ");
        dec(add(1, 2));
        out(" dyn_value ");
        dec(*value);
        out("\n");
    }
    SetLastError(0);
    result("exe: GetProcAddress missing", GetProcAddress(a, "nope") != 0);
    result("exe: first FreeLibrary", FreeLibrary(a));
    check("exe: still loaded", GetModuleHandleA("k32_dyndll.dll") == a);
    out("exe: second FreeLibrary\n");
    result("exe: second FreeLibrary", FreeLibrary(a));
    SetLastError(0);
    result("exe: loaded after free", GetModuleHandleA("k32_dyndll.dll") != 0);

    HMODULE c = LoadLibraryA("k32_dyndll.dll");
    check("exe: loaded again", c != 0);
    out("exe: exit\n");
    ExitProcess(0);
}
