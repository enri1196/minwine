// level: crt
//
// M11 (D1029): ntdll's system call exports have the shape of Windows x64
// stubs, and the number a stub loads is the one a raw `syscall` answers to
// (D953). The program reads ntdll's export table and checks, for every Zw*
// export (forwarders skipped):
//
//   stubs.shape            the stub begins 4C 8B D1 B8 (mov r10, rcx;
//                          mov eax, imm32)
//   stubs.number           the imm32 is the export's position among the
//                          Zw* exports in address order
//   stubs.aligned          the stub is 32-byte aligned
//   stubs.syscall_at_12    0F 05 C3 (syscall; ret) at +0x12 and CD 2E C3
//                          (int 0x2E; ret) at +0x15
//   stubs.nt_same_address  the Nt* name is at the same address
//
// Then, with the number read from the stub bytes, as a program that parses
// stub prologues gets it, it makes the call three ways and checks that each
// returns what the export returns: through a `syscall` of its own
// (direct.*), and by jumping to the stub's own `syscall` at +0x12 with EAX
// and R10 set (indirect.*). The calls: ZwClose of an invalid handle,
// ZwWaitForSingleObject of a signalled event, and
// ZwQueryInformationProcess(ProcessBasicInformation) of the process.
//
// Self-checking (oracle = no): Wine's ntdll has neither minwine's numbers
// nor its stubs. Prints "<check>: ok" or "FAIL <check>" lines (no address,
// number or handle) and exits with the failure count.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef LONG NTSTATUS_;
typedef NTSTATUS_(NTAPI *raw_fn)(ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR,
                                 ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR);

#define STATUS_INVALID_HANDLE_ ((NTSTATUS_)0xC0000008)

static int failures;
static HMODULE ntdll;
static raw_fn direct, indirect;

static void verify(const char *label, int ok) {
    if (ok) {
        printf("%s: ok\n", label);
    } else {
        printf("FAIL %s\n", label);
        failures++;
    }
}

typedef struct {
    DWORD rva;
    const char *name;
} ZW;

static int by_rva(const void *a, const void *b) {
    DWORD x = ((const ZW *)a)->rva, y = ((const ZW *)b)->rva;
    return x < y ? -1 : x > y;
}

static ZW zw[4096];
static int zw_count;

static void list_zw(void) {
    BYTE *base = (BYTE *)ntdll;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    IMAGE_EXPORT_DIRECTORY *e = (IMAGE_EXPORT_DIRECTORY *)(base + d.VirtualAddress);
    DWORD *names = (DWORD *)(base + e->AddressOfNames);
    WORD *ordinals = (WORD *)(base + e->AddressOfNameOrdinals);
    DWORD *functions = (DWORD *)(base + e->AddressOfFunctions);
    for (DWORD i = 0; i < e->NumberOfNames && zw_count < 4096; i++) {
        const char *n = (const char *)(base + names[i]);
        DWORD rva = functions[ordinals[i]];
        if (n[0] == 'Z' && n[1] == 'w' && !(rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size)) {
            zw[zw_count].rva = rva;
            zw[zw_count].name = n;
            zw_count++;
        }
    }
    qsort(zw, zw_count, sizeof zw[0], by_rva);
}

static void check_stubs(void) {
    static const BYTE head[4] = {0x4C, 0x8B, 0xD1, 0xB8};
    static const BYTE tail[6] = {0x0F, 0x05, 0xC3, 0xCD, 0x2E, 0xC3};
    int shape = 1, number = 1, aligned = 1, syscall_at = 1, same = 1;
    for (int i = 0; i < zw_count; i++) {
        const BYTE *p = (const BYTE *)ntdll + zw[i].rva;
        char nt[256];
        DWORD n;
        memcpy(&n, p + 4, 4);
        if (memcmp(p, head, sizeof head)) {
            shape = 0;
            printf("shape differs: %s\n", zw[i].name);
        } else if (n != (DWORD)i) {
            number = 0;
            printf("number differs: %s\n", zw[i].name);
        }
        if (zw[i].rva % 32) {
            aligned = 0;
            printf("not aligned: %s\n", zw[i].name);
        }
        if (memcmp(p + 0x12, tail, sizeof tail)) {
            syscall_at = 0;
            printf("no syscall at +0x12: %s\n", zw[i].name);
        }
        snprintf(nt, sizeof nt, "Nt%s", zw[i].name + 2);
        if ((const BYTE *)GetProcAddress(ntdll, nt) != p) {
            same = 0;
            printf("Nt* elsewhere: %s\n", zw[i].name);
        }
    }
    verify("stubs.present", zw_count > 0);
    verify("stubs.shape", shape);
    verify("stubs.number", number);
    verify("stubs.aligned", aligned);
    verify("stubs.syscall_at_12", syscall_at);
    verify("stubs.nt_same_address", same);
}

