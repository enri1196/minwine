// Shared by the `ntdll-only` test programs (plan §3.2): the NT prototypes
// they use and output helpers. No CRT and no headers: the programs link
// with -nostdlib -lntdll, so everything they import is listed here.
//
// Keep stack frames under 4 KiB (there is no __chkstk without a CRT) and
// build with -ffreestanding -fno-builtin so the compiler does not call
// memset/memcpy, which ntdll does not export.

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
typedef long long i64;
typedef int NTSTATUS;
typedef void *HANDLE;
typedef u8 BOOLEAN;

typedef struct {
    u16 Length, MaximumLength;
    u16 *Buffer;
} UNICODE_STRING;

typedef struct {
    u16 Length, MaximumLength;
    char *Buffer;
} STRING;

typedef struct {
    NTSTATUS Status;
    u64 Information;
} IO_STATUS_BLOCK;

typedef struct {
    u32 Length;
    HANDLE RootDirectory;
    UNICODE_STRING *ObjectName;
    u32 Attributes;
    void *SecurityDescriptor, *SecurityQualityOfService;
} OBJECT_ATTRIBUTES;

#define NTAPI __stdcall
#define IMPORT __declspec(dllimport)

IMPORT NTSTATUS NTAPI NtWriteFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, const void *, u32, i64 *, u32 *);
IMPORT NTSTATUS NTAPI NtReadFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, u32, i64 *, u32 *);
IMPORT NTSTATUS NTAPI NtCreateFile(HANDLE *, u32, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, i64 *, u32, u32, u32, u32,
                                   void *, u32);
