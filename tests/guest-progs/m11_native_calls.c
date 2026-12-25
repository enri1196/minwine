// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1222: the native calls that 32-bit code had no conversion for, asked
// alike in both widths (m11_wow64_native_calls.c builds this for x86):
// NtSetTimerEx, NtQueryDirectoryObject, NtQueryOpenSubKeysEx,
// NtQueryVirtualMemory(MemoryRegionInformation),
// NtQuerySection(SectionOriginalBaseInformation), NtCreateUserProcess, and
// what a class nobody has answers. The structures are phnt's, laid out by the
// compiler for the width. Statuses that a native run has shown for x64
// (D345's timer probe, D984's KnownDlls probe, D991's run 50495258775) are
// checked in x86 too, where that Windows answers the same is inferred;
// "observe" lines never fail. No golden: self-checking (D49).
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <winternl.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void status(const char *what, NTSTATUS got, NTSTATUS want) {
    if (got == want)
        printf("%s: ok\n", what);
    else
        printf("%s: FAIL 0x%08lX, not 0x%08lX\n", what, (unsigned long)got, (unsigned long)want);
    fails += got != want;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(NTAPI *name##_t)(__VA_ARGS__);                                                                         \
    static name##_t p##name;
FN(NTSTATUS, NtSetTimerEx, HANDLE, ULONG, void *, ULONG)
FN(NTSTATUS, NtOpenDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
FN(NTSTATUS, NtQueryDirectoryObject, HANDLE, void *, ULONG, BOOLEAN, BOOLEAN, ULONG *, ULONG *)
FN(NTSTATUS, NtQueryOpenSubKeysEx, OBJECT_ATTRIBUTES *, ULONG, void *, ULONG *)
FN(NTSTATUS, NtQueryVirtualMemory, HANDLE, void *, ULONG, void *, SIZE_T, SIZE_T *)
FN(NTSTATUS, NtQuerySection, HANDLE, ULONG, void *, SIZE_T, SIZE_T *)
FN(NTSTATUS, NtNotifyChangeMultipleKeys, HANDLE, ULONG, void *, HANDLE, void *, void *, void *, ULONG, BOOLEAN, void *,
   ULONG, BOOLEAN)
FN(NTSTATUS, NtCreateUserProcess, HANDLE *, HANDLE *, ACCESS_MASK, ACCESS_MASK, void *, void *, ULONG, ULONG, void *,
   void *, void *)
FN(NTSTATUS, RtlCreateProcessParametersEx, void **, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *,
   UNICODE_STRING *, void *, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *, ULONG)

static void us(UNICODE_STRING *s, const WCHAR *w) {
    s->Buffer = (PWSTR)w;
    s->Length = (USHORT)(wcslen(w) * 2);
    s->MaximumLength = s->Length + 2;
}

static int within(const void *p, const void *buf, SIZE_T len) {
    return (const BYTE *)p >= (const BYTE *)buf && (const BYTE *)p < (const BYTE *)buf + len;
}

// ---------------------------------------------------------------- NtSetTimerEx

typedef struct {
    LARGE_INTEGER DueTime;
    void *TimerApcRoutine;
    void *TimerContext;
    void *WakeContext;
    ULONG Period;
    ULONG TolerableDelay;
    BOOLEAN *PreviousState;
} TIMER_INFO;

static int apc_runs, apc_context;

static void NTAPI timer_apc(void *context, ULONG low, LONG high) {
    apc_runs++;
    apc_context = context == &apc_runs && (low || high);
}

static void timers(void) {
    HANDLE t = CreateWaitableTimerW(NULL, TRUE, NULL);
    BOOLEAN previous = 0xCC;
    TIMER_INFO i = {.DueTime.QuadPart = -10 * 10000, .PreviousState = &previous};
    status("timer set", pNtSetTimerEx(t, 0, &i, sizeof i), 0);
    check("timer previous state", previous == 0);
    check("timer signalled", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0);
    i.TimerApcRoutine = timer_apc;
    i.TimerContext = &apc_runs;
    status("timer set with a routine", pNtSetTimerEx(t, 0, &i, sizeof i), 0);
    check("timer was signalled", previous == 1);
    for (int n = 0; n < 100 && !apc_runs; n++)
        SleepEx(50, TRUE);
    check("timer routine ran once with its context", apc_runs == 1 && apc_context);
    i.TimerApcRoutine = NULL;
    i.Period = 10;
    CancelWaitableTimer(t);
    HANDLE a = CreateWaitableTimerW(NULL, FALSE, NULL);
    i.PreviousState = NULL;
    status("timer set periodic", pNtSetTimerEx(a, 0, &i, sizeof i), 0);
    int fired = 0;
    while (fired < 3 && WaitForSingleObject(a, 5000) == WAIT_OBJECT_0)
        fired++;
    check("timer fires again", fired == 3);
    status("timer length", pNtSetTimerEx(a, 0, &i, sizeof i - 4), 0xC0000004);
    status("timer class", pNtSetTimerEx(a, 1, &i, sizeof i), 0xC0000003);
    i.Period = 0x80000000;
    status("timer negative period", pNtSetTimerEx(a, 0, &i, sizeof i), 0xC00000F1);
    status("timer null", pNtSetTimerEx(a, 0, NULL, sizeof i), 0xC0000005);
    CloseHandle(a);
    CloseHandle(t);
}

// ------------------------------------------------------ NtQueryDirectoryObject

typedef struct {
    UNICODE_STRING Name;
    UNICODE_STRING TypeName;
} DIR_INFO;

static _Alignas(16) BYTE all[0x8000], one[0x400];

// The entries at `buf`, each string in it and ended by a NUL, up to the
// zeroed one; -1 if one is wrong.
static int entries(const BYTE *buf, ULONG len) {
    const DIR_INFO *d = (const DIR_INFO *)buf;
    int n = 0;
    for (; d[n].Name.Buffer; n++)
        if (!within(d[n].Name.Buffer, buf, len) || !within(d[n].TypeName.Buffer, buf, len) ||
            wcslen(d[n].Name.Buffer) * 2 != d[n].Name.Length || wcslen(d[n].TypeName.Buffer) * 2 != d[n].TypeName.Length)
            return -1;
    return d[n].Name.Length || d[n].TypeName.Buffer ? -1 : n;
}

static void directories(void) {
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    HANDLE dir = NULL;
    us(&name, L"\\KnownDlls");
    InitializeObjectAttributes(&oa, &name, OBJ_CASE_INSENSITIVE, NULL, NULL);
    status("directory open", pNtOpenDirectoryObject(&dir, 1 /* DIRECTORY_QUERY */, &oa), 0);
    ULONG context = 77, len = 0;
    status("directory whole", pNtQueryDirectoryObject(dir, all, sizeof all, FALSE, TRUE, &context, &len), 0);
    int total = entries(all, len);
    check("directory entries", total > 1 && context == (ULONG)total && len < sizeof all);
    const DIR_INFO *d = (const DIR_INFO *)all;
    // One at a time, and as many as a small buffer holds: the same names.
    ULONG at = 0;
    int same = 0;
    NTSTATUS s;
    while (same < total && (s = pNtQueryDirectoryObject(dir, one, sizeof one, TRUE, FALSE, &at, &len)) == 0 &&
           entries(one, len) == 1 && !wcscmp(((DIR_INFO *)one)->Name.Buffer, d[same].Name.Buffer))
        same++;
    check("directory one by one", same == total && at == context);
    status("directory end", pNtQueryDirectoryObject(dir, one, sizeof one, TRUE, FALSE, &at, &len), 0x8000001A);
    BOOLEAN restart = TRUE;
    int got = 0, calls = 0;
    do {
        s = pNtQueryDirectoryObject(dir, one, 256, FALSE, restart, &at, &len);
        restart = FALSE;
        int n = s == 0 || s == 0x105 ? entries(one, len) : -1;
        for (int i = 0; i < n && got < total; i++, got++)
            if (wcscmp(((DIR_INFO *)one)[i].Name.Buffer, d[got].Name.Buffer))
                n = -1;
        if (n < 1 || len > 256 || at != (ULONG)got)
            break;
        calls++;
    } while (s == 0x105);
    check("directory in parts", s == 0 && got == total && calls > 1);
    memset(one, 0xCC, sizeof one);
    at = 0;
    len = 0;
    status("directory too small", pNtQueryDirectoryObject(dir, one, 8, TRUE, TRUE, &at, &len), 0xC0000023);
    ULONG need = len;
    status("directory just right", pNtQueryDirectoryObject(dir, one, need, TRUE, TRUE, &at, &len), 0);
    check("directory length", len == need && entries(one, len) == 1);
    status("directory a byte short", pNtQueryDirectoryObject(dir, one, need - 1, TRUE, TRUE, &at, &len), 0xC0000023);
    status("directory no context", pNtQueryDirectoryObject(dir, one, sizeof one, TRUE, TRUE, NULL, &len), 0xC0000005);
    status("directory bad handle",
           pNtQueryDirectoryObject((HANDLE)(ULONG_PTR)0x7770, one, sizeof one, TRUE, TRUE, &at, &len), 0xC0000008);
    CloseHandle(dir);
}

// -------------------------------------------------------- NtQueryOpenSubKeysEx

typedef struct {
    HANDLE ProcessId;
    UNICODE_STRING KeyName;
} KEY_PID;

typedef struct {
    ULONG Count;
    KEY_PID Keys[1];
} OPEN_SUBKEYS;

static void subkeys(void) {
    static const WCHAR want[] = L"\\REGISTRY\\MACHINE\\SOFTWARE\\Microsoft";
    HKEY k;
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft", 0, KEY_READ | KEY_WOW64_64KEY, &k);
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    us(&name, L"\\REGISTRY\\MACHINE");
    InitializeObjectAttributes(&oa, &name, OBJ_CASE_INSENSITIVE, NULL, NULL);
    ULONG need = 0, again = 0;
    NTSTATUS s = pNtQueryOpenSubKeysEx(&oa, 0, NULL, &need);
    if (s == (NTSTATUS)0xC0000061 || s == (NTSTATUS)0xC000000D) {
        // Windows wants SeRestorePrivilege, and a hive's root, which
        // \REGISTRY\MACHINE is only here (D308).
        printf("observe subkeys: 0x%08lX\n", (unsigned long)s);
        RegCloseKey(k);
        return;
    }
    status("subkeys length asked", s, 0xC0000023);
    // Native run 51756426351: 0xC0000023 again for the length it had asked
    // for. Keys may have been opened in between, or a 32-bit caller's length
    // may be another one: these lines tell.
    ULONG size = need;
    BYTE *b = NULL;
    for (int i = 0; i < 6; i++, size *= 2) {
        ULONG got = 0;
        LocalFree(b);
        b = LocalAlloc(LPTR, size + 16);
        memset(b, 0xCC, size + 16);
        s = pNtQueryOpenSubKeysEx(&oa, size, b, &got);
        again = got;
        printf("observe subkeys %d times the length asked for: 0x%08lX, length %s the first, head %s\n", 1 << i,
               (unsigned long)s, got < need ? "below" : got == need ? "as" : "above",
               *(ULONG *)b == 0xCCCCCCCC ? "untouched" : *(ULONG *)b ? "written" : "0");
        if (s != (NTSTATUS)0xC0000023)
            break;
    }
    if (s) {
        // Nothing to read, and why is not known; no other answer is.
        status("subkeys given", s, 0xC0000023);
        LocalFree(b);
        RegCloseKey(k);
        return;
    }
    status("subkeys given", s, 0);
    need = size;
    OPEN_SUBKEYS *o = (OPEN_SUBKEYS *)b;
    SIZE_T length = offsetof(OPEN_SUBKEYS, Keys) + o->Count * sizeof(KEY_PID);
    int found = 0, whole = 1;
    for (ULONG i = 0; i < o->Count; i++) {
        UNICODE_STRING *n = &o->Keys[i].KeyName;
        whole &= within(n->Buffer, b, need) && within((BYTE *)n->Buffer + n->Length - 1, b, need);
        length += n->Length;
        found |= (ULONG_PTR)o->Keys[i].ProcessId == GetCurrentProcessId() && n->Length == sizeof want - 2 &&
                 !_wcsnicmp(n->Buffer, want, n->Length / 2);
    }
    check("subkeys within the buffer", whole && length == again && again <= need);
    check("subkeys name the open key", found);
    check("subkeys end there", b[again] == 0xCC);
    status("subkeys a byte short", pNtQueryOpenSubKeysEx(&oa, again - 1, b, &need), 0xC0000023);
    status("subkeys no length", pNtQueryOpenSubKeysEx(&oa, again, b, NULL), 0xC0000005);
    LocalFree(b);
    HKEY two[2] = {k, k};
    HANDLE e = CreateEventW(NULL, TRUE, FALSE, NULL);
    IO_STATUS_BLOCK io;
    // More than one subordinate key: Learn documents one at most.
    status("notify on two keys",
           pNtNotifyChangeMultipleKeys(k, 2, two, e, NULL, NULL, &io, REG_NOTIFY_CHANGE_NAME, FALSE, NULL, 0, TRUE),
           0xC000000D);
    CloseHandle(e);
    RegCloseKey(k);
}

// --------------------------------------------------------- memory and sections

typedef struct {
    void *AllocationBase;
    ULONG AllocationProtect;
    ULONG RegionType;
    SIZE_T RegionSize;
    SIZE_T CommitSize;
    ULONG_PTR PartitionId;
    ULONG_PTR NodePreference;
} REGION_INFO;

static void memory(void) {
    HANDLE me = GetCurrentProcess();
    BYTE *p = VirtualAlloc(NULL, 0x30000, MEM_RESERVE, PAGE_READWRITE);
    VirtualAlloc(p + 0x10000, 0x2000, MEM_COMMIT, PAGE_READWRITE);
    REGION_INFO r;
    SIZE_T got = 0;
    memset(&r, 0xCC, sizeof r);
    status("region", pNtQueryVirtualMemory(me, p + 0x11000, 3, &r, sizeof r, &got), 0);
    check("region values", got == sizeof r && r.AllocationBase == p && r.AllocationProtect == PAGE_READWRITE &&
                               r.RegionSize == 0x30000 && r.CommitSize == 0x2000);
    SIZE_T head = offsetof(REGION_INFO, PartitionId);
    memset(&r, 0xCC, sizeof r);
    status("region documented part", pNtQueryVirtualMemory(me, p, 3, &r, head, &got), 0);
    check("region documented values",
          got == head && r.AllocationBase == p && r.CommitSize == 0x2000 && ((BYTE *)&r)[head] == 0xCC);
    // How short is too short: native run 51756426351 took head - 4 on x64.
    for (SIZE_T len = 0; len <= sizeof r; len += 4) {
        memset(&r, 0xCC, sizeof r);
        got = 0xCC;
        NTSTATUS s = pNtQueryVirtualMemory(me, p, 3, &r, len, &got);
        SIZE_T last = sizeof r;
        while (last && ((BYTE *)&r)[last - 1] == 0xCC)
            last--;
        printf("observe region length %lu: 0x%08lX, returned %lu, written up to %lu\n", (unsigned long)len,
               (unsigned long)s, (unsigned long)got, (unsigned long)last);
    }
    status("memory class", pNtQueryVirtualMemory(me, p, 99, &r, sizeof r, NULL), 0xC0000003);
    VirtualFree(p, 0, MEM_RELEASE);

    WCHAR path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    BYTE head_bytes[0x400] = {0};
    DWORD read;
    ReadFile(f, head_bytes, sizeof head_bytes, &read, NULL);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(head_bytes + ((IMAGE_DOS_HEADER *)head_bytes)->e_lfanew);
    HANDLE s = CreateFileMappingW(f, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
    ULONG_PTR base[2] = {0, 0xCCCC};
    status("section original base", pNtQuerySection(s, 3, base, sizeof base[0], &got), 0);
    check("section original base value", base[0] == nt->OptionalHeader.ImageBase && base[1] == 0xCCCC &&
                                             got == sizeof base[0]);
    status("section class", pNtQuerySection(s, 99, base, sizeof base[0], NULL), 0xC0000003);
    CloseHandle(s);
    CloseHandle(f);
}

// --------------------------------------------------------- NtCreateUserProcess

typedef struct {
    ULONG_PTR Attribute;
    SIZE_T Size;
    void *Value;
    SIZE_T *ReturnLength;
} PS_ATTR;

typedef struct {
    SIZE_T TotalLength;
    PS_ATTR Attributes[4];
} PS_LIST;

typedef struct {
    SIZE_T Size;
    ULONG State;
    union {
        struct {
            ULONG OutputFlags;
            HANDLE FileHandle;
            HANDLE SectionHandle;
            ULONGLONG UserProcessParametersNative;
            ULONG UserProcessParametersWow64;
            ULONG CurrentParameterFlags;
            ULONGLONG PebAddressNative;
            ULONG PebAddressWow64;
            ULONGLONG ManifestAddress;
            ULONG ManifestSize;
        } Success;
    } u;
} CREATE_INFO;

enum { GOOD, NO_INFO, BAD_SIZE, NO_IMAGE, NOT_NORMALIZED, SUSPENDED };

static HANDLE process, thread;
static struct {
    HANDLE Process, Thread;
} cid;
static CREATE_INFO info;

static NTSTATUS create(const WCHAR *path, const WCHAR *line, int variant, HANDLE *inherited, int count) {
    WCHAR nt_path[MAX_PATH + 8];
    swprintf(nt_path, MAX_PATH + 8, L"\\??\\%ls", path);
    UNICODE_STRING image, cmd;
    us(&image, nt_path);
    us(&cmd, line);
    void *params = NULL;
    if (pRtlCreateProcessParametersEx(&params, &image, NULL, NULL, &cmd, NULL, NULL, NULL, NULL, NULL,
                                      variant == NOT_NORMALIZED ? 0 : 1) < 0)
        return 0xDEAD;
    memset(&info, 0, sizeof info);
    memset(&cid, 0, sizeof cid);
    info.Size = variant == BAD_SIZE ? sizeof info - 8 : sizeof info;
    PS_LIST list = {.TotalLength = sizeof(SIZE_T)};
    int n = 0;
    if (variant != NO_IMAGE)
        list.Attributes[n++] = (PS_ATTR){0x20005, image.Length, nt_path, NULL};
    list.Attributes[n++] = (PS_ATTR){0x10003, sizeof cid, &cid, NULL};
    if (count)
        list.Attributes[n++] = (PS_ATTR){0x2000B, count * sizeof(HANDLE), inherited, NULL};
    list.TotalLength += n * sizeof(PS_ATTR);
    process = thread = NULL;
    return pNtCreateUserProcess(&process, &thread, MAXIMUM_ALLOWED, MAXIMUM_ALLOWED, NULL, NULL, 4,
                                variant == SUSPENDED, params, variant == NO_INFO ? NULL : &info, &list);
}

static DWORD ended(void) {
    DWORD code = 0xDEAD;
    if (WaitForSingleObject(process, 20000) == WAIT_OBJECT_0)
        GetExitCodeProcess(process, &code);
    else
        TerminateProcess(process, 0xDEAD);
    CloseHandle(process);
    CloseHandle(thread);
    return code;
}

static void processes(void) {
    WCHAR self[MAX_PATH], line[MAX_PATH + 64];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE listed = CreateEventW(&sa, TRUE, FALSE, NULL), unlisted = CreateEventW(&sa, TRUE, FALSE, NULL);
    swprintf(line, MAX_PATH + 64, L"\"%ls\" child %lu %lu", self, (unsigned long)(ULONG_PTR)listed,
             (unsigned long)(ULONG_PTR)unlisted);
    status("process create", create(self, line, GOOD, &listed, 1), 0);
    check("process state", info.Size == sizeof info && info.State == 6);
    check("process handles", process && thread);
    check("process client id", (ULONG_PTR)cid.Process == GetProcessId(process) &&
                                   (ULONG_PTR)cid.Thread == GetThreadId(thread));
    BOOL mine = 0, its = 1;
    IsWow64Process(GetCurrentProcess(), &mine);
    IsWow64Process(process, &its);
    check("process width", mine == its);
    check("process exit code", ended() == 0x42);
    check("process inherits what the list names",
          WaitForSingleObject(listed, 0) == WAIT_OBJECT_0 && WaitForSingleObject(unlisted, 0) == WAIT_TIMEOUT);

    ResetEvent(listed);
    status("process create suspended", create(self, line, SUSPENDED, &listed, 1), 0);
    check("process waits", WaitForSingleObject(process, 300) == WAIT_TIMEOUT &&
                               WaitForSingleObject(listed, 0) == WAIT_TIMEOUT);
    check("process resumes", ResumeThread(thread) == 1 && ended() == 0x42);

    // A DLL is a process's image as well (D991): System32's for the width
    // that asks. How long its process lives after its DllMain is Windows'
    // own matter.
    WCHAR dll[MAX_PATH];
    GetSystemDirectoryW(dll, MAX_PATH);
    wcscat(dll, L"\\version.dll");
    status("process of a dll", create(dll, dll, GOOD, NULL, 0), 0);
    its = !mine;
    IsWow64Process(process, &its);
    check("process of a dll width", mine == its);
    DWORD wait = WaitForSingleObject(process, 3000);
    printf("observe process of a dll: %s\n", wait == WAIT_OBJECT_0 ? "ended" : "running");
    TerminateProcess(process, 1);
    ended();

    status("process no create info", create(self, line, NO_INFO, NULL, 0), 0xC0000005);
    status("process create info size", create(self, line, BAD_SIZE, NULL, 0), 0xC000000D);
    check("process create info untouched", info.State == 0 && !process && !thread && !cid.Process);
    status("process no image name", create(self, line, NO_IMAGE, NULL, 0), 0xC000000D);
    status("process not normalized", create(self, line, NOT_NORMALIZED, NULL, 0), 0xC000000D);
    CloseHandle(listed);
    CloseHandle(unlisted);
}

int main(int argc, char **argv) {
    if (argc == 4) {
        SetEvent((HANDLE)(ULONG_PTR)strtoul(argv[2], NULL, 10));
        SetEvent((HANDLE)(ULONG_PTR)strtoul(argv[3], NULL, 10));
        return 0x42;
    }
    setvbuf(stdout, NULL, _IONBF, 0);
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
#define GET(name)                                                                                                      \
    p##name = (name##_t)(void *)GetProcAddress(ntdll, #name);                                                          \
    if (!p##name) {                                                                                                    \
        printf(#name ": FAIL missing\n");                                                                              \
        return 1;                                                                                                      \
    }
    GET(NtSetTimerEx)
    GET(NtOpenDirectoryObject)
    GET(NtQueryDirectoryObject)
    GET(NtQueryOpenSubKeysEx)
    GET(NtQueryVirtualMemory)
    GET(NtQuerySection)
    GET(NtNotifyChangeMultipleKeys)
    GET(NtCreateUserProcess)
    GET(RtlCreateProcessParametersEx)
    printf("create info size: %s\n", sizeof(CREATE_INFO) == (sizeof(void *) == 8 ? 0x58 : 0x48) ? "ok" : "FAIL");
    timers();
    directories();
    subkeys();
    memory();
    processes();
    printf("fails: %d\n", fails);
    return fails != 0;
}
