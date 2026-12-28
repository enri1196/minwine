// arch: x86
// level: crt
// cflags: -Wl,--large-address-aware
//
// M11, D1426, self-checking (D49, oracle = no): the heaps of a 32-bit program that
// may use memory above 2 GB, when what is below is taken. A heap's handle is its
// address, so its highest bit is set there.
#include <windows.h>
#include <stdio.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

static BOOL high(const void *p) { return (ULONG_PTR)p >= 0x80000000; }

/// Reserve what is free below 2 GB, in steps that leave no room for a heap: first
/// region by region, then whatever the system itself still finds there, for a
/// region may be too large to be reserved at once.
static void take_low(void) {
    MEMORY_BASIC_INFORMATION m;
    int refused = 0;
    DWORD why = 0;
    for (BYTE *at = NULL; !high(at) && VirtualQuery(at, &m, sizeof m); at = (BYTE *)m.BaseAddress + m.RegionSize) {
        BYTE *from = (BYTE *)(((ULONG_PTR)m.BaseAddress + 0xFFFF) & ~(ULONG_PTR)0xFFFF);
        BYTE *end = (BYTE *)m.BaseAddress + m.RegionSize;
        // At 0 there is no asking for a place.
        if (!from) from += 0x10000;
        if (m.State != MEM_FREE || from >= end) continue;
        if (high(end)) end = (BYTE *)0x80000000;
        for (SIZE_T step = 0x10000000; step >= 0x10000; step /= 16)
            for (; (SIZE_T)(end - from) >= step && VirtualAlloc(from, step, MEM_RESERVE, PAGE_NOACCESS); from += step) {}
        // One that the system keeps for itself does not end it.
        for (; (SIZE_T)(end - from) >= 0x10000; from += 0x10000)
            if (!VirtualAlloc(from, 0x10000, MEM_RESERVE, PAGE_NOACCESS)) refused++, why = GetLastError();
    }
    printf("refused below 2 GB: %d, the last with error %lu\n", refused, why);
    SIZE_T largest = 0;
    for (BYTE *at = NULL; !high(at) && VirtualQuery(at, &m, sizeof m); at = (BYTE *)m.BaseAddress + m.RegionSize)
        if (m.State == MEM_FREE) {
            SIZE_T n = high((BYTE *)m.BaseAddress + m.RegionSize) ? 0x80000000 - (SIZE_T)m.BaseAddress : m.RegionSize;
            largest = n > largest ? n : largest;
        }
    printf("a region of 256 KB is left below 2 GB: %s\n", largest >= 0x40000 ? "yes" : "no");
}

int main(void) {
    take_low();
    HANDLE h = HeapCreate(0, 0, 0), fixed = HeapCreate(0, 0x10000, 0x40000);
    check(h && high(h), "heap.high");
    check(fixed && high(fixed), "heap.high-fixed");
    if (!h) h = GetProcessHeap();
    BYTE *p = HeapAlloc(h, HEAP_ZERO_MEMORY, 1000);
    check(p && HeapSize(h, 0, p) == 1000, "heap.alloc");
    p = HeapReAlloc(h, 0, p, 100000);
    check(p && HeapSize(h, 0, p) == 100000, "heap.realloc");
    check(HeapValidate(h, 0, NULL) && HeapValidate(h, 0, p), "heap.validate");
    ULONG kind = 2, got = 77;
    check(HeapSetInformation(h, HeapCompatibilityInformation, &kind, 4) &&
              HeapQueryInformation(h, HeapCompatibilityInformation, &got, 4, NULL) && got == 2,
          "heap.information");
    PROCESS_HEAP_ENTRY e = {0};
    int busy = 0;
    HeapLock(h);
    while (HeapWalk(h, &e)) busy += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) && e.lpData == p;
    HeapUnlock(h);
    check(busy == 1, "heap.walk");
    HANDLE all[64];
    DWORD n = GetProcessHeaps(64, all);
    int there = 0;
    for (DWORD i = 0; i < n && i < 64; i++) there += all[i] == h || all[i] == fixed;
    check(there == 2, "heap.listed");
    check(HeapFree(h, 0, p), "heap.free");
    check(fixed && HeapDestroy(fixed) && HeapDestroy(h), "heap.destroy");
    check(GetProcessHeaps(64, all) == n - 2, "heap.not-listed");
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
