// level: crt
//
// M11 (D984): \KnownDlls, checked against native run 50474286286 of
// m11_knowndlls_probe (Windows 26100,
// docs/m11-evidence/knowndlls/run-50474286286/). Each line names a value,
// what minwine gave and what Windows gave; the exit code counts the
// differences.
//
//   dir.*     the directory's entries: every one is a name the run listed,
//             with its type, and a listed name is there exactly when
//             System32 holds that DLL (minwine ships no WOW64 and not every
//             Windows DLL: D984 lists the absent ones)
//   link.*    KnownDllPath and its target
//   open.*    names, the case rule and each access mask
//   query.*   NtQuerySection on the ntdll section
//   map.*     a view of the ntdll, kernel32 and user32 sections: away from
//             a loaded image's base with STATUS_IMAGE_NOT_AT_BASE and the
//             same bytes, at the preferred base otherwise (D981)
//   raw.open  NtOpenSection through a raw `syscall` with the number taken
//             from the Zw* exports sorted by address, as the PS PC SDK
//             packer does (D953)
//   snw.*     ntdll's _snwprintf_s, which the packer's error reporter
//             calls: the buffer rules Microsoft Learn documents for it
//
// Observation only: statuses and comparisons, never an address.
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS(NTAPI *OpenFn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *QueryDirFn)(HANDLE, void *, ULONG, BOOLEAN, BOOLEAN, ULONG *, ULONG *);
typedef NTSTATUS(NTAPI *QueryLinkFn)(HANDLE, UNICODE_STRING *, ULONG *);
typedef NTSTATUS(NTAPI *QuerySectionFn)(HANDLE, int, void *, SIZE_T, SIZE_T *);
typedef NTSTATUS(NTAPI *MapFn)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int,
                               ULONG, ULONG);
typedef NTSTATUS(NTAPI *UnmapFn)(HANDLE, void *);
typedef NTSTATUS(NTAPI *CloseFn)(HANDLE);
typedef int(__cdecl *SnwprintfS)(wchar_t *, size_t, size_t, const wchar_t *, ...);

static OpenFn OpenDir, OpenSection, OpenLink;
static QueryDirFn QueryDir;
static QueryLinkFn QueryLink;
static QuerySectionFn QuerySection;
static MapFn MapView;
static UnmapFn UnmapView;
static CloseFn Close;
static SnwprintfS Snw;
static BYTE *ntdll;
static int failures;

static void check(const char *name, unsigned long got, unsigned long windows) {
    if (got == windows) {
        printf("%s: 0x%08lX ok\n", name, got);
    } else {
        printf("%s: 0x%08lX FAIL (Windows 0x%08lX)\n", name, got, windows);
        failures++;
    }
}

static void check_str(const char *name, const char *got, const char *windows) {
    if (!strcmp(got, windows)) {
        printf("%s: %s ok\n", name, got);
    } else {
        printf("%s: %s FAIL (Windows %s)\n", name, got, windows);
        failures++;
    }
}

static void init_oa(OBJECT_ATTRIBUTES *oa, UNICODE_STRING *us, const wchar_t *name, ULONG attrs) {
    us->Buffer = (PWSTR)name;
    us->Length = (USHORT)(wcslen(name) * 2);
    us->MaximumLength = us->Length + 2;
    memset(oa, 0, sizeof *oa);
    oa->Length = sizeof *oa;
    oa->ObjectName = us;
    oa->Attributes = attrs;
}

static NTSTATUS open_section(const wchar_t *name, ACCESS_MASK access, ULONG attrs, HANDLE *h) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    init_oa(&oa, &us, name, attrs);
    *h = NULL;
    return OpenSection(h, access, &oa);
}

static void narrow(char *out, size_t cap, const UNICODE_STRING *s) {
    size_t n = s->Length / 2;
    if (n >= cap)
        n = cap - 1;
    for (size_t i = 0; i < n; i++)
        out[i] = s->Buffer[i] < 0x80 ? (char)s->Buffer[i] : '?';
    out[n] = 0;
}

