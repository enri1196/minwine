// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D173/D176, oracle=no: values from recorded Server 2025 format-2 probe.
// No Wine golden and no Windows 10 claim. See case.txt for source groups.
#include "k32.h"

typedef LONG (WINAPI *create_fn)(HANDLE *, DWORD, void *, LONGLONG *, DWORD, DWORD, HANDLE);
typedef LONG (WINAPI *open_fn)(HANDLE *, DWORD, void *);
typedef LONG (WINAPI *map_fn)(HANDLE, HANDLE, void **, SIZE_T, SIZE_T, LONGLONG *, SIZE_T *, DWORD, DWORD, DWORD);
typedef LONG (WINAPI *flush_fn)(HANDLE, void **, SIZE_T *, ULONG_PTR *);
typedef LONG (WINAPI *query_fn)(HANDLE, DWORD, void *, DWORD, DWORD *);
typedef struct { WORD len, max; WCHAR *text; } US;
typedef struct { DWORD len; HANDLE root; US *name; DWORD flags; void *sd, *sqos; } OA;
static create_fn ntcreate;
static open_fn ntopen;
static map_fn ntmap;
static flush_fn ntflush;
static query_fn ntquery;
static unsigned failures;
static unsigned char data[0x1000];
static unsigned char namebuf[0x800];

static void want(const char *s, unsigned long long got, unsigned long long expected) {
    show(s, got);
    if (got != expected) { out("FAIL "); out(s); out("\n"); failures++; }
}
static void ok(const char *s, int yes) { want(s, yes != 0, 1); }
static void error(const char *s, int failed, DWORD expected) {
    DWORD e = GetLastError(); ok(s, failed); want("LastError", e, expected);
}
static DWORD granted(HANDLE h) {
    DWORD b[14];
    want("query granted status", (DWORD)ntquery(h, 0, b, sizeof b, 0), 0);
    return b[1];
}
static void view_query(void *v, DWORD p, SIZE_T size) {
    MEMORY_BASIC_INFORMATION q;
    want("query size", VirtualQuery(v, &q, sizeof q), sizeof q);
    want("view protection", q.Protect, p); want("allocation protection", q.AllocationProtect, p);
    want("state", q.State, MEM_COMMIT); want("type", q.Type, MEM_MAPPED);
    want("view size", q.RegionSize, size); ok("allocation base", q.AllocationBase == v);
}
static DWORD rawmap(HANDLE h, void **b, SIZE_T *s, LONGLONG off, SIZE_T zero, SIZE_T commit, DWORD inherit, DWORD alloc, DWORD prot) {
    return (DWORD)ntmap(h, GetCurrentProcess(), b, zero, commit, &off, s, inherit, alloc, prot);
}

