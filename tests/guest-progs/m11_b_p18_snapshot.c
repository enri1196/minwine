// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): process snapshots. What the
// functions and structures hold is Learn's processsnapshot.h; the flags, that
// free regions are listed and the statuses of NtPssCaptureVaSpaceBulk, whose
// structure phnt has, are native run 52106714478's (D1417), where this program
// ended at its first call, which had no place for the snapshot. So the errors
// for wrong handles and classes are inferred.
#include "m11_b_p18.h"
#include <processsnapshot.h>
#include <stddef.h>

#define PARTS                                                                                                      \
    (PSS_CAPTURE_HANDLES | PSS_CAPTURE_HANDLE_NAME_INFORMATION | PSS_CAPTURE_HANDLE_BASIC_INFORMATION |            \
     PSS_CAPTURE_HANDLE_TYPE_SPECIFIC_INFORMATION | PSS_CAPTURE_THREADS | PSS_CAPTURE_THREAD_CONTEXT |             \
     PSS_CAPTURE_VA_SPACE | PSS_CAPTURE_VA_SPACE_SECTION_INFORMATION)
#define SELF GetCurrentProcess()
#define NAMED(x) L"m11_b_p18_snapshot_" x

static HPSS take(DWORD flags) {
    HPSS s = NULL;
    is("capture", PssCaptureSnapshot(SELF, flags, CONTEXT_FULL, &s), 0);
    return s;
}

static HPSSWALK marker(void) {
    HPSSWALK w = NULL;
    is("marker", PssWalkMarkerCreate(NULL, &w), 0);
    return w;
}

static BOOL ends(const wchar_t *name, WORD bytes, const wchar_t *end) {
    size_t n = bytes / 2, m = wcslen(end);
    return name && n >= m && name[n] == 0 && !_wcsicmp(name + n - m, end);
}

static void arguments(void) {
    HPSS s = NULL;
    HPSSWALK w = NULL;
    PSS_PROCESS_INFORMATION p;
    is("bad-process", PssCaptureSnapshot((HANDLE)0x7FFC, 0, 0, &s), ERROR_INVALID_HANDLE);
    is("bad-flag", PssCaptureSnapshot(SELF, 0x8000, 0, &s), ERROR_INVALID_PARAMETER);
    check("none-made", s == NULL);
    // Details without what they are of, and what is reserved, ask for nothing.
    is("part-alone", PssCaptureSnapshot(SELF, PSS_CAPTURE_THREAD_CONTEXT | PSS_CAPTURE_RESERVED_00000002, 0, &s), 0);
    is("part-free", PssFreeSnapshot(SELF, s), 0);
    // Windows clones the process, minwine does not.
    DWORD cloned = PssCaptureSnapshot(SELF, PSS_CAPTURE_VA_CLONE, 0, &s);
    check("clone", cloned ? cloned == ERROR_NOT_SUPPORTED : PssFreeSnapshot(SELF, s) == 0);
    is("query-null", PssQuerySnapshot(NULL, PSS_QUERY_PROCESS_INFORMATION, &p, sizeof p), ERROR_INVALID_HANDLE);
    is("query-bad", PssQuerySnapshot((HPSS)&p, PSS_QUERY_PROCESS_INFORMATION, &p, sizeof p), ERROR_INVALID_HANDLE);
    is("query-nothing", PssQuerySnapshot((HPSS)16, PSS_QUERY_PROCESS_INFORMATION, &p, sizeof p), ERROR_INVALID_HANDLE);
    is("free-null", PssFreeSnapshot(SELF, NULL), ERROR_INVALID_HANDLE);
    is("marker-free-null", PssWalkMarkerFree(NULL), ERROR_INVALID_HANDLE);

    // Only what was asked for is there.
    s = take(0);
    w = marker();
    DWORD n = 77;
    is("size", PssQuerySnapshot(s, PSS_QUERY_PROCESS_INFORMATION, &p, sizeof p - 1), ERROR_BAD_LENGTH);
    is("class", PssQuerySnapshot(s, (PSS_QUERY_INFORMATION_CLASS)99, &p, sizeof p), ERROR_INVALID_PARAMETER);
    is("no-regions", PssQuerySnapshot(s, PSS_QUERY_VA_SPACE_INFORMATION, &n, 4), ERROR_NOT_FOUND);
    is("no-handles", PssQuerySnapshot(s, PSS_QUERY_HANDLE_INFORMATION, &n, 4), ERROR_NOT_FOUND);
    is("no-clone", PssQuerySnapshot(s, PSS_QUERY_VA_CLONE_INFORMATION, &p, sizeof(HANDLE)), ERROR_NOT_FOUND);
    is("no-costs", PssQuerySnapshot(s, PSS_QUERY_PERFORMANCE_COUNTERS, &p, 96), ERROR_NOT_FOUND);
    is("no-threads", PssWalkSnapshot(s, PSS_WALK_THREADS, w, NULL, 0), ERROR_NOT_FOUND);
    is("walk-class", PssWalkSnapshot(s, (PSS_WALK_INFORMATION_CLASS)9, w, NULL, 0), ERROR_INVALID_PARAMETER);
    is("walk-no-marker", PssWalkSnapshot(s, PSS_WALK_THREADS, NULL, NULL, 0), ERROR_INVALID_HANDLE);
    check("untouched", n == 77);
    is("marker-free", PssWalkMarkerFree(w), 0);
    is("free", PssFreeSnapshot(SELF, s), 0);
    is("free-again", PssFreeSnapshot(SELF, s), ERROR_INVALID_HANDLE);
}