// The run's 44 entries, in its spelling.
static const char *const windows_entries[] = {
    "advapi32.dll", "bcryptPrimitives.dll", "clbcatq.dll", "combase.dll", "COMCTL32.dll", "COMDLG32.dll",
    "coml2.dll", "CRYPT32.dll", "difxapi.dll", "gdi32.dll", "gdi32full.dll", "gdiplus.dll", "IMAGEHLP.dll",
    "IMM32.dll", "kernel32.dll", "kernelbase.dll", "KnownDllPath", "MSCTF.dll", "msvcp_win.dll", "MSVCRT.dll",
    "NORMALIZ.dll", "NSI.dll", "ntdll.dll", "ole32.dll", "OLEAUT32.dll", "PSAPI.DLL", "rpcrt4.dll",
    "sechost.dll", "Setupapi.dll", "SHCORE.dll", "SHELL32.dll", "SHLWAPI.dll", "ucrtbase.dll", "user32.dll",
    "win32u.dll", "WINTRUST.dll", "wintypes.dll", "WLDAP32.dll", "wow64.dll", "wow64base.dll", "wow64con.dll",
    "wow64cpu.dll", "wow64win.dll", "WS2_32.dll",
};
#define WINDOWS_ENTRIES (sizeof windows_entries / sizeof windows_entries[0])

static int in_system32(const char *name) {
    char path[MAX_PATH];
    snprintf(path, sizeof path, "C:\\Windows\\System32\\%s", name);
    DWORD a = GetFileAttributesA(path);
    return a != INVALID_FILE_ATTRIBUTES && !(a & FILE_ATTRIBUTE_DIRECTORY);
}

static void directory(void) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    HANDLE d = NULL;
    init_oa(&oa, &us, L"\\KnownDlls", OBJ_CASE_INSENSITIVE);
    NTSTATUS s = OpenDir(&d, 0x0003 /* DIRECTORY_QUERY | DIRECTORY_TRAVERSE */, &oa);
    check("dir.open", s, 0);
    if (s < 0)
        return;
    static BYTE buf[64 * 1024];
    int seen[WINDOWS_ENTRIES] = {0};
    int unknown = 0, wrong_type = 0, count = 0;
    ULONG ctx = 0, ret = 0;
    BOOLEAN first = TRUE;
    for (;;) {
        s = QueryDir(d, buf, sizeof buf, TRUE, first, &ctx, &ret);
        first = FALSE;
        if (s < 0 || s == 0x8000001A /* STATUS_NO_MORE_ENTRIES */)
            break;
        UNICODE_STRING *e = (UNICODE_STRING *)buf; // Name, TypeName
        char name[128], type[64];
        narrow(name, sizeof name, &e[0]);
        narrow(type, sizeof type, &e[1]);
        count++;
        size_t i = 0;
        while (i < WINDOWS_ENTRIES && strcmp(windows_entries[i], name))
            i++;
        if (i == WINDOWS_ENTRIES) {
            printf("dir.unknown_entry: %s\n", name);
            unknown++;
            continue;
        }
        seen[i]++;
        if (strcmp(type, strcmp(name, "KnownDllPath") ? "Section" : "SymbolicLink"))
            wrong_type++;
    }
    check("dir.query_end", s, 0x8000001A);
    check("dir.unknown_entries", unknown, 0);
    check("dir.wrong_types", wrong_type, 0);
    // An entry for each name whose DLL System32 holds, once; none for the
    // others.
    int expected = 0, mismatched = 0;
    for (size_t i = 0; i < WINDOWS_ENTRIES; i++) {
        int want = !strcmp(windows_entries[i], "KnownDllPath") || in_system32(windows_entries[i]);
        expected += want;
        if (seen[i] != want) {
            printf("dir.mismatch: %s %d\n", windows_entries[i], seen[i]);
            mismatched++;
        }
    }
    check("dir.entries_match_system32", mismatched, 0);
    check("dir.entries_counted", count, expected);
    Close(d);
    HANDLE d32 = NULL;
    init_oa(&oa, &us, L"\\KnownDlls32", OBJ_CASE_INSENSITIVE);
    s = OpenDir(&d32, 0x0003, &oa);
    check("dir32.open", s, 0);
    if (s >= 0)
        Close(d32);
}

static void link(void) {
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    HANDLE l = NULL;
    init_oa(&oa, &us, L"\\KnownDlls\\KnownDllPath", OBJ_CASE_INSENSITIVE);
    NTSTATUS s = OpenLink(&l, 0x0001 /* SYMBOLIC_LINK_QUERY */, &oa);
    check("link.open", s, 0);
    if (s < 0)
        return;
    WCHAR wbuf[260];
    UNICODE_STRING t = {0, sizeof wbuf, wbuf};
    ULONG ret = 0;
    s = QueryLink(l, &t, &ret);
    check("link.query", s, 0);
    char target[260];
    narrow(target, sizeof target, &t);
    check_str("link.target", target, "C:\\Windows\\System32");
    check("link.returned_length", ret, 40);
    Close(l);
}

