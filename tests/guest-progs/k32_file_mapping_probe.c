// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Only values observed by the recorded Windows probe. Self-check each
// value before allowing Wine to serve as an oracle for this subset.
#include "k32.h"

static unsigned failures;
static void want(const char *label, unsigned long long got, unsigned long long expected) {
    show(label, got);
    if (got != expected) { out("FAIL "); out(label); out("\n"); failures++; }
}
static void error(const char *label, void *ret, DWORD expected) {
    DWORD e = GetLastError();
    want(label, ret == 0, 1); want("  LastError", e, expected);
    if (ret) CloseHandle(ret);
}

void entry(void) {
    error("pagefile size zero", CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0, 0), 87);
    error("NULL file size zero", CreateFileMappingW(0, 0, PAGE_READWRITE, 0, 0, 0), 87);
    error("NOACCESS section", CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_NOACCESS, 0, 0x10000, 0), 87);
    error("zero protection", CreateFileMappingW(INVALID_HANDLE_VALUE, 0, 0, 0, 0x10000, 0), 87);
    HANDLE s = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x21000, 0);
    if (!s) ExitProcess(100);
    // Setup has no printed host-specific handles or addresses.
    HANDLE f = CreateFileA("alignment.bin", GENERIC_READ | GENERIC_WRITE,
                          FILE_SHARE_READ | FILE_SHARE_WRITE, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE) ExitProcess(103);
    SetFilePointer(f, 0x30000, 0, FILE_BEGIN);
    if (!SetEndOfFile(f)) ExitProcess(104);
    HANDLE fs = CreateFileMappingW(f, 0, PAGE_READWRITE, 0, 0, 0);
    if (!fs) ExitProcess(105);
    error("unaligned offset", MapViewOfFile(fs, FILE_MAP_WRITE, 0, 0x1000, 0x1000), 1132);
    CloseHandle(fs); CloseHandle(f); DeleteFileA("alignment.bin");
    // Wine 11.21 reports 87 rather than Windows' 5 for offset past end.
    // That behavior lives only in k32_file_mapping (oracle = no).
    error("range past end", MapViewOfFile(s, FILE_MAP_READ, 0, 0x20000, 0x2000), 5);
    unsigned char *p = MapViewOfFile(s, FILE_MAP_READ, 0, 0x20000, 0);
    want("size zero maps remainder", p != 0, 1);
    if (p) {
        MEMORY_BASIC_INFORMATION q;
        VirtualQuery(p, &q, sizeof q);
        want("  AllocationProtect", q.AllocationProtect, PAGE_READONLY);
        want("  Protect", q.Protect, PAGE_READONLY);
        want("  State", q.State, MEM_COMMIT);
        want("  Type", q.Type, MEM_MAPPED);
        want("  RegionSize", q.RegionSize, 0x1000);
        UnmapViewOfFile(p);
    }
    CloseHandle(s);
    HANDLE e = CreateEventW(0, 0, 0, L"mapping-probe-type");
    if (!e) ExitProcess(101);
    error("create name of event", CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x10000, L"mapping-probe-type"), 6);
    error("open name of event", OpenFileMappingW(FILE_MAP_READ, 0, L"mapping-probe-type"), 6);
    CloseHandle(e);
    typedef ULONG (WINAPI *dos_fn)(LONG);
    dos_fn dos = (dos_fn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlNtStatusToDosError");
    if (!dos) ExitProcess(102);
    static const DWORD statuses[] = {0xC000004E, 0xC0000040, 0xC0000220, 0xC0000243,
        0xC000011E, 0xC000001F, 0xC0000020, 0xC0000088, 0xC000011F,
        0xC0000019, 0xC0000006, 0xC0000185};
    static const DWORD errors[] = {87, 8, 1132, 1224, 1006, 5, 193, 487, 4, 487, 999, 1117};
    for (unsigned i = 0; i < sizeof statuses / sizeof statuses[0]; i++) {
        show("status", statuses[i]); want("  DOS error", dos(statuses[i]), errors[i]);
    }
    want("failures", failures, 0);
    ExitProcess(failures != 0);
}
