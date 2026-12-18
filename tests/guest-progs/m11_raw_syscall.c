// level: crt
//
// M11 (D953): raw `syscall` instructions, issued the way the PlayStation PC
// SDK's packed runtime.dll issues them. The program numbers its calls as
// the packer does (observed under minwine, D953): ntdll's `Zw*` exports
// sorted by address, a call's number its export's position. Its own stub
// takes the number as the twelfth argument, at [rsp + 0x60], as the
// packer's does: `mov r10, rcx; mov eax, [rsp + 0x60]; syscall; nop; ret`.
//
//   open       ZwOpenFile on a directory the program made
//   query      ZwQueryDirectoryFile, FileIdFullDirectoryInformation (0x26):
//              the one name that matches, then STATUS_NO_MORE_FILES, and
//              STATUS_NO_SUCH_FILE for a pattern nothing matches; each
//              result and entry the same as a call of ntdll's export
//   close      ZwClose: STATUS_SUCCESS, then STATUS_INVALID_HANDLE for the
//              closed handle
//   unknown    number 0xFFF, past every service table:
//              STATUS_INVALID_SYSTEM_SERVICE (0xC000001C)
//   sysret     (D975) a second stub sets CF, keeps the flags, issues the
//              `syscall` and stores RCX, R11 and the flags it returns with:
//              RCX the address after the `syscall`, R11 the flags it was
//              issued with, and those flags still set, as the CPU's
//              `sysret` leaves them; for ZwClose of NULL and for 0xFFF
//
// Self-checking (D49, oracle = no): Wine sends a raw `syscall` to its own
// numbering, not ntdll's export order, and minwine's numbers are not
// Windows'. The expected statuses are Windows' documented ones (D953
// names what is observed and what is inferred). Prints "<check>: ok" or
// "FAIL <check>" lines (no path, handle or address) and exits with the
// failure count. It removes what it creates.
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

typedef LONG NTSTATUS_;
typedef struct {
    USHORT Length, MaximumLength;
    PWSTR Buffer;
} USTR;
typedef struct {
    ULONG Length;
    HANDLE RootDirectory;
    USTR *ObjectName;
    ULONG Attributes;
    PVOID SecurityDescriptor, SecurityQualityOfService;
} OBJ_ATTR;
typedef struct {
    union {
        NTSTATUS_ Status;
        PVOID Pointer;
    };
    ULONG_PTR Information;
} IOSB;

typedef NTSTATUS_(NTAPI *raw_fn)(ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR,
                                 ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR);
typedef NTSTATUS_(NTAPI *query_fn)(HANDLE, HANDLE, PVOID, PVOID, IOSB *, PVOID, ULONG, ULONG, BOOLEAN, USTR *,
                                   BOOLEAN);

#define STATUS_SUCCESS_ 0
#define STATUS_NO_MORE_FILES_ ((NTSTATUS_)0x80000006)
#define STATUS_NO_SUCH_FILE_ ((NTSTATUS_)0xC000000F)
#define STATUS_INVALID_HANDLE_ ((NTSTATUS_)0xC0000008)
#define STATUS_INVALID_SYSTEM_SERVICE_ ((NTSTATUS_)0xC000001C)
#define FILE_ID_FULL_DIRECTORY_INFORMATION 0x26
#define NAME_LENGTH_AT 0x3C
#define NAME_AT 0x50

static int failures;
static raw_fn raw, regs;
static HMODULE ntdll;

static void verify(const char *label, int ok) {
    if (ok) {
        printf("%s: ok\n", label);
    } else {
        printf("FAIL %s\n", label);
        failures++;
    }
}

// ------------------------------------------------------------ numbering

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

// ntdll's Zw* exports in address order, as the packer sorts them.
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

