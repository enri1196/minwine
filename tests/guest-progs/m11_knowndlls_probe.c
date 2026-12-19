// level: crt
//
// M11 native observation (D982): the PS PC SDK packer (runtime.dll in
// God of War Ragnarok's SDK helpers) opens \KnownDlls\ntdll.dll with a raw
// NtOpenSection right after its single-stepped syscall. This probe prints
// what the \KnownDlls directory holds on Windows and how its sections
// open, map and compare with the loaded images.
//
//   dir.*        NtOpenDirectoryObject(\KnownDlls), every entry's name and
//                type (sorted), \KnownDlls32's status
//   link.*       \KnownDlls\KnownDllPath: type, NtQuerySymbolicLinkObject
//   open.<name>  NtOpenSection status for ntdll.dll, kernel32.dll,
//                kernelbase.dll, user32.dll, version.dll, NTDLL.DLL
//                without OBJ_CASE_INSENSITIVE, ntdll (no extension)
//   access.*     ntdll.dll opened with each access mask (MAP_READ,
//                MAP_EXECUTE, QUERY, MAP_WRITE, SECTION_ALL_ACCESS)
//   query.*      NtQuerySection(SectionBasicInformation,
//                SectionImageInformation) on the ntdll section
//   map.<name>   NtMapViewOfSection status, whether the view is at the
//                loaded image's base, and whether its ZwClose stub bytes
//                and its export directory equal the loaded image's
//   raw.open     the same open through a raw `syscall` with the number
//                the packer would compute (Zw* exports sorted by address)
//
// Observation only: statuses, names, comparisons; never an address.
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef NTSTATUS(NTAPI *OpenFn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *QueryDirFn)(HANDLE, void *, ULONG, BOOLEAN, BOOLEAN, ULONG *, ULONG *);
typedef NTSTATUS(NTAPI *QueryLinkFn)(HANDLE, UNICODE_STRING *, ULONG *);
typedef NTSTATUS(NTAPI *QuerySectionFn)(HANDLE, int, void *, SIZE_T, SIZE_T *);
typedef NTSTATUS(NTAPI *MapFn)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int,
                               ULONG, ULONG);
typedef NTSTATUS(NTAPI *UnmapFn)(HANDLE, void *);
typedef NTSTATUS(NTAPI *CloseFn)(HANDLE);

static OpenFn OpenDir, OpenSection, OpenLink;
static QueryDirFn QueryDir;
static QueryLinkFn QueryLink;
static QuerySectionFn QuerySection;
static MapFn MapView;
static UnmapFn UnmapView;
static CloseFn Close;
static BYTE *ntdll;

static void init_oa(OBJECT_ATTRIBUTES *oa, UNICODE_STRING *us, const wchar_t *name, ULONG attrs,
                    HANDLE root) {
    us->Buffer = (PWSTR)name;
    us->Length = (USHORT)(wcslen(name) * 2);
    us->MaximumLength = us->Length + 2;
    memset(oa, 0, sizeof *oa);
    oa->Length = sizeof *oa;
    oa->RootDirectory = root;
    oa->ObjectName = us;
    oa->Attributes = attrs;
}

static NTSTATUS open_section(const wchar_t *name, ACCESS_MASK access, ULONG attrs, HANDLE *h) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    init_oa(&oa, &us, name, attrs, NULL);
    *h = NULL;
    return OpenSection(h, access, &oa);
}

typedef struct {
    char name[128];
    char type[64];
} Entry;
static Entry entries[512];
static int entry_count;

static int by_name(const void *a, const void *b) {
    return _stricmp(((const Entry *)a)->name, ((const Entry *)b)->name);
}

static void narrow(char *out, size_t cap, const UNICODE_STRING *s) {
    size_t n = s->Length / 2;
    if (n >= cap)
        n = cap - 1;
    for (size_t i = 0; i < n; i++)
        out[i] = s->Buffer[i] < 0x80 ? (char)s->Buffer[i] : '?';
    out[n] = 0;
}

