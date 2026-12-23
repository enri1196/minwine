// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// D1079: the DLL of m11_exit_heap.exe. At process detach it frees small,
// medium and large blocks of the process heap and a block of a heap of its
// own, allocates in between, reads the freed blocks and frees them again. A failed
// check ends the process with 1.

#include "k32.h"

#define BLOCKS 4

static const SIZE_T sizes[BLOCKS] = {40, 5000, 3 << 20, 40};
static HANDLE heaps[BLOCKS];
static ULONGLONG *blocks[BLOCKS];
static void *freed;

/// Do blocks hold what `exit_heap_arm` wrote?
static int intact(const ULONGLONG *p, int i) {
    return p[0] == 0 && p[1] == 0x1122334455667788ull + i && p[sizes[i] / 8 - 1] == 7;
}

static int failures;

static void expect(const char *label, int ok) {
    check(label, ok);
    failures += !ok;
}

static void detach(void) {
    int ok = 1;
    for (int i = 0; i < BLOCKS; i++)
        ok &= HeapFree(heaps[i], 0, blocks[i]);
    expect("dll: HeapFree", ok);
    // New blocks do not take the freed ones' memory.
    ok = 1;
    for (int i = 0; i < BLOCKS; i++) {
        ULONGLONG *p = (ULONGLONG *)HeapAlloc(heaps[i], 0, sizes[i]);
        ok &= p != 0 && p != blocks[i];
        if (p)
            p[0] = p[1] = 1;
    }
    expect("dll: HeapAlloc gives other blocks", ok);
    ok = 1;
    for (int i = 0; i < BLOCKS; i++)
        ok &= intact(blocks[i], i);
    expect("dll: the freed blocks keep their contents", ok);
    ok = 1;
    for (int i = 0; i < BLOCKS; i++)
        ok &= HeapFree(heaps[i], 0, blocks[i]);
    expect("dll: a second HeapFree succeeds", ok);

    ULONGLONG *moved = (ULONGLONG *)HeapReAlloc(heaps[0], 0, blocks[0], 20000);
    expect("dll: HeapReAlloc moves the block", moved != 0 && moved != blocks[0] && moved[1] == blocks[0][1]);
    expect("dll: the old block keeps its contents", intact(blocks[0], 0));

    // What is no busy block still fails.
    expect("dll: HeapFree inside a block fails", !HeapFree(heaps[0], 0, (char *)blocks[0] + 16));
    expect("dll: HeapFree of a block freed before the exit fails", !HeapFree(heaps[0], 0, freed));
    expect("dll: HeapFree of memory of no heap fails", !HeapFree(heaps[0], 0, &heaps));

    HANDLE late = HeapCreate(0, 0, 0);
    ULONGLONG *p = (ULONGLONG *)HeapAlloc(late, 0, 64);
    p[1] = 5;
    expect("dll: a heap made now does the same", HeapFree(late, 0, p) && HeapFree(late, 0, p) && p[1] == 5);
    expect("dll: HeapDestroy", HeapDestroy(heaps[3]));
    expect("dll: the destroyed heap's memory stays", intact(blocks[3], 3));
    expect("dll: HeapFree of its block fails", !HeapFree(heaps[3], 0, blocks[3]));
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    if (r != DLL_PROCESS_DETACH)
        return TRUE;
    out(reserved ? "dll: detach reserved=set\n" : "dll: detach reserved=null\n");
    if (reserved)
        detach();
    // The verdict: the process's exit code (D49).
    if (failures)
        TerminateProcess(GetCurrentProcess(), 1);
    return TRUE;
}

/// Make the blocks the detach frees.
__declspec(dllexport) void exit_heap_arm(void) {
    heaps[0] = heaps[1] = heaps[2] = GetProcessHeap();
    heaps[3] = HeapCreate(0, 0, 0);
    for (int i = 0; i < BLOCKS; i++) {
        blocks[i] = (ULONGLONG *)HeapAlloc(heaps[i], 0, sizes[i]);
        blocks[i][0] = 0;
        blocks[i][1] = 0x1122334455667788ull + i;
        blocks[i][sizes[i] / 8 - 1] = 7;
    }
    freed = HeapAlloc(heaps[0], 0, 200);
    HeapFree(heaps[0], 0, freed);
}
