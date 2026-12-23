// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// D1079: the heap releases nothing once process exit has begun. Before the
// exit a block freed twice fails the second time, and its memory is used
// again. m11_exit_heap_dll.dll then does at process detach what a C++ DLL's
// static destructors may do by mistake: it reads and frees blocks a second
// time. DXVK-NVAPI v0.9.3 does so after a D3D11 device was used. The
// exit code is 0 when every check holds.

#include "k32.h"

void entry(void) {
    HANDLE heap = GetProcessHeap();
    void *a = HeapAlloc(heap, 0, 72);
    int ok = HeapFree(heap, 0, a);
    check("exe: HeapFree", ok);
    int second = HeapFree(heap, 0, a);
    check("exe: a second HeapFree fails", !second);
    int again = HeapAlloc(heap, 0, 72) == a;
    check("exe: the block is used again", again);

    HMODULE dll = LoadLibraryA("m11_exit_heap_dll.dll");
    void (*arm)(void) = (void (*)(void))GetProcAddress(dll, "exit_heap_arm");
    check("exe: LoadLibrary dll", arm != 0);
    if (!ok || second || !again || !arm)
        TerminateProcess(GetCurrentProcess(), 1);
    arm();
    out("exe: exit\n");
    ExitProcess(0);
}
