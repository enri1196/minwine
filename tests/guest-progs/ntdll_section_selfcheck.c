// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// Task 17 checkpoint (D174): this preserves the approved D170 contract
// pending D173. The recorded Windows probes contradict several rules
// below; passing this older case is not Windows conformance evidence for
// those rules. Only K1/K2/K3 have been separately selected by the user.
//
// M8b (D170): the section and view rules D170 chose where Windows'
// documentation is silent or contradicts itself, and the statuses the
// pinned Wine does not give, checked by the program itself (D49): offsets
// and bases that are not 64 KiB aligned (STATUS_MAPPED_ALIGNMENT), views
// past the section (STATUS_INVALID_VIEW_SIZE), a pagefile section without a
// size (STATUS_INVALID_PARAMETER_4), the parameter-numbered statuses, the
// protection bound of a view (STATUS_SECTION_PROTECTION, and
// STATUS_NOT_SUPPORTED for copy-on-write on a shared view), free and commit
// on views, flush of private memory (STATUS_NOT_MAPPED_DATA) and past a
// view, truncation of a mapped file (STATUS_USER_MAPPED_FILE), and the
// granted access of a section handle; and where Wine 11.21 differs from
// Windows: the IO_STATUS_BLOCK of a flush and a read-write view of a
// read-only section (STATUS_SECTION_PROTECTION). These stay open Windows checks until
// a Windows run (D170 question 2). It prints "FAIL <check>" for each check
// that does not hold and exits with the number of failures. It leaves
// nothing in C:\work.

#include "ntdll.h"

