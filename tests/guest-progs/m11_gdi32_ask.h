// What the programs about gdi32.dll (D1468) share: a call whose exception is kept, checks
// with a name, what the program holds, and a look into the records of a metafile.
#ifndef M11_GDI32_ASK_H
#define M11_GDI32_ASK_H
#include <stdio.h>
#include <windows.h>
#ifdef __i386__
#include "seh32.h"
#endif

#define BAD ((void *)0x10)

static volatile DWORD fault;
#ifdef __i386__
#define GUARDED(call)                                                                                                  \
    do {                                                                                                               \
        struct frame32 f_;                                                                                             \
        fault = 0;                                                                                                     \
        if (GUARD32(f_)) {                                                                                             \
            call;                                                                                                      \
        } else {                                                                                                       \
            fault = f_.code;                                                                                           \
        }                                                                                                              \
        unguard32(&f_);                                                                                                \
    } while (0)
#else
#define GUARDED(call)                                                                                                  \
    do {                                                                                                               \
        fault = 0;                                                                                                     \
        __try {                                                                                                        \
            call;                                                                                                      \
        } __except (fault = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                           \
        }                                                                                                              \
    } while (0)
#endif

/// Windows wants each exception frame of 32-bit code below the one before it on the stack,
/// which only a call makes sure of.
static __attribute__((noinline, unused)) void run(void (*volatile f)(void)) { f(); }

/// The bytes that the program's blocks take.
static __attribute__((unused)) SIZE_T used(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e))
        if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n += e.cbData;
    HeapUnlock(GetProcessHeap());
    return n;
}

static __attribute__((unused)) DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}
static __attribute__((unused)) DWORD objects(void) { return GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS); }

/// The bytes that the program has committed.
static __attribute__((unused)) SIZE_T committed(void) {
    MEMORY_BASIC_INFORMATION m;
    SIZE_T n = 0;
    for (char *at = NULL; VirtualQuery(at, &m, sizeof m) == sizeof m && (char *)m.BaseAddress + m.RegionSize > at;
         at = (char *)m.BaseAddress + m.RegionSize)
        if (m.State == MEM_COMMIT && m.Type == MEM_PRIVATE) n += m.RegionSize;
    return n;
}

/// Two pages, of which the second cannot be read: the end of the first.
static __attribute__((unused)) char *page_end(void) {
    DWORD old;
    char *p = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return p + 4096;
}

// ---------------------------------------------------------------- metafiles

/// The records of `h`, which free() takes back.
static __attribute__((unused)) BYTE *emf_bits(HENHMETAFILE h, UINT *n) {
    *n = GetEnhMetaFileBits(h, 0, NULL);
    BYTE *b = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, *n + 8);
    if (*n) GetEnhMetaFileBits(h, *n, b);
    return b;
}

/// Whether the records of `b` follow each other to the end, and how many are of `type`.
static __attribute__((unused)) int emf_count(const BYTE *b, UINT n, DWORD type, int *found) {
    UINT at = 0;
    *found = 0;
    while (at + 8 <= n) {
        const ENHMETARECORD *r = (const ENHMETARECORD *)(b + at);
        if (r->nSize < 8 || r->nSize & 3 || r->nSize > n - at) return 0;
        *found += r->iType == type;
        at += r->nSize;
        if (r->iType == EMR_EOF) return at == n;
    }
    return 0;
}

/// Close `dc`: how many records of `type` it has, -1 when there is no metafile, -2 when its
/// records are none.
static __attribute__((unused)) int closed_with(HDC dc, DWORD type) {
    HENHMETAFILE h = CloseEnhMetaFile(dc);
    UINT n;
    int found;
    if (!h) return -1;
    BYTE *b = emf_bits(h, &n);
    int whole = emf_count(b, n, type, &found);
    HeapFree(GetProcessHeap(), 0, b);
    DeleteEnhMetaFile(h);
    return whole ? found : -2;
}
#endif