static HANDLE event_, mutex_, semaphore_, section_, thread_, process_;
static DWORD thread_id_;
static char *region_;

static DWORD WINAPI waits(void *p) {
    SetEvent(p);
    Sleep(INFINITE);
    return 0;
}

static void make(void) {
    event_ = CreateEventW(NULL, TRUE, TRUE, NAMED(L"event"));
    mutex_ = CreateMutexW(NULL, TRUE, NAMED(L"mutex"));
    semaphore_ = CreateSemaphoreW(NULL, 3, 7, NULL);
    section_ = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x5000, NULL);
    HANDLE started = CreateEventW(NULL, FALSE, FALSE, NULL);
    thread_ = CreateThread(NULL, 0, waits, started, 0, &thread_id_);
    WaitForSingleObject(started, WAIT_MS);
    SuspendThread(thread_);
    SuspendThread(thread_);
    process_ = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    region_ = VirtualAlloc(NULL, 0x30000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(region_ + 0x10000, 0x10000, PAGE_READONLY, &old);
}

static void process(HPSS s, DWORD pid, BOOL own) {
    PSS_PROCESS_INFORMATION p;
    is("process", PssQuerySnapshot(s, PSS_QUERY_PROCESS_INFORMATION, &p, sizeof p), 0);
    is("process-id", p.ProcessId, pid);
    is("still-active", p.ExitStatus, STILL_ACTIVE);
    is("priority-class", p.PriorityClass, NORMAL_PRIORITY_CLASS);
    is("wow64", (p.Flags & PSS_PROCESS_FLAGS_WOW64) != 0, sizeof(void *) == 4);
    check("created", p.CreateTime.dwHighDateTime != 0);
    wchar_t image[MAX_PATH];
    GetModuleFileNameW(NULL, image, MAX_PATH);
    check("image", !_wcsicmp(image, p.ImageFileName));
    if (!own) return;
    check("peb", p.PebBaseAddress == (void *)NtCurrentTeb()->ProcessEnvironmentBlock);
    check("memory", p.WorkingSetSize != 0 && p.PrivateUsage != 0);
}

