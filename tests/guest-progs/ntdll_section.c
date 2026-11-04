// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M8b (D170): file and pagefile sections and their views, called through
// ntdll directly and printed so the oracle's output can be compared. Every
// sharing check looks through another view or the file itself, never only
// at a returned status: two views of one file see each other's writes,
// NtReadFile sees a view's write and a view sees NtWriteFile, a
// copy-on-write view's writes reach neither the file nor a shared view, a
// view outlives its section and file handles, and a named pagefile section
// opened by name shares its pages. Also: offsets and size-0 views, the
// VirtualQuery fields of views, flush, extension of the file by a larger
// section, the unchanged file position, unmap errors, and the statuses of
// bad handles, protections and names on which Windows' documentation and
// Wine agree (the D170 choices, and the two lines where Wine 11.21 differs,
// are in ntdll_section_selfcheck.c). Addresses are only compared.
//
// It prints every value, ready for oracle goldens, and also checks each
// against the documented one, printing "FAIL <label>" and exiting with the
// number of failures: the pinned oracle (wine-11.20, D17) is not installed,
// so the case runs as a self-check (D49) until goldens can be recorded.
// It leaves nothing in C:\work.

#include "ntdll.h"

typedef struct {
    void *BaseAddress, *AllocationBase;
    u32 AllocationProtect;
    u16 PartitionId;
    u64 RegionSize;
    u32 State, Protect, Type;
} MEMORY_BASIC_INFORMATION;

IMPORT NTSTATUS NTAPI NtCreateSection(HANDLE *, u32, OBJECT_ATTRIBUTES *, i64 *, u32, u32, HANDLE);
IMPORT NTSTATUS NTAPI NtOpenSection(HANDLE *, u32, OBJECT_ATTRIBUTES *);
IMPORT NTSTATUS NTAPI NtMapViewOfSection(HANDLE, HANDLE, void **, u64, u64, i64 *, u64 *, u32, u32, u32);
IMPORT NTSTATUS NTAPI NtUnmapViewOfSection(HANDLE, void *);
IMPORT NTSTATUS NTAPI NtFlushVirtualMemory(HANDLE, void **, u64 *, IO_STATUS_BLOCK *);
IMPORT NTSTATUS NTAPI ZwCreateSection(HANDLE *, u32, OBJECT_ATTRIBUTES *, i64 *, u32, u32, HANDLE);
IMPORT NTSTATUS NTAPI ZwMapViewOfSection(HANDLE, HANDLE, void **, u64, u64, i64 *, u64 *, u32, u32, u32);
IMPORT NTSTATUS NTAPI ZwUnmapViewOfSection(HANDLE, void *);
IMPORT NTSTATUS NTAPI NtDeleteFile(OBJECT_ATTRIBUTES *);
IMPORT void NTAPI RtlExitUserProcess(u32);

#define SECTION_ALL_ACCESS 0xF001F
#define SECTION_MAP_READ 0x4
#define SEC_COMMIT 0x8000000
#define PAGE_READONLY 0x02
#define PAGE_READWRITE 0x04
#define PAGE_WRITECOPY 0x08
#define MEM_COMMIT 0x1000
#define MEM_MAPPED 0x40000
#define OBJ_OPENIF 0x80

static u8 scratch[0x400];
static int failures;

