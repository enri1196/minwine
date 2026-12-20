// level: crt
//
// M11 (D1010): the ntdll exports the PS PC SDK packer resolves by name and
// then patches or checks, each by the rule its documentation gives. Each
// line names a value, what minwine gave and what the rule says; the exit
// code counts the differences.
//
//   dbg.*     DbgBreakPoint and DbgUserBreakPoint are `int3; ret`;
//             DbgUiRemoteBreakin and DbgUiIssueRemoteBreakin exist, and the
//             latter fails for a handle that is not a process
//   alias.*   each new Nt* export has its Zw* alias at the same address
//   ldr.*     LdrEnumerateLoadedModules: the main image first, every module
//             once, Stop ends the walk, a NULL callback is refused
//   rand.*    RtlRandomEx: below MAXLONG and the seed advanced
//   section.* NtCreateSectionEx without extended parameters is
//             NtCreateSection
//   thread.*  NtCreateThread with a context that starts at
//             RtlUserThreadStart runs the routine in RCX with RDX
//
// Observation only: statuses and comparisons, never an address.
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS(NTAPI *IssueFn)(HANDLE);
typedef void(NTAPI *EnumCb)(void *, void *, BOOLEAN *);
typedef NTSTATUS(NTAPI *EnumFn)(BOOLEAN, EnumCb, void *);
typedef ULONG(NTAPI *RandomFn)(ULONG *);
typedef NTSTATUS(NTAPI *SectionExFn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, LARGE_INTEGER *, ULONG, ULONG,
                                     HANDLE, void *, ULONG);
typedef NTSTATUS(NTAPI *CloseFn)(HANDLE);
typedef struct {
    void *StackBase, *StackLimit, *AllocatedStackBase, *Reserved[2];
} INITIAL_TEB_;
typedef NTSTATUS(NTAPI *CreateThreadFn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, HANDLE, CLIENT_ID *, CONTEXT *,
                                        INITIAL_TEB_ *, BOOLEAN);

static HMODULE n;
static int failures;

static void check(const char *name, unsigned long got, unsigned long want) {
    if (got == want) {
        printf("%s: 0x%08lX ok\n", name, got);
    } else {
        printf("%s: 0x%08lX FAIL (want 0x%08lX)\n", name, got, want);
        failures++;
    }
}

static void dbg(void) {
    const BYTE *bp = (const BYTE *)GetProcAddress(n, "DbgBreakPoint");
    const BYTE *ubp = (const BYTE *)GetProcAddress(n, "DbgUserBreakPoint");
    check("dbg.breakpoint", bp && bp[0] == 0xCC && bp[1] == 0xC3, 1);
    check("dbg.user_breakpoint", ubp && ubp[0] == 0xCC && ubp[1] == 0xC3, 1);
    check("dbg.remote_breakin", GetProcAddress(n, "DbgUiRemoteBreakin") != NULL, 1);
    IssueFn issue = (IssueFn)GetProcAddress(n, "DbgUiIssueRemoteBreakin");
    check("dbg.issue_present", issue != NULL, 1);
    if (issue) {
        HANDLE ev = CreateEventW(NULL, FALSE, FALSE, NULL);
        check("dbg.issue_event_fails", issue(ev) < 0, 1);
        CloseHandle(ev);
    }
}

static void alias(const char *nt, const char *zw) {
    char name[64];
    snprintf(name, sizeof name, "alias.%s", zw);
    FARPROC a = GetProcAddress(n, nt), b = GetProcAddress(n, zw);
    check(name, a != NULL && a == b, 1);
}

static int seen, stop_at, first_is_exe, ntdll_seen;

static void NTAPI enum_cb(void *entry, void *context, BOOLEAN *stop) {
    // The entry itself: winternl.h's LDR_DATA_TABLE_ENTRY, DllBase after
    // the load-order and memory-order links.
    void *base = ((LDR_DATA_TABLE_ENTRY *)entry)->DllBase;
    if (seen == 0)
        first_is_exe = base == (void *)GetModuleHandleW(NULL);
    if (base == (void *)n)
        ntdll_seen = 1;
    seen++;
    if (context == (void *)1 && seen == stop_at)
        *stop = TRUE;
}

static void ldr(void) {
    EnumFn en = (EnumFn)GetProcAddress(n, "LdrEnumerateLoadedModules");
    check("ldr.present", en != NULL, 1);
    if (!en)
        return;
    check("ldr.status", en(FALSE, enum_cb, NULL), 0);
    check("ldr.first_is_exe", first_is_exe, 1);
    check("ldr.ntdll_listed", ntdll_seen, 1);
    check("ldr.several", seen >= 2, 1);
    seen = 0;
    stop_at = 2;
    en(FALSE, enum_cb, (void *)1);
    check("ldr.stop_after_two", seen, 2);
    check("ldr.null_callback", en(FALSE, NULL, NULL), 0xC000000D);
}

static void rand_ex(void) {
    RandomFn r = (RandomFn)GetProcAddress(n, "RtlRandomEx");
    check("rand.present", r != NULL, 1);
    if (!r)
        return;
    ULONG seed = 12345, before = seed;
    ULONG v = r(&seed);
    check("rand.below_maxlong", v < 0x7FFFFFFF, 1);
    check("rand.seed_advanced", seed != before, 1);
}

static void section(void) {
    SectionExFn sx = (SectionExFn)GetProcAddress(n, "NtCreateSectionEx");
    CloseFn close = (CloseFn)GetProcAddress(n, "NtClose");
    check("section.present", sx != NULL, 1);
    if (!sx)
        return;
    HANDLE h = NULL;
    LARGE_INTEGER size;
    size.QuadPart = 0x10000;
    NTSTATUS s = sx(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL, NULL, 0);
    check("section.pagefile", s, 0);
    if (s == 0)
        close(h);
}

static volatile LONG ran;

static void NTAPI routine(void *arg) {
    ran = (LONG)(ULONG_PTR)arg;
    ExitThread(0);
}

static void thread(void) {
    CreateThreadFn ct = (CreateThreadFn)GetProcAddress(n, "NtCreateThread");
    void *start = (void *)GetProcAddress(n, "RtlUserThreadStart");
    check("thread.present", ct != NULL && start != NULL, 1);
    if (!ct || !start)
        return;
    static CONTEXT c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_FULL;
    c.Rip = (DWORD64)start;
    c.Rcx = (DWORD64)routine;
    c.Rdx = 0x5A;
    INITIAL_TEB_ teb;
    memset(&teb, 0, sizeof teb);
    HANDLE h = NULL;
    CLIENT_ID cid;
    NTSTATUS s = ct(&h, THREAD_ALL_ACCESS, NULL, GetCurrentProcess(), &cid, &c, &teb, FALSE);
    check("thread.status", s, 0);
    if (s == 0) {
        WaitForSingleObject(h, 10000);
        check("thread.ran_with_rdx", ran, 0x5A);
        check("thread.client_id", (DWORD)(ULONG_PTR)cid.UniqueThread == GetThreadId(h), 1);
        CloseHandle(h);
    }
}

int main(void) {
    n = GetModuleHandleW(L"ntdll.dll");
    dbg();
    alias("NtCreateThread", "ZwCreateThread");
    alias("NtCreateSectionEx", "ZwCreateSectionEx");
    alias("NtCreateWorkerFactory", "ZwCreateWorkerFactory");
    ldr();
    rand_ex();
    section();
    thread();
    printf("failures: %d\n", failures);
    return failures;
}
