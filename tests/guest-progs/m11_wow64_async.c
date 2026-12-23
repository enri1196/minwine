// level: kernel32-only
// arch: x86
// link: advapi32
//
// M11 WoW64 slice 4 (D1117): I/O that completes after the call that started
// it, from 32-bit code, and the calls that slice 2 left unconverted.
// Self-checking against documented Windows behaviour (the case has
// `oracle = no`): it prints "FAIL <check>" for each check that does not hold
// and exits with the number of failures.
//
//   pipe     an overlapped read of a named pipe that pends: its 8-byte
//            status block is written when the data comes, whatever other
//            calls ran since, and nothing past it
//   cancel   CancelIoEx of one of two pended reads, by its OVERLAPPED
//   port     a pended read's completion packet
//   job      JOBOBJECT_EXTENDED_LIMIT_INFORMATION (112 bytes)
//   cpu      GetLogicalProcessorInformationEx's 44, 52 and 76-byte records,
//            and GetLogicalProcessorInformation's 24-byte ones
//   token    OpenThreadToken without one, IsProcessInJob, ReadProcessMemory

#define _WIN32_WINNT 0x0A00
#include <windows.h>

static int failures;

static void out(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, 0);
}

static void check(const char *name, BOOL ok) {
    if (!ok) {
        out("FAIL ");
        out(name);
        out("\r\n");
        failures++;
    }
}

// No CRT: the compiler's own calls.
void *memset(void *p, int c, size_t n) {
    volatile BYTE *b = p;
    while (n--) {
        *b++ = (BYTE)c;
    }
    return p;
}

#define PIPE L"\\\\.\\pipe\\m11_wow64_async"

static HANDLE server, client;

// Calls that use the thread's conversion area.
static void stir(void) {
    for (int i = 0; i < 32; i++) {
        LARGE_INTEGER t;
        WCHAR path[MAX_PATH];
        QueryPerformanceCounter(&t);
        GetFileAttributesW(L"C:\\Windows\\System32\\ntdll.dll");
        GetModuleFileNameW(0, path, MAX_PATH);
        CloseHandle(CreateEventW(0, TRUE, FALSE, L"m11-wow64-async"));
    }
}

struct guarded {
    DWORD before;
    OVERLAPPED ov;
    DWORD after[4];
};

static BOOL intact(const struct guarded *g) {
    return g->before == 0x11111111 && g->after[0] == 0x11111111 && g->after[1] == 0x11111111 &&
           g->after[2] == 0x11111111 && g->after[3] == 0x11111111;
}

static void arm(struct guarded *g) {
    memset(g, 0x11, sizeof *g);
    memset(&g->ov, 0, sizeof g->ov);
    g->ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
}