static void opens(void) {
    static const struct {
        const char *tag;
        const wchar_t *name;
        ULONG attrs;
        unsigned long windows;
    } cases[] = {
        {"open.ntdll.dll", L"\\KnownDlls\\ntdll.dll", OBJ_CASE_INSENSITIVE, 0},
        {"open.kernel32.dll", L"\\KnownDlls\\kernel32.dll", OBJ_CASE_INSENSITIVE, 0},
        {"open.kernelbase.dll", L"\\KnownDlls\\kernelbase.dll", OBJ_CASE_INSENSITIVE, 0},
        {"open.user32.dll", L"\\KnownDlls\\user32.dll", OBJ_CASE_INSENSITIVE, 0},
        {"open.version.dll", L"\\KnownDlls\\version.dll", OBJ_CASE_INSENSITIVE, 0xC0000034},
        {"open.NTDLL.DLL.case_sensitive", L"\\KnownDlls\\NTDLL.DLL", 0, 0xC0000034},
        {"open.ntdll.dll.case_sensitive", L"\\KnownDlls\\ntdll.dll", 0, 0},
        {"open.ntdll.no_extension", L"\\KnownDlls\\ntdll", OBJ_CASE_INSENSITIVE, 0xC0000034},
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        HANDLE h;
        NTSTATUS s = open_section(cases[i].name, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY,
                                  cases[i].attrs, &h);
        check(cases[i].tag, s, cases[i].windows);
        if (s >= 0)
            Close(h);
    }
    static const struct {
        const char *tag;
        ACCESS_MASK access;
        unsigned long windows;
    } masks[] = {
        {"access.map_read", SECTION_MAP_READ, 0},
        {"access.map_execute", SECTION_MAP_EXECUTE, 0},
        {"access.query", SECTION_QUERY, 0},
        {"access.map_write", SECTION_MAP_WRITE, 0},
        {"access.all_access", SECTION_ALL_ACCESS, 0xC0000022},
        {"access.zero", 0, 0xC0000022},
    };
    for (size_t i = 0; i < sizeof masks / sizeof masks[0]; i++) {
        HANDLE h;
        NTSTATUS s = open_section(L"\\KnownDlls\\ntdll.dll", masks[i].access, OBJ_CASE_INSENSITIVE, &h);
        check(masks[i].tag, s, masks[i].windows);
        if (s >= 0)
            Close(h);
    }
}

static IMAGE_NT_HEADERS64 *nt_of(BYTE *m) {
    return (IMAGE_NT_HEADERS64 *)(m + ((IMAGE_DOS_HEADER *)m)->e_lfanew);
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
    check("query.basic", s, 0);
    if (s >= 0) {
        check("query.basic.attributes", basic.attributes, 0x01800000);
        check("query.basic.size_is_image_size", basic.size.QuadPart == nt_of(ntdll)->OptionalHeader.SizeOfImage,
              1);
    }
    BYTE img[64];
    memset(img, 0, sizeof img);
    s = QuerySection(h, 1, img, sizeof img, &ret);
    check("query.image", s, 0);
    if (s >= 0) {
        void *entry = *(void **)img;
        check("query.image.transfer_is_loaded_entry",
              entry == (void *)(ntdll + nt_of(ntdll)->OptionalHeader.AddressOfEntryPoint), 1);
    }
    Close(h);
}

static void map(const char *tag, const wchar_t *name, const char *module, unsigned long windows,
                int windows_loaded) {
    char k[96];
    HANDLE h;
    NTSTATUS s = open_section(name, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, OBJ_CASE_INSENSITIVE, &h);
    snprintf(k, sizeof k, "map.%s.open", tag);
    check(k, s, 0);
    if (s < 0)
        return;
    void *base = NULL;
    SIZE_T size = 0;
    s = MapView(h, (HANDLE)-1, &base, 0, 0, NULL, &size, 1 /* ViewShare */, 0, PAGE_READONLY);
    snprintf(k, sizeof k, "map.%s", tag);
    check(k, s, windows);
    if (s >= 0) {
        BYTE *loaded = (BYTE *)GetModuleHandleA(module);
        snprintf(k, sizeof k, "map.%s.module_loaded", tag);
        check(k, loaded != NULL, windows_loaded);
        if (loaded) {
            IMAGE_NT_HEADERS64 *nt = nt_of(loaded);
            IMAGE_DATA_DIRECTORY ed = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
            snprintf(k, sizeof k, "map.%s.at_loaded_base", tag);
            check(k, base == loaded, 0);
            snprintf(k, sizeof k, "map.%s.headers_match", tag);
            check(k, !memcmp(base, loaded, 0x400), 1);
            snprintf(k, sizeof k, "map.%s.exports_match", tag);
            check(k, !memcmp((BYTE *)base + ed.VirtualAddress, loaded + ed.VirtualAddress, ed.Size), 1);
            BYTE *zc = (BYTE *)GetProcAddress((HMODULE)loaded, "ZwClose");
            if (zc) {
                snprintf(k, sizeof k, "map.%s.zwclose_bytes_match", tag);
                check(k, !memcmp((BYTE *)base + (zc - loaded), zc, 32), 1);
            }
            snprintf(k, sizeof k, "map.%s.size_is_image_size", tag);
            check(k, size == nt->OptionalHeader.SizeOfImage, 1);
        }
        MEMORY_BASIC_INFORMATION mbi;
        VirtualQuery(base, &mbi, sizeof mbi);
        snprintf(k, sizeof k, "map.%s.type", tag);
        check(k, mbi.Type, 0x1000000);
        snprintf(k, sizeof k, "map.%s.protect", tag);
        check(k, mbi.Protect, 0x2);
        UnmapView((HANDLE)-1, base);
    }
    Close(h);
}