static void directory(void) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    HANDLE d = NULL;
    init_oa(&oa, &us, L"\\KnownDlls", OBJ_CASE_INSENSITIVE, NULL);
    NTSTATUS s = OpenDir(&d, 0x0003 /* DIRECTORY_QUERY | DIRECTORY_TRAVERSE */, &oa);
    printf("dir.open: 0x%08lX\n", (unsigned long)s);
    if (s >= 0) {
        static BYTE buf[64 * 1024];
        ULONG ctx = 0, ret = 0;
        BOOLEAN first = TRUE;
        for (;;) {
            s = QueryDir(d, buf, sizeof buf, TRUE, first, &ctx, &ret);
            first = FALSE;
            if (s < 0 || s == 0x8000001A /* STATUS_NO_MORE_ENTRIES */)
                break;
            UNICODE_STRING *e = (UNICODE_STRING *)buf; // Name, TypeName
            if (entry_count < 512) {
                narrow(entries[entry_count].name, sizeof entries[0].name, &e[0]);
                narrow(entries[entry_count].type, sizeof entries[0].type, &e[1]);
                entry_count++;
            }
        }
        printf("dir.query_end: 0x%08lX\n", (unsigned long)s);
        qsort(entries, entry_count, sizeof entries[0], by_name);
        printf("dir.entries: %d\n", entry_count);
        for (int i = 0; i < entry_count; i++)
            printf("dir.entry: %s %s\n", entries[i].name, entries[i].type);
        Close(d);
    }
    HANDLE d32 = NULL;
    init_oa(&oa, &us, L"\\KnownDlls32", OBJ_CASE_INSENSITIVE, NULL);
    s = OpenDir(&d32, 0x0003, &oa);
    printf("dir32.open: 0x%08lX\n", (unsigned long)s);
    if (s >= 0)
        Close(d32);
}

static void link(void) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    HANDLE l = NULL;
    init_oa(&oa, &us, L"\\KnownDlls\\KnownDllPath", OBJ_CASE_INSENSITIVE, NULL);
    NTSTATUS s = OpenLink(&l, 0x0001 /* SYMBOLIC_LINK_QUERY */, &oa);
    printf("link.open: 0x%08lX\n", (unsigned long)s);
    if (s < 0)
        return;
    WCHAR wbuf[260];
    UNICODE_STRING t = {0, sizeof wbuf, wbuf};
    ULONG ret = 0;
    s = QueryLink(l, &t, &ret);
    char target[260];
    narrow(target, sizeof target, &t);
    printf("link.query: 0x%08lX\n", (unsigned long)s);
    printf("link.target: %s\n", target);
    printf("link.returned_length: %lu\n", (unsigned long)ret);
    Close(l);
}

static void opens(void) {
    static const struct {
        const char *tag;
        const wchar_t *name;
        ULONG attrs;
    } cases[] = {
        {"ntdll.dll", L"\\KnownDlls\\ntdll.dll", OBJ_CASE_INSENSITIVE},
        {"kernel32.dll", L"\\KnownDlls\\kernel32.dll", OBJ_CASE_INSENSITIVE},
        {"kernelbase.dll", L"\\KnownDlls\\kernelbase.dll", OBJ_CASE_INSENSITIVE},
        {"user32.dll", L"\\KnownDlls\\user32.dll", OBJ_CASE_INSENSITIVE},
        {"version.dll", L"\\KnownDlls\\version.dll", OBJ_CASE_INSENSITIVE},
        {"NTDLL.DLL.case_sensitive", L"\\KnownDlls\\NTDLL.DLL", 0},
        {"ntdll.dll.case_sensitive", L"\\KnownDlls\\ntdll.dll", 0},
        {"ntdll.no_extension", L"\\KnownDlls\\ntdll", OBJ_CASE_INSENSITIVE},
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        HANDLE h;
        NTSTATUS s = open_section(cases[i].name, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY,
                                  cases[i].attrs, &h);
        printf("open.%s: 0x%08lX\n", cases[i].tag, (unsigned long)s);
        if (s >= 0)
            Close(h);
    }
    static const struct {
        const char *tag;
        ACCESS_MASK access;
    } masks[] = {
        {"map_read", SECTION_MAP_READ},
        {"map_execute", SECTION_MAP_EXECUTE},
        {"query", SECTION_QUERY},
        {"map_write", SECTION_MAP_WRITE},
        {"all_access", SECTION_ALL_ACCESS},
        {"zero", 0},
    };
    for (size_t i = 0; i < sizeof masks / sizeof masks[0]; i++) {
        HANDLE h;
        NTSTATUS s = open_section(L"\\KnownDlls\\ntdll.dll", masks[i].access, OBJ_CASE_INSENSITIVE, &h);
        printf("access.%s: 0x%08lX\n", masks[i].tag, (unsigned long)s);
        if (s >= 0)
            Close(h);
    }
}