static void flags_and_rights(void) {
    out("-- Windows groups 6/7/8/20/23/24: flags and rights\n");
    HANDLE h = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_EXECUTE_READWRITE, 0, 0x10000, 0);
    ok("executable pagefile section", h != 0); if (!h) ExitProcess(100);
    want("Win32 create granted", granted(h), 0xF000F);
    const DWORD a[] = {0, 0x20, 8, 0x10, FILE_MAP_READ, FILE_MAP_WRITE, FILE_MAP_COPY, FILE_MAP_ALL_ACCESS, 3, 0x24, 0x22, 0x21};
    const DWORD p[] = {1, 1, 1, 1, 2, 4, 8, 4, 4, 0x20, 0x40, 0x80};
    for (unsigned i = 0; i < sizeof a / sizeof a[0]; i++) {
        show("access", a[i]); void *v = MapViewOfFile(h, a[i], 0, 0, 0x1000);
        ok("map access", v != 0); if (v) { view_query(v, p[i], 0x1000); UnmapViewOfFile(v); }
    }
    const DWORD bad[] = {0, 1, PAGE_EXECUTE, PAGE_READONLY | PAGE_READWRITE, PAGE_READWRITE | PAGE_GUARD};
    for (unsigned i = 0; i < sizeof bad / sizeof bad[0]; i++)
        error("Win32 create invalid protection", !CreateFileMappingW(INVALID_HANDLE_VALUE, 0, bad[i], 0, 0x1000, 0), 87);
    // Native rights matrix deliberately uses only observed non-executable views.
    HANDLE rw = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x1000, 0);
    const DWORD rights[] = {0, 1, 2, 4, 8};
    const DWORD vp[] = {1, 2, 4, 8};
    for (unsigned i = 0; i < sizeof rights / sizeof rights[0]; i++) {
        HANDLE d = 0;
        ok("duplicate desired rights", DuplicateHandle(GetCurrentProcess(), rw, GetCurrentProcess(), &d, rights[i], FALSE, 0));
        want("duplicate granted", granted(d), rights[i]);
        for (unsigned j = 0; j < sizeof vp / sizeof vp[0]; j++) {
            void *b = 0; SIZE_T sz = 0;
            DWORD expected = (vp[j] == 4 ? rights[i] & 2 : rights[i] & 4) ? 0 : 0xC0000022;
            want("native map rights", rawmap(d, &b, &sz, 0, 0, 0, 1, 0, vp[j]), expected);
            if (!expected) UnmapViewOfFile(b);
        }
        CloseHandle(d);
    }
    HANDLE d = 0;
    ok("duplicate MAXIMUM_ALLOWED", DuplicateHandle(GetCurrentProcess(), rw, GetCurrentProcess(), &d, 0x2000000, FALSE, 0));
    want("duplicate MAX grants zero", granted(d), 0); CloseHandle(d);
    error("wait lacks SYNCHRONIZE", WaitForSingleObject(rw, 0) == WAIT_FAILED, 5);
    CloseHandle(rw); CloseHandle(h);
}

static void native_parameters(void) {
    out("-- Windows groups 8/9: native create/map parameters\n");
    HANDLE h = 0; LONGLONG length = 0x10000;
    want("native COMMIT bit0", (DWORD)ntcreate(&h, 0xF001F, 0, &length, 4, 0x8000001, 0), 0);
    if (!h) ExitProcess(101);
    want("native ALL_ACCESS", granted(h), 0xF001F);
    for (unsigned i = 0; i < 8; i++) {
        void *b = 0; SIZE_T s = 0;
        DWORD st = rawmap(h, &b, &s, 0, i < 3 ? (i == 0 ? 22 : i == 1 ? 25 : 32) : 0,
                         i == 3 ? 0x20000 : 0, i == 4 ? 0 : 1,
                         i == 5 ? MEM_RESERVE : i == 6 ? MEM_COMMIT : i == 7 ? MEM_LARGE_PAGES : 0, 4);
        want("invalid native map parameter", st, 0xC000000D);
        ok("failed base unchanged", b == 0); want("failed size unchanged", s, 0);
    }
    void *b = 0; SIZE_T s = 0;
    want("native allocation bit0", rawmap(h, &b, &s, 0, 0, 0, 1, 1, 4), 0);
    if (b) UnmapViewOfFile(b); CloseHandle(h);
    h = 0;
    want("native SYNCHRONIZE create", (DWORD)ntcreate(&h, 0x100000, 0, &length, 4, 0x8000000, 0), 0);
    if (h) { want("SYNCHRONIZE retained", granted(h), 0x100000); CloseHandle(h); }
    h = 0;
    want("native explicit-execute create", (DWORD)ntcreate(&h, 0xF003F, 0, &length, 4, 0x8000000, 0), 0);
    if (h) { want("explicit execute dropped", granted(h), 0xF001F); CloseHandle(h); }
    h = 0;
    want("native EXECUTE section", (DWORD)ntcreate(&h, 0xF001F, 0, &length, PAGE_EXECUTE, 0x8000000, 0), 0);
    if (h) CloseHandle(h);
    h = 0;
    want("large section requires privilege", (DWORD)ntcreate(&h, 0xF001F, 0, &length, 4, 0x88000000, 0), 0xC0000061);
}