static void handle_entry(const PSS_HANDLE_ENTRY *e, unsigned *seen) {
    const DWORD all = PSS_HANDLE_HAVE_TYPE | PSS_HANDLE_HAVE_NAME | PSS_HANDLE_HAVE_BASIC_INFORMATION |
                      PSS_HANDLE_HAVE_TYPE_SPECIFIC_INFORMATION;
    if (e->Handle == event_) {
        *seen |= 1;
        is("event", e->ObjectType, PSS_OBJECT_TYPE_EVENT);
        is("event-flags", e->Flags, all);
        check("event-type", ends(e->TypeName, e->TypeNameLength, L"Event") && e->TypeNameLength == 10);
        check("event-name", ends(e->ObjectName, e->ObjectNameLength, L"m11_b_p18_snapshot_event"));
        check("event-manual", e->TypeSpecificInformation.Event.ManualReset == TRUE);
        check("event-signaled", e->TypeSpecificInformation.Event.Signaled == TRUE);
        check("event-access", (e->GrantedAccess & EVENT_ALL_ACCESS) == EVENT_ALL_ACCESS && e->HandleCount == 1);
        check("event-time", e->CaptureTime.dwHighDateTime != 0);
    } else if (e->Handle == mutex_) {
        *seen |= 2;
        is("mutex", e->ObjectType, PSS_OBJECT_TYPE_MUTANT);
        is("mutex-count", e->TypeSpecificInformation.Mutant.CurrentCount, 0);
        is("mutex-abandoned", e->TypeSpecificInformation.Mutant.Abandoned, FALSE);
        is("mutex-process", e->TypeSpecificInformation.Mutant.OwnerProcessId, GetCurrentProcessId());
        is("mutex-thread", e->TypeSpecificInformation.Mutant.OwnerThreadId, GetCurrentThreadId());
    } else if (e->Handle == semaphore_) {
        *seen |= 4;
        is("semaphore", e->ObjectType, PSS_OBJECT_TYPE_SEMAPHORE);
        is("semaphore-count", e->TypeSpecificInformation.Semaphore.CurrentCount, 3);
        is("semaphore-maximum", e->TypeSpecificInformation.Semaphore.MaximumCount, 7);
        check("semaphore-no-name", e->ObjectName == NULL && e->ObjectNameLength == 0);
    } else if (e->Handle == section_) {
        *seen |= 8;
        is("section", e->ObjectType, PSS_OBJECT_TYPE_SECTION);
        is("section-size", e->TypeSpecificInformation.Section.MaximumSize.QuadPart, 0x5000);
        check("section-kind", (e->TypeSpecificInformation.Section.AllocationAttributes & SEC_COMMIT) != 0);
    } else if (e->Handle == thread_) {
        *seen |= 16;
        is("thread", e->ObjectType, PSS_OBJECT_TYPE_THREAD);
        is("thread-id", e->TypeSpecificInformation.Thread.ThreadId, thread_id_);
        is("thread-process", e->TypeSpecificInformation.Thread.ProcessId, GetCurrentProcessId());
        check("thread-start", e->TypeSpecificInformation.Thread.Win32StartAddress == (void *)waits);
    } else if (e->Handle == process_) {
        *seen |= 32;
        is("process", e->ObjectType, PSS_OBJECT_TYPE_PROCESS);
        is("process-handle-id", e->TypeSpecificInformation.Process.ProcessId, GetCurrentProcessId());
        is("process-access", e->GrantedAccess, PROCESS_QUERY_LIMITED_INFORMATION);
    }
}

static void handles(HPSS s, HPSSWALK w) {
    PSS_HANDLE_INFORMATION h = {0};
    PSS_HANDLE_ENTRY e;
    unsigned seen = 0, n = 0;
    DWORD r;
    is("handles", PssQuerySnapshot(s, PSS_QUERY_HANDLE_INFORMATION, &h, sizeof h), 0);
    PssWalkMarkerSeekToBeginning(w);
    is("walk-size", PssWalkSnapshot(s, PSS_WALK_HANDLES, w, &e, sizeof e - 8), ERROR_BAD_LENGTH);
    while (!(r = PssWalkSnapshot(s, PSS_WALK_HANDLES, w, &e, sizeof e))) handle_entry(&e, &seen), n++;
    is("handles-end", r, ERROR_NO_MORE_ITEMS);
    is("handles-count", n, h.HandlesCaptured);
    is("handles-seen", seen, 63);
}

