// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M9 Task 41 slice 1 (D666 item 7): the DLL m9_delayload_probe.exe is
// linked against (its import library gives the probe a delay-load
// descriptor naming it) but which is absent at run time: the build writes
// it to target/guest-progs/, and the workflow's `dlls` input names only
// m9_delay_present, so it is never placed next to the exe on Windows (and
// is not staged under minwine). Its code never runs.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    (void)r;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) int da_fn(void) {
    return 1;
}
