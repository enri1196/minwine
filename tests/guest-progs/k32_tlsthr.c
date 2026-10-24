// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M6 exit criterion: a DLL with static TLS that counts its DllMain calls
// by reason, imported by k32_tlsthreads.exe. Every thread gets its own
// copy of `value`, initialized from the template.

#include "k32.h"

static __thread int value = 42;
static volatile LONG calls[4];

K32_TLS_DIRECTORY(0);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance, (void)reserved;
    if (r < 4)
        InterlockedIncrement(&calls[r]);
    return TRUE;
}

__declspec(dllexport) int tlsthr_get(void) {
    return value;
}

__declspec(dllexport) void tlsthr_set(int v) {
    value = v;
}

/// DllMain calls with `reason` so far.
__declspec(dllexport) LONG tlsthr_calls(DWORD reason) {
    return calls[reason];
}