static void threads(HPSS s, HPSSWALK w, DWORD pid, DWORD stopped) {
    PSS_THREAD_INFORMATION t = {0};
    PSS_THREAD_ENTRY e;
    unsigned n = 0, own = 0, other = 0;
    is("threads", PssQuerySnapshot(s, PSS_QUERY_THREAD_INFORMATION, &t, sizeof t), 0);
    is("context-length", t.ContextLength, sizeof(CONTEXT));
    PssWalkMarkerSeekToBeginning(w);
    is("more", PssWalkSnapshot(s, PSS_WALK_THREADS, w, NULL, 0), ERROR_MORE_DATA);
    for (; !PssWalkSnapshot(s, PSS_WALK_THREADS, w, &e, sizeof e); n++) {
        const CONTEXT *c = e.ContextRecord;
        check("thread-of", e.ProcessId == pid && e.TebBaseAddress && e.ExitStatus == STILL_ACTIVE && !e.Flags);
        check("thread-context", c && e.SizeOfContextRecord == sizeof *c && PC(*c) != 0);
        if (e.ThreadId == GetCurrentThreadId()) own++, is("own-suspended", e.SuspendCount, 0);
        if (e.ThreadId != stopped) continue;
        other++;
        is("suspended", e.SuspendCount, pid == GetCurrentProcessId() ? 2 : 0);
        check("aligned", ((ULONG_PTR)c & (sizeof(void *) == 8 ? 15 : 3)) == 0);
        if (pid != GetCurrentProcessId()) continue;
        CONTEXT now = {.ContextFlags = CONTEXT_FULL};
        GetThreadContext(thread_, &now);
        check("same-context", PC(now) == PC(*c) && now.ContextFlags == c->ContextFlags);
        check("start", e.Win32StartAddress == (void *)waits);
    }
    is("threads-count", n, t.ThreadsCaptured);
    is("own-thread", own, pid == GetCurrentProcessId());
    is("other-thread", other, 1);
}

static void regions(HPSS s, HPSSWALK w, BOOL own) {
    PSS_VA_SPACE_INFORMATION v = {0};
    PSS_VA_SPACE_ENTRY e;
    unsigned n = 0, ours = 0, exe = 0, ntdll = 0;
    char *end = NULL;
    BOOL order = TRUE;
    char *base = (char *)GetModuleHandleW(NULL);
    const IMAGE_NT_HEADERS *nt = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    is("regions", PssQuerySnapshot(s, PSS_QUERY_VA_SPACE_INFORMATION, &v, sizeof v), 0);
    PssWalkMarkerSeekToBeginning(w);
    for (; !PssWalkSnapshot(s, PSS_WALK_VA_SPACE, w, &e, sizeof e); n++) {
        order &= (char *)e.BaseAddress >= end && e.RegionSize != 0;
        end = (char *)e.BaseAddress + e.RegionSize;
        if (e.Type == MEM_IMAGE && ends(e.MappedFileName, e.MappedFileNameLength, L"\\ntdll.dll")) ntdll++;
        if (own && e.AllocationBase == region_) {
            static const DWORD protect[] = {PAGE_READWRITE, PAGE_READONLY, PAGE_READWRITE};
            check("region", ours < 3 && (char *)e.BaseAddress == region_ + 0x10000 * ours && e.RegionSize == 0x10000 &&
                                e.State == MEM_COMMIT && e.Type == MEM_PRIVATE && e.Protect == protect[ours] &&
                                !e.MappedFileName && !e.SizeOfImage);
            ours++;
        }
        if (own && e.AllocationBase == base && !exe++) {
            check("exe-type", e.Type == MEM_IMAGE && e.ImageBase == base);
            is("exe-size", e.SizeOfImage, nt->OptionalHeader.SizeOfImage);
            is("exe-stamp", e.TimeDateStamp, nt->FileHeader.TimeDateStamp);
            is("exe-checksum", e.CheckSum, nt->OptionalHeader.CheckSum);
            wchar_t image[MAX_PATH];
            GetModuleFileNameW(NULL, image, MAX_PATH);
            check("exe-name", ends(e.MappedFileName, e.MappedFileNameLength, wcsrchr(image, L'\\')));
        }
    }
    is("regions-count", n, v.RegionCount);
    check("regions-in-order", order);
    check("regions-ntdll", ntdll != 0);
    if (own) is("regions-of-ours", ours, 3), check("regions-of-exe", exe > 1);
}

static int blocks_, allocated_;

static void *WINAPI allocate(void *context, DWORD size) {
    blocks_ += context == &blocks_;
    allocated_++;
    return malloc(size);
}

static void WINAPI release(void *context, void *p) {
    if (p) blocks_ -= context == &blocks_;
    free(p);
}

static void *WINAPI nothing(void *context, DWORD size) {
    (void)context, (void)size;
    return NULL;
}

