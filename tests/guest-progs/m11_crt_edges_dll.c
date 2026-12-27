// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// D1461: the DLL of m11_crt_edges.exe that has a thread's function in it.

typedef unsigned long DWORD;
typedef void *HANDLE;

__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);

/// Says that it runs, and waits for the word to end.
__declspec(dllexport) void __cdecl waits(void *arg) {
    HANDLE *events = arg;
    SetEvent(events[0]);
    WaitForSingleObject(events[1], 10000);
}

__declspec(dllexport) unsigned __stdcall waits_ex(void *arg) {
    waits(arg);
    return 5;
}

int __stdcall DllMain(void *instance, DWORD reason, void *reserved) {
    (void)instance, (void)reason, (void)reserved;
    return 1;
}