// The packer's stub, in a page of its own.
static void make_stub(void) {
    static const BYTE code[] = {
        0x4C, 0x8B, 0xD1, // mov r10, rcx
        0x8B, 0x44, 0x24, 0x60, // mov eax, [rsp + 0x60]
        0x0F, 0x05, // syscall
        0x48, 0x0F, 0x1F, 0x00, // nop
        0xC3, // ret
    };
    BYTE *p = VirtualAlloc(NULL, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memcpy(p, code, sizeof code);
    DWORD old;
    FlushInstructionCache(GetCurrentProcess(), p, sizeof code);
    raw = (raw_fn)p;
    // D975: the registers a `syscall` returns with, into the buffer that
    // is the eleventh argument (RCX, R11, the flags after, the flags
    // before), the flags before kept in the home slot of RCX.
    static const BYTE regs_code[] = {
        0x4C, 0x8B, 0xD1, // mov r10, rcx
        0x8B, 0x44, 0x24, 0x60, // mov eax, [rsp + 0x60]
        0xF9, // stc
        0x9C, // pushfq
        0x8F, 0x44, 0x24, 0x08, // pop qword [rsp + 8]
        0x0F, 0x05, // syscall
        0x9C, // pushfq
        0x8F, 0x44, 0x24, 0x10, // pop qword [rsp + 0x10]
        0x48, 0x8B, 0x54, 0x24, 0x58, // mov rdx, [rsp + 0x58]
        0x48, 0x89, 0x0A, // mov [rdx], rcx
        0x4C, 0x89, 0x5A, 0x08, // mov [rdx + 8], r11
        0x4C, 0x8B, 0x44, 0x24, 0x10, // mov r8, [rsp + 0x10]
        0x4C, 0x89, 0x42, 0x10, // mov [rdx + 0x10], r8
        0x4C, 0x8B, 0x44, 0x24, 0x08, // mov r8, [rsp + 8]
        0x4C, 0x89, 0x42, 0x18, // mov [rdx + 0x18], r8
        0xC3, // ret
    };
    memcpy(p + 0x100, regs_code, sizeof regs_code);
    VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ, &old);
    FlushInstructionCache(GetCurrentProcess(), p + 0x100, sizeof regs_code);
    regs = (raw_fn)(p + 0x100);
}

// Where `regs` resumes after its `syscall`.
#define REGS_RESUME 15

// ------------------------------------------------------------ checks

static WCHAR dir_[MAX_PATH], file_a[MAX_PATH], file_b[MAX_PATH], nt_dir[MAX_PATH + 8];

static HANDLE open_dir(void) {
    USTR name = {(USHORT)(wcslen(nt_dir) * 2), (USHORT)(wcslen(nt_dir) * 2), nt_dir};
    OBJ_ATTR oa = {sizeof oa, NULL, &name, 0x40 /* OBJ_CASE_INSENSITIVE */, NULL, NULL};
    IOSB io = {{0}, 0};
    HANDLE h = NULL;
    NTSTATUS_ s = raw((ULONG_PTR)&h, SYNCHRONIZE | FILE_LIST_DIRECTORY, (ULONG_PTR)&oa, (ULONG_PTR)&io,
                      FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                      0x21 /* FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT */, 0, 0, 0, 0, 0,
                      number_of("ZwOpenFile"));
    verify("open.status", s == STATUS_SUCCESS_ && io.Status == STATUS_SUCCESS_);
    verify("open.handle", h != NULL && h != INVALID_HANDLE_VALUE);
    return h;
}

static BYTE raw_buf[0x1000], direct_buf[0x1000];

// One query of `pattern` by the raw stub and one by ntdll's export, on a
// fresh handle each: the same status and the same entry name.
static NTSTATUS_ query_both(const WCHAR *pattern, int restart_twice, NTSTATUS_ *direct, int *same_name) {
    query_fn q = (query_fn)GetProcAddress(ntdll, "NtQueryDirectoryFile");
    USTR p = {(USHORT)(wcslen(pattern) * 2), (USHORT)(wcslen(pattern) * 2), (PWSTR)pattern};
    HANDLE h1 = open_dir(), h2 = open_dir();
    IOSB io1 = {{0}, 0}, io2 = {{0}, 0};
    memset(raw_buf, 0xCC, sizeof raw_buf);
    memset(direct_buf, 0xCC, sizeof direct_buf);
    ULONG_PTR nr = number_of("ZwQueryDirectoryFile");
    NTSTATUS_ s = raw((ULONG_PTR)h1, 0, 0, 0, (ULONG_PTR)&io1, (ULONG_PTR)raw_buf, sizeof raw_buf,
                      FILE_ID_FULL_DIRECTORY_INFORMATION, FALSE, (ULONG_PTR)&p, FALSE, nr);
    *direct = q(h2, NULL, NULL, NULL, &io2, direct_buf, sizeof direct_buf, FILE_ID_FULL_DIRECTORY_INFORMATION, FALSE,
                &p, FALSE);
    *same_name = 1;
    if (s == STATUS_SUCCESS_ && *direct == STATUS_SUCCESS_) {
        ULONG n1 = *(ULONG *)(raw_buf + NAME_LENGTH_AT), n2 = *(ULONG *)(direct_buf + NAME_LENGTH_AT);
        *same_name = n1 == n2 && !memcmp(raw_buf + NAME_AT, direct_buf + NAME_AT, n1) &&
                     n1 == 12 && !memcmp(raw_buf + NAME_AT, L"b1.txt", 12);
        verify("query.iosb", io1.Status == STATUS_SUCCESS_ && io1.Information == io2.Information);
        if (restart_twice) {
            // The next call on the same handle: the one entry was the last.
            NTSTATUS_ again = raw((ULONG_PTR)h1, 0, 0, 0, (ULONG_PTR)&io1, (ULONG_PTR)raw_buf, sizeof raw_buf,
                                  FILE_ID_FULL_DIRECTORY_INFORMATION, FALSE, (ULONG_PTR)&p, FALSE, nr);
            verify("query.no_more_files", again == STATUS_NO_MORE_FILES_);
        }
    }
    CloseHandle(h1);
    CloseHandle(h2);
    return s;
}

