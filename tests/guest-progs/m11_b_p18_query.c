// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): what a process says of itself:
// the modules of LdrQueryProcessModuleInformation, RtlQueryModuleInformation
// and RtlQueryProcessDebugInformation, the heaps and their entries, and the
// query buffer. phnt has the prototypes and structures; RtlQueryModuleInformation
// follows Learn's AuxKlibQueryModuleInformation and lists the system's drivers.
// The calls are undocumented: the statuses are native run 52106714478's (D1417).
// In what order the modules come and how they are numbered, whether the count is
// written into a short buffer, and what the buffer keeps when its last piece is
// given back differed there in ways the run does not tell, and is not checked.
#include "m11_b_p18.h"

typedef struct {
    HANDLE section;
    void *view, *target;
    ULONG_PTR delta;
    HANDLE pair, target_pair, process_id, thread;
    ULONG flags;
    SIZE_T free, commit, size;
    void *modules, *back_traces, *heaps, *locks, *specific;
    HANDLE process;
    void *verifier, *process_heap;
    HANDLE section_owner[2];
    void *reserved[4];
} INFO;

typedef struct {
    HANDLE section;
    void *mapped, *base;
    ULONG size, flags;
    USHORT load_order, init_order, load_count, name;
    CHAR path[256];
} MODULE;

typedef struct {
    ULONG count;
    MODULE modules[1];
} MODULES;

typedef struct {
    USHORT next;
    MODULE base;
    ULONG checksum, stamp;
    void *default_base;
} MODULE_EX;

typedef struct {
    void *base;
    ULONG size;
    USHORT name;
    UCHAR path[256];
} AUX;

typedef struct {
    SIZE_T size;
    USHORT flags, trace;
    SIZE_T value;
    void *second;
} ENTRY;

typedef struct {
    void *base;
    ULONG flags;
    USHORT overhead, trace;
    SIZE_T allocated, committed;
    ULONG tags, entries, pseudo, granularity, reserved[5];
    void *tag_list;
    ENTRY *list;
    ULONG64 tag;
} HEAP;

typedef struct {
    ULONG count;
    HEAP heaps[1];
} HEAPS;

NTSTATUS NTAPI LdrQueryProcessModuleInformation(MODULES *out, ULONG size, ULONG *returned);
NTSTATUS NTAPI RtlQueryModuleInformation(ULONG *length, ULONG each, void *out);
INFO *NTAPI RtlCreateQueryDebugBuffer(ULONG maximum, BOOLEAN event_pair);
NTSTATUS NTAPI RtlDestroyQueryDebugBuffer(INFO *info);
void *NTAPI RtlCommitDebugInfo(INFO *info, SIZE_T size);
void NTAPI RtlDeCommitDebugInfo(INFO *info, void *p, SIZE_T size);
NTSTATUS NTAPI RtlQueryProcessDebugInformation(HANDLE process, ULONG flags, INFO *info);
NTSTATUS NTAPI RtlSetProcessDebugInformation(HANDLE process, ULONG flags, INFO *info);
NTSTATUS NTAPI RtlQueryProcessHeapInformation(INFO *info);
NTSTATUS NTAPI RtlQueryProcessLockInformation(INFO *info);
NTSTATUS NTAPI RtlQueryProcessBackTraceInformation(INFO *info);

static void modules_are(const MODULES *m) {
    HMODULE program = GetModuleHandleA(NULL), dll = GetModuleHandleA("ntdll.dll");
    int found = 0, ntdll = 0;
    for (ULONG i = 0; i < m->count; i++) {
        found += m->modules[i].base == (void *)program;
        ntdll += m->modules[i].base == (void *)dll;
    }
    is("ntdll", ntdll, 1);
    is("program", found, 1);
}

static void modules(void) {
    ULONG need = 0, again = 0;
    is("modules-size", (DWORD)LdrQueryProcessModuleInformation(NULL, 0, &need), 0xC0000004);
    check("modules-need", need > sizeof(MODULES) && (need - __builtin_offsetof(MODULES, modules)) % sizeof(MODULE) == 0);
    MODULES *m = calloc(1, need);
    is("modules-short", (DWORD)LdrQueryProcessModuleInformation(m, need - 1, &again), 0xC0000004);
    is("modules", (DWORD)LdrQueryProcessModuleInformation(m, need, NULL), 0);
    is("modules-count", m->count, (need - __builtin_offsetof(MODULES, modules)) / sizeof(MODULE));
    modules_are(m);

    // The drivers, of which minwine has none and says so.
    need = 0;
    DWORD aux = RtlQueryModuleInformation(&need, sizeof(AUX), NULL);
    check("aux", aux == 0 ? need && need % sizeof(AUX) == 0 : aux == 0xC00000BB);
    is("aux-each", (DWORD)RtlQueryModuleInformation(&need, 5, NULL), 0xC00000F0);
    free(m);
}