/// `label value`, and a failure counted if it is not `expected`.
static void want(const char *label, u64 got, u64 expected) {
    show(label, got);
    if (got != expected) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

/// `label yes|no`, and a failure counted for no.
static void ok(const char *label, int cond) {
    check(label, cond);
    if (!cond) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static void attrs_flags(OBJECT_ATTRIBUTES *oa, UNICODE_STRING *name, u32 flags) {
    attrs(oa, name, 0);
    oa->Attributes = flags;
}

static HANDLE create_file(const u16 *path, u32 disposition) {
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE h = 0;
    RtlInitUnicodeString(&name, path);
    attrs(&oa, &name, 0);
    // GENERIC_READ | GENERIC_WRITE | DELETE | SYNCHRONIZE, synchronous,
    // not a directory.
    NTSTATUS s = NtCreateFile(&h, 0xC0110000, &oa, &io, 0, 0x80, 7, disposition, 0x60, 0, 0);
    if (s)
        show("NtCreateFile failed", (u32)s);
    return h;
}

static void delete_file(const u16 *path) {
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    RtlInitUnicodeString(&name, path);
    attrs(&oa, &name, 0);
    want("  NtDeleteFile", (u32)NtDeleteFile(&oa), 0);
}

static NTSTATUS map(HANDLE s, void **base, u64 *size, i64 offset, u32 prot) {
    i64 off = offset;
    *base = 0;
    return NtMapViewOfSection(s, CURRENT_PROCESS, base, 0, 0, &off, size, 1, 0, prot);
}

static int same(const u8 *a, const char *b, int n) {
    for (int i = 0; i < n; i++)
        if (a[i] != (u8)b[i])
            return 0;
    return 1;
}

static void fill(u8 *p, char c, int n) {
    for (int i = 0; i < n; i++)
        p[i] = (u8)c;
}

static void put(u8 *p, const char *s) {
    while (*s)
        *p++ = (u8)*s++;
}

static void query(const char *what, void *addr, void *base, u32 alloc, u64 region, u32 protect) {
    MEMORY_BASIC_INFORMATION m;
    u64 len = 0;
    NTSTATUS s = NtQueryVirtualMemory(CURRENT_PROCESS, addr, 0, &m, sizeof m, &len);
    out(what);
    out(":");
    want(" status", (u32)s, 0);
    ok("  base is the view", m.AllocationBase == base);
    want("  AllocationProtect", m.AllocationProtect, alloc);
    want("  RegionSize", m.RegionSize, region);
    want("  State", m.State, MEM_COMMIT);
    want("  Protect", m.Protect, protect);
    want("  Type", m.Type, MEM_MAPPED);
}

static i64 position(HANDLE f) {
    IO_STATUS_BLOCK io;
    i64 pos = -1;
    NtQueryInformationFile(f, &io, &pos, 8, 14);
    return pos;
}

static void file_views(void) {
    out("-- file views\n");
    const u16 *path = L"\\??\\C:\\work\\section.bin";
    HANDLE f = create_file(path, 5);
    IO_STATUS_BLOCK io;
    fill(scratch, '.', 0x100);
    for (int i = 0; i < 0x23; i++)
        NtWriteFile(f, 0, 0, 0, &io, scratch, 0x100, 0, 0);
    NtWriteFile(f, 0, 0, 0, &io, scratch, 0x45, 0, 0); // 0x2345 bytes
    i64 seven = 7;
    NtSetInformationFile(f, &io, &seven, 8, 14);

    HANDLE s = 0;
    want("NtCreateSection rw", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, 0, 0, PAGE_READWRITE, SEC_COMMIT, f), 0x0);
    void *a = 0, *b = 0, *c = 0, *r = 0;
    u64 asz = 0, bsz = 0x1000, csz = 0, rsz = 0;
    want("NtMapViewOfSection rw", (u32)map(s, &a, &asz, 0, PAGE_READWRITE), 0x0);
    want("  size 0 gives", asz, 0x3000);
    want("ZwMapViewOfSection rw second", (u32)ZwMapViewOfSection(s, CURRENT_PROCESS, &b, 0, 0, 0, &bsz, 1, 0, PAGE_READWRITE), 0x0);
    want("  size", bsz, 0x1000);
    ok("  views differ", a != b);
    want("  file position after create and map", (u64)position(f), 0x7);
    u8 *pa = a, *pb = b;
    ok("  view has the file", pa[0x2344] == '.' && pb[0x10] == '.');
    ok("  past the end of file reads zero", pa[0x2345] == 0 && pa[0x2fff] == 0);
    put(pa + 0x20, "one");
    ok("  second view sees the first's write", same(pb + 0x20, "one", 3));
    put(pb + 0x30, "two");
    ok("  first view sees the second's write", same(pa + 0x30, "two", 3));
    i64 at = 0x20;
    fill(scratch, 0, 8);
    NtReadFile(f, 0, 0, 0, &io, scratch, 3, &at, 0);
    ok("  NtReadFile sees a view write", same(scratch, "one", 3));
    at = 0x1000;
    NtWriteFile(f, 0, 0, 0, &io, "file", 4, &at, 0);
    ok("  a view sees NtWriteFile", same(pa + 0x1000, "file", 4));

    want("NtMapViewOfSection copy-on-write", (u32)map(s, &c, &csz, 0, PAGE_WRITECOPY), 0x0);
    u8 *pc = c;
    ok("  copy-on-write view has the data", same(pc + 0x20, "one", 3));
    put(pc + 0x40, "private");
    ok("  shared view does not see it", pa[0x40] == '.');
    at = 0x40;
    NtReadFile(f, 0, 0, 0, &io, scratch, 7, &at, 0);
    ok("  file does not see it", scratch[0] == '.');
    want("NtMapViewOfSection read-only", (u32)map(s, &r, &rsz, 0, PAGE_READONLY), 0x0);
    ok("  read-only view sees shared writes", same((u8 *)r + 0x30, "two", 3));

    query("query rw view", pa + 0x1234, a, PAGE_READWRITE, 0x2000, PAGE_READWRITE);
    query("query read-only view", r, r, PAGE_READONLY, 0x3000, PAGE_READONLY);
    query("query copy-on-write view", c, c, PAGE_WRITECOPY, 0x3000, PAGE_WRITECOPY);

    i64 nine = 9;
    NtSetInformationFile(f, &io, &nine, 8, 14);
    void *fb = pa + 0x1100;
    u64 fsz = 0x10;
    want("NtFlushVirtualMemory", (u32)NtFlushVirtualMemory(CURRENT_PROCESS, &fb, &fsz, &io), 0x0);
    ok("  base rounded down to a page", fb == pa + 0x1000);
    want("  file position after flush", (u64)position(f), 0x9);

    // The views outlive both handles.
    want("NtClose section", (u32)NtClose(s), 0x0);
    want("NtClose file", (u32)NtClose(f), 0x0);
    put(pa + 0x50, "late");
    ok("  views still share after the handles closed", same(pb + 0x50, "late", 4));
    want("NtUnmapViewOfSection inside the view", (u32)NtUnmapViewOfSection(CURRENT_PROCESS, pa + 0x1fff), 0x0);
    want("  again", (u32)NtUnmapViewOfSection(CURRENT_PROCESS, a), 0xc0000019);
    ok("  other views still there", same(pb + 0x50, "late", 4));
    want("ZwUnmapViewOfSection second", (u32)ZwUnmapViewOfSection(CURRENT_PROCESS, b), 0x0);
    want("NtUnmapViewOfSection copy-on-write", (u32)NtUnmapViewOfSection(CURRENT_PROCESS, c), 0x0);
    want("NtUnmapViewOfSection read-only", (u32)NtUnmapViewOfSection(CURRENT_PROCESS, r), 0x0);

    // The writes reached the file; the private one did not.
    f = create_file(path, 1);
    at = 0;
    NtReadFile(f, 0, 0, 0, &io, scratch, 0x60, &at, 0);
    ok("file has the shared writes", same(scratch + 0x20, "one", 3) && same(scratch + 0x30, "two", 3) &&
                                            same(scratch + 0x50, "late", 4));
    ok("file lacks the private write", scratch[0x40] == '.');
    NtClose(f);
    delete_file(path);
}

static void sizes(void) {
    out("-- sizes and offsets\n");
    const u16 *path = L"\\??\\C:\\work\\sizes.bin";
    HANDLE f = create_file(path, 5), s = 0;
    IO_STATUS_BLOCK io;
    want("NtCreateSection of an empty file", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, 0, 0, PAGE_READWRITE, SEC_COMMIT, f), 0xc000011e);
    fill(scratch, 'x', 0x100);
    NtWriteFile(f, 0, 0, 0, &io, scratch, 0x100, 0, 0);
    i64 big = 0x5000;
    want("read-only section larger than the file", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, 0, &big, PAGE_READONLY, SEC_COMMIT, f), 0xc0000040);
    want("read-write section larger than the file", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, 0, &big, PAGE_READWRITE, SEC_COMMIT, f), 0x0);
    struct {
        i64 allocation, end;
        u32 links;
        u8 pending, dir;
    } st;
    NtQueryInformationFile(f, &io, &st, sizeof st, 5);
    want("  file extended to", (u64)st.end, 0x5000);
    void *v = 0;
    u64 sz = 0;
    want("NtMapViewOfSection size 0", (u32)map(s, &v, &sz, 0, PAGE_READWRITE), 0x0);
    want("  size", sz, 0x5000);
    ok("  extension reads zero", ((u8 *)v)[0x4fff] == 0 && ((u8 *)v)[0xff] == 'x');
    NtUnmapViewOfSection(CURRENT_PROCESS, v);
    NtClose(s);

    i64 psize = 0x21000;
    want("pagefile section", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, 0, &psize, PAGE_READWRITE, SEC_COMMIT, 0), 0x0);
    void *whole = 0, *part = 0;
    u64 wsz = 0, psz = 0x800;
    map(s, &whole, &wsz, 0, PAGE_READWRITE);
    want("  whole view", wsz, 0x21000);
    ok("  pagefile pages start zeroed", ((u8 *)whole)[0x20fff] == 0);
    want("  view at offset 0x10000", (u32)map(s, &part, &psz, 0x10000, PAGE_READWRITE), 0x0);
    want("  size rounded up", psz, 0x1000);
    put((u8 *)whole + 0x10010, "offset");
    ok("  offset view sees it", same((u8 *)part + 0x10, "offset", 6));
    NtUnmapViewOfSection(CURRENT_PROCESS, whole);
    NtUnmapViewOfSection(CURRENT_PROCESS, part);
    NtClose(s);
    NtClose(f);
    delete_file(path);
}

