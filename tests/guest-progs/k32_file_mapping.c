// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D170/D173: every value is printed and checked (D49). The case notes
// distinguish recorded Windows observations from unobserved D170 rules.
#include "k32.h"

static unsigned failures;
static unsigned char page[0x1000];

static void want(const char *label, unsigned long long got, unsigned long long expected) {
    show(label, got);
    if (got != expected) {
        out("FAIL "); out(label); out("\n"); failures++;
    }
}

static void ok(const char *label, int yes) { want(label, yes != 0, 1); }

static void error(const char *label, int failed, DWORD code) {
    DWORD e = GetLastError();
    ok(label, failed);
    want("  LastError", e, code);
}

static HANDLE file(const char *path, DWORD disposition) {
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE,
                          FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                          0, disposition, 0, 0);
    ok("file handle", f != INVALID_HANDLE_VALUE);
    return f;
}

static void query(void *p, void *allocation, DWORD protection, SIZE_T length) {
    MEMORY_BASIC_INFORMATION q;
    want("VirtualQuery size", VirtualQuery(p, &q, sizeof q), sizeof q);
    ok("  allocation base", q.AllocationBase == allocation);
    want("  AllocationProtect", q.AllocationProtect, protection);
    want("  Protect", q.Protect, protection);
    want("  State", q.State, MEM_COMMIT);
    want("  Type", q.Type, MEM_MAPPED);
    want("  RegionSize", q.RegionSize, length);
}