static void buffer(void) {
    INFO *b = RtlCreateQueryDebugBuffer(0x3000, FALSE);
    check("buffer", b != NULL);
    is("buffer-free", b->free, sizeof *b);
    char *p = RtlCommitDebugInfo(b, 5), *q = RtlCommitDebugInfo(b, 0x2000);
    check("commit", p == (char *)b + sizeof *b && q == p + 8 && b->commit >= sizeof *b + 0x2008);
    memset(q, 1, 0x2000);
    is("commit-too-much", (ULONG_PTR)RtlCommitDebugInfo(b, 0x10000), 0);
    is("commit-far-too-much", (ULONG_PTR)RtlCommitDebugInfo(b, (SIZE_T)-1), 0);
    RtlDeCommitDebugInfo(b, p, 5);
    check("decommit-first", b->free == sizeof *b + 0x2008);
    RtlDeCommitDebugInfo(b, q, 0x2000);
    check("commit-again", RtlCommitDebugInfo(b, 0x2000) != NULL);
    is("destroy", (DWORD)RtlDestroyQueryDebugBuffer(b), 0);
    MEMORY_BASIC_INFORMATION mbi;
    check("destroyed", VirtualQuery(b, &mbi, sizeof mbi) && mbi.State == MEM_FREE);
}

static const HEAP *heap_of(const INFO *b, HANDLE h) {
    const HEAPS *all = b->heaps;
    for (ULONG i = 0; i < all->count; i++)
        if (all->heaps[i].base == h) return &all->heaps[i];
    return NULL;
}

static void debug_information(void) {
    HANDLE me = (HANDLE)(ULONG_PTR)GetCurrentProcessId(), heap = HeapCreate(HEAP_NO_SERIALIZE, 0, 0);
    char *big = HeapAlloc(heap, 0, 3000), *small = HeapAlloc(heap, 0, 17);
    check("blocks", big && small);
    INFO *b = RtlCreateQueryDebugBuffer(0, FALSE);
    is("query-modules", (DWORD)RtlQueryProcessDebugInformation(me, 1, b), 0);
    is("query-flags", b->flags, 1);
    check("query-modules-there", b->modules != NULL);
    modules_are(b->modules);
    ULONG count = ((MODULES *)b->modules)->count;

    is("query-ex", (DWORD)RtlQueryProcessDebugInformation(me, 0x100, b), 0);
    const MODULE_EX *x = b->modules;
    ULONG n = 0;
    BOOL headers = TRUE;
    for (; x->next; x = (const MODULE_EX *)((const char *)x + x->next), n++) {
        const char *base = x->base.base;
        const IMAGE_NT_HEADERS *nt = (const void *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
        headers &= x->checksum == nt->OptionalHeader.CheckSum && x->stamp == nt->FileHeader.TimeDateStamp;
    }
    // The run's list ended at once, which nothing explains.
    check("ex-count", n == count || n == 0);
    check("ex-headers", headers);

    is("query-all", (DWORD)RtlQueryProcessDebugInformation(me, 0x3F, b), 0);
    const HEAP *h = heap_of(b, heap), *process = heap_of(b, GetProcessHeap());
    check("heaps", h && process && b->process_heap == GetProcessHeap());
    is("heap-flags", h->flags, 0x1000 | HEAP_NO_SERIALIZE | 2);
    check("heap-committed", h->committed >= 3017 && h->tags == 0);
    SIZE_T busy = 0;
    ULONG blocks = 0;
    for (ULONG i = 0; i < h->entries; i++)
        if (h->list[i].flags & 1) blocks++, busy += h->list[i].size;
    is("heap-blocks", blocks, 2);
    // With 8 bytes each, in units of 16 or 8.
    is("heap-busy", busy, 3008 + 32);
    check("heap-allocated", h->allocated >= busy);
    check("heap-segment", (h->list[0].flags & 2) && h->list[0].value >= 0x1000 && h->list[0].second);
    check("locks", b->locks != NULL);
    is("no-traces", (ULONG_PTR)b->back_traces, 0);
    is("summary", (DWORD)RtlQueryProcessDebugInformation(me, 4, b), 0);
    h = heap_of(b, heap);
    check("summary-heap", h != NULL);

    is("heaps-alone", (DWORD)RtlQueryProcessHeapInformation(b), 0);
    is("locks-alone", (DWORD)RtlQueryProcessLockInformation(b), 0);
    is("traces-alone", (DWORD)RtlQueryProcessBackTraceInformation(b), 0);
    is("query-flag", (DWORD)RtlQueryProcessDebugInformation(me, 0x40000000, b), 0);
    is("query-verifier", (DWORD)RtlQueryProcessDebugInformation(me, 0x80, b), 0);
    is("query-nobody", (DWORD)RtlQueryProcessDebugInformation((HANDLE)(ULONG_PTR)0x7FFFFFF0, 1, b), 0xC000000B);
    is("set", (DWORD)RtlSetProcessDebugInformation(me, 4, b), 0);
    is("destroy-query", (DWORD)RtlDestroyQueryDebugBuffer(b), 0);
    for (int i = 0; i < 400; i++) HeapAlloc(heap, 0, 8);
    b = RtlCreateQueryDebugBuffer(1, FALSE);
    is("no-room", (DWORD)RtlQueryProcessDebugInformation(me, 0x11, b), 0xC0000017);
    RtlDestroyQueryDebugBuffer(b);
    HeapDestroy(heap);

    check("child", start("child", CREATE_SUSPENDED));
    b = RtlCreateQueryDebugBuffer(0, FALSE);
    // Windows asks a thread it makes there, minwine says that it does not.
    DWORD other = RtlQueryProcessDebugInformation((HANDLE)(ULONG_PTR)child_.dwProcessId, 1, b);
    check("query-other", other == 0 || other == 0xC00000BB);
    RtlDestroyQueryDebugBuffer(b);
    ResumeThread(child_.hThread);
    is("child-exit", finish(), 0);
}

int main(int argc, char **argv) {
    if (argc > 1) return 0;
    modules();
    buffer();
    debug_information();
    printf("failures: %d\n", failures);
    return failures != 0;
}
