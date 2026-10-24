// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M6: a DLL that reports its process detach, imported by
// k32_exitthreads.exe. By then the other threads are stopped (D72), so
// the heap and stdout are free to use.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    if (r == DLL_PROCESS_DETACH) {
        void *p = HeapAlloc(GetProcessHeap(), 0, 64);
        check("exitdll: process detach, heap usable", p != 0 && HeapFree(GetProcessHeap(), 0, p));
        check("exitdll: process ending", reserved != 0);
    }
    return TRUE;
}

__declspec(dllexport) int exitdll_ready(void) {
    return 1;
}
