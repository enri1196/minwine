// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M6: a DLL without TLS that counts its thread notifications until it
// turns them off with DisableThreadLibraryCalls (k32_tlsthreads.exe).

#include "k32.h"

static volatile LONG attaches, detaches;
static HINSTANCE self;

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)reserved;
    if (r == DLL_PROCESS_ATTACH)
        self = instance;
    if (r == DLL_THREAD_ATTACH)
        InterlockedIncrement(&attaches);
    if (r == DLL_THREAD_DETACH)
        InterlockedIncrement(&detaches);
    return TRUE;
}

__declspec(dllexport) BOOL nothr_disable(void) {
    return DisableThreadLibraryCalls(self);
}

__declspec(dllexport) LONG nothr_attaches(void) {
    return attaches;
}

__declspec(dllexport) LONG nothr_detaches(void) {
    return detaches;
}