static void query(void) {
    HANDLE h;
    NTSTATUS s = open_section(L"\\KnownDlls\\ntdll.dll", SECTION_QUERY | SECTION_MAP_READ, OBJ_CASE_INSENSITIVE, &h);
    if (s < 0)
        return;
    struct {
        void *base;
        ULONG attributes;
        LARGE_INTEGER size;
    } basic;
    SIZE_T ret = 0;
    s = QuerySection(h, 0, &basic, sizeof basic, &ret);
    printf("query.basic: 0x%08lX\n", (unsigned long)s);
    if (s >= 0) {
        printf("query.basic.attributes: 0x%08lX\n", (unsigned long)basic.attributes);
        IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(ntdll + ((IMAGE_DOS_HEADER *)ntdll)->e_lfanew);
        printf("query.basic.size_is_image_size: %s\n",
               basic.size.QuadPart == nt->OptionalHeader.SizeOfImage ? "yes" : "no");
    }
    BYTE img[64];
    memset(img, 0, sizeof img);
    s = QuerySection(h, 1, img, sizeof img, &ret);
    printf("query.image: 0x%08lX\n", (unsigned long)s);
    if (s >= 0) {
        void *entry = *(void **)img;
        IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(ntdll + ((IMAGE_DOS_HEADER *)ntdll)->e_lfanew);
        printf("query.image.transfer_is_loaded_entry: %s\n",
               entry == (void *)(ntdll + nt->OptionalHeader.AddressOfEntryPoint) ? "yes" : "no");
    }
    Close(h);
}

static void map(const char *tag, const wchar_t *name, const char *module) {
    HANDLE h;
    NTSTATUS s = open_section(name, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, OBJ_CASE_INSENSITIVE, &h);
    if (s < 0) {
        printf("map.%s: open 0x%08lX\n", tag, (unsigned long)s);
        return;
    }
    void *base = NULL;
    SIZE_T size = 0;
    s = MapView(h, (HANDLE)-1, &base, 0, 0, NULL, &size, 1 /* ViewShare */, 0, PAGE_READONLY);
    printf("map.%s: 0x%08lX\n", tag, (unsigned long)s);
    if (s >= 0) {
        BYTE *loaded = (BYTE *)GetModuleHandleA(module);
        printf("map.%s.module_loaded: %s\n", tag, loaded ? "yes" : "no");
        if (loaded) {
            printf("map.%s.at_loaded_base: %s\n", tag, base == loaded ? "yes" : "no");
            IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(loaded + ((IMAGE_DOS_HEADER *)loaded)->e_lfanew);
            IMAGE_DATA_DIRECTORY ed = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
            printf("map.%s.headers_match: %s\n", tag, !memcmp(base, loaded, 0x400) ? "yes" : "no");
            printf("map.%s.exports_match: %s\n", tag,
                   !memcmp((BYTE *)base + ed.VirtualAddress, loaded + ed.VirtualAddress, ed.Size) ? "yes" : "no");
            BYTE *zc = (BYTE *)GetProcAddress((HMODULE)loaded, "ZwClose");
            if (zc)
                printf("map.%s.zwclose_bytes_match: %s\n", tag,
                       !memcmp((BYTE *)base + (zc - loaded), zc, 32) ? "yes" : "no");
            printf("map.%s.size_is_image_size: %s\n", tag,
                   size == nt->OptionalHeader.SizeOfImage ? "yes" : "no");
        }
        MEMORY_BASIC_INFORMATION mbi;
        VirtualQuery(base, &mbi, sizeof mbi);
        printf("map.%s.type: 0x%lX\n", tag, (unsigned long)mbi.Type);
        printf("map.%s.protect: 0x%lX\n", tag, (unsigned long)mbi.Protect);
        UnmapView((HANDLE)-1, base);
    }
    Close(h);
}

// The packer's way: NtOpenSection through a raw `syscall` with the number
// computed from the Zw* exports sorted by address (D953).
typedef struct {
    DWORD rva;
    const char *name;
} ZW;
static ZW zw[4096];
static int zw_count;

