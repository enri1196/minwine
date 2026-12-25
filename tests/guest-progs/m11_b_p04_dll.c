// level: kernel32-only
// output: dll
// link: ntdll
// cflags: -ffreestanding -fno-builtin
//
// M11, D1167: the DLL m11_b_p04_loader_checks loads, unloads and delay-loads.
// Its DllMain says whether it ran, whether RtlIsThreadWithinLoaderCallout
// knows it does, and calls LdrFastFailInLoaderCallout when asked to.

#include "k32.h"

__declspec(dllimport) BOOLEAN NTAPI RtlIsThreadWithinLoaderCallout(void);
__declspec(dllimport) void NTAPI LdrFastFailInLoaderCallout(void);

__declspec(dllexport) int p04_attached, p04_within;

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        p04_attached = 1;
        p04_within = RtlIsThreadWithinLoaderCallout();
        if (GetEnvironmentVariableA("P04_FAIL", NULL, 0))
            LdrFastFailInLoaderCallout();
    } else if (reason == DLL_PROCESS_DETACH) {
        p04_attached = 2;
    }
    return TRUE;
}

__declspec(dllexport) int p04_delayed(void) {
    return p04_attached;
}