IMPORT NTSTATUS NTAPI NtCreateSection(HANDLE *, u32, OBJECT_ATTRIBUTES *, i64 *, u32, u32, HANDLE);
IMPORT NTSTATUS NTAPI NtMapViewOfSection(HANDLE, HANDLE, void **, u64, u64, i64 *, u64 *, u32, u32, u32);
IMPORT NTSTATUS NTAPI NtUnmapViewOfSection(HANDLE, void *);
IMPORT NTSTATUS NTAPI NtFlushVirtualMemory(HANDLE, void **, u64 *, IO_STATUS_BLOCK *);
IMPORT NTSTATUS NTAPI NtQueryObject(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtDeleteFile(OBJECT_ATTRIBUTES *);
IMPORT void NTAPI RtlExitUserProcess(u32);

#define ALL 0xF001F
#define SEC_COMMIT 0x8000000
#define RO 0x02
#define RW 0x04
#define WC 0x08
#define XR 0x20
#define NOACCESS 0x01

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static void expect_status(const char *what, NTSTATUS got, u32 want) {
    if ((u32)got != want) {
        out("FAIL ");
        out(what);
        out(": ");
        hex((u32)got);
        out("\n");
        failures++;
    }
}

static NTSTATUS map_at(HANDLE s, void **base, u64 *size, i64 off, u32 inherit, u32 type, u32 prot) {
    return NtMapViewOfSection(s, CURRENT_PROCESS, base, 0, 0, &off, size, inherit, type, prot);
}

static NTSTATUS map(HANDLE s, void **base, u64 *size, u32 prot) {
    *base = 0;
    *size = 0;
    return map_at(s, base, size, 0, 1, 0, prot);
}

static void placement(void) {
    HANDLE s = 0;
    i64 size = 0x21000;
    expect_status("pagefile section", NtCreateSection(&s, ALL, 0, &size, RW, SEC_COMMIT, 0), 0);
    void *v = 0;
    u64 sz = 0;
    expect_status("unaligned offset", map_at(s, &v, &sz, 0x1000, 1, 0, RW), 0xC0000220);
    v = (void *)0x7f001000;
    expect_status("unaligned base", map_at(s, &v, &sz, 0, 1, 0, RW), 0xC0000220);
    v = 0;
    expect_status("offset at the section's end", map_at(s, &v, &sz, 0x30000, 1, 0, RW), 0xC000001F);
    sz = 0x22000;
    expect_status("view larger than the section", map_at(s, &v, &sz, 0, 1, 0, RW), 0xC000001F);
    sz = 0x2000;
    expect_status("view past the section's end", map_at(s, &v, &sz, 0x20000, 1, 0, RW), 0xC000001F);
    sz = 0;
    expect_status("inherit 0", map_at(s, &v, &sz, 0, 0, 0, RW), 0xC00000F6);
    expect_status("MEM_RESERVE", map_at(s, &v, &sz, 0, 1, 0x2000, RW), 0xC00000F7);
    expect_status("NOACCESS view", map_at(s, &v, &sz, 0, 1, 0, NOACCESS), 0xC0000045);
    expect_status("zero bits 25", NtMapViewOfSection(s, CURRENT_PROCESS, &v, 25, 0, 0, &sz, 1, 0, RW), 0xC00000F2);
    NtClose(s);
    // Wine maps it; Windows refuses a view the section protection does not
    // allow, whatever the handle's access.
    size = 0x1000;
    NtCreateSection(&s, ALL, 0, &size, RO, SEC_COMMIT, 0);
    v = 0;
    sz = 0;
    expect_status("read-write view of a read-only section", map_at(s, &v, &sz, 0, 1, 0, RW), 0xC000004E);
    NtClose(s);
    expect_status("pagefile section without a size", NtCreateSection(&s, ALL, 0, 0, RW, SEC_COMMIT, 0), 0xC00000F2);
    size = 0x1000;
    expect_status("NOACCESS section", NtCreateSection(&s, ALL, 0, &size, NOACCESS, SEC_COMMIT, 0), 0xC0000045);
    expect_status("SEC_COMMIT | SEC_RESERVE", NtCreateSection(&s, ALL, 0, &size, RW, SEC_COMMIT | 0x4000000, 0), 0xC00000F4);
    expect_status("no attributes", NtCreateSection(&s, ALL, 0, &size, RW, 0, 0), 0xC00000F4);
}

static void protections(void) {
    HANDLE s = 0;
    i64 size = 0x3000;
    NtCreateSection(&s, ALL, 0, &size, RW, SEC_COMMIT, 0);
    void *shared = 0, *ro = 0, *cow = 0;
    u64 sz = 0;
    u32 old = 0;
    map(s, &shared, &sz, RW);
    map(s, &ro, &sz, RO);
    map(s, &cow, &sz, WC);
    void *b = shared;
    u64 len = 0x1000;
    expect_status("shared view to WRITECOPY", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, WC, &old), 0xC00000BB);
    expect_status("shared view to READONLY", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, RO, &old), 0);
    expect("  old protection READWRITE", old == RW);
    expect_status("shared view back to READWRITE", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, RW, &old), 0);
    expect_status("shared view to EXECUTE_READ", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, XR, &old), 0xC000004E);
    b = ro;
    expect_status("read-only view to READWRITE", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, RW, &old), 0xC000004E);
    b = cow;
    expect_status("copy-on-write view to READWRITE", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, RW, &old), 0xC000004E);
    expect_status("copy-on-write view to READONLY", NtProtectVirtualMemory(CURRENT_PROCESS, &b, &len, RO, &old), 0);

    b = shared;
    len = 0;
    expect_status("release a view", NtFreeVirtualMemory(CURRENT_PROCESS, &b, &len, 0x8000), 0xC000000D);
    b = shared;
    len = 0x1000;
    expect_status("decommit a view", NtFreeVirtualMemory(CURRENT_PROCESS, &b, &len, 0x4000), 0xC000000D);
    b = ro;
    len = 0x1000;
    expect_status("commit in a read-only view", NtAllocateVirtualMemory(CURRENT_PROCESS, &b, 0, &len, 0x1000, RO), 0);
    b = ro;
    len = 0x1000;
    expect_status("commit read-write in a read-only view", NtAllocateVirtualMemory(CURRENT_PROCESS, &b, 0, &len, 0x1000, RW), 0xC000004E);

    IO_STATUS_BLOCK io;
    b = (char *)shared + 0x1800;
    len = 0x100000;
    io.Status = -1;
    io.Information = 7;
    expect_status("flush past the view", NtFlushVirtualMemory(CURRENT_PROCESS, &b, &len, &io), 0);
    // D174 K1: the user selected Server 2025 outputs. The clamped data
    // range itself remains D170's rule pending D173's approval.
    expect("  rounded base and original size (Server 2025)", b == (char *)shared + 0x1000 && len == 0x100000);
    // Wine leaves the IO_STATUS_BLOCK alone; Windows fills it.
    expect("  IO_STATUS_BLOCK filled", io.Status == 0 && io.Information == 0);
    void *priv = 0;
    len = 0x1000;
    NtAllocateVirtualMemory(CURRENT_PROCESS, &priv, 0, &len, 0x3000, RW);
    b = priv;
    len = 0;
    expect_status("flush private memory", NtFlushVirtualMemory(CURRENT_PROCESS, &b, &len, &io), 0xC0000088);
    len = 0;
    NtFreeVirtualMemory(CURRENT_PROCESS, &priv, &len, 0x8000);

    struct {
        u32 attributes, granted, handles, pointers;
        u8 rest[40];
    } basic;
    expect_status("NtQueryObject", NtQueryObject(s, 0, &basic, sizeof basic, 0), 0);
    expect("  granted SECTION_ALL_ACCESS", basic.granted == ALL);
    NtUnmapViewOfSection(CURRENT_PROCESS, shared);
    NtUnmapViewOfSection(CURRENT_PROCESS, ro);
    NtUnmapViewOfSection(CURRENT_PROCESS, cow);
    NtClose(s);
}

static void truncation(void) {
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE f = 0, s = 0;
    RtlInitUnicodeString(&name, L"\\??\\C:\\work\\selfcheck.bin");
    attrs(&oa, &name, 0);
    expect_status("file created", NtCreateFile(&f, 0xC0110000, &oa, &io, 0, 0x80, 7, 5, 0x60, 0, 0), 0);
    NtWriteFile(f, 0, 0, 0, &io, "0123456789abcdef", 16, 0, 0);
    expect_status("file section", NtCreateSection(&s, ALL, 0, 0, RW, SEC_COMMIT, f), 0);
    void *v = 0;
    u64 sz = 0;
    map(s, &v, &sz, RO);
    NtClose(s);
    i64 eof = 4;
    expect_status("truncate a mapped file", NtSetInformationFile(f, &io, &eof, 8, 20), 0xC0000243);
    eof = 32;
    expect_status("grow a mapped file", NtSetInformationFile(f, &io, &eof, 8, 20), 0);
    NtUnmapViewOfSection(CURRENT_PROCESS, v);
    eof = 4;
    expect_status("truncate it after the unmap", NtSetInformationFile(f, &io, &eof, 8, 20), 0);
    NtClose(f);
    expect_status("file deleted", NtDeleteFile(&oa), 0);
}

void entry(void) {
    placement();
    protections();
    truncation();
    RtlExitUserProcess(failures);
}