static void names_and_errors(void) {
    out("-- names and errors\n");
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    HANDLE s = 0, t = 0, u = 0, e = 0;
    i64 size = 0x1000;
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\minwine-section-test");
    attrs_flags(&oa, &name, 0);
    want("named pagefile section", (u32)ZwCreateSection(&s, SECTION_ALL_ACCESS, &oa, &size, PAGE_READWRITE, SEC_COMMIT, 0), 0x0);
    want("  again", (u32)NtCreateSection(&t, SECTION_ALL_ACCESS, &oa, &size, PAGE_READWRITE, SEC_COMMIT, 0), 0xc0000035);
    attrs_flags(&oa, &name, OBJ_OPENIF);
    want("  again with OBJ_OPENIF", (u32)NtCreateSection(&t, SECTION_ALL_ACCESS, &oa, &size, PAGE_READWRITE, SEC_COMMIT, 0), 0x40000000);
    attrs_flags(&oa, &name, 0);
    want("NtOpenSection", (u32)NtOpenSection(&u, SECTION_MAP_READ | 2, &oa), 0x0);
    void *a = 0, *b = 0;
    u64 asz = 0, bsz = 0;
    map(s, &a, &asz, 0, PAGE_READWRITE);
    want("  map the opened handle", (u32)map(u, &b, &bsz, 0, PAGE_READWRITE), 0x0);
    put(a, "named");
    ok("  the opened section shares the pages", same(b, "named", 5));
    want("NtCreateEvent under the section's name", (u32)NtCreateEvent(&e, 0x1F0003, &oa, 0, 0), 0xc0000035);
    want("NtOpenEvent of the section's name", (u32)NtOpenEvent(&e, 0x1F0003, &oa), 0xc0000024);
    NtUnmapViewOfSection(CURRENT_PROCESS, a);
    NtUnmapViewOfSection(CURRENT_PROCESS, b);
    NtClose(s);
    NtClose(t);
    NtClose(u);
    want("NtOpenSection after the last handle", (u32)NtOpenSection(&u, SECTION_MAP_READ, &oa), 0xc0000034);

    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\minwine-section-event");
    attrs_flags(&oa, &name, 0);
    NtCreateEvent(&e, 0x1F0003, &oa, 0, 0);
    want("NtCreateSection under an event's name", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, &oa, &size, PAGE_READWRITE, SEC_COMMIT, 0), 0xc0000035);
    want("NtOpenSection of an event's name", (u32)NtOpenSection(&s, SECTION_MAP_READ, &oa), 0xc0000024);

    void *v = 0;
    u64 vsz = 0;
    want("map a bad handle", (u32)map((HANDLE)0x7770, &v, &vsz, 0, PAGE_READONLY), 0xc0000008);
    want("map an event", (u32)map(e, &v, &vsz, 0, PAGE_READONLY), 0xc0000024);
    want("section of an event handle", (u32)NtCreateSection(&s, SECTION_ALL_ACCESS, 0, &size, PAGE_READWRITE, SEC_COMMIT, e), 0xc0000024);
    NtClose(e);
    want("map a closed handle", (u32)map(e, &v, &vsz, 0, PAGE_READONLY), 0xc0000008);
    NtCreateSection(&s, SECTION_ALL_ACCESS, 0, &size, PAGE_READONLY, SEC_COMMIT, 0);
    want("read-only view of a read-only section", (u32)map(s, &v, &vsz, 0, PAGE_READONLY), 0x0);
    void *priv = 0;
    u64 plen = 0x1000;
    NtAllocateVirtualMemory(CURRENT_PROCESS, &priv, 0, &plen, 0x3000, PAGE_READWRITE);
    want("unmap private memory", (u32)NtUnmapViewOfSection(CURRENT_PROCESS, priv), 0xc0000019);
    plen = 0;
    NtFreeVirtualMemory(CURRENT_PROCESS, &priv, &plen, 0x8000);
    want("unmap NULL", (u32)NtUnmapViewOfSection(CURRENT_PROCESS, 0), 0xc0000019);
    NtUnmapViewOfSection(CURRENT_PROCESS, v);
    NtClose(s);
}

void entry(void) {
    file_views();
    sizes();
    names_and_errors();
    RtlExitUserProcess(failures);
}
