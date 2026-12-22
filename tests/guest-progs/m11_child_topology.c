// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1072): a process and the child it starts see the same processors.
// The program starts itself; the parent puts its processor records in a
// mapping, the child compares them with its own and reports the differences
// as the bits of its exit code:
//
//   check child-count      GetSystemInfo's processor count
//   check child-cores      RelationProcessorCore's records, and how many have
//                          LTP_PC_SMT
//   check child-caches     RelationCache's records
//   check child-all        GetLogicalProcessorInformationEx(RelationAll),
//                          every byte
//   check child-cpu-sets   GetSystemCpuSetInformation, every byte
//
// Only relations are printed, never the machine's counts. Self-checking
// (D49): "FAIL <what>" for each difference, the failure count as the exit
// code.

#include "k32.h"

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

struct layout {
    DWORD processors, records, sets;
    unsigned cores, smt, caches;
    BOOL ok;
    unsigned char all[128 * 1024];
    unsigned char cpu_sets[64 * 1024];
};

static struct layout mine;

static void read_layout(struct layout *l) {
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    l->processors = si.dwNumberOfProcessors;
    l->records = sizeof l->all;
    ULONG n = 0;
    l->ok = GetLogicalProcessorInformationEx(RelationAll, (void *)l->all, &l->records)
            && GetSystemCpuSetInformation((void *)l->cpu_sets, sizeof l->cpu_sets, &n, GetCurrentProcess(), 0);
    l->sets = n;
    if (!l->ok)
        return;
    for (DWORD at = 0; at < l->records;) {
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX *r = (void *)(l->all + at);
        if (r->Relationship == RelationProcessorCore) {
            l->cores++;
            l->smt += (r->Processor.Flags & LTP_PC_SMT) != 0;
        }
        l->caches += r->Relationship == RelationCache;
        at += r->Size;
    }
}

static int same_bytes(const unsigned char *a, const unsigned char *b, DWORD n) {
    while (n && *a == *b)
        a++, b++, n--;
    return !n;
}

enum { DIFFERENT_COUNT = 1, DIFFERENT_CORES = 2, DIFFERENT_CACHES = 4, DIFFERENT_ALL = 8, DIFFERENT_SETS = 16, FAILED = 32 };

static UINT compare(const struct layout *parent) {
    if (!mine.ok)
        return FAILED;
    UINT r = 0;
    if (mine.processors != parent->processors)
        r |= DIFFERENT_COUNT;
    if (mine.cores != parent->cores || mine.smt != parent->smt)
        r |= DIFFERENT_CORES;
    if (mine.caches != parent->caches)
        r |= DIFFERENT_CACHES;
    if (mine.records != parent->records || !same_bytes(mine.all, parent->all, mine.records))
        r |= DIFFERENT_ALL;
    if (mine.sets != parent->sets || !same_bytes(mine.cpu_sets, parent->cpu_sets, mine.sets))
        r |= DIFFERENT_SETS;
    return r;
}

static WCHAR *put(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

/// The mapping's handle, after "@@" in the child's command line; NULL for
/// the parent.
static HANDLE handed(void) {
    const WCHAR *s = GetCommandLineW(), *last = 0;
    for (; *s; s++)
        if (s[0] == L'@' && s[1] == L'@')
            last = s + 2;
    if (!last)
        return 0;
    ULONG_PTR v = 0;
    for (; *last; last++)
        v = v * 16 + (ULONG_PTR)(*last <= L'9' ? *last - L'0' : *last - L'a' + 10);
    return (HANDLE)v;
}

void entry(void) {
    HANDLE map = handed();
    read_layout(&mine);
    if (map) {
        const struct layout *parent = MapViewOfFile(map, FILE_MAP_READ, 0, 0, sizeof *parent);
        ExitProcess(parent ? compare(parent) : FAILED);
    }

    verify("parent-layout", mine.ok && mine.cores > 0 && mine.sets > 0);
    SECURITY_ATTRIBUTES inherit = { sizeof inherit, 0, TRUE };
    map = CreateFileMappingW(INVALID_HANDLE_VALUE, &inherit, PAGE_READWRITE, 0, sizeof mine, 0);
    struct layout *shared = map ? MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, sizeof *shared) : 0;
    verify("mapping", shared != 0);
    if (!shared)
        ExitProcess((UINT)failures);
    for (DWORD i = 0; i < sizeof mine; i++)
        ((unsigned char *)shared)[i] = ((unsigned char *)&mine)[i];

    static WCHAR path[MAX_PATH], cmd[MAX_PATH + 32];
    GetModuleFileNameW(0, path, MAX_PATH);
    WCHAR *d = put(put(put(cmd, L"\""), path), L"\" @@");
    for (int i = 60; i >= 0; i -= 4)
        *d++ = L"0123456789abcdef"[((ULONG_PTR)map >> i) & 15];
    *d = 0;
    static STARTUPINFOW si;
    si.cb = sizeof si;
    PROCESS_INFORMATION pi;
    DWORD code = FAILED;
    BOOL ran = CreateProcessW(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)
               && WaitForSingleObject(pi.hProcess, 30000) == WAIT_OBJECT_0 && GetExitCodeProcess(pi.hProcess, &code);
    verify("child-ran", ran && !(code & ~31u));
    verify("child-count", !(code & DIFFERENT_COUNT));
    verify("child-cores", !(code & DIFFERENT_CORES));
    verify("child-caches", !(code & DIFFERENT_CACHES));
    verify("child-all", !(code & DIFFERENT_ALL));
    verify("child-cpu-sets", !(code & DIFFERENT_SETS));
    out(failures ? "m11 child topology: fail\n" : "m11 child topology: pass\n");
    ExitProcess((UINT)failures);
}
