// level: kernel32-only
// link: k32_dyndll mingwex
// cflags: -ffreestanding -fno-builtin -Wl,-delayload=k32_dyndll.dll
//
// M4 exit criterion: a delay-loaded DLL resolves on first call. The
// delay-load helper (__delayLoadHelper2, linked from the toolchain's
// libmingwex) is the program's own code and calls LoadLibrary and
// GetProcAddress; the loader only maps the exe.

#include "k32.h"

__declspec(dllimport) int dyn_add(int a, int b);

void entry(void) {
    SetLastError(0);
    result("delay: loaded before the call", GetModuleHandleA("k32_dyndll.dll") != 0);
    out("delay: calling\n");
    int v = dyn_add(2, 3);
    out("delay: dyn_add(2, 3) ");
    dec(v);
    out("\n");
    check("delay: loaded after the call", GetModuleHandleA("k32_dyndll.dll") != 0);
    out("delay: again ");
    dec(dyn_add(10, 20));
    out("\n");
    ExitProcess(0);
}
