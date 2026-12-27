// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): what a process says of itself:
// the modules of LdrQueryProcessModuleInformation, RtlQueryModuleInformation
// and RtlQueryProcessDebugInformation, the heaps and their entries, and the
// query buffer. phnt has the prototypes and structures; RtlQueryModuleInformation
// follows Learn's AuxKlibQueryModuleInformation. The calls are undocumented:
// the statuses are inferred, not observed on Windows.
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

static BOOL module_is(const MODULE *m, const char *name) {
    HMODULE h = GetModuleHandleA(name);
    char path[MAX_PATH];
    GetModuleFileNameA(h, path, MAX_PATH);
    const char *file = strrchr(path, '\\') + 1;
    return m->base == (void *)h && !_stricmp(m->path, path) && !_stricmp(m->path + m->name, file) &&
           m->size == ((IMAGE_NT_HEADERS *)((char *)h + ((IMAGE_DOS_HEADER *)h)->e_lfanew))->OptionalHeader.SizeOfImage;
}

static void modules_are(const MODULES *m) {
    int ntdll = 0;
    ULONG i;
    for (i = 0; i < m->count; i++) {
        if (m->modules[i].load_order != i) break;
        if (module_is(&m->modules[i], "ntdll.dll")) ntdll++;
    }
    is("load-order", i, m->count);
    is("ntdll", ntdll, 1);
    check("program-first", module_is(&m->modules[0], NULL) && m->modules[0].init_order == 0);
}

static void modules(void) {
    ULONG need = 0, again = 0;
    is("modules-size", (DWORD)LdrQueryProcessModuleInformation(NULL, 0, &need), 0xC0000004);
    check("modules-need", need > sizeof(MODULES) && (need - __builtin_offsetof(MODULES, modules)) % sizeof(MODULE) == 0);
    MODULES *m = calloc(1, need);
    is("modules-short", (DWORD)LdrQueryProcessModuleInformation(m, need - 1, &again), 0xC0000004);
    check("modules-none", again == need && m->count == 0);
    is("modules", (DWORD)LdrQueryProcessModuleInformation(m, need, NULL), 0);
    is("modules-count", m->count, (need - __builtin_offsetof(MODULES, modules)) / sizeof(MODULE));
    modules_are(m);

    need = 0;
    is("aux-size", (DWORD)RtlQueryModuleInformation(&need, sizeof(AUX), NULL), 0);
    is("aux-need", need, m->count * sizeof(AUX));
    AUX *aux = calloc(1, need);
    again = need - 1;
    is("aux-short", (DWORD)RtlQueryModuleInformation(&again, sizeof(AUX), aux), 0xC0000023);
    is("aux-short-need", again, need);
    is("aux", (DWORD)RtlQueryModuleInformation(&need, sizeof(AUX), aux), 0);
    check("aux-same", aux[0].base == m->modules[0].base && aux[1].size == m->modules[1].size &&
                          aux[1].name == m->modules[1].name && !strcmp((char *)aux[1].path, m->modules[1].path));
    void **bases = (void **)aux;
    is("aux-bases", (DWORD)RtlQueryModuleInformation(&need, sizeof(void *), bases), 0);
    check("aux-bases-same", need == m->count * sizeof(void *) && bases[1] == m->modules[1].base);
    is("aux-each", (DWORD)RtlQueryModuleInformation(&need, 5, bases), 0xC00000F0);
    free(aux);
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
    check("decommit-last", b->free == sizeof *b + 8 && b->commit == 0x1000);
    check("zero-again", RtlCommitDebugInfo(b, 0x2000) == q && q[0] == 0 && q[0x1FFF] == 0);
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
    check("query-only-modules", b->process_id == me && b->modules && !b->heaps && !b->locks && !b->back_traces);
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
    is("ex-count", n, count);
    check("ex-headers", headers);

    is("query-all", (DWORD)RtlQueryProcessDebugInformation(me, 0x3F, b), 0);
    const HEAP *h = heap_of(b, heap), *process = heap_of(b, GetProcessHeap());
    check("heaps", h && process && b->process_heap == GetProcessHeap());
    is("heap-flags", h->flags, HEAP_NO_SERIALIZE | 2);
    is("heap-allocated", h->allocated, 3017);
    check("heap-committed", h->committed >= 3017 && h->tags == 0);
    SIZE_T busy = 0;
    ULONG blocks = 0;
    for (ULONG i = 0; i < h->entries; i++)
        if (h->list[i].flags & 1) blocks++, busy += h->list[i].size;
    is("heap-blocks", blocks, 2);
    is("heap-busy", busy, 3017);
    check("heap-segment", (h->list[0].flags & 2) && h->list[0].value >= 0x1000 && h->list[0].second);
    is("locks", *(ULONG *)b->locks, 0);
    is("no-traces", (ULONG_PTR)b->back_traces, 0);
    is("summary", (DWORD)RtlQueryProcessDebugInformation(me, 4, b), 0);
    h = heap_of(b, heap);
    check("summary-no-list", h && h->entries && !h->list);

    is("heaps-alone", (DWORD)RtlQueryProcessHeapInformation(b), 0);
    is("locks-alone", (DWORD)RtlQueryProcessLockInformation(b), 0);
    is("traces-alone", (DWORD)RtlQueryProcessBackTraceInformation(b), 0);
    is("query-flag", (DWORD)RtlQueryProcessDebugInformation(me, 0x40000000, b), 0xC000000D);
    is("query-verifier", (DWORD)RtlQueryProcessDebugInformation(me, 0x80, b), 0xC00000BB);
    is("query-nobody", (DWORD)RtlQueryProcessDebugInformation((HANDLE)(ULONG_PTR)0x7FFFFFF0, 1, b), 0xC000000D);
    is("set", (DWORD)RtlSetProcessDebugInformation(me, 4, b), 0xC00000BB);
    is("destroy-query", (DWORD)RtlDestroyQueryDebugBuffer(b), 0);
    for (int i = 0; i < 400; i++) HeapAlloc(heap, 0, 8);
    b = RtlCreateQueryDebugBuffer(1, FALSE);
    is("no-room", (DWORD)RtlQueryProcessDebugInformation(me, 0x11, b), 0xC0000017);
    RtlDestroyQueryDebugBuffer(b);
    HeapDestroy(heap);

    check("child", start("child", CREATE_SUSPENDED));
    b = RtlCreateQueryDebugBuffer(0, FALSE);
    is("query-other", (DWORD)RtlQueryProcessDebugInformation((HANDLE)(ULONG_PTR)child_.dwProcessId, 1, b), 0xC00000BB);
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