IMPORT NTSTATUS NTAPI NtOpenFile(HANDLE *, u32, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, u32, u32);
IMPORT NTSTATUS NTAPI NtClose(HANDLE);
IMPORT NTSTATUS NTAPI NtQueryInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI NtSetInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI NtQueryInformationProcess(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtQuerySystemInformation(u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtAllocateVirtualMemory(HANDLE, void **, u64, u64 *, u32, u32);
IMPORT NTSTATUS NTAPI NtFreeVirtualMemory(HANDLE, void **, u64 *, u32);
IMPORT NTSTATUS NTAPI NtProtectVirtualMemory(HANDLE, void **, u64 *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtQueryVirtualMemory(HANDLE, void *, u32, void *, u64, u64 *);
IMPORT NTSTATUS NTAPI NtTerminateProcess(HANDLE, NTSTATUS);
IMPORT NTSTATUS NTAPI LdrLoadDll(u16 *, u32 *, UNICODE_STRING *, void **);
IMPORT NTSTATUS NTAPI LdrGetDllHandle(u16 *, u32 *, UNICODE_STRING *, void **);
IMPORT NTSTATUS NTAPI LdrGetProcedureAddress(void *, STRING *, u32, void **);
IMPORT void NTAPI RtlInitUnicodeString(UNICODE_STRING *, const u16 *);
IMPORT void NTAPI RtlInitAnsiString(STRING *, const char *);

#define CURRENT_PROCESS ((HANDLE)(i64)-1)

static u64 gs_read(u32 off) {
    u64 v;
    __asm__ volatile("movq %%gs:(%1), %0" : "=r"(v) : "r"((u64)off));
    return v;
}

__attribute__((unused)) static char *teb(void) { return (char *)gs_read(0x30); }
static char *peb(void) { return (char *)gs_read(0x60); }
static char *params(void) { return *(char **)(peb() + 0x20); }
static HANDLE std_handle(int i) { return *(HANDLE *)(params() + 0x20 + 8 * i); }

static void out_n(const char *s, u32 n) {
    IO_STATUS_BLOCK io;
    NtWriteFile(std_handle(1), 0, 0, 0, &io, s, n, 0, 0);
}

static void out(const char *s) {
    u32 n = 0;
    while (s[n])
        n++;
    out_n(s, n);
}

__attribute__((unused)) static void hex(u64 v) {
    char b[18];
    int n = 0;
    b[n++] = '0';
    b[n++] = 'x';
    int started = 0;
    for (int i = 15; i >= 0; i--) {
        int d = (v >> (4 * i)) & 15;
        if (d || started || i == 0) {
            b[n++] = "0123456789abcdef"[d];
            started = 1;
        }
    }
    out_n(b, n);
}

__attribute__((unused)) static void dec(i64 v) {
    char b[24];
    int n = 24;
    u64 u = v < 0 ? (u64)-v : (u64)v;
    do {
        b[--n] = '0' + u % 10;
        u /= 10;
    } while (u);
    if (v < 0)
        b[--n] = '-';
    out_n(b + n, 24 - n);
}

/// `label value\n` with the value in hex.
__attribute__((unused)) static void show(const char *label, u64 v) {
    out(label);
    out(" ");
    hex(v);
    out("\n");
}

/// `label yes|no\n`.
__attribute__((unused)) static void check(const char *label, int ok) {
    out(label);
    out(ok ? " yes\n" : " no\n");
}

__attribute__((unused)) static void attrs(OBJECT_ATTRIBUTES *oa, UNICODE_STRING *name, HANDLE root) {
    oa->Length = sizeof *oa;
    oa->RootDirectory = root;
    oa->ObjectName = name;
    oa->Attributes = 0x40; // OBJ_CASE_INSENSITIVE
    oa->SecurityDescriptor = 0;
    oa->SecurityQualityOfService = 0;
}

// M6: synchronization objects, waits and threads.
typedef struct {
    HANDLE UniqueProcess, UniqueThread;
} CLIENT_ID;
IMPORT NTSTATUS NTAPI NtCreateEvent(HANDLE *, u32, OBJECT_ATTRIBUTES *, u32, BOOLEAN);
IMPORT NTSTATUS NTAPI NtOpenEvent(HANDLE *, u32, OBJECT_ATTRIBUTES *);
IMPORT NTSTATUS NTAPI NtSetEvent(HANDLE, int *);
IMPORT NTSTATUS NTAPI NtResetEvent(HANDLE, int *);
IMPORT NTSTATUS NTAPI NtClearEvent(HANDLE);
IMPORT NTSTATUS NTAPI NtPulseEvent(HANDLE, int *);
IMPORT NTSTATUS NTAPI NtQueryEvent(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtCreateMutant(HANDLE *, u32, OBJECT_ATTRIBUTES *, BOOLEAN);
IMPORT NTSTATUS NTAPI NtReleaseMutant(HANDLE, int *);
IMPORT NTSTATUS NTAPI NtQueryMutant(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtCreateSemaphore(HANDLE *, u32, OBJECT_ATTRIBUTES *, int, int);
IMPORT NTSTATUS NTAPI NtOpenSemaphore(HANDLE *, u32, OBJECT_ATTRIBUTES *);
IMPORT NTSTATUS NTAPI NtReleaseSemaphore(HANDLE, int, int *);
IMPORT NTSTATUS NTAPI NtQuerySemaphore(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtWaitForSingleObject(HANDLE, BOOLEAN, i64 *);
IMPORT NTSTATUS NTAPI NtWaitForMultipleObjects(u32, HANDLE *, u32, BOOLEAN, i64 *);
IMPORT NTSTATUS NTAPI NtSignalAndWaitForSingleObject(HANDLE, HANDLE, BOOLEAN, i64 *);
IMPORT NTSTATUS NTAPI NtDelayExecution(BOOLEAN, i64 *);
IMPORT NTSTATUS NTAPI NtYieldExecution(void);
IMPORT NTSTATUS NTAPI NtCreateThreadEx(HANDLE *, u32, OBJECT_ATTRIBUTES *, HANDLE, void *, void *, u32, u64, u64, u64,
                                       void *);
IMPORT NTSTATUS NTAPI NtTerminateThread(HANDLE, NTSTATUS);
IMPORT NTSTATUS NTAPI NtResumeThread(HANDLE, u32 *);
IMPORT NTSTATUS NTAPI NtOpenThread(HANDLE *, u32, OBJECT_ATTRIBUTES *, CLIENT_ID *);
IMPORT NTSTATUS NTAPI NtQueryInformationThread(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtSetInformationThread(HANDLE, u32, void *, u32);
IMPORT NTSTATUS NTAPI NtWaitForAlertByThreadId(void *, i64 *);
IMPORT NTSTATUS NTAPI NtAlertThreadByThreadId(HANDLE);
IMPORT NTSTATUS NTAPI RtlWaitOnAddress(const void *, const void *, u64, i64 *);
IMPORT void NTAPI RtlWakeAddressSingle(const void *);
IMPORT void NTAPI RtlWakeAddressAll(const void *);
IMPORT void NTAPI RtlExitUserThread(NTSTATUS);
IMPORT NTSTATUS NTAPI RtlCreateUserThread(HANDLE, void *, BOOLEAN, u32, u64, u64, void *, void *, HANDLE *, CLIENT_ID *);

#define CURRENT_THREAD ((HANDLE)(i64)-2)