typedef struct {
    DWORD rva;
    const char *name;
} ZW;
static ZW zw[4096];

static ULONG number_of(const char *name) {
    IMAGE_DATA_DIRECTORY d = nt_of(ntdll)->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    IMAGE_EXPORT_DIRECTORY *ex = (IMAGE_EXPORT_DIRECTORY *)(ntdll + d.VirtualAddress);
    DWORD *names = (DWORD *)(ntdll + ex->AddressOfNames);
    WORD *ords = (WORD *)(ntdll + ex->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(ntdll + ex->AddressOfFunctions);
    int n = 0;
    for (DWORD i = 0; i < ex->NumberOfNames && n < 4096; i++) {
        const char *s = (const char *)(ntdll + names[i]);
        DWORD rva = funcs[ords[i]];
        if (s[0] == 'Z' && s[1] == 'w' && !(rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size))
            zw[n++] = (ZW){rva, s};
    }
    // Insertion sort by address: the export count is small.
    for (int i = 1; i < n; i++) {
        ZW t = zw[i];
        int j = i - 1;
        while (j >= 0 && zw[j].rva > t.rva) {
            zw[j + 1] = zw[j];
            j--;
        }
        zw[j + 1] = t;
    }
    for (int i = 0; i < n; i++)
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
    init_oa(&oa, &us, L"\\KnownDlls\\ntdll.dll", OBJ_CASE_INSENSITIVE);
    NTSTATUS s = raw3(&h, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, &oa, number_of("ZwOpenSection"));
    check("raw.open", s, 0);
    check("raw.open.handle_set", h != NULL, 1);
    if (s >= 0)
        Close(h);
}

// _snwprintf_s: the rules Microsoft Learn gives for it (no native run).
static void snw_case(const char *tag, size_t size, size_t count, const wchar_t *fmt, int want, const char *text) {
    wchar_t buf[16];
    char k[64], got[32];
    for (int i = 0; i < 16; i++)
        buf[i] = L'#';
    int r = Snw(buf, size, count, fmt, L"ab", 12);
    UNICODE_STRING us = {(USHORT)(wcsnlen(buf, 16) * 2), 32, buf};
    narrow(got, sizeof got, &us);
    snprintf(k, sizeof k, "snw.%s", tag);
    check(k, (unsigned long)r, (unsigned long)want);
    snprintf(k, sizeof k, "snw.%s.text", tag);
    check_str(k, got, text);
}

static void snwprintf_s(void) {
    check("snw.export", Snw != NULL, 1);
    if (!Snw)
        return;
    snw_case("fits", 16, 15, L"%s-%d", 5, "ab-12");
    snw_case("fits_truncate", 16, (size_t)-1, L"%s-%d", 5, "ab-12");
    snw_case("cut_truncate", 4, (size_t)-1, L"%s-%d", -1, "ab-");
    snw_case("cut_count", 16, 3, L"%s-%d", -1, "ab-");
    snw_case("count_zero", 16, 0, L"%s-%d", -1, "");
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
    Snw = (SnwprintfS)GetProcAddress(n, "_snwprintf_s");
    int exports = OpenDir && OpenSection && OpenLink && QueryDir && QueryLink && QuerySection && MapView &&
                  UnmapView && Close;
    check("exports", exports, 1);
    if (!exports)
        return 100;
    directory();
    link();
    opens();
    query();
    map("ntdll.dll", L"\\KnownDlls\\ntdll.dll", "ntdll.dll", 0x40000003, 1);
    map("kernel32.dll", L"\\KnownDlls\\kernel32.dll", "kernel32.dll", 0x40000003, 1);
    map("user32.dll", L"\\KnownDlls\\user32.dll", "user32.dll", 0, 0);
    raw_open();
    snwprintf_s();
    printf("failures: %d\n", failures);
    return failures;
}
