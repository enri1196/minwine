// level: crt
//
// M11 (D1011): a raw `syscall` is not affected by a patch of the ntdll
// export its number names, as on Windows, where the instruction enters the
// kernel. The program numbers ntdll's Zw* exports by address as the PS PC
// SDK packer does (D953), overwrites the first bytes of an export with
// `mov eax, 0xC0000022; ret`, as the packer's hooks overwrite them, and
// checks that the export now answers STATUS_ACCESS_DENIED while the raw
// call still reaches the service:
//
//   close.*    NtClose, one gate call: an invalid handle
//   wait.*     NtWaitForSingleObject, which has logic in ntdll: a
//              signalled event
//   protect.*  NtProtectVirtualMemory, a Local call: a committed page
//
// Each patch is undone after its check. Self-checking (oracle = no): Wine
// numbers raw syscalls its own way. Prints "<check>: ok" or "FAIL <check>"
// lines (no address or handle) and exits with the failure count.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef LONG NTSTATUS_;
typedef NTSTATUS_(NTAPI *raw_fn)(ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR,
                                 ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR);

#define STATUS_ACCESS_DENIED_ ((NTSTATUS_)0xC0000022)
#define STATUS_INVALID_HANDLE_ ((NTSTATUS_)0xC0000008)

static int failures;
static raw_fn raw;
static HMODULE ntdll;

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

static void number_calls(void) {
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

static ULONG_PTR number_of(const char *name) {
    for (int i = 0; i < zw_count; i++) {
        if (!strcmp(zw[i].name, name))
            return (ULONG_PTR)i;
    }
    return 0xFFF;
}

static void make_stub(void) {
    static const BYTE code[] = {
        0x4C, 0x8B, 0xD1, // mov r10, rcx
        0x8B, 0x44, 0x24, 0x60, // mov eax, [rsp + 0x60]
        0x0F, 0x05, // syscall
        0xC3, // ret
    };
    BYTE *p = VirtualAlloc(NULL, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    memcpy(p, code, sizeof code);
    FlushInstructionCache(GetCurrentProcess(), p, sizeof code);
    raw = (raw_fn)p;
}

static BYTE saved[6];

// The packer's kind of hook: the export's first bytes replaced.
static void patch(BYTE *f, int on) {
    static const BYTE deny[6] = {0xB8, 0x22, 0x00, 0x00, 0xC0, 0xC3}; // mov eax, 0xC0000022; ret
    DWORD old;
    VirtualProtect(f, sizeof deny, PAGE_EXECUTE_READWRITE, &old);
    if (on) {
        memcpy(saved, f, sizeof saved);
        memcpy(f, deny, sizeof deny);
    } else {
        memcpy(f, saved, sizeof saved);
    }
    VirtualProtect(f, sizeof deny, old, &old);
    FlushInstructionCache(GetCurrentProcess(), f, sizeof deny);
}

#define R(nr, a1, a2, a3, a4, a5) raw((ULONG_PTR)(a1), (ULONG_PTR)(a2), (ULONG_PTR)(a3), (ULONG_PTR)(a4), \
                                      (ULONG_PTR)(a5), 0, 0, 0, 0, 0, 0, (nr))

int main(void) {
    ntdll = GetModuleHandleW(L"ntdll.dll");
    number_calls();
    make_stub();

    typedef NTSTATUS_(NTAPI * close_fn)(HANDLE);
    BYTE *close = (BYTE *)GetProcAddress(ntdll, "NtClose");
    patch(close, 1);
    verify("close.export_patched", ((close_fn)close)((HANDLE)0x1234) == STATUS_ACCESS_DENIED_);
    verify("close.raw_reaches_service", R(number_of("ZwClose"), 0x1234, 0, 0, 0, 0) == STATUS_INVALID_HANDLE_);
    patch(close, 0);

    typedef NTSTATUS_(NTAPI * wait_fn)(HANDLE, BOOLEAN, PLARGE_INTEGER);
    BYTE *wait = (BYTE *)GetProcAddress(ntdll, "NtWaitForSingleObject");
    HANDLE ev = CreateEventW(NULL, TRUE, TRUE, NULL);
    patch(wait, 1);
    verify("wait.export_patched", ((wait_fn)wait)(ev, FALSE, NULL) == STATUS_ACCESS_DENIED_);
    NTSTATUS_ w = R(number_of("ZwWaitForSingleObject"), ev, 0, 0, 0, 0);
    verify("wait.raw_reaches_service", w == 0);
    if (w != 0)
        printf("wait.raw_status: 0x%08lX\n", (unsigned long)w);
    patch(wait, 0);
    CloseHandle(ev);

    typedef NTSTATUS_(NTAPI * protect_fn)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG *);
    BYTE *protect = (BYTE *)GetProcAddress(ntdll, "NtProtectVirtualMemory");
    void *page = VirtualAlloc(NULL, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    PVOID base = page;
    SIZE_T size = 0x1000;
    ULONG old = 0;
    patch(protect, 1);
    verify("protect.export_patched",
           ((protect_fn)protect)(GetCurrentProcess(), &base, &size, PAGE_READONLY, &old) == STATUS_ACCESS_DENIED_);
    NTSTATUS_ s = R(number_of("ZwProtectVirtualMemory"), (HANDLE)-1, &base, &size, PAGE_READONLY, &old);
    patch(protect, 0);
    verify("protect.raw_reaches_service", s == 0 && old == PAGE_READWRITE);
    VirtualFree(page, 0, MEM_RELEASE);

    printf("failures: %d\n", failures);
    return failures;
}