// An ordinary guest instruction must fault; probe helpers alone cannot
// establish the actual host protection of a mapped read-only view.
__asm__(".text\n.globl mapping_store\nmapping_store:\n movb $0x7f, (%rcx)\n ret\n");
void mapping_store(void *);
static volatile LONG write_fault;
static void *fault_target;
static LONG WINAPI on_fault(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION ||
        e->ContextRecord->Rip != (ULONG_PTR)mapping_store ||
        e->ExceptionRecord->ExceptionInformation[0] != 1 ||
        e->ExceptionRecord->ExceptionInformation[1] != (ULONG_PTR)fault_target)
        return EXCEPTION_CONTINUE_SEARCH;
    write_fault++;
    e->ContextRecord->Rip += 3;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void file_views(void) {
    out("-- Windows effects (format 2 group 26); actual read-only write fault remains unobserved\n");
    HANDLE f = file("mapping.bin", CREATE_ALWAYS);
    for (unsigned i = 0; i < sizeof page; i++) page[i] = '.';
    DWORD n;
    for (unsigned i = 0; i < 0x21; i++) {
        ok("initialize file", WriteFile(f, page, sizeof page, &n, 0));
        want("  bytes written", n, sizeof page);
    }
    want("set file position", SetFilePointer(f, 9, 0, FILE_BEGIN), 9);
    SetLastError(0x1234);
    HANDLE s = CreateFileMappingW(f, 0, PAGE_READWRITE, 0, 0, 0);
    DWORD created_error = GetLastError();
    ok("create file mapping W", s != 0);
    want("  create LastError", created_error, 0);
    // A second section over the same inode, not just the same handle.
    HANDLE t = CreateFileMappingA(f, 0, PAGE_READONLY, 0, 0, 0);
    ok("create independent file mapping A", t != 0);
    unsigned char *a = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, 0);
    unsigned char *b = MapViewOfFile(t, FILE_MAP_READ, 0, 0, 0);
    unsigned char *c = MapViewOfFile(s, FILE_MAP_COPY, 0, 0, 0);
    ok("write view", a != 0); ok("independent read view", b != 0); ok("copy view", c != 0);
    if (!a || !b || !c) ExitProcess(100);
    a[0x20] = 'S';
    want("independent view sees shared write", b[0x20], 'S');
    c[0x40] = 'C';
    want("shared view excludes private write", a[0x40], '.');
    want("independent view excludes private write", b[0x40], '.');
    SetFilePointer(f, 0, 0, FILE_BEGIN);
    ok("ReadFile while views are live", ReadFile(f, page, 0x100, &n, 0));
    want("live file sees shared byte", page[0x20], 'S');
    want("live file excludes COW byte", page[0x40], '.');
    SetFilePointer(f, 9, 0, FILE_BEGIN);
    query(a, a, PAGE_READWRITE, 0x21000);
    query(b, b, PAGE_READONLY, 0x21000);
    // Probe 3.cow_write confirms AllocationProtect but Windows changes
    // Protect after a private write. Do not assert minwine's known
    // WRITECOPY reporting difference as Windows behavior.
    MEMORY_BASIC_INFORMATION q;
    VirtualQuery(c, &q, sizeof q);
    want("COW allocation protection", q.AllocationProtect, PAGE_WRITECOPY);
    want("COW mapped type", q.Type, MEM_MAPPED);
    PVOID handler = AddVectoredExceptionHandler(1, on_fault);
    ok("write fault handler", handler != 0);
    fault_target = b + 0x20;
    mapping_store(fault_target);
    want("read-only write fault", write_fault, 1);
    want("shared byte survives refused write", a[0x20], 'S');
    ok("remove fault handler", RemoveVectoredExceptionHandler(handler));

    unsigned char *offset = MapViewOfFileEx(s, FILE_MAP_READ, 0, 0x20000, 0, 0);
    ok("offset size-zero view", offset != 0);
    if (!offset) ExitProcess(101);
    a[0x20000] = 'O';
    want("offset view sees shared write", offset[0], 'O');
    query(offset, offset, PAGE_READONLY, 0x1000);
    want("file position after mapping", SetFilePointer(f, 0, 0, FILE_CURRENT), 9);
    ok("flush unaligned range", FlushViewOfFile(a + 0x1100, 0x10));
    out("-- Server 2025 K1 flush outputs; Server 2022 differs\n");
    typedef LONG (WINAPI *flush_fn)(HANDLE, void **, SIZE_T *, ULONG_PTR *);
    flush_fn ntflush = (flush_fn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtFlushVirtualMemory");
    ok("NtFlushVirtualMemory available", ntflush != 0);
    if (!ntflush) ExitProcess(103);
    void *fb = a + 0x1800;
    SIZE_T length = 0x10;
    ULONG_PTR io[2] = {0x12345678, 0x77};
    want("NT flush status", (DWORD)ntflush(GetCurrentProcess(), &fb, &length, io), 0);
    ok("NT flush base rounded", fb == a + 0x1000);
    want("NT flush size unchanged", length, 0x10);
    want("NT flush IO status", io[0], 0);
    want("NT flush IO information", io[1], 0);
    fb = a + 0x1800; length = 0; io[0] = 0x12345678; io[1] = 0x77;
    want("NT flush zero size status", (DWORD)ntflush(GetCurrentProcess(), &fb, &length, io), 0);
    want("NT flush zero size unchanged", length, 0);
    want("NT flush zero IO information", io[1], 0);
    want("file position after flush", SetFilePointer(f, 0, 0, FILE_CURRENT), 9);
    ok("close mapping handle", CloseHandle(s));
    ok("close other mapping handle", CloseHandle(t));
    ok("close file handle", CloseHandle(f));
    a[0x50] = 'L';
    want("live view after handle closure", b[0x50], 'L');
    ok("flush live view without handles", FlushViewOfFile(a, 0));
    ok("flush COW view", FlushViewOfFile(c, 0));
    ok("unmap offset", UnmapViewOfFile(offset));
    ok("unmap copy", UnmapViewOfFile(c));
    ok("unmap read", UnmapViewOfFile(b));
    ok("unmap shared via interior address (probe X.unmap_inner)", UnmapViewOfFile(a + 0x1800));
    VirtualQuery(a, &q, sizeof q);
    want("unmapped state", q.State, MEM_FREE);
    f = file("mapping.bin", OPEN_EXISTING);
    ok("read file after flush and close", ReadFile(f, page, 0x100, &n, 0));
    want("  bytes read", n, 0x100);
    want("file holds shared write", page[0x20], 'S');
    want("file excludes COW write", page[0x40], '.');
    want("file holds late write", page[0x50], 'L');
    SetFilePointer(f, 0x20000, 0, FILE_BEGIN);
    ok("read offset file byte", ReadFile(f, page, 1, &n, 0));
    want("file holds offset write", page[0], 'O');
    CloseHandle(f);
    ok("delete file", DeleteFileA("mapping.bin"));
}