typedef DWORD(WINAPI *Rewind)(HPSSWALK);
typedef DWORD(WINAPI *Seek)(HPSSWALK, ULONG_PTR);
typedef DWORD(WINAPI *Tell)(HPSSWALK, ULONG_PTR *);

static void markers(HPSS s) {
    PSS_ALLOCATOR a = {&blocks_, allocate, release};
    HPSSWALK w = NULL;
    ULONG_PTR at = 99, third;
    PSS_VA_SPACE_ENTRY e, again;
    is("allocator", PssWalkMarkerCreate(&a, &w), 0);
    check("allocated", blocks_ == 1);
    is("position", PssWalkMarkerGetPosition(w, &at), 0);
    is("position-first", at, 0);
    for (int i = 0; i < 2; i++) PssWalkSnapshot(s, PSS_WALK_VA_SPACE, w, &e, sizeof e);
    PssWalkMarkerGetPosition(w, &third);
    PssWalkSnapshot(s, PSS_WALK_VA_SPACE, w, &e, sizeof e);
    is("set-position", PssWalkMarkerSetPosition(w, third), 0);
    PssWalkSnapshot(s, PSS_WALK_VA_SPACE, w, &again, sizeof again);
    check("position-again", e.BaseAddress == again.BaseAddress);
    while (!PssWalkSnapshot(s, PSS_WALK_VA_SPACE, w, &e, sizeof e)) {}
    check("allocated-more", blocks_ > 1);

    // kernel32's other names of three of them.
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    Rewind rewind_ = (Rewind)(void *)GetProcAddress(k, "PssWalkMarkerRewind");
    Seek seek = (Seek)(void *)GetProcAddress(k, "PssWalkMarkerSeek");
    Tell tell = (Tell)(void *)GetProcAddress(k, "PssWalkMarkerTell");
    if (rewind_ && seek && tell) {
        is("seek", seek(w, third), 0);
        is("tell", tell(w, &at), 0);
        is("told", at, third);
        is("rewind", rewind_(w), 0);
        PssWalkMarkerGetPosition(w, &at);
        is("rewound", at, 0);
    } else check("kernel32-names", FALSE);
    is("free-marker", PssWalkMarkerFree(w), 0);
    check("all-freed", blocks_ == 0 && allocated_ > 1);
    a.AllocRoutine = nothing;
    is("no-memory", PssWalkMarkerCreate(&a, &w), ERROR_NOT_ENOUGH_MEMORY);
}

static void whole(void) {
    make();
    HPSS s = take(PARTS), copy = NULL;
    HPSSWALK w = marker();
    process(s, GetCurrentProcessId(), TRUE);
    handles(s, w);
    threads(s, w, GetCurrentProcessId(), thread_id_);
    regions(s, w, TRUE);
    markers(s);

    // A copy that outlives the first, which goes with it.
    is("duplicate-flags", PssDuplicateSnapshot(SELF, s, SELF, &copy, 2), ERROR_INVALID_PARAMETER);
    is("duplicate", PssDuplicateSnapshot(SELF, s, SELF, &copy, PSS_DUPLICATE_NONE), 0);
    check("two", copy && copy != s);
    is("free-first", PssFreeSnapshot(SELF, s), 0);
    is("duplicate-close", PssDuplicateSnapshot(SELF, copy, SELF, &s, PSS_DUPLICATE_CLOSE_SOURCE), 0);
    is("closed", PssFreeSnapshot(SELF, copy), ERROR_INVALID_HANDLE);
    process(s, GetCurrentProcessId(), TRUE);
    handles(s, w);
    threads(s, w, GetCurrentProcessId(), thread_id_);
    HANDLE weak = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    is("free-weak", PssFreeSnapshot(weak, s), ERROR_ACCESS_DENIED);
    CloseHandle(weak);
    is("free-copy", PssFreeSnapshot(SELF, s), 0);
    PssWalkMarkerFree(w);

    // What it took.
    PSS_PERFORMANCE_COUNTERS c = {0};
    s = take(PSS_CAPTURE_VA_SPACE | PSS_CREATE_MEASURE_PERFORMANCE | PSS_CREATE_USE_VM_ALLOCATIONS);
    is("costs", PssQuerySnapshot(s, PSS_QUERY_PERFORMANCE_COUNTERS, &c, sizeof c), 0);
    check("costs-total", c.TotalCycleCount && c.TotalWallClockPeriod >= c.VaSpaceWallClockPeriod &&
                             c.TotalCycleCount >= c.VaSpaceCycleCount && c.VaSpaceCycleCount);
    check("costs-none", !c.HandlesCycleCount && !c.VaCloneCycleCount);
    PssFreeSnapshot(SELF, s);
}