static void pipes(void) {
    server = CreateNamedPipeW(PIPE, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0, 0);
    client = CreateFileW(PIPE, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    check("pipe.open", server != INVALID_HANDLE_VALUE && client != INVALID_HANDLE_VALUE);
    struct guarded a;
    arm(&a);
    char buf[16];
    memset(buf, 0, sizeof buf);
    SetLastError(0);
    check("pipe.pends", sizeof a.ov == 20 && !ReadFile(server, buf, sizeof buf, 0, &a.ov) &&
                            GetLastError() == ERROR_IO_PENDING);
    check("pipe.pending_status", a.ov.Internal == 0x103 && !HasOverlappedIoCompleted(&a.ov));
    stir();
    DWORD n = 0;
    check("pipe.write", WriteFile(client, "hello", 5, &n, 0) && n == 5);
    check("pipe.wait", WaitForSingleObject(a.ov.hEvent, 5000) == WAIT_OBJECT_0);
    check("pipe.status", a.ov.Internal == 0 && a.ov.InternalHigh == 5 && a.ov.Offset == 0);
    check("pipe.result", GetOverlappedResult(server, &a.ov, &n, FALSE) && n == 5 && lstrcmpA(buf, "hello") == 0);
    check("pipe.guards", intact(&a));
    CloseHandle(a.ov.hEvent);
}

static void cancels(void) {
    struct guarded a, b;
    char x[4], y[4];
    arm(&a);
    arm(&b);
    check("cancel.pend", !ReadFile(server, x, 4, 0, &a.ov) && GetLastError() == ERROR_IO_PENDING &&
                             !ReadFile(server, y, 4, 0, &b.ov) && GetLastError() == ERROR_IO_PENDING);
    OVERLAPPED other;
    memset(&other, 0, sizeof other);
    SetLastError(0);
    check("cancel.unknown", !CancelIoEx(server, &other) && GetLastError() == ERROR_NOT_FOUND);
    check("cancel.first", CancelIoEx(server, &a.ov));
    DWORD n = 77;
    SetLastError(0);
    check("cancel.result", !GetOverlappedResult(server, &a.ov, &n, TRUE) && GetLastError() == ERROR_OPERATION_ABORTED);
    check("cancel.other_stays", WaitForSingleObject(b.ov.hEvent, 0) == WAIT_TIMEOUT);
    check("cancel.other_reads", WriteFile(client, "abcd", 4, &n, 0) && GetOverlappedResult(server, &b.ov, &n, TRUE) &&
                                    n == 4 && y[0] == 'a' && y[3] == 'd');
    check("cancel.guards", intact(&a) && intact(&b));
    CloseHandle(a.ov.hEvent);
    CloseHandle(b.ov.hEvent);
}

static void ports(void) {
    HANDLE port = CreateIoCompletionPort(server, 0, 0x87654321, 1);
    check("port.create", port != 0);
    struct guarded a;
    char x[8];
    memset(&a, 0x11, sizeof a);
    memset(&a.ov, 0, sizeof a.ov);
    check("port.pend", !ReadFile(server, x, 8, 0, &a.ov) && GetLastError() == ERROR_IO_PENDING);
    stir();
    DWORD n = 0;
    check("port.write", WriteFile(client, "xyz", 3, &n, 0));
    ULONG_PTR key = 0;
    OVERLAPPED *got = 0;
    n = 0;
    check("port.packet", GetQueuedCompletionStatus(port, &n, &key, &got, 5000) && n == 3 && key == 0x87654321 &&
                             got == &a.ov && a.ov.InternalHigh == 3 && intact(&a));
    OVERLAPPED_ENTRY e[2];
    ULONG count = 0;
    check("port.post", PostQueuedCompletionStatus(port, 9, 0xFFFFFFFF, &a.ov) &&
                           GetQueuedCompletionStatusEx(port, e, 2, &count, 5000, FALSE) && count == 1 &&
                           sizeof e[0] == 16 && e[0].lpCompletionKey == 0xFFFFFFFF && e[0].lpOverlapped == &a.ov &&
                           e[0].dwNumberOfBytesTransferred == 9);
    CloseHandle(port);
}

static void jobs(void) {
    HANDLE job = CreateJobObjectW(0, 0);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION in, got;
    memset(&in, 0, sizeof in);
    memset(&got, 0xEE, sizeof got);
    in.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    in.BasicLimitInformation.ActiveProcessLimit = 7;
    in.ProcessMemoryLimit = 0x90000000;
    check("job.set", sizeof in == 112 &&
                         SetInformationJobObject(job, JobObjectExtendedLimitInformation, &in, sizeof in));
    DWORD n = 0;
    check("job.query", QueryInformationJobObject(job, JobObjectExtendedLimitInformation, &got, sizeof got, &n) &&
                           n == sizeof got && got.BasicLimitInformation.LimitFlags == in.BasicLimitInformation.LimitFlags &&
                           got.BasicLimitInformation.ActiveProcessLimit == 7 && got.ProcessMemoryLimit == 0x90000000);
    BOOL in_job = 5;
    check("job.member", IsProcessInJob(GetCurrentProcess(), job, &in_job) && !in_job);
    CloseHandle(job);
}

static void cpus(void) {
    static BYTE buf[0x8000];
    DWORD n = 0;
    SetLastError(0);
    check("cpu.size", !GetLogicalProcessorInformationEx(RelationAll, 0, &n) &&
                          GetLastError() == ERROR_INSUFFICIENT_BUFFER && n != 0 && n <= sizeof buf);
    DWORD want = n;
    check("cpu.all", GetLogicalProcessorInformationEx(RelationAll, (void *)buf, &n) && n == want);
    DWORD_PTR cores = 0, group = 0;
    BOOL sizes = TRUE;
    DWORD at = 0;
    while (at < n) {
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX *r = (void *)(buf + at);
        if (r->Relationship == RelationProcessorCore) {
            sizes &= r->Size == 44 && r->Processor.GroupCount == 1;
            cores |= r->Processor.GroupMask[0].Mask;
        } else if (r->Relationship == RelationCache) {
            sizes &= r->Size == 52 && r->Cache.LineSize != 0;
        } else if (r->Relationship == RelationGroup) {
            sizes &= r->Size == 76;
            group = r->Group.GroupInfo[0].ActiveProcessorMask;
        }
        if (!r->Size) {
            break;
        }
        at += r->Size;
    }
    check("cpu.records", sizes && at == n);
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    check("cpu.masks", cores != 0 && cores == group && cores == si.dwActiveProcessorMask);
    n = sizeof buf;
    check("cpu.old", GetLogicalProcessorInformation((void *)buf, &n) && n % 24 == 0 &&
                         sizeof(SYSTEM_LOGICAL_PROCESSOR_INFORMATION) == 24);
}

static void tokens(void) {
    HANDLE t = 0;
    SetLastError(0);
    check("token.none", !OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t) &&
                            GetLastError() == ERROR_NO_TOKEN);
    DWORD v = 0x89ABCDEF, got = 0;
    SIZE_T n[2] = {0, 0x22222222};
    check("token.read_memory", ReadProcessMemory(GetCurrentProcess(), &v, &got, 4, &n[0]) && got == v && n[0] == 4 &&
                                   n[1] == 0x22222222);
}

void entry(void) {
    pipes();
    cancels();
    ports();
    jobs();
    cpus();
    tokens();
    CloseHandle(client);
    CloseHandle(server);
    ExitProcess(failures);
}