static int by_rva(const void *a, const void *b) {
    DWORD x = ((const ZW *)a)->rva, y = ((const ZW *)b)->rva;
    return x < y ? -1 : x > y;
}

static ULONG number_of(const char *name) {
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(ntdll + ((IMAGE_DOS_HEADER *)ntdll)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    IMAGE_EXPORT_DIRECTORY *ex = (IMAGE_EXPORT_DIRECTORY *)(ntdll + d.VirtualAddress);
    DWORD *names = (DWORD *)(ntdll + ex->AddressOfNames);
    WORD *ords = (WORD *)(ntdll + ex->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(ntdll + ex->AddressOfFunctions);
    zw_count = 0;
    for (DWORD i = 0; i < ex->NumberOfNames && zw_count < 4096; i++) {
        const char *n = (const char *)(ntdll + names[i]);
        DWORD rva = funcs[ords[i]];
        if (n[0] == 'Z' && n[1] == 'w' && !(rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size))
            zw[zw_count++] = (ZW){rva, n};
    }
    qsort(zw, zw_count, sizeof zw[0], by_rva);
    for (int i = 0; i < zw_count; i++)
        if (!strcmp(zw[i].name, name))
            return (ULONG)i;
    return 0xFFF;
}

__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl raw3\n"
        "raw3:\n" // raw3(a1, a2, a3, nr)
        "  mov r10, rcx\n"
        "  mov eax, r9d\n"
        "  syscall\n"
        "  ret\n"
        ".att_syntax\n");
NTSTATUS raw3(void *, ULONG_PTR, void *, ULONG nr) __asm__("raw3");

static void raw_open(void) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    HANDLE h = NULL;
    init_oa(&oa, &us, L"\\KnownDlls\\ntdll.dll", OBJ_CASE_INSENSITIVE, NULL);
    ULONG nr = number_of("ZwOpenSection");
    NTSTATUS s = raw3(&h, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, &oa, nr);
    printf("raw.open: 0x%08lX\n", (unsigned long)s);
    printf("raw.open.handle: %s\n", h ? "set" : "null");
    if (s >= 0)
        Close(h);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    ntdll = (BYTE *)GetModuleHandleW(L"ntdll.dll");
    HMODULE n = (HMODULE)ntdll;
    OpenDir = (OpenFn)GetProcAddress(n, "NtOpenDirectoryObject");
    OpenSection = (OpenFn)GetProcAddress(n, "NtOpenSection");
    OpenLink = (OpenFn)GetProcAddress(n, "NtOpenSymbolicLinkObject");
    QueryDir = (QueryDirFn)GetProcAddress(n, "NtQueryDirectoryObject");
    QueryLink = (QueryLinkFn)GetProcAddress(n, "NtQuerySymbolicLinkObject");
    QuerySection = (QuerySectionFn)GetProcAddress(n, "NtQuerySection");
    MapView = (MapFn)GetProcAddress(n, "NtMapViewOfSection");
    UnmapView = (UnmapFn)GetProcAddress(n, "NtUnmapViewOfSection");
    Close = (CloseFn)GetProcAddress(n, "NtClose");
    printf("export.NtOpenDirectoryObject: %s\n", OpenDir ? "yes" : "no");
    printf("export.NtOpenSection: %s\n", OpenSection ? "yes" : "no");
    printf("export.NtOpenSymbolicLinkObject: %s\n", OpenLink ? "yes" : "no");
    printf("export.NtQueryDirectoryObject: %s\n", QueryDir ? "yes" : "no");
    printf("export.NtQuerySymbolicLinkObject: %s\n", QueryLink ? "yes" : "no");
    printf("export.NtQuerySection: %s\n", QuerySection ? "yes" : "no");
    if (!(OpenSection && MapView && UnmapView && Close))
        return 1;
    if (OpenDir && QueryDir)
        directory();
    if (OpenLink && QueryLink)
        link();
    opens();
    if (QuerySection)
        query();
    map("ntdll.dll", L"\\KnownDlls\\ntdll.dll", "ntdll.dll");
    map("kernel32.dll", L"\\KnownDlls\\kernel32.dll", "kernel32.dll");
    map("user32.dll", L"\\KnownDlls\\user32.dll", "user32.dll");
    raw_open();
    printf("done\n");
    return 0;
}