static void names(void) {
    out("-- Windows groups 7/20/21: direct open and name lifetime\n");
    HANDLE h = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x1000, L"Local\\d173-mapping");
    ok("create named", h != 0); if (!h) ExitProcess(102);
    want("query native name", (DWORD)ntquery(h, 1, namebuf, sizeof namebuf, 0), 0);
    OA oa = {sizeof oa, 0, (US *)namebuf, 0x40, 0, 0};
    const DWORD access[] = {0, 0x20, 0x100000, 0x100004, 1, 2, 4, 8, 0x2000000};
    for (unsigned i = 0; i < sizeof access / sizeof access[0]; i++) {
        HANDLE d = 0;
        want("direct open", (DWORD)ntopen(&d, access[i], &oa), i < 4 ? 0xC0000022 : 0);
        if (d) { want("open granted", granted(d), i == 8 ? 0xF001F : access[i]); CloseHandle(d); }
    }
    HANDLE copy = OpenFileMappingW(FILE_MAP_COPY, FALSE, L"Local\\d173-mapping");
    ok("COPY open", copy != 0); if (copy) { want("COPY grants READ", granted(copy), 4); CloseHandle(copy); }
    HANDLE x = OpenFileMappingW(FILE_MAP_EXECUTE, FALSE, L"Local\\d173-mapping");
    ok("EXECUTE open", x != 0); if (x) { want("EXECUTE grants native bit8", granted(x), 8); CloseHandle(x); }
    error("existing name cannot hide bogus file", !CreateFileMappingW((HANDLE)0x1234, 0, PAGE_READWRITE, 0, 0x1000, L"Local\\d173-mapping"), 6);
    unsigned char *v = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0); ok("named live view", v != 0);
    if (v) v[0] = 0x5A;
    CloseHandle(h);
    error("last handle removes name", !OpenFileMappingW(FILE_MAP_READ, FALSE, L"Local\\d173-mapping"), 2);
    if (v) { want("live byte after name removed", v[0], 0x5A); UnmapViewOfFile(v); }
}

