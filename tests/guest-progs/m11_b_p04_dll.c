// level: kernel32-only
// output: dll
// link: ntdll
// cflags: -ffreestanding -fno-builtin
//
// M11, D1277: the DLL m11_b_p04_loader_checks loads, unloads and delay-loads,
// and m11_b_p04_pool_checks to have its DllMain called when the process ends.
// Its DllMain says whether it ran, whether RtlIsThreadWithinLoaderCallout
// knows it does, and calls LdrFastFailInLoaderCallout when asked to.

#include "k32.h"

__declspec(dllimport) BOOLEAN NTAPI RtlIsThreadWithinLoaderCallout(void);
__declspec(dllimport) void NTAPI LdrFastFailInLoaderCallout(void);

__declspec(dllexport) int p04_attached, p04_within;
// Called when the process ends.
__declspec(dllexport) void (*p04_at_exit)(void);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    if (reason == DLL_PROCESS_ATTACH) {
        p04_attached = 1;
        p04_within = RtlIsThreadWithinLoaderCallout();
        if (GetEnvironmentVariableA("P04_FAIL", NULL, 0))
            LdrFastFailInLoaderCallout();
    } else if (reason == DLL_PROCESS_DETACH) {
        p04_attached = 2;
        if (reserved && p04_at_exit)
            p04_at_exit();
    }
    return TRUE;
}

__declspec(dllexport) int p04_delayed(void) {
    return p04_attached;
}