static void query(void) {
    NTSTATUS_ direct;
    int same;
    NTSTATUS_ s = query_both(L"b1.txt", 1, &direct, &same);
    verify("query.match.status", s == STATUS_SUCCESS_ && direct == STATUS_SUCCESS_);
    verify("query.match.entry", same);
    s = query_both(L"zz*", 0, &direct, &same);
    verify("query.none.status", s == STATUS_NO_SUCH_FILE_ && direct == STATUS_NO_SUCH_FILE_);
}

static void close_(void) {
    HANDLE h = open_dir();
    ULONG_PTR nr = number_of("ZwClose");
    NTSTATUS_ s = raw((ULONG_PTR)h, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, nr);
    verify("close.status", s == STATUS_SUCCESS_);
    s = raw((ULONG_PTR)h, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, nr);
    verify("close.again", s == STATUS_INVALID_HANDLE_);
}

static void unknown(void) {
    NTSTATUS_ s = raw(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFFF);
    verify("unknown.status", s == STATUS_INVALID_SYSTEM_SERVICE_);
}

// CF, PF, AF, ZF, SF, IF, DF and OF.
#define FLAGS 0xED5ull

static void sysret_case(const char *label, ULONG_PTR a1, ULONG_PTR nr, NTSTATUS_ want) {
    ULONG_PTR out[4] = {0, 0, 0, 0};
    char name[64];
    NTSTATUS_ s = regs(a1, 0, 0, 0, 0, 0, 0, 0, 0, 0, (ULONG_PTR)out, nr);
    snprintf(name, sizeof name, "sysret.%s.status", label);
    verify(name, s == want);
    snprintf(name, sizeof name, "sysret.%s.rcx", label);
    verify(name, out[0] == (ULONG_PTR)regs + REGS_RESUME);
    snprintf(name, sizeof name, "sysret.%s.r11", label);
    verify(name, (out[1] & FLAGS) == (out[3] & FLAGS) && (out[3] & 1));
    snprintf(name, sizeof name, "sysret.%s.flags", label);
    verify(name, (out[2] & FLAGS) == (out[3] & FLAGS));
}

static void sysret(void) {
    sysret_case("close", 0, number_of("ZwClose"), STATUS_INVALID_HANDLE_);
    sysret_case("unknown", 0, 0xFFF, STATUS_INVALID_SYSTEM_SERVICE_);
}

int main(void) {
    ntdll = GetModuleHandleW(L"ntdll.dll");
    number_calls();
    make_stub();
    verify("numbers", zw_count > 0 && number_of("ZwClose") != 0xFFF &&
                          number_of("ZwOpenFile") != 0xFFF && number_of("ZwQueryDirectoryFile") != 0xFFF);
    GetTempPathW(MAX_PATH, dir_);
    wcscat(dir_, L"m11_raw_syscall");
    swprintf(file_a, MAX_PATH, L"%ls\\a1.txt", dir_);
    swprintf(file_b, MAX_PATH, L"%ls\\b1.txt", dir_);
    WCHAR full[MAX_PATH];
    GetFullPathNameW(dir_, MAX_PATH, full, NULL);
    swprintf(nt_dir, MAX_PATH + 8, L"\\??\\%ls", full);
    CreateDirectoryW(dir_, NULL);
    CloseHandle(CreateFileW(file_a, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    CloseHandle(CreateFileW(file_b, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    CloseHandle(open_dir());
    query();
    close_();
    unknown();
    sysret();
    DeleteFileW(file_a);
    DeleteFileW(file_b);
    RemoveDirectoryW(dir_);
    printf("failures %d\n", failures);
    return failures;
}