static void flush(void *v, SIZE_T size, DWORD expected, void *rounded) {
    void *b = v; SIZE_T s = size; ULONG_PTR io[2] = {0x12345678, 0x77};
    want("native flush status", (DWORD)ntflush(GetCurrentProcess(), &b, &s, io), expected);
    ok("flush base rounded", b == rounded); want("flush size preserved", s, size);
    want("flush IO status", (DWORD)io[0], expected); want("flush IO information", io[1], 0);
}
static void bounds_and_flush(void) {
    out("-- Windows groups 2/4/5/25: exact bounds and Server 2025 flush outputs\n");
    HANDLE f = CreateFileA("d173.bin", GENERIC_READ | GENERIC_WRITE, 7, 0, CREATE_ALWAYS, 0, 0);
    ok("file created", f != INVALID_HANDLE_VALUE); if (f == INVALID_HANDLE_VALUE) ExitProcess(103);
    DWORD n;
    for (unsigned i = 0; i < 32; i++) ok("file page written", WriteFile(f, data, sizeof data, &n, 0) && n == sizeof data);
    ok("file partial page", WriteFile(f, data, 0x800, &n, 0) && n == 0x800);
    SetFilePointer(f, 9, 0, FILE_BEGIN);
    HANDLE h = CreateFileMappingW(f, 0, PAGE_READWRITE, 0, 0, 0); ok("file section", h != 0);
    error("rounded size exceeds exact section", !MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0x21000), 5);
    error("offset remainder smaller than page", !MapViewOfFile(h, FILE_MAP_READ, 0, 0x20000, 0x1000), 5);
    void *tail = MapViewOfFile(h, FILE_MAP_READ, 0, 0x20000, 0);
    ok("offset size zero", tail != 0); if (tail) { view_query(tail, 2, 0x1000); UnmapViewOfFile(tail); }
    unsigned char *v = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0x20800);
    ok("exact byte size rounds after bound check", v != 0); if (!v) ExitProcess(104);
    view_query(v, 4, 0x21000);
    flush(v + 0x1800, 0x10, 0, v + 0x1000);
    flush(v + 0x20800, 0x1000, 0xC0000019, v + 0x20000);
    error("wrapper rejects range past view", !FlushViewOfFile(v + 0x20800, 0x1000), 487);
    error("release mapped base", !VirtualFree(v, 0, MEM_RELEASE), 87);
    error("release inner view", !VirtualFree(v + 0x1000, 0, MEM_RELEASE), 487);
    UnmapViewOfFile(v);
    void *na = MapViewOfFile(h, 0, 0, 0, 0x1000); ok("NOACCESS view", na != 0);
    DWORD old = 0xFFFFFFFF;
    error("NOACCESS maximum blocks read", !VirtualProtect(na, 0x1000, PAGE_READONLY, &old), 87);
    want("failed VirtualProtect old protection", old, PAGE_NOACCESS);
    UnmapViewOfFile(na);
    // Reserve and release space so both requested bases are valid; establish adjacency explicitly.
    unsigned char *space = VirtualAlloc(0, 0x20000, MEM_RESERVE, PAGE_NOACCESS);
    ok("reserve adjacency", space != 0); if (!space) ExitProcess(105);
    VirtualFree(space, 0, MEM_RELEASE);
    void *a = MapViewOfFileEx(h, FILE_MAP_WRITE, 0, 0, 0x10000, space);
    void *b = MapViewOfFileEx(h, FILE_MAP_WRITE, 0, 0x10000, 0x10000, space + 0x10000);
    ok("first adjacent view", a == space); ok("second adjacent view", b == space + 0x10000);
    if (a && b) {
        flush(space + 0xF800, 0x1000, 0xC0000019, space + 0xF000);
        error("cross-view wrapper error", !FlushViewOfFile(space + 0xF800, 0x1000), 487);
        flush(space + 0xF800, 0, 0, space + 0xF000);
    }
    if (a) UnmapViewOfFile(a); if (b) UnmapViewOfFile(b);
    want("file position unchanged", SetFilePointer(f, 0, 0, FILE_CURRENT), 9);
    CloseHandle(h); CloseHandle(f); ok("delete file", DeleteFileA("d173.bin"));
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x1000, 0);
    v = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0); ok("pagefile view", v != 0);
    if (v) { flush(v, 0, 0xC0000088, v); ok("pagefile wrapper succeeds", FlushViewOfFile(v, 0)); UnmapViewOfFile(v); }
    CloseHandle(h);
    v = VirtualAlloc(0, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    ok("private memory", v != 0);
    if (v) { flush(v, 0, 0xC0000019, v); error("private wrapper error", !FlushViewOfFile(v, 0), 487); VirtualFree(v, 0, MEM_RELEASE); }
    flush(0, 0, 0xC0000019, 0);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    ntcreate = (create_fn)(void *)GetProcAddress(nt, "NtCreateSection");
    ntopen = (open_fn)(void *)GetProcAddress(nt, "NtOpenSection");
    ntmap = (map_fn)(void *)GetProcAddress(nt, "NtMapViewOfSection");
    ntflush = (flush_fn)(void *)GetProcAddress(nt, "NtFlushVirtualMemory");
    ntquery = (query_fn)(void *)GetProcAddress(nt, "NtQueryObject");
    ok("NT entry points available", ntcreate && ntopen && ntmap && ntflush && ntquery);
    if (!ntcreate || !ntopen || !ntmap || !ntflush || !ntquery) ExitProcess(106);
    flags_and_rights(); native_parameters(); names(); bounds_and_flush();
    want("failures", failures, 0); ExitProcess(failures != 0);
}
