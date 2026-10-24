// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M6: a DLL with static TLS loaded at run time, while other threads run:
// each of them gets a TLS block too (D73), but no DLL_THREAD_ATTACH.

#include "k32.h"

static __thread int value = 7;
static volatile LONG attaches;

K32_TLS_DIRECTORY(0);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance, (void)reserved;
    if (r == DLL_THREAD_ATTACH)
        InterlockedIncrement(&attaches);
    return TRUE;
}

__declspec(dllexport) int tlsdyn_get(void) {
    return value++;
}

__declspec(dllexport) LONG tlsdyn_attaches(void) {
    return attaches;
}