// A raw call by a number of the caller's: the twelfth argument slot.
static void make_stubs(void) {
    static const BYTE own[] = {
        0x4C, 0x8B, 0xD1, // mov r10, rcx
        0x8B, 0x44, 0x24, 0x60, // mov eax, [rsp + 0x60]
        0x0F, 0x05, // syscall
        0xC3, // ret
    };
    // The same, but through ntdll's own `syscall; ret` (the eleventh slot):
    // the `ret` there returns to this stub's caller.
    static const BYTE through[] = {
        0x4C, 0x8B, 0xD1, // mov r10, rcx
        0x8B, 0x44, 0x24, 0x60, // mov eax, [rsp + 0x60]
        0x4C, 0x8B, 0x5C, 0x24, 0x58, // mov r11, [rsp + 0x58]
        0x41, 0xFF, 0xE3, // jmp r11
    };
    BYTE *p = VirtualAlloc(NULL, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    memcpy(p, own, sizeof own);
    memcpy(p + 0x40, through, sizeof through);
    FlushInstructionCache(GetCurrentProcess(), p, 0x1000);
    direct = (raw_fn)p;
    indirect = (raw_fn)(p + 0x40);
}

// The number in the stub of `name`, read as a prologue parser reads it.
static ULONG_PTR number_in_stub(const char *name) {
    const BYTE *p = (const BYTE *)GetProcAddress(ntdll, name);
    DWORD n = 0xFFF;
    if (p && p[0] == 0x4C && p[1] == 0x8B && p[2] == 0xD1 && p[3] == 0xB8)
        memcpy(&n, p + 4, 4);
    return n;
}

static ULONG_PTR syscall_of(const char *name) {
    return (ULONG_PTR)GetProcAddress(ntdll, name) + 0x12;
}

#define RAW(f, name, a1, a2, a3, a4, a5)                                                                             \
    f((ULONG_PTR)(a1), (ULONG_PTR)(a2), (ULONG_PTR)(a3), (ULONG_PTR)(a4), (ULONG_PTR)(a5), 0, 0, 0, 0, 0,            \
      syscall_of(name), number_in_stub(name))

typedef struct {
    NTSTATUS_ ExitStatus;
    PVOID PebBaseAddress;
    ULONG_PTR AffinityMask;
    LONG BasePriority;
    ULONG_PTR UniqueProcessId;
    ULONG_PTR InheritedFromUniqueProcessId;
} PBI;

int main(void) {
    ntdll = GetModuleHandleW(L"ntdll.dll");
    list_zw();
    check_stubs();
    make_stubs();

    typedef NTSTATUS_(NTAPI * close_fn)(HANDLE);
    close_fn close = (close_fn)GetProcAddress(ntdll, "ZwClose");
    NTSTATUS_ want = close((HANDLE)0x1234);
    verify("close.export", want == STATUS_INVALID_HANDLE_);
    verify("close.direct", RAW(direct, "ZwClose", 0x1234, 0, 0, 0, 0) == want);
    verify("close.indirect", RAW(indirect, "ZwClose", 0x1234, 0, 0, 0, 0) == want);

    typedef NTSTATUS_(NTAPI * wait_fn)(HANDLE, BOOLEAN, PLARGE_INTEGER);
    wait_fn wait = (wait_fn)GetProcAddress(ntdll, "ZwWaitForSingleObject");
    HANDLE ev = CreateEventW(NULL, TRUE, TRUE, NULL);
    verify("wait.export", wait(ev, FALSE, NULL) == 0);
    verify("wait.direct", RAW(direct, "ZwWaitForSingleObject", ev, 0, 0, 0, 0) == 0);
    verify("wait.indirect", RAW(indirect, "ZwWaitForSingleObject", ev, 0, 0, 0, 0) == 0);
    CloseHandle(ev);

    typedef NTSTATUS_(NTAPI * query_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);
    query_fn query = (query_fn)GetProcAddress(ntdll, "ZwQueryInformationProcess");
    PBI a, b, c;
    ULONG la = 0, lb = 0, lc = 0;
    memset(&a, 0, sizeof a);
    memset(&b, 0xAA, sizeof b);
    memset(&c, 0x55, sizeof c);
    NTSTATUS_ s = query((HANDLE)-1, 0, &a, sizeof a, &la);
    verify("query.export", s == 0 && a.UniqueProcessId == GetCurrentProcessId());
    s = (NTSTATUS_)RAW(direct, "ZwQueryInformationProcess", -1, 0, &b, sizeof b, &lb);
    verify("query.direct", s == 0 && lb == la && b.UniqueProcessId == a.UniqueProcessId &&
                               b.PebBaseAddress == a.PebBaseAddress);
    s = (NTSTATUS_)RAW(indirect, "ZwQueryInformationProcess", -1, 0, &c, sizeof c, &lc);
    verify("query.indirect", s == 0 && lc == la && c.UniqueProcessId == a.UniqueProcessId &&
                                 c.PebBaseAddress == a.PebBaseAddress);

    printf("failures: %d\n", failures);
    return failures;
}