typedef struct {
    ULONG flags, count;
    void *next;
    MEMORY_BASIC_INFORMATION entries[8];
} BULK;

NTSTATUS NTAPI NtPssCaptureVaSpaceBulk(HANDLE, void *, BULK *, SIZE_T, SIZE_T *);

static void bulk(void) {
    __attribute__((aligned(16))) BULK b = {1}, odd = {4};
    SIZE_T got = 0;
    unsigned n = 0;
    BOOL same = TRUE;
    char *at = NULL;
    NTSTATUS s;
    is("bulk-kind", (ULONG)NtPssCaptureVaSpaceBulk(SELF, NULL, &odd, sizeof odd, &got), 0xC00000BB);
    odd.flags = 0;
    is("bulk-no-kind", (ULONG)NtPssCaptureVaSpaceBulk(SELF, NULL, &odd, sizeof odd, &got), 0xC000000D);
    is("bulk-short", (ULONG)NtPssCaptureVaSpaceBulk(SELF, NULL, &b, 8, &got), 0xC0000004);
    is("bulk-none-fits", (ULONG)NtPssCaptureVaSpaceBulk(SELF, NULL, &b, 16, &got), 0x105);
    is("bulk-none", b.count, 0);
    is("bulk-null", (ULONG)NtPssCaptureVaSpaceBulk(SELF, NULL, NULL, sizeof b, &got), 0xC0000005);
    do {
        s = NtPssCaptureVaSpaceBulk(SELF, b.next, &b, sizeof b, &got);
        if (s < 0 && n) break;
        if (s < 0 || !b.count || got != offsetof(BULK, entries) + b.count * sizeof *b.entries) break;
        for (ULONG i = 0; i < b.count; i++, n++) {
            MEMORY_BASIC_INFORMATION m;
            VirtualQuery(b.entries[i].BaseAddress, &m, sizeof m);
            same &= m.BaseAddress == b.entries[i].BaseAddress && m.State == b.entries[i].State && (char *)m.BaseAddress >= at;
            at = (char *)m.BaseAddress + m.RegionSize;
        }
    } while (s >= 0);
    // The last piece is followed by one of nothing.
    is("bulk", (ULONG)s, 0xC0000141);
    check("bulk-same", same && n > 8);
}

/// Of a process this one debugs, all but the handles.
static void debuggee(void) {
    DEBUG_EVENT e;
    HPSS s = NULL;
    check("child", start("sleep", DEBUG_ONLY_THIS_PROCESS));
    if (!to_breakpoint(&e)) return;
    is("remote-handles", PssCaptureSnapshot(child_.hProcess, PSS_CAPTURE_HANDLES, 0, &s), ERROR_NOT_SUPPORTED);
    is("remote", PssCaptureSnapshot(child_.hProcess, PARTS & ~0x3C, CONTEXT_FULL, &s), 0);
    is("remote-free", PssFreeSnapshot(child_.hProcess, s), ERROR_PARTIAL_COPY);
    if (s) {
        HPSSWALK w = marker();
        process(s, child_.dwProcessId, FALSE);
        threads(s, w, child_.dwProcessId, child_.dwThreadId);
        regions(s, w, FALSE);
        PssWalkMarkerFree(w);
        PssFreeSnapshot(SELF, s);
    }
    go_on(&e, DBG_CONTINUE);
    if (until(&e, EXIT_PROCESS_DEBUG_EVENT)) go_on(&e, DBG_CONTINUE);
    is("child-exit", finish(), 0x21);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "sleep")) return 0x21;
    arguments();
    whole();
    bulk();
    // Only now: its stack goes with it, and bulk() compares two looks at the
    // memory.
    TerminateThread(thread_, 0);
    debuggee();
    printf("%d failures\n", failures);
    return failures != 0;
}
