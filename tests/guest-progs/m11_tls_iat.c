// level: kernel32-only
// link: m11_tls_iat_dll
// cflags: -ffreestanding -fno-builtin
//
// D968: an exe whose TLS callback array is its IAT. AddressOfCallBacks
// points at the IAT slot of its one import from m11_tls_iat_dll.dll, so the
// file holds an import thunk there (an import by name), not a callback,
// and the slot after it is the NULL that ends that DLL's IAT. Windows'
// loader reads the array as it calls the callbacks, after the imports are
// bound and the DLL is initialized: the callback is the DLL's export, at
// process attach and at each thread's attach. PsPcSdkAppMgr.exe, Core.exe
// and Telemetry.exe of the PS PC SDK are laid out this way, with
// preloader.dll's ordinal 1.

#include "k32.h"

// The IAT slot of tls_iat_hook (the import library's `__imp_` symbol).
extern PVOID __imp_tls_iat_hook;

K32_C char _tls_start __attribute__((section(".tls"), used)) = 0;
K32_C char _tls_end __attribute__((section(".tls$ZZZ"), used)) = 0;
K32_C ULONG _tls_index = 0;
K32_C const IMAGE_TLS_DIRECTORY64 _tls_used __attribute__((used)) = {
    (ULONGLONG)&_tls_start, (ULONGLONG)&_tls_end, (ULONGLONG)&_tls_index, (ULONGLONG)&__imp_tls_iat_hook, 0, 0,
};

static DWORD WINAPI thread(LPVOID arg) {
    (void)arg;
    out("exe: thread runs\n");
    return 7;
}

void entry(void) {
    out("exe: entry\n");
    HMODULE dll = GetModuleHandleA("m11_tls_iat_dll.dll");
    FARPROC hook = GetProcAddress(dll, "tls_iat_hook");
    check("exe: the array's first entry is the bound import", hook != 0 && (PVOID)hook == __imp_tls_iat_hook);
    check("exe: the second entry ends the array", (&__imp_tls_iat_hook)[1] == 0);
    HANDLE t = CreateThread(0, 0, thread, 0, 0, 0);
    check("exe: CreateThread", t != 0);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    out("exe: done\n");
    ExitProcess(0);
}