static void names(void) {
    out("-- named/pagefile mappings (format 2 groups 7, 21 and 26)\n");
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE s = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 0x20000, "Local\\mapping-\xe9");
    ok("named A mapping", s != 0);
    // Settled by probe 2.w32_past_end; Wine 11.21 returns 87, so this
    // assertion must stay in this oracle=no case, outside Wine goldens.
    error("offset past section end (Windows 5, Wine 87)", !MapViewOfFile(s, FILE_MAP_READ, 0, 0x20000, 0), ERROR_ACCESS_DENIED);
    DWORD flags = 0;
    ok("query inherit", GetHandleInformation(s, &flags));
    want("inherit flag", flags & HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    HANDLE o = OpenFileMappingW(FILE_MAP_READ, FALSE, L"Local\\mapping-\x00e9");
    ok("open W of ANSI name", o != 0);
    HANDLE copy = OpenFileMappingA(FILE_MAP_COPY, FALSE, "Local\\mapping-\xe9");
    ok("open A COPY translated to READ (probe 7.w32_open)", copy != 0);
    SetLastError(0);
    HANDLE again = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READONLY, 0, 0x20000, L"Local\\mapping-\x00e9");
    DWORD e = GetLastError();
    ok("create existing name", again != 0); want("  LastError", e, ERROR_ALREADY_EXISTS);
    unsigned char *a = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, 0);
    unsigned char *b = MapViewOfFile(o, FILE_MAP_READ, 0, 0, 0);
    unsigned char *c = MapViewOfFile(copy, FILE_MAP_COPY, 0, 0, 0);
    ok("pagefile write/read/copy views", a && b && c);
    if (!a || !b || !c) ExitProcess(102);
    want("pagefile starts zero", b[0x123], 0);
    a[0x123] = 0x5A;
    want("pagefile views share", b[0x123], 0x5A);
    c[0x123] = 0x44;
    want("pagefile copy isolated", b[0x123], 0x5A);
    ok("pagefile flush wrapper success (probe 5.w32_flush_pagefile)", FlushViewOfFile(a, 0));
    HANDLE duplicate = 0;
    ok("duplicate section", DuplicateHandle(GetCurrentProcess(), s, GetCurrentProcess(), &duplicate, 0, FALSE, DUPLICATE_SAME_ACCESS));
    CloseHandle(s); CloseHandle(o); CloseHandle(copy); CloseHandle(again); CloseHandle(duplicate);
    a[0x124] = 0x33;
    want("pagefile survives last handle", b[0x124], 0x33);
    // Name lifetime: format 2 group 21, last handle closed with a live view.
    error("name gone after last handle", !OpenFileMappingW(FILE_MAP_READ, FALSE, L"Local\\mapping-\x00e9"), ERROR_FILE_NOT_FOUND);
    UnmapViewOfFile(a); UnmapViewOfFile(b); UnmapViewOfFile(c);
}

static void additional(void) {
    out("-- Additional Windows observations: groups 18, 19, 22 and fixed p2_free\n");
    HANDLE f = file("unobserved.bin", CREATE_ALWAYS);
    DWORD n;
    WriteFile(f, ".", 1, &n, 0);
    SetFilePointer(f, 9, 0, FILE_BEGIN);
    HANDLE s = CreateFileMappingW(f, 0, PAGE_READWRITE, 0, 0x20000, 0);
    ok("extend writable file mapping", s != 0);
    want("extended size", GetFileSize(f, 0), 0x20000);
    want("extension keeps file position", SetFilePointer(f, 0, 0, FILE_CURRENT), 9);
    unsigned char *extended = MapViewOfFile(s, FILE_MAP_READ, 0, 0, 0);
    ok("extended file read view", extended != 0);
    if (extended) {
        want("extension retains original byte", extended[0], '.');
        want("first extended byte zero", extended[1], 0);
        want("last extended byte zero", extended[0x1FFFF], 0);
        UnmapViewOfFile(extended);
    }
    void *occupied = VirtualAlloc(0, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    ok("occupied range", occupied != 0);
    error("requested occupied base", !MapViewOfFileEx(s, FILE_MAP_WRITE, 0, 0, 0x1000, occupied), ERROR_INVALID_ADDRESS);
    error("private memory is not a view", !UnmapViewOfFile(occupied), ERROR_INVALID_ADDRESS);
    VirtualFree(occupied, 0, MEM_RELEASE);
    error("unmap free memory (fixed probe p2_free)", !UnmapViewOfFile(occupied), ERROR_INVALID_ADDRESS);
    error("wrong-type section handle", !MapViewOfFile(f, FILE_MAP_READ, 0, 0, 0), ERROR_INVALID_HANDLE);
    error("pseudo section handle", !MapViewOfFile(GetCurrentProcess(), FILE_MAP_READ, 0, 0, 0), ERROR_INVALID_HANDLE);
    CloseHandle(s); CloseHandle(f);
    error("stale section handle", !MapViewOfFile(s, FILE_MAP_READ, 0, 0, 0), ERROR_INVALID_HANDLE);
    f = CreateFileA("unobserved.bin", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    error("read-only file cannot create RW section", !CreateFileMappingW(f, 0, PAGE_READWRITE, 0, 0, 0), ERROR_ACCESS_DENIED);
    CloseHandle(f); DeleteFileA("unobserved.bin");
}

void entry(void) {
    file_views();
    names();
    additional();

    want("failures", failures, 0);
    ExitProcess(failures != 0);
}
