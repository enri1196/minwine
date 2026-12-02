// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M9 Task 41 slice 1 (D666 item 7): the DLL m9_delayload_probe.exe
// delay-loads and finds at run time (the workflow's `dlls` input ships it
// next to the exe). Two exports by name, dp_add and dp_value, and one by
// ordinal only, dp_ordinal at ordinal 7 (NONAME, so the probe's delay
// import of it is by ordinal). DllMain prints
// "observe delay-dllmain <reason>" for process attach and detach, so the
// probe's output shows when a resolve loads it and a FreeLibrary unloads it.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (r == DLL_PROCESS_ATTACH || r == DLL_PROCESS_DETACH) {
        out("observe delay-dllmain ");
        dec(r);
        out("\n");
    }
    return TRUE;
}

__declspec(dllexport) int dp_add(int a, int b) {
    return a + b + 1000;
}

__declspec(dllexport) int dp_value(void) {
    return 4242;
}

// Exported by ordinal only (lld's -export directive with NONAME).
int dp_ordinal(void) {
    return 77;
}
__asm__(".section .drectve\n.ascii \" -export:dp_ordinal,@7,NONAME\"\n.text\n");
