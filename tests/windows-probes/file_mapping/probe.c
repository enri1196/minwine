/*
 * File-mapping behaviour probe for real Windows (evidence for D170).
 *
 * What it is
 *   A standalone C program that records what Windows does for the file-mapping
 *   behaviours that D170 ("File sections, views and the VA manager") lists
 *   under "Windows checks (question 2)": the cases where the Microsoft
 *   documentation is silent or contradicts itself. Task 17 reads its output to
 *   decide goldens and self-checks. Until a run's output has been reviewed and
 *   recorded in docs/decisions/README.md, D170's rules stand.
 *
 * What it is not
 *   It is not a conformance gate. It contains no expected Windows return
 *   values and decides nothing: every line reports an observation. Fixture
 *   preconditions are checked so a setup error cannot masquerade as evidence.
 *   It is not part of any
 *   cargo or xtask build. It has no minwine dependencies. It is run only by
 *   .github/workflows/file-mapping-probe.yml (manual dispatch).
 *
 * Build (MSVC x64 Developer Command Prompt; kernel32 only, no CRT)
 *   cl /nologo /W4 /O1 /GS- probe.c /link /nodefaultlib /entry:probe_entry
 *      /subsystem:console kernel32.lib /out:probe.exe
 *   Every ntdll function is resolved at run time with GetProcAddress on
 *   ntdll.dll, so no ntdll import library is needed.
 *
 * Sources of the declarations
 *   Kernel32 functions and the PAGE_, MEM_, SEC_, SECTION_ and FILE_MAP_
 *   constants come from the SDK's <windows.h> at build time (nothing is copied
 *   into the repository). The ntdll types and function types below are written
 *   here from the public prototypes on Microsoft Learn (retrieved 2026-11-04):
 *     ZwCreateSection, ZwMapViewOfSection, ZwUnmapViewOfSection, ZwOpenSection,
 *     RtlGetVersion (windows-hardware/drivers/ddi/wdm);
 *     NtAllocateVirtualMemory, NtFreeVirtualMemory, ZwQueryVirtualMemory,
 *     ZwFlushVirtualMemory (windows-hardware/drivers/ddi/ntifs);
 *     NtQueryObject with PUBLIC_OBJECT_BASIC_INFORMATION and
 *     PUBLIC_OBJECT_TYPE_INFORMATION, RtlNtStatusToDosError
 *     (windows/win32/api/winternl).
 *   NtProtectVirtualMemory has no Learn page, so it is not called: the
 *   protection checks use VirtualProtect and report its Win32 result only.
 *   No code, header or table from Wine, ReactOS or any other runtime was used.
 *
 * Isolation
 *   Run without arguments, the program is a harness: it prints the INFO
 *   lines, creates a private temporary directory, and runs each check group in
 *   a child process of itself ("probe.exe --one N"), one at a time, with a
 *   60-second limit. A crash or hang in one group therefore cannot stop the
 *   others; the harness prints a RUN line with the child's exit code after
 *   each group. Most temporary files are delete-on-close; the file-effects
 *   group explicitly deletes its persistent readback file. The harness removes
 *   leftover files and its private directory at the end.
 *
 * Output grammar (one record per line, ASCII, fields separated by one space)
 *   INFO <key>=<value> ...                 environment and harness facts
 *   CHECK <item>.<name>: <inputs> -> <results>
 *       <item> is D170's Windows-check number (1..10) or X for a related
 *       extra; <inputs> and <results> are key=value fields without spaces.
 *       status=0xHHHHHHHH(NAME)   NTSTATUS from a direct ntdll call
 *       ret=0x...  err=N(NAME)    Win32 return value and GetLastError
 *                                 (SetLastError(0) is called first)
 *       q.*                       NtQueryVirtualMemory(MemoryBasicInformation)
 *                                 of the address after the call
 *       Hex values are authoritative. NAME is a convenience label from a
 *       small table in this file; "?" means the value is not in the table.
 *   RUN group=<id> index=N exit=0xHHHHHHHH [timeout=1]
 *   END groups=N nonzero=N
 *   The harness exit code is the number of groups whose child did not exit
 *   with 0 (a crash or a timeout), or 0xFF if the harness itself could not
 *   start.
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdarg.h>

/* ---------------------------------------------------------------- types -- */

typedef LONG nts;
typedef unsigned long long u64;

typedef struct {
    USHORT Length;
    USHORT MaximumLength;
    PWSTR Buffer;
} P_UNICODE_STRING;

typedef struct {
    ULONG Length;
    HANDLE RootDirectory;
    P_UNICODE_STRING *ObjectName;
    ULONG Attributes;
    PVOID SecurityDescriptor;
    PVOID SecurityQualityOfService;
} P_OBJECT_ATTRIBUTES;

typedef struct {
    union {
        nts Status;
        PVOID Pointer;
    } u;
    ULONG_PTR Information;
} P_IO_STATUS_BLOCK;

typedef struct {
    ULONG Attributes;
    ACCESS_MASK GrantedAccess;
    ULONG HandleCount;
    ULONG PointerCount;
    ULONG Reserved[10];
} P_PUBLIC_OBJECT_BASIC_INFORMATION;

typedef struct {
    P_UNICODE_STRING TypeName;
    ULONG Reserved[22];
} P_PUBLIC_OBJECT_TYPE_INFORMATION;

/* OBJECT_INFORMATION_CLASS and MEMORY_INFORMATION_CLASS values used here. */
#define K_ObjectBasicInformation 0
#define K_ObjectNameInformation 1
#define K_ObjectTypeInformation 2
#define K_MemoryBasicInformation 0

/* SECTION_INHERIT */
#define K_ViewShare 1
#define K_ViewUnmap 2

/* Constants that older SDK headers may lack. */
#ifndef SEC_COMMIT
#define SEC_COMMIT 0x08000000
#endif
#ifndef SEC_RESERVE
#define SEC_RESERVE 0x04000000
#endif
#ifndef SEC_IMAGE
#define SEC_IMAGE 0x01000000
#endif
#ifndef SEC_LARGE_PAGES
#define SEC_LARGE_PAGES 0x80000000
#endif
#ifndef FILE_MAP_EXECUTE
#define FILE_MAP_EXECUTE 0x0020
#endif
#ifndef SECTION_MAP_EXECUTE_EXPLICIT
#define SECTION_MAP_EXECUTE_EXPLICIT 0x0020
#endif
#ifndef MEM_LARGE_PAGES
#define MEM_LARGE_PAGES 0x20000000
#endif
#ifndef PAGE_WRITECOMBINE
#define PAGE_WRITECOMBINE 0x400
#endif
#define K_MEM_REPLACE_PLACEHOLDER 0x00004000

#define CUR ((HANDLE)(LONG_PTR)-1)
#define GRAN 0x10000
#define PG 0x1000

/* -------------------------------------------------- ntdll function types -- */

typedef nts(NTAPI *t_NtCreateSection)(PHANDLE, ACCESS_MASK, P_OBJECT_ATTRIBUTES *, PLARGE_INTEGER, ULONG, ULONG,
                                      HANDLE);
typedef nts(NTAPI *t_NtOpenSection)(PHANDLE, ACCESS_MASK, P_OBJECT_ATTRIBUTES *);
typedef nts(NTAPI *t_NtMapViewOfSection)(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, PLARGE_INTEGER, PSIZE_T,
                                         ULONG /* SECTION_INHERIT */, ULONG, ULONG);
typedef nts(NTAPI *t_NtUnmapViewOfSection)(HANDLE, PVOID);
typedef nts(NTAPI *t_NtAllocateVirtualMemory)(HANDLE, PVOID *, ULONG_PTR, PSIZE_T, ULONG, ULONG);
typedef nts(NTAPI *t_NtFreeVirtualMemory)(HANDLE, PVOID *, PSIZE_T, ULONG);
typedef nts(NTAPI *t_NtQueryVirtualMemory)(HANDLE, PVOID, ULONG /* MEMORY_INFORMATION_CLASS */, PVOID, SIZE_T,
                                           PSIZE_T);
typedef nts(NTAPI *t_NtFlushVirtualMemory)(HANDLE, PVOID *, PSIZE_T, P_IO_STATUS_BLOCK *);
typedef nts(NTAPI *t_NtQueryObject)(HANDLE, ULONG /* OBJECT_INFORMATION_CLASS */, PVOID, ULONG, PULONG);
typedef nts(NTAPI *t_RtlGetVersion)(OSVERSIONINFOW *);
typedef ULONG(NTAPI *t_RtlNtStatusToDosError)(nts);

static t_NtCreateSection pNtCreateSection;
static t_NtOpenSection pNtOpenSection;
static t_NtMapViewOfSection pNtMapViewOfSection;
static t_NtUnmapViewOfSection pNtUnmapViewOfSection;
static t_NtAllocateVirtualMemory pNtAllocateVirtualMemory;
static t_NtFreeVirtualMemory pNtFreeVirtualMemory;
static t_NtQueryVirtualMemory pNtQueryVirtualMemory;
static t_NtFlushVirtualMemory pNtFlushVirtualMemory;
static t_NtQueryObject pNtQueryObject;
static t_RtlGetVersion pRtlGetVersion;
static t_RtlNtStatusToDosError pRtlNtStatusToDosError;

/* ------------------------------------------------- freestanding support -- */

/* No CRT is linked, so the compiler's implicit memset/memcpy calls land here. */
void *__cdecl memset(void *d, int c, size_t n);
void *__cdecl memcpy(void *d, const void *s, size_t n);
#if defined(_MSC_VER)
#pragma function(memset, memcpy)
#endif
void *__cdecl memset(void *d, int c, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    while (n--) *p++ = (unsigned char)c;
    return d;
}
void *__cdecl memcpy(void *d, const void *s, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    const unsigned char *q = (const unsigned char *)s;
    while (n--) *p++ = *q++;
    return d;
}

static void wcopy(WCHAR *d, const WCHAR *s) {
    while ((*d++ = *s++) != 0) {
    }
}
static void wcat(WCHAR *d, const WCHAR *s) {
    while (*d) d++;
    wcopy(d, s);
}
static void wcat_dec(WCHAR *d, u64 v) {
    WCHAR t[24];
    int n = 0;
    do {
        t[n++] = (WCHAR)(L'0' + (int)(v % 10));
        v /= 10;
    } while (v);
    while (*d) d++;
    while (n) *d++ = t[--n];
    *d = 0;
}

/* ------------------------------------------------------------- output -- */

static HANDLE g_out;
static char g_line[8192];
static unsigned g_len;

static void ch(char c) {
    if (g_len < sizeof g_line - 2) g_line[g_len++] = c;
}
static void str(const char *s) {
    while (*s) ch(*s++);
}
static void hex(u64 v) {
    char t[17];
    int n = 0;
    str("0x");
    do {
        t[n++] = "0123456789ABCDEF"[v & 15];
        v >>= 4;
    } while (v);
    while (n) ch(t[--n]);
}
static void hex8(u64 v) {
    int i;
    str("0x");
    for (i = 7; i >= 0; i--) ch("0123456789ABCDEF"[(v >> (i * 4)) & 15]);
}
static void dec(u64 v) {
    char t[24];
    int n = 0;
    do {
        t[n++] = (char)('0' + (int)(v % 10));
        v /= 10;
    } while (v);
    while (n) ch(t[--n]);
}
static void wstr_n(const WCHAR *w, unsigned n) {
    unsigned i;
    for (i = 0; i < n && w[i]; i++) {
        WCHAR c = w[i];
        ch(c > 0x20 && c < 0x7F ? (char)c : '_');
    }
}

struct name {
    u64 v;
    const char *n;
};

static const struct name k_status[] = {
    {0x00000000, "SUCCESS"},
    {0x40000000, "OBJECT_NAME_EXISTS"},
    {0x40000003, "IMAGE_NOT_AT_BASE"},
    {0x80000005, "BUFFER_OVERFLOW"},
    {0xC0000001, "UNSUCCESSFUL"},
    {0xC0000002, "NOT_IMPLEMENTED"},
    {0xC0000003, "INVALID_INFO_CLASS"},
    {0xC0000004, "INFO_LENGTH_MISMATCH"},
    {0xC0000005, "ACCESS_VIOLATION"},
    {0xC0000006, "IN_PAGE_ERROR"},
    {0xC0000008, "INVALID_HANDLE"},
    {0xC000000D, "INVALID_PARAMETER"},
    {0xC0000017, "NO_MEMORY"},
    {0xC0000018, "CONFLICTING_ADDRESSES"},
    {0xC0000019, "NOT_MAPPED_VIEW"},
    {0xC000001A, "UNABLE_TO_FREE_VM"},
    {0xC000001B, "UNABLE_TO_DELETE_SECTION"},
    {0xC000001F, "INVALID_VIEW_SIZE"},
    {0xC0000020, "INVALID_FILE_FOR_SECTION"},
    {0xC0000021, "ALREADY_COMMITTED"},
    {0xC0000022, "ACCESS_DENIED"},
    {0xC0000023, "BUFFER_TOO_SMALL"},
    {0xC0000024, "OBJECT_TYPE_MISMATCH"},
    {0xC000002D, "NOT_COMMITTED"},
    {0xC0000030, "INVALID_PARAMETER_MIX"},
    {0xC0000033, "OBJECT_NAME_INVALID"},
    {0xC0000034, "OBJECT_NAME_NOT_FOUND"},
    {0xC0000035, "OBJECT_NAME_COLLISION"},
    {0xC0000040, "SECTION_TOO_BIG"},
    {0xC0000045, "INVALID_PAGE_PROTECTION"},
    {0xC000004E, "SECTION_PROTECTION"},
    {0xC0000061, "PRIVILEGE_NOT_HELD"},
    {0xC000007F, "DISK_FULL"},
    {0xC0000088, "NOT_MAPPED_DATA"},
    {0xC0000098, "FILE_INVALID"},
    {0xC000009F, "FREE_VM_NOT_AT_BASE"},
    {0xC00000A0, "MEMORY_NOT_ALLOCATED"},
    {0xC00000BB, "NOT_SUPPORTED"},
    {0xC00000EF, "INVALID_PARAMETER_1"},
    {0xC00000F0, "INVALID_PARAMETER_2"},
    {0xC00000F1, "INVALID_PARAMETER_3"},
    {0xC00000F2, "INVALID_PARAMETER_4"},
    {0xC00000F3, "INVALID_PARAMETER_5"},
    {0xC00000F4, "INVALID_PARAMETER_6"},
    {0xC00000F5, "INVALID_PARAMETER_7"},
    {0xC00000F6, "INVALID_PARAMETER_8"},
    {0xC00000F7, "INVALID_PARAMETER_9"},
    {0xC00000F8, "INVALID_PARAMETER_10"},
    {0xC00000F9, "INVALID_PARAMETER_11"},
    {0xC00000FA, "INVALID_PARAMETER_12"},
    {0xC000011E, "MAPPED_FILE_SIZE_ZERO"},
    {0xC000011F, "TOO_MANY_OPENED_FILES"},
    {0xC000012D, "COMMITMENT_LIMIT"},
    {0xC0000141, "INVALID_ADDRESS"},
    {0xC0000185, "IO_DEVICE_ERROR"},
    {0xC0000220, "MAPPED_ALIGNMENT"},
    {0xC0000243, "USER_MAPPED_FILE"},
    {0, 0},
};

static const struct name k_error[] = {
    {0, "SUCCESS"},
    {1, "INVALID_FUNCTION"},
    {4, "TOO_MANY_OPEN_FILES"},
    {5, "ACCESS_DENIED"},
    {6, "INVALID_HANDLE"},
    {8, "NOT_ENOUGH_MEMORY"},
    {31, "GEN_FAILURE"},
    {50, "NOT_SUPPORTED"},
    {87, "INVALID_PARAMETER"},
    {112, "DISK_FULL"},
    {183, "ALREADY_EXISTS"},
    {193, "BAD_EXE_FORMAT"},
    {487, "INVALID_ADDRESS"},
    {998, "NOACCESS"},
    {999, "SWAPERROR"},
    {1006, "FILE_INVALID"},
    {1132, "MAPPED_ALIGNMENT"},
    {1224, "USER_MAPPED_FILE"},
    {1314, "PRIVILEGE_NOT_HELD"},
    {1455, "COMMITMENT_LIMIT"},
    {0, 0},
};

static const char *lookup(const struct name *t, u64 v) {
    for (; t->n; t++)
        if (t->v == v) return t->n;
    return "?";
}

static void status(nts s) {
    hex8((ULONG)s);
    ch('(');
    str(lookup(k_status, (ULONG)s));
    ch(')');
}
static void error(DWORD e) {
    dec(e);
    ch('(');
    str(lookup(k_error, e));
    ch(')');
}
static void prot(ULONG p) {
    static const char *base[] = {"NOACCESS", "READONLY", "READWRITE", "WRITECOPY",
                                 "EXECUTE", "EXECUTE_READ", "EXECUTE_READWRITE", "EXECUTE_WRITECOPY"};
    ULONG low = p & 0xFF;
    int i, first = 1;
    hex(p);
    ch('(');
    if (p == 0) str("none");
    for (i = 0; i < 8; i++)
        if (low & (1u << i)) {
            if (!first) ch('|');
            str(base[i]);
            first = 0;
        }
    if (p & PAGE_GUARD) str(first ? "GUARD" : "+GUARD"), first = 0;
    if (p & PAGE_NOCACHE) str(first ? "NOCACHE" : "+NOCACHE"), first = 0;
    if (p & PAGE_WRITECOMBINE) str(first ? "WRITECOMBINE" : "+WRITECOMBINE"), first = 0;
    if (p & ~0x7FFu) str(first ? "?" : "+?");
    ch(')');
}

/*
 * Formatter: %s char string, %w wide string, %x 32-bit hex, %X 64-bit hex
 * (also pointers), %u 32-bit decimal, %U 64-bit decimal, %t NTSTATUS,
 * %e Win32 error, %p page protection, %% percent.
 */
static void vfmt(const char *f, va_list ap) {
    for (; *f; f++) {
        if (*f != '%') {
            ch(*f);
            continue;
        }
        switch (*++f) {
        case 's': str(va_arg(ap, const char *)); break;
        case 'w': wstr_n(va_arg(ap, const WCHAR *), 512); break;
        case 'x': hex(va_arg(ap, ULONG)); break;
        case 'X': hex(va_arg(ap, u64)); break;
        case 'u': dec(va_arg(ap, ULONG)); break;
        case 'U': dec(va_arg(ap, u64)); break;
        case 't': status(va_arg(ap, nts)); break;
        case 'e': error(va_arg(ap, DWORD)); break;
        case 'p': prot(va_arg(ap, ULONG)); break;
        case '%': ch('%'); break;
        default: ch('?'); break;
        }
    }
}

static void A(const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    vfmt(f, ap);
    va_end(ap);
}
static void B(const char *id) {
    g_len = 0;
    str("CHECK ");
    str(id);
    str(": ");
}
static void E(void) {
    DWORD w;
    g_line[g_len++] = '\r';
    g_line[g_len++] = '\n';
    WriteFile(g_out, g_line, g_len, &w, NULL);
    g_len = 0;
}
static void L(const char *id, const char *f, ...) {
    va_list ap;
    B(id);
    va_start(ap, f);
    vfmt(f, ap);
    va_end(ap);
    E();
}
static void INFO(const char *f, ...) {
    va_list ap;
    g_len = 0;
    str("INFO ");
    va_start(ap, f);
    vfmt(f, ap);
    va_end(ap);
    E();
}

/* Appends the NtQueryVirtualMemory view of an address. */
static void q(void *addr) {
    MEMORY_BASIC_INFORMATION m;
    SIZE_T len = 0;
    nts s;
    memset(&m, 0, sizeof m);
    s = pNtQueryVirtualMemory(CUR, addr, K_MemoryBasicInformation, &m, sizeof m, &len);
    if (s < 0) {
        A(" q.status=%t", s);
        return;
    }
    A(" q.base=%X q.alloc=%X q.aprot=%p q.size=%X q.state=%x q.prot=%p q.type=%x", (u64)m.BaseAddress,
      (u64)m.AllocationBase, m.AllocationProtect, (u64)m.RegionSize, m.State, m.Protect, m.Type);
}

static int readable(ULONG p) {
    if (p & PAGE_GUARD) return 0;
    switch (p & 0xFF) {
    case PAGE_READONLY:
    case PAGE_READWRITE:
    case PAGE_WRITECOPY:
    case PAGE_EXECUTE_READ:
    case PAGE_EXECUTE_READWRITE:
    case PAGE_EXECUTE_WRITECOPY: return 1;
    default: return 0;
    }
}

/* Protection of an address now, or 0 if it cannot be queried or is not committed. */
static ULONG prot_now(void *addr) {
    MEMORY_BASIC_INFORMATION m;
    SIZE_T len = 0;
    memset(&m, 0, sizeof m);
    if (pNtQueryVirtualMemory(CUR, addr, K_MemoryBasicInformation, &m, sizeof m, &len) < 0) return 0;
    if (m.State != MEM_COMMIT) return 0;
    return m.Protect;
}

/* Appends the first byte of an address when its page is readable. */
static void first_byte(void *addr) {
    if (readable(prot_now(addr)))
        A(" byte0=%x", (ULONG) * (volatile BYTE *)addr);
    else
        A(" byte0=unreadable");
}

/* ------------------------------------------------------------ helpers -- */

static WCHAR g_dir[MAX_PATH + 1];
static WCHAR g_path[MAX_PATH + 64];
static BYTE g_buf[4096];

static const ULONG k_prots[8] = {PAGE_NOACCESS,     PAGE_READONLY,         PAGE_READWRITE,
                                 PAGE_WRITECOPY,    PAGE_EXECUTE,          PAGE_EXECUTE_READ,
                                 PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY};

/*
 * A new file of `size` bytes, opened for read, write and execute, delete on
 * close. Page n of the file is filled with the byte 'A' + n % 26, so a view's
 * first byte shows which file page it maps.
 */
static HANDLE new_file(ULONG size) {
    static ULONG counter;
    HANDLE f;
    ULONG off;
    g_path[0] = 0;
    wcat(g_path, g_dir);
    wcat(g_path, L"\\p");
    wcat_dec(g_path, GetCurrentProcessId());
    wcat(g_path, L"_");
    wcat_dec(g_path, ++counter);
    wcat(g_path, L".bin");
    f = CreateFileW(g_path, GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE | DELETE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS,
                    FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    if (f == INVALID_HANDLE_VALUE) {
        L("setup", "api=CreateFileW size=%x -> err=%e", size, GetLastError());
        return NULL;
    }
    for (off = 0; off < size; off += sizeof g_buf) {
        ULONG n = size - off < sizeof g_buf ? size - off : (ULONG)sizeof g_buf;
        ULONG i;
        DWORD w = 0;
        for (i = 0; i < n; i++) g_buf[i] = (BYTE)('A' + (off / PG) % 26);
        if (!WriteFile(f, g_buf, n, &w, NULL) || w != n) {
            L("setup", "api=WriteFile -> err=%e", GetLastError());
            CloseHandle(f);
            return NULL;
        }
    }
    return f;
}

/* A pagefile-backed section with SECTION_ALL_ACCESS. */
static nts pf_section(HANDLE *s, u64 size, ULONG protect) {
    LARGE_INTEGER li;
    li.QuadPart = (LONGLONG)size;
    *s = NULL;
    return pNtCreateSection(s, SECTION_ALL_ACCESS, NULL, &li, protect, SEC_COMMIT, NULL);
}

/* A file-backed section of the whole file with SECTION_ALL_ACCESS. */
static nts file_section(HANDLE *s, HANDLE f, ULONG protect) {
    *s = NULL;
    return pNtCreateSection(s, SECTION_ALL_ACCESS, NULL, NULL, protect, SEC_COMMIT, f);
}

static nts map(HANDLE s, void **base, SIZE_T *size, u64 off, ULONG protect) {
    LARGE_INTEGER li;
    li.QuadPart = (LONGLONG)off;
    return pNtMapViewOfSection(s, CUR, base, 0, 0, &li, size, K_ViewShare, 0, protect);
}

static void unmap(void *base) {
    if (base) pNtUnmapViewOfSection(CUR, base);
}

static void hclose(HANDLE h) {
    if (h && h != INVALID_HANDLE_VALUE) CloseHandle(h);
}

/* A free, 64 KiB aligned address range of `len` bytes (reserved, then released). */
static ULONG_PTR free_area(SIZE_T len) {
    void *p = VirtualAlloc(NULL, len, MEM_RESERVE, PAGE_NOACCESS);
    if (!p) return 0;
    VirtualFree(p, 0, MEM_RELEASE);
    return (ULONG_PTR)p;
}

static ACCESS_MASK granted(HANDLE h, nts *st) {
    P_PUBLIC_OBJECT_BASIC_INFORMATION b;
    ULONG ret = 0;
    memset(&b, 0, sizeof b);
    *st = pNtQueryObject(h, K_ObjectBasicInformation, &b, sizeof b, &ret);
    return b.GrantedAccess;
}

static void A_granted(HANDLE h) {
    nts st;
    ACCESS_MASK g;
    if (!h) return;
    g = granted(h, &st);
    if (st < 0)
        A(" granted.status=%t", st);
    else
        A(" granted=%x", g);
}

/* =============================================================== checks == */

/* --- 1. unaligned offsets and bases: STATUS_MAPPED_ALIGNMENT or rounding? */

static void c1_alignment_nt(void) {
    static const struct {
        u64 off;
        SIZE_T size;
    } cs[] = {{0x1000, 0},    {0x1000, 0x1000}, {0x10, 0x1000}, {0xFFFF, 0x1000},
              {0x8000, 0x1000}, {0x10000, 0},   {0x10000, 0x1000}};
    HANDLE f = new_file(0x30000), s;
    nts st;
    unsigned i;
    ULONG_PTR area;
    if (!f) return;
    st = file_section(&s, f, PAGE_READWRITE);
    if (st < 0) {
        L("1.setup", "api=NtCreateSection file=0x30000 prot=READWRITE -> status=%t", st);
        hclose(f);
        return;
    }
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        void *base = NULL;
        SIZE_T size = cs[i].size;
        LARGE_INTEGER off;
        off.QuadPart = (LONGLONG)cs[i].off;
        st = pNtMapViewOfSection(s, CUR, &base, 0, 0, &off, &size, K_ViewShare, 0, PAGE_READWRITE);
        B("1.nt_offset");
        A("api=NtMapViewOfSection section=file:0x30000:READWRITE view=READWRITE off_in=%X size_in=%X -> "
          "status=%t base=%X size=%X off_out=%X",
          cs[i].off, (u64)cs[i].size, st, (u64)base, (u64)size, (u64)off.QuadPart);
        if (st >= 0) first_byte(base);
        E();
        if (st >= 0) unmap(base);
    }
    area = free_area(0x100000);
    {
        static const struct {
            ULONG_PTR delta;
            SIZE_T size;
        } bs[] = {{0x1000, 0x1000}, {0x10, 0x1000}, {0x8000, 0x1000}, {0x10000, 0x1000}, {0x1000, 0}};
        for (i = 0; area && i < sizeof bs / sizeof bs[0]; i++) {
            void *base = (void *)(area + bs[i].delta);
            SIZE_T size = bs[i].size;
            st = map(s, &base, &size, 0, PAGE_READWRITE);
            B("1.nt_base");
            A("api=NtMapViewOfSection section=file:0x30000:READWRITE view=READWRITE base_in=free64k+%X off_in=0x0 "
              "size_in=%X -> status=%t base=%X size=%X",
              (u64)bs[i].delta, (u64)bs[i].size, st, (u64)base, (u64)size);
            if (st >= 0) {
                A(" base_minus_free64k=%X", (u64)((ULONG_PTR)base - area));
                first_byte(base);
            }
            E();
            if (st >= 0) unmap(base);
        }
    }
    hclose(s);
    hclose(f);
}

static void c1_alignment_w32(void) {
    static const struct {
        DWORD off;
        SIZE_T size;
    } cs[] = {{0x1000, 0}, {0x1000, 0x1000}, {0x10, 0x1000}, {0x8000, 0x1000}, {0x10000, 0x1000}};
    HANDLE f = new_file(0x30000), h;
    unsigned i;
    ULONG_PTR area;
    if (!f) return;
    SetLastError(0);
    h = CreateFileMappingW(f, NULL, PAGE_READWRITE, 0, 0, NULL);
    if (!h) {
        L("1.setup", "api=CreateFileMappingW file=0x30000 prot=READWRITE -> ret=0x0 err=%e", GetLastError());
        hclose(f);
        return;
    }
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        void *v;
        DWORD e;
        SetLastError(0);
        v = MapViewOfFile(h, FILE_MAP_WRITE, 0, cs[i].off, cs[i].size);
        e = GetLastError();
        B("1.w32_offset");
        A("api=MapViewOfFile mapping=file:0x30000:READWRITE access=FILE_MAP_WRITE off_in=%x size_in=%X -> ret=%X "
          "err=%e",
          cs[i].off, (u64)cs[i].size, (u64)v, e);
        if (v) q(v), first_byte(v);
        E();
        if (v) UnmapViewOfFile(v);
    }
    area = free_area(0x100000);
    {
        static const ULONG_PTR ds[] = {0x1000, 0x10, 0x8000, 0x10000};
        for (i = 0; area && i < sizeof ds / sizeof ds[0]; i++) {
            void *v;
            DWORD e;
            SetLastError(0);
            v = MapViewOfFileEx(h, FILE_MAP_WRITE, 0, 0, 0x1000, (void *)(area + ds[i]));
            e = GetLastError();
            B("1.w32_base");
            A("api=MapViewOfFileEx mapping=file:0x30000:READWRITE access=FILE_MAP_WRITE base_in=free64k+%X "
              "size_in=0x1000 -> ret=%X err=%e",
              (u64)ds[i], (u64)v, e);
            if (v) A(" base_minus_free64k=%X", (u64)((ULONG_PTR)v - area));
            E();
            if (v) UnmapViewOfFile(v);
        }
    }
    hclose(h);
    hclose(f);
}

/* --- 2. views past the section's end; a pagefile section without a size */

static void map_case(const char *id, const char *what, HANDLE s, u64 off, SIZE_T size) {
    void *base = NULL;
    SIZE_T sz = size;
    nts st = map(s, &base, &sz, off, PAGE_READONLY);
    B(id);
    A("api=NtMapViewOfSection section=%s view=READONLY off_in=%X size_in=%X -> status=%t base=%X size=%X", what, off,
      (u64)size, st, (u64)base, (u64)sz);
    if (st >= 0) q(base);
    E();
    if (st >= 0) unmap(base);
}

static void c2_past_end_nt(void) {
    HANDLE s, f;
    nts st = pf_section(&s, 0x21000, PAGE_READWRITE);
    if (st < 0) {
        L("2.setup", "api=NtCreateSection pagefile=0x21000 -> status=%t", st);
    } else {
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0x30000, 0);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0x40000, 0);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0x20000, 0);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0x20000, 0x1000);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0x20000, 0x2000);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0, 0x21000);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0, 0x21001);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0, 0x22000);
        map_case("2.nt_past_end", "pagefile:0x21000:READWRITE", s, 0, 0x100000);
        hclose(s);
    }
    st = pf_section(&s, 0x20000, PAGE_READWRITE);
    if (st >= 0) {
        map_case("2.nt_past_end", "pagefile:0x20000:READWRITE", s, 0x20000, 0);
        map_case("2.nt_past_end", "pagefile:0x20000:READWRITE", s, 0x20000, 0x1000);
        map_case("2.nt_past_end", "pagefile:0x20000:READWRITE", s, 0x10000, 0x10001);
        hclose(s);
    }
    f = new_file(0x20800);
    if (f) {
        st = file_section(&s, f, PAGE_READONLY);
        if (st < 0) {
            L("2.setup", "api=NtCreateSection file=0x20800 prot=READONLY -> status=%t", st);
        } else {
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0, 0);
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0, 0x20800);
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0, 0x21000);
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0, 0x21001);
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0x20000, 0x1000);
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0x20000, 0x2000);
            map_case("2.nt_past_end", "file:0x20800:READONLY", s, 0x30000, 0);
            hclose(s);
        }
        hclose(f);
    }
}

static void w32_map_case(const char *id, const char *what, HANDLE h, DWORD off, SIZE_T size) {
    void *v;
    DWORD e;
    SetLastError(0);
    v = MapViewOfFile(h, FILE_MAP_READ, 0, off, size);
    e = GetLastError();
    B(id);
    A("api=MapViewOfFile mapping=%s access=FILE_MAP_READ off_in=%x size_in=%X -> ret=%X err=%e", what, off,
      (u64)size, (u64)v, e);
    if (v) q(v);
    E();
    if (v) UnmapViewOfFile(v);
}

static void c2_past_end_w32(void) {
    HANDLE h;
    SetLastError(0);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x21000, NULL);
    if (!h) {
        L("2.setup", "api=CreateFileMappingW pagefile=0x21000 -> ret=0x0 err=%e", GetLastError());
    } else {
        w32_map_case("2.w32_past_end", "pagefile:0x21000:READWRITE", h, 0x30000, 0);
        w32_map_case("2.w32_past_end", "pagefile:0x21000:READWRITE", h, 0x20000, 0);
        w32_map_case("2.w32_past_end", "pagefile:0x21000:READWRITE", h, 0x20000, 0x2000);
        w32_map_case("2.w32_past_end", "pagefile:0x21000:READWRITE", h, 0, 0x21001);
        w32_map_case("2.w32_past_end", "pagefile:0x21000:READWRITE", h, 0, 0x22000);
        hclose(h);
    }
    SetLastError(0);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x20000, NULL);
    if (h) {
        w32_map_case("2.w32_past_end", "pagefile:0x20000:READWRITE", h, 0x20000, 0);
        w32_map_case("2.w32_past_end", "pagefile:0x20000:READWRITE", h, 0x20000, 0x1000);
        hclose(h);
    }
}

static void c2_pagefile_nosize(void) {
    HANDLE s = NULL, h;
    LARGE_INTEGER zero;
    nts st;
    DWORD e;
    st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, NULL, PAGE_READWRITE, SEC_COMMIT, NULL);
    L("2.nt_pagefile_nosize", "api=NtCreateSection file=NULL MaximumSize=NULL prot=READWRITE attrs=SEC_COMMIT -> status=%t",
      st);
    if (st >= 0) hclose(s);
    zero.QuadPart = 0;
    s = NULL;
    st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, &zero, PAGE_READWRITE, SEC_COMMIT, NULL);
    L("2.nt_pagefile_nosize", "api=NtCreateSection file=NULL MaximumSize=0 prot=READWRITE attrs=SEC_COMMIT -> status=%t",
      st);
    if (st >= 0) hclose(s);
    SetLastError(0);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0, NULL);
    e = GetLastError();
    L("2.w32_pagefile_nosize", "api=CreateFileMappingW file=INVALID_HANDLE_VALUE size=0 prot=READWRITE -> ret=%X err=%e",
      (u64)h, e);
    hclose(h);
    SetLastError(0);
    h = CreateFileMappingW(NULL, NULL, PAGE_READWRITE, 0, 0, NULL);
    e = GetLastError();
    L("2.w32_pagefile_nosize", "api=CreateFileMappingW file=NULL size=0 prot=READWRITE -> ret=%X err=%e", (u64)h, e);
    hclose(h);
}

/* --- 3. the VirtualProtect bound on views; WRITECOPY on a shared view */

static void c3_protect_matrix(void) {
    unsigned si, vi, ni;
    for (si = 0; si < 8; si++) {
        for (vi = 0; vi < 8; vi++) {
            HANDLE s;
            void *base = NULL;
            SIZE_T size = 0;
            nts st = pf_section(&s, 0x10000, k_prots[si]);
            if (st < 0) {
                if (vi == 0) L("3.section", "api=NtCreateSection pagefile=0x10000 prot=%p -> status=%t", k_prots[si], st);
                break;
            }
            st = map(s, &base, &size, 0, k_prots[vi]);
            L("3.map", "api=NtMapViewOfSection section=pagefile:0x10000:%p view=%p -> status=%t", k_prots[si],
              k_prots[vi], st);
            if (st >= 0) {
                for (ni = 0; ni < 8; ni++) {
                    void *page = (BYTE *)base + ni * PG;
                    DWORD old = 0xFFFFFFFF, e;
                    BOOL ok;
                    SetLastError(0);
                    ok = VirtualProtect(page, PG, k_prots[ni], &old);
                    e = GetLastError();
                    B("3.protect");
                    A("api=VirtualProtect section=%p view=%p new=%p -> ret=%u err=%e old=%x", k_prots[si], k_prots[vi],
                      k_prots[ni], (ULONG)ok, e, old);
                    q(page);
                    E();
                }
                unmap(base);
            }
            hclose(s);
        }
    }
}

/* A view of a file section: the bound for file-backed views, which the matrix above does with pagefile ones. */
static void c3_protect_file(void) {
    static const struct {
        ULONG sec, view, nw;
    } cs[] = {
        {PAGE_READWRITE, PAGE_READWRITE, PAGE_WRITECOPY},
        {PAGE_READWRITE, PAGE_READONLY, PAGE_READWRITE},
        {PAGE_READWRITE, PAGE_WRITECOPY, PAGE_READWRITE},
        {PAGE_READWRITE, PAGE_WRITECOPY, PAGE_READONLY},
        {PAGE_READONLY, PAGE_READONLY, PAGE_WRITECOPY},
        {PAGE_EXECUTE_READWRITE, PAGE_READWRITE, PAGE_EXECUTE_READWRITE},
        {PAGE_EXECUTE_READWRITE, PAGE_READONLY, PAGE_EXECUTE_READ},
        {PAGE_EXECUTE_READ, PAGE_READONLY, PAGE_EXECUTE_READ},
    };
    unsigned i;
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        HANDLE f = new_file(0x2000), s;
        void *base = NULL;
        SIZE_T size = 0;
        nts st;
        if (!f) return;
        st = file_section(&s, f, cs[i].sec);
        if (st >= 0) st = map(s, &base, &size, 0, cs[i].view);
        if (st < 0) {
            L("3.file_protect", "section=file:0x2000:%p view=%p -> setup_status=%t", cs[i].sec, cs[i].view, st);
        } else {
            DWORD old = 0xFFFFFFFF, e;
            BOOL ok;
            SetLastError(0);
            ok = VirtualProtect(base, PG, cs[i].nw, &old);
            e = GetLastError();
            B("3.file_protect");
            A("api=VirtualProtect section=file:0x2000:%p view=%p new=%p -> ret=%u err=%e old=%x", cs[i].sec, cs[i].view,
              cs[i].nw, (ULONG)ok, e, old);
            q(base);
            E();
            unmap(base);
        }
        hclose(s);
        hclose(f);
    }
}

/* What a written copy-on-write page reports (D170 records a known difference). */
static void c3_cow_write(void) {
    HANDLE f = new_file(0x2000), s;
    void *base = NULL;
    SIZE_T size = 0;
    nts st;
    if (!f) return;
    st = file_section(&s, f, PAGE_READWRITE);
    if (st >= 0) st = map(s, &base, &size, 0, PAGE_WRITECOPY);
    if (st < 0) {
        L("3.cow_write", "setup -> status=%t", st);
    } else {
        B("3.cow_write");
        A("before_write page0");
        q(base);
        E();
        *(volatile BYTE *)base = 0x5A;
        B("3.cow_write");
        A("after_write page0");
        q(base);
        E();
        B("3.cow_write");
        A("after_write page1");
        q((BYTE *)base + PG);
        E();
        {
            BYTE b = 0;
            DWORD r = 0;
            LARGE_INTEGER z;
            z.QuadPart = 0;
            SetFilePointerEx(f, z, NULL, FILE_BEGIN);
            ReadFile(f, &b, 1, &r, NULL);
            L("3.cow_write", "file_byte0_after_write -> byte=%x read=%u", (ULONG)b, r);
        }
        unmap(base);
    }
    hclose(s);
    hclose(f);
}

/* --- 4. NtFreeVirtualMemory / VirtualFree and MEM_COMMIT on views */

static nts fresh_view(HANDLE *s, void **base, ULONG sec, ULONG view) {
    SIZE_T size = 0;
    nts st = pf_section(s, 0x10000, sec);
    *base = NULL;
    if (st < 0) return st;
    st = map(*s, base, &size, 0, view);
    if (st < 0) {
        hclose(*s);
        *s = NULL;
    }
    return st;
}

static void c4_free(void) {
    static const struct {
        const char *what;
        ULONG delta;
        SIZE_T size;
        ULONG type;
    } cs[] = {
        {"release_base", 0, 0, MEM_RELEASE},
        {"release_inner", 0x1000, 0, MEM_RELEASE},
        {"release_base_sized", 0, 0x10000, MEM_RELEASE},
        {"decommit_page", 0, 0x1000, MEM_DECOMMIT},
        {"decommit_all", 0, 0, MEM_DECOMMIT},
        {"decommit_inner", 0x1000, 0x1000, MEM_DECOMMIT},
    };
    unsigned i;
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        HANDLE s;
        void *base;
        nts st = fresh_view(&s, &base, PAGE_READWRITE, PAGE_READWRITE);
        if (st < 0) {
            L("4.setup", "fresh_view -> status=%t", st);
            return;
        }
        {
            void *b = (BYTE *)base + cs[i].delta;
            SIZE_T sz = cs[i].size;
            st = pNtFreeVirtualMemory(CUR, &b, &sz, cs[i].type);
            B("4.nt_free");
            A("api=NtFreeVirtualMemory view=pagefile:0x10000:READWRITE case=%s base_in=view+%x size_in=%X type=%x -> "
              "status=%t base=%X size=%X",
              cs[i].what, cs[i].delta, (u64)cs[i].size, cs[i].type, st, (u64)b, (u64)sz);
            q(base);
            E();
        }
        unmap(base);
        hclose(s);

        st = fresh_view(&s, &base, PAGE_READWRITE, PAGE_READWRITE);
        if (st < 0) return;
        {
            BOOL ok;
            DWORD e;
            SetLastError(0);
            ok = VirtualFree((BYTE *)base + cs[i].delta, cs[i].size, cs[i].type);
            e = GetLastError();
            B("4.w32_free");
            A("api=VirtualFree view=pagefile:0x10000:READWRITE case=%s base_in=view+%x size_in=%X type=%x -> ret=%u "
              "err=%e",
              cs[i].what, cs[i].delta, (u64)cs[i].size, cs[i].type, (ULONG)ok, e);
            q(base);
            E();
        }
        unmap(base);
        hclose(s);
    }
}

static void c4_commit(void) {
    static const struct {
        ULONG sec, view, type, nw;
    } cs[] = {
        {PAGE_READWRITE, PAGE_READWRITE, MEM_COMMIT, PAGE_READWRITE},
        {PAGE_READWRITE, PAGE_READWRITE, MEM_COMMIT, PAGE_READONLY},
        {PAGE_READWRITE, PAGE_READWRITE, MEM_COMMIT, PAGE_NOACCESS},
        {PAGE_READWRITE, PAGE_READWRITE, MEM_COMMIT, PAGE_WRITECOPY},
        {PAGE_READWRITE, PAGE_READWRITE, MEM_COMMIT, PAGE_EXECUTE_READ},
        {PAGE_READWRITE, PAGE_READONLY, MEM_COMMIT, PAGE_READONLY},
        {PAGE_READWRITE, PAGE_READONLY, MEM_COMMIT, PAGE_READWRITE},
        {PAGE_READWRITE, PAGE_READONLY, MEM_COMMIT, PAGE_WRITECOPY},
        {PAGE_READWRITE, PAGE_WRITECOPY, MEM_COMMIT, PAGE_READWRITE},
        {PAGE_READWRITE, PAGE_WRITECOPY, MEM_COMMIT, PAGE_READONLY},
        {PAGE_EXECUTE_READWRITE, PAGE_READWRITE, MEM_COMMIT, PAGE_EXECUTE_READWRITE},
        {PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_READ, MEM_COMMIT, PAGE_EXECUTE_READ},
        {PAGE_READWRITE, PAGE_READWRITE, MEM_RESERVE, PAGE_READWRITE},
        {PAGE_READWRITE, PAGE_READWRITE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE},
    };
    unsigned i;
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        int pass;
        for (pass = 0; pass < 2; pass++) {
            HANDLE s;
            void *base, *writer = NULL;
            SIZE_T wsz = 0;
            nts st = fresh_view(&s, &base, cs[i].sec, cs[i].view);
            if (st < 0) {
                L("4.setup", "fresh_view section=%p view=%p -> status=%t", cs[i].sec, cs[i].view, st);
                break;
            }
            /* A second, read/write view writes a marker the commit must keep or lose. */
            if (map(s, &writer, &wsz, 0, PAGE_READWRITE) >= 0) *(volatile BYTE *)writer = 0x5A;
            if (pass == 0) {
                void *b = base;
                SIZE_T sz = PG;
                st = pNtAllocateVirtualMemory(CUR, &b, 0, &sz, cs[i].type, cs[i].nw);
                B("4.nt_commit");
                A("api=NtAllocateVirtualMemory section=pagefile:0x10000:%p view=%p type=%x prot=%p size_in=0x1000 -> "
                  "status=%t base=%X size=%X",
                  cs[i].sec, cs[i].view, cs[i].type, cs[i].nw, st, (u64)b, (u64)sz);
            } else {
                void *r;
                DWORD e;
                SetLastError(0);
                r = VirtualAlloc(base, PG, cs[i].type, cs[i].nw);
                e = GetLastError();
                B("4.w32_commit");
                A("api=VirtualAlloc section=pagefile:0x10000:%p view=%p type=%x prot=%p size_in=0x1000 -> ret=%X "
                  "err=%e",
                  cs[i].sec, cs[i].view, cs[i].type, cs[i].nw, (u64)r, e);
                if (r) A(" ret_is_view=%u", (ULONG)(r == base));
            }
            q(base);
            first_byte(base);
            E();
            unmap(writer);
            unmap(base);
            hclose(s);
        }
    }
}

/* --- 5. FlushViewOfFile on private memory, and a flush range past the view */

static void nt_flush_case(const char *id, const char *what, void *addr, SIZE_T size, void *view) {
    void *b = addr;
    SIZE_T sz = size;
    P_IO_STATUS_BLOCK io;
    nts st;
    io.u.Status = 0x12345678;
    io.Information = 0x77;
    st = pNtFlushVirtualMemory(CUR, &b, &sz, &io);
    B(id);
    A("api=NtFlushVirtualMemory target=%s size_in=%X", what, (u64)size);
    if (view) A(" addr_in=view+%X", (u64)((ULONG_PTR)addr - (ULONG_PTR)view));
    else A(" addr_in=%X", (u64)addr);
    A(" -> status=%t base=%X size=%X io.status=%x io.info=%X", st, (u64)b, (u64)sz, (ULONG)io.u.Status,
      (u64)io.Information);
    if (view && st >= 0) A(" base_minus_view=%X", (u64)((ULONG_PTR)b - (ULONG_PTR)view));
    E();
}

static void w32_flush_case(const char *id, const char *what, void *addr, SIZE_T size, void *view) {
    BOOL ok;
    DWORD e;
    SetLastError(0);
    ok = FlushViewOfFile(addr, size);
    e = GetLastError();
    B(id);
    A("api=FlushViewOfFile target=%s size_in=%X", what, (u64)size);
    if (view) A(" addr_in=view+%X", (u64)((ULONG_PTR)addr - (ULONG_PTR)view));
    else A(" addr_in=%X", (u64)addr);
    A(" -> ret=%u err=%e", (ULONG)ok, e);
    E();
}

static void c5_flush_view(void) {
    static const struct {
        ULONG delta;
        SIZE_T size;
    } cs[] = {{0x1800, 0x100000}, {0x1800, 0}, {0x1800, 0x10}, {0, 0}, {0x2FFF, 2}, {0x2000, 0x2000}};
    HANDLE f = new_file(0x3000), s;
    void *base = NULL;
    SIZE_T size = 0;
    unsigned i;
    nts st;
    if (!f) return;
    st = file_section(&s, f, PAGE_READWRITE);
    if (st >= 0) st = map(s, &base, &size, 0, PAGE_READWRITE);
    if (st < 0) {
        L("5.setup", "file view -> status=%t", st);
        hclose(s);
        hclose(f);
        return;
    }
    L("5.view", "file=0x3000 view=READWRITE -> size=%X", (u64)size);
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        nt_flush_case("5.nt_flush_view", "file:0x3000:READWRITE", (BYTE *)base + cs[i].delta, cs[i].size, base);
        w32_flush_case("5.w32_flush_view", "file:0x3000:READWRITE", (BYTE *)base + cs[i].delta, cs[i].size, base);
    }
    /* The address just past the view: what follows it is whatever the process has there. */
    B("5.after_view");
    A("addr=view+0x3000");
    q((BYTE *)base + 0x3000);
    E();
    nt_flush_case("5.nt_flush_view", "file:0x3000:READWRITE", (BYTE *)base + 0x3000, 0, base);
    w32_flush_case("5.w32_flush_view", "file:0x3000:READWRITE", (BYTE *)base + 0x3000, 0, base);
    unmap(base);
    hclose(s);
    hclose(f);
}

static void c5_flush_other(void) {
    HANDLE s;
    void *base = NULL, *priv, *resv;
    SIZE_T size = 0;
    ULONG_PTR area;
    nts st;
    priv = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (priv) {
        nt_flush_case("5.nt_flush_private", "private:committed", priv, 0, NULL);
        nt_flush_case("5.nt_flush_private", "private:committed", priv, PG, NULL);
        w32_flush_case("5.w32_flush_private", "private:committed", priv, 0, NULL);
        w32_flush_case("5.w32_flush_private", "private:committed", priv, PG, NULL);
        VirtualFree(priv, 0, MEM_RELEASE);
    }
    resv = VirtualAlloc(NULL, 0x10000, MEM_RESERVE, PAGE_NOACCESS);
    if (resv) {
        nt_flush_case("5.nt_flush_private", "private:reserved", resv, 0, NULL);
        w32_flush_case("5.w32_flush_private", "private:reserved", resv, 0, NULL);
        VirtualFree(resv, 0, MEM_RELEASE);
    }
    area = free_area(0x10000);
    if (area) {
        nt_flush_case("5.nt_flush_free", "free", (void *)area, 0, NULL);
        w32_flush_case("5.w32_flush_free", "free", (void *)area, 0, NULL);
    }
    nt_flush_case("5.nt_flush_image", "image:probe.exe", GetModuleHandleW(NULL), 0, NULL);
    w32_flush_case("5.w32_flush_image", "image:probe.exe", GetModuleHandleW(NULL), 0, NULL);
    st = pf_section(&s, 0x10000, PAGE_READWRITE);
    if (st >= 0 && map(s, &base, &size, 0, PAGE_READWRITE) >= 0) {
        nt_flush_case("5.nt_flush_pagefile", "pagefile:0x10000:READWRITE", base, 0, base);
        w32_flush_case("5.w32_flush_pagefile", "pagefile:0x10000:READWRITE", base, 0, base);
        unmap(base);
    }
    hclose(s);
    {
        HANDLE f = new_file(0x2000), fs;
        base = NULL;
        size = 0;
        if (f && file_section(&fs, f, PAGE_READWRITE) >= 0) {
            if (map(fs, &base, &size, 0, PAGE_WRITECOPY) >= 0) {
                *(volatile BYTE *)base = 0x5A;
                nt_flush_case("5.nt_flush_cow", "file:0x2000:WRITECOPY-written", base, 0, base);
                w32_flush_case("5.w32_flush_cow", "file:0x2000:WRITECOPY-written", base, 0, base);
                unmap(base);
            }
            hclose(fs);
        }
        hclose(f);
    }
}

/* --- 6. MapViewOfFile with FILE_MAP_EXECUTE alone, and with 0 */

static void c6_map_access(void) {
    static const ULONG secs[] = {PAGE_READWRITE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE};
    static const struct {
        const char *n;
        DWORD a;
    } acc[] = {
        {"0", 0},
        {"EXECUTE", FILE_MAP_EXECUTE},
        {"EXECUTE|READ", FILE_MAP_EXECUTE | FILE_MAP_READ},
        {"EXECUTE|WRITE", FILE_MAP_EXECUTE | FILE_MAP_WRITE},
        {"EXECUTE|COPY", FILE_MAP_EXECUTE | FILE_MAP_COPY},
        {"READ", FILE_MAP_READ},
        {"WRITE", FILE_MAP_WRITE},
        {"COPY", FILE_MAP_COPY},
        {"COPY|WRITE", FILE_MAP_COPY | FILE_MAP_WRITE},
        {"ALL_ACCESS", FILE_MAP_ALL_ACCESS},
        {"ALL_ACCESS|EXECUTE", FILE_MAP_ALL_ACCESS | FILE_MAP_EXECUTE},
        {"SECTION_MAP_EXECUTE", SECTION_MAP_EXECUTE},
        {"SECTION_QUERY", SECTION_QUERY},
        {"SECTION_EXTEND_SIZE", SECTION_EXTEND_SIZE},
    };
    unsigned si, ai;
    for (si = 0; si < sizeof secs / sizeof secs[0]; si++) {
        int handle_kind;
        for (handle_kind = 0; handle_kind < 2; handle_kind++) {
            HANDLE h = NULL;
            DWORD e;
            if (handle_kind == 0) {
                SetLastError(0);
                h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, secs[si], 0, 0x10000, NULL);
                e = GetLastError();
                if (!h) {
                    L("6.setup", "api=CreateFileMappingW pagefile=0x10000 prot=%p -> ret=0x0 err=%e", secs[si], e);
                    continue;
                }
            } else {
                nts st = pf_section(&h, 0x10000, secs[si]);
                if (st < 0) {
                    L("6.setup", "api=NtCreateSection pagefile=0x10000 prot=%p access=SECTION_ALL_ACCESS -> status=%t",
                      secs[si], st);
                    continue;
                }
            }
            for (ai = 0; ai < sizeof acc / sizeof acc[0]; ai++) {
                void *v;
                SetLastError(0);
                v = MapViewOfFile(h, acc[ai].a, 0, 0, 0);
                e = GetLastError();
                B("6.map_access");
                A("api=MapViewOfFile handle=%s prot=%p access=%s(%x) -> ret=%X err=%e",
                  handle_kind == 0 ? "CreateFileMappingW" : "NtCreateSection:ALL_ACCESS", secs[si], acc[ai].n,
                  acc[ai].a, (u64)v, e);
                if (v) q(v);
                E();
                if (v) UnmapViewOfFile(v);
            }
            hclose(h);
        }
    }
}

/* --- 7. granted access of CreateFileMapping's handle; the section generic mapping */

static ULONGLONG g_qbuf[512];

static void type_info(const char *id, const char *what, HANDLE h) {
    ULONG ret = 0, words = 22, i;
    nts st;
    memset(g_qbuf, 0, sizeof g_qbuf);
    st = pNtQueryObject(h, K_ObjectTypeInformation, g_qbuf, sizeof g_qbuf, &ret);
    B(id);
    A("api=NtQueryObject class=ObjectTypeInformation object=%s -> status=%t retlen=%u", what, st, ret);
    if (st >= 0) {
        P_PUBLIC_OBJECT_TYPE_INFORMATION *t = (P_PUBLIC_OBJECT_TYPE_INFORMATION *)g_qbuf;
        const ULONG *w = t->Reserved;
        if (t->TypeName.Buffer) {
            ULONG_PTR d = (ULONG_PTR)((BYTE *)t->TypeName.Buffer - (BYTE *)g_qbuf);
            A(" type=");
            if (d < sizeof g_qbuf) wstr_n(t->TypeName.Buffer, t->TypeName.Length / 2);
            /* Every word between the name descriptor and the name text: the fixed part of the reply. */
            if (d >= sizeof(P_UNICODE_STRING) && d <= sizeof g_qbuf) words = (ULONG)((d - sizeof(P_UNICODE_STRING)) / 4);
        }
        if (words > 64) words = 64;
        A(" words=%u", words);
        for (i = 0; i < words; i++) A(" w%u=%x", i, w[i]);
    }
    E();
}

static void c7_create_access(void) {
    unsigned i;
    for (i = 0; i < 8; i++) {
        HANDLE h;
        DWORD e;
        SetLastError(0);
        h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, k_prots[i], 0, 0x10000, NULL);
        e = GetLastError();
        B("7.w32_create");
        A("api=CreateFileMappingW file=INVALID_HANDLE_VALUE size=0x10000 prot=%p -> ret=%X err=%e", k_prots[i], (u64)h,
          e);
        A_granted(h);
        E();
        hclose(h);
    }
    for (i = 1; i < 8; i++) {
        HANDLE f = new_file(0x2000), h;
        DWORD e;
        if (!f) return;
        SetLastError(0);
        h = CreateFileMappingW(f, NULL, k_prots[i], 0, 0, NULL);
        e = GetLastError();
        B("7.w32_create");
        A("api=CreateFileMappingW file=rwx:0x2000 size=0 prot=%p -> ret=%X err=%e", k_prots[i], (u64)h, e);
        A_granted(h);
        E();
        hclose(h);
        hclose(f);
    }
    {
        HANDLE f = new_file(0x2000), h;
        DWORD e;
        if (!f) return;
        SetLastError(0);
        h = CreateFileMappingW(f, NULL, PAGE_READWRITE | SEC_COMMIT, 0, 0, NULL);
        e = GetLastError();
        B("7.w32_create");
        A("api=CreateFileMappingW file=rwx:0x2000 size=0 prot=READWRITE|SEC_COMMIT -> ret=%X err=%e", (u64)h, e);
        A_granted(h);
        E();
        hclose(h);
        hclose(f);
    }
}

static void c7_named(void) {
    static const struct {
        const char *n;
        DWORD a;
    } acc[] = {
        {"FILE_MAP_READ", FILE_MAP_READ},
        {"FILE_MAP_WRITE", FILE_MAP_WRITE},
        {"FILE_MAP_COPY", FILE_MAP_COPY},
        {"FILE_MAP_EXECUTE", FILE_MAP_EXECUTE},
        {"FILE_MAP_ALL_ACCESS", FILE_MAP_ALL_ACCESS},
        {"FILE_MAP_READ|SYNCHRONIZE", FILE_MAP_READ | SYNCHRONIZE},
        {"GENERIC_READ", GENERIC_READ},
        {"GENERIC_ALL", GENERIC_ALL},
        {"MAXIMUM_ALLOWED", MAXIMUM_ALLOWED},
        {"0", 0},
    };
    static WCHAR name[96];
    HANDLE h, h2;
    DWORD e;
    unsigned i;
    name[0] = 0;
    wcat(name, L"Local\\minwine-fmprobe-");
    wcat_dec(name, GetCurrentProcessId());
    SetLastError(0);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x10000, name);
    e = GetLastError();
    B("7.w32_named");
    A("api=CreateFileMappingW name=Local\\minwine-fmprobe-pid prot=READWRITE size=0x10000 -> ret=%X err=%e", (u64)h, e);
    A_granted(h);
    E();
    if (!h) return;
    SetLastError(0);
    h2 = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READONLY, 0, 0x1000, name);
    e = GetLastError();
    B("7.w32_named");
    A("api=CreateFileMappingW name=same prot=READONLY size=0x1000 -> ret=%X err=%e", (u64)h2, e);
    A_granted(h2);
    E();
    hclose(h2);
    for (i = 0; i < sizeof acc / sizeof acc[0]; i++) {
        SetLastError(0);
        h2 = OpenFileMappingW(acc[i].a, FALSE, name);
        e = GetLastError();
        B("7.w32_open");
        A("api=OpenFileMappingW name=same access=%s(%x) -> ret=%X err=%e", acc[i].n, acc[i].a, (u64)h2, e);
        A_granted(h2);
        E();
        hclose(h2);
    }
    hclose(h);
}

static void c7_generic(void) {
    static const struct {
        const char *n;
        ACCESS_MASK a;
    } acc[] = {
        {"0", 0},
        {"GENERIC_READ", GENERIC_READ},
        {"GENERIC_WRITE", GENERIC_WRITE},
        {"GENERIC_EXECUTE", GENERIC_EXECUTE},
        {"GENERIC_ALL", GENERIC_ALL},
        {"MAXIMUM_ALLOWED", MAXIMUM_ALLOWED},
        {"SYNCHRONIZE", SYNCHRONIZE},
        {"SECTION_QUERY", SECTION_QUERY},
        {"SECTION_QUERY|SYNCHRONIZE", SECTION_QUERY | SYNCHRONIZE},
        {"SECTION_MAP_EXECUTE_EXPLICIT", SECTION_MAP_EXECUTE_EXPLICIT},
        {"SECTION_ALL_ACCESS|SECTION_MAP_EXECUTE_EXPLICIT", SECTION_ALL_ACCESS | SECTION_MAP_EXECUTE_EXPLICIT},
        {"specific_0x40", 0x40},
        {"specific_0xFFFF", 0xFFFF},
        {"ACCESS_SYSTEM_SECURITY", ACCESS_SYSTEM_SECURITY},
    };
    unsigned i;
    HANDLE all = NULL;
    nts st;
    for (i = 0; i < sizeof acc / sizeof acc[0]; i++) {
        HANDLE s = NULL;
        LARGE_INTEGER li;
        li.QuadPart = 0x10000;
        st = pNtCreateSection(&s, acc[i].a, NULL, &li, PAGE_EXECUTE_READWRITE, SEC_COMMIT, NULL);
        B("7.nt_create_access");
        A("api=NtCreateSection pagefile=0x10000 prot=EXECUTE_READWRITE desired=%s(%x) -> status=%t", acc[i].n, acc[i].a,
          st);
        if (st >= 0) A_granted(s);
        E();
        if (st >= 0) hclose(s);
    }
    st = pf_section(&all, 0x10000, PAGE_EXECUTE_READWRITE);
    if (st < 0) {
        L("7.setup", "api=NtCreateSection prot=EXECUTE_READWRITE -> status=%t", st);
        return;
    }
    for (i = 0; i < sizeof acc / sizeof acc[0]; i++) {
        HANDLE d = NULL;
        BOOL ok;
        DWORD e;
        SetLastError(0);
        ok = DuplicateHandle(GetCurrentProcess(), all, GetCurrentProcess(), &d, acc[i].a, FALSE, 0);
        e = GetLastError();
        B("7.dup_access");
        A("api=DuplicateHandle source=NtCreateSection:ALL_ACCESS desired=%s(%x) -> ret=%u err=%e", acc[i].n, acc[i].a,
          (ULONG)ok, e);
        if (ok) A_granted(d);
        E();
        if (ok) hclose(d);
    }
    {
        HANDLE d = NULL, d2 = NULL;
        BOOL ok;
        DWORD e;
        if (DuplicateHandle(GetCurrentProcess(), all, GetCurrentProcess(), &d, SECTION_MAP_READ, FALSE, 0)) {
            SetLastError(0);
            ok = DuplicateHandle(GetCurrentProcess(), d, GetCurrentProcess(), &d2, SECTION_MAP_WRITE, FALSE, 0);
            e = GetLastError();
            B("7.dup_access");
            A("api=DuplicateHandle source=MAP_READ-only desired=SECTION_MAP_WRITE -> ret=%u err=%e", (ULONG)ok, e);
            if (ok) A_granted(d2);
            E();
            hclose(d2);
            hclose(d);
        }
    }
    {
        DWORD r, e;
        SetLastError(0);
        r = WaitForSingleObject(all, 0);
        e = GetLastError();
        L("7.wait", "api=WaitForSingleObject handle=section:ALL_ACCESS timeout=0 -> ret=%x err=%e", r, e);
    }
    hclose(all);
}

static void c7_type_info(void) {
    HANDLE s = NULL, f, ev;
    nts st = pf_section(&s, 0x10000, PAGE_READWRITE);
    if (st >= 0) {
        type_info("7.type_info", "section", s);
        hclose(s);
    } else {
        L("7.setup", "pf_section -> status=%t", st);
    }
    /* Reference objects: a file's generic mapping is documented (FILE_GENERIC_*), which locates the field. */
    f = new_file(0x1000);
    if (f) {
        type_info("7.type_info", "file", f);
        hclose(f);
    }
    ev = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (ev) {
        type_info("7.type_info", "event", ev);
        hclose(ev);
    }
    INFO("reference FILE_GENERIC_READ=%x FILE_GENERIC_WRITE=%x FILE_GENERIC_EXECUTE=%x FILE_ALL_ACCESS=%x",
         (ULONG)FILE_GENERIC_READ, (ULONG)FILE_GENERIC_WRITE, (ULONG)FILE_GENERIC_EXECUTE, (ULONG)FILE_ALL_ACCESS);
}

/* --- 8. PAGE_NOACCESS and PAGE_EXECUTE sections and views */

static void c8_sections(void) {
    static const ULONG ps[] = {PAGE_NOACCESS, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
                               PAGE_EXECUTE_WRITECOPY, PAGE_READWRITE | PAGE_GUARD, PAGE_READWRITE | PAGE_NOCACHE,
                               PAGE_READWRITE | PAGE_WRITECOMBINE, 0, PAGE_READONLY | PAGE_NOACCESS};
    unsigned i;
    for (i = 0; i < sizeof ps / sizeof ps[0]; i++) {
        HANDLE s = NULL, h, f;
        LARGE_INTEGER li;
        DWORD e;
        nts st;
        li.QuadPart = 0x10000;
        st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, &li, ps[i], SEC_COMMIT, NULL);
        L("8.nt_section", "api=NtCreateSection pagefile=0x10000 prot=%p -> status=%t", ps[i], st);
        if (st >= 0) hclose(s);
        SetLastError(0);
        h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, ps[i], 0, 0x10000, NULL);
        e = GetLastError();
        L("8.w32_section", "api=CreateFileMappingW pagefile=0x10000 prot=%p -> ret=%X err=%e", ps[i], (u64)h, e);
        hclose(h);
        f = new_file(0x2000);
        if (f) {
            s = NULL;
            st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, NULL, ps[i], SEC_COMMIT, f);
            L("8.nt_file_section", "api=NtCreateSection file=rwx:0x2000 prot=%p -> status=%t", ps[i], st);
            if (st >= 0) hclose(s);
            hclose(f);
        }
    }
}

static void c8_views(void) {
    static const ULONG secs[] = {PAGE_READWRITE, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE, PAGE_EXECUTE_READ};
    static const ULONG views[] = {PAGE_NOACCESS,
                                  PAGE_EXECUTE,
                                  PAGE_EXECUTE | PAGE_GUARD,
                                  PAGE_READWRITE | PAGE_GUARD,
                                  PAGE_READWRITE | PAGE_NOCACHE,
                                  PAGE_READWRITE | PAGE_WRITECOMBINE,
                                  0,
                                  PAGE_READONLY | PAGE_READWRITE};
    unsigned si, vi;
    for (si = 0; si < sizeof secs / sizeof secs[0]; si++) {
        HANDLE s;
        nts st = pf_section(&s, 0x10000, secs[si]);
        if (st < 0) {
            L("8.setup", "api=NtCreateSection pagefile=0x10000 prot=%p -> status=%t", secs[si], st);
            continue;
        }
        for (vi = 0; vi < sizeof views / sizeof views[0]; vi++) {
            void *base = NULL;
            SIZE_T size = 0;
            st = map(s, &base, &size, 0, views[vi]);
            B("8.nt_view");
            A("api=NtMapViewOfSection section=pagefile:0x10000:%p view=%p -> status=%t", secs[si], views[vi], st);
            if (st >= 0) q(base);
            E();
            if (st >= 0) unmap(base);
        }
        hclose(s);
    }
}

/* --- 9. parameter-numbered statuses */

struct mapcase {
    const char *what;
    int sec;            /* 0 valid, 1 bogus 0x1234, 2 NULL */
    ULONG_PTR proc;     /* 0 means NULL; CURV means the current process */
    ULONG_PTR base;
    ULONG_PTR zb;
    SIZE_T commit;
    int off_null;
    LONGLONG off;
    SIZE_T size;
    ULONG inh;
    ULONG type;
    ULONG prot;
};
#define CURV ((ULONG_PTR)-1)

static void c9_map_params(void) {
    static const struct mapcase cs[] = {
        {"baseline", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p1_section_bogus", 1, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p1_section_null", 2, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p2_process_bogus", 0, 0x1234, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p2_process_null", 0, 0, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p3_base_kernel", 0, CURV, 0xFFFF800000000000ull, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p3_base_top_user", 0, CURV, 0x00007FFFFFFF0000ull, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p4_zerobits_21", 0, CURV, 0, 21, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p4_zerobits_22", 0, CURV, 0, 22, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p4_zerobits_25", 0, CURV, 0, 25, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p4_zerobits_32", 0, CURV, 0, 32, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p4_zerobits_mask_4g", 0, CURV, 0, 0xFFFFFFFFull, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p5_commit_gt_view", 0, CURV, 0, 0, 0x20000, 0, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p6_offset_null", 0, CURV, 0, 0, 0, 1, 0, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p6_offset_negative", 0, CURV, 0, 0, 0, 0, -0x10000, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p6_offset_4g", 0, CURV, 0, 0, 0, 0, 0x100000000ll, 0, K_ViewShare, 0, PAGE_READWRITE},
        {"p7_size_huge", 0, CURV, 0, 0, 0, 0, 0, (SIZE_T)0xFFFFFFFFFFFF0000ull, K_ViewShare, 0, PAGE_READWRITE},
        {"p8_inherit_0", 0, CURV, 0, 0, 0, 0, 0, 0, 0, 0, PAGE_READWRITE},
        {"p8_inherit_2", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewUnmap, 0, PAGE_READWRITE},
        {"p8_inherit_3", 0, CURV, 0, 0, 0, 0, 0, 0, 3, 0, PAGE_READWRITE},
        {"p9_type_reserve", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, MEM_RESERVE, PAGE_READWRITE},
        {"p9_type_commit", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, MEM_COMMIT, PAGE_READWRITE},
        {"p9_type_bit0", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 1, PAGE_READWRITE},
        {"p9_type_topdown", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, MEM_TOP_DOWN, PAGE_READWRITE},
        {"p9_type_large_pages", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, MEM_LARGE_PAGES, PAGE_READWRITE},
        {"p9_type_replace_placeholder", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, K_MEM_REPLACE_PLACEHOLDER,
         PAGE_READWRITE},
        {"p10_prot_0", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, 0},
        {"p10_prot_ro_rw", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_READONLY | PAGE_READWRITE},
        {"p10_prot_guard_only", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_GUARD},
        {"p10_prot_noaccess", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, PAGE_NOACCESS},
        {"p10_prot_0x800", 0, CURV, 0, 0, 0, 0, 0, 0, K_ViewShare, 0, 0x800},
    };
    HANDLE s;
    unsigned i;
    nts st = pf_section(&s, 0x10000, PAGE_READWRITE);
    if (st < 0) {
        L("9.setup", "pf_section -> status=%t", st);
        return;
    }
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        const struct mapcase *c = &cs[i];
        HANDLE sec = c->sec == 0 ? s : c->sec == 1 ? (HANDLE)(ULONG_PTR)0x1234 : NULL;
        HANDLE proc = (HANDLE)c->proc;
        void *base = (void *)c->base;
        SIZE_T size = c->size;
        LARGE_INTEGER off;
        off.QuadPart = c->off;
        st = pNtMapViewOfSection(sec, proc, &base, c->zb, c->commit, c->off_null ? NULL : &off, &size, c->inh, c->type,
                                 c->prot);
        L("9.nt_map", "api=NtMapViewOfSection case=%s section=pagefile:0x10000:READWRITE -> status=%t base=%X size=%X",
          c->what, st, (u64)base, (u64)size);
        if (st >= 0 && base) unmap(base);
    }
    hclose(s);
}

static void c9_create_params(void) {
    static const struct {
        const char *what;
        int oa;      /* 0 NULL, 1 Length 0 */
        int size_mode; /* 0 NULL, 1 value */
        LONGLONG size;
        ULONG prot, attrs;
        int file; /* 0 NULL, 1 bogus, 2 event, 3 current process pseudo, 4 a 0x1000-byte file */
    } cs[] = {
        {"baseline", 0, 1, 0x10000, PAGE_READWRITE, SEC_COMMIT, 0},
        {"p3_oa_length0", 1, 1, 0x10000, PAGE_READWRITE, SEC_COMMIT, 0},
        {"p4_size_null", 0, 0, 0, PAGE_READWRITE, SEC_COMMIT, 0},
        {"p4_size_negative", 0, 1, -1, PAGE_READWRITE, SEC_COMMIT, 0},
        {"p4_size_max", 0, 1, 0x7FFFFFFFFFFFFFFFll, PAGE_READWRITE, SEC_COMMIT, 0},
        {"p4_size_0x400000000000", 0, 1, 0x400000000000ll, PAGE_READWRITE, SEC_RESERVE, 0},
        {"p5_prot_0", 0, 1, 0x10000, 0, SEC_COMMIT, 0},
        {"p5_prot_ro_rw", 0, 1, 0x10000, PAGE_READONLY | PAGE_READWRITE, SEC_COMMIT, 0},
        {"p5_prot_0x800", 0, 1, 0x10000, 0x800, SEC_COMMIT, 0},
        {"p6_attrs_0", 0, 1, 0x10000, PAGE_READWRITE, 0, 0},
        {"p6_attrs_commit_reserve", 0, 1, 0x10000, PAGE_READWRITE, SEC_COMMIT | SEC_RESERVE, 0},
        {"p6_attrs_commit_bit0", 0, 1, 0x10000, PAGE_READWRITE, SEC_COMMIT | 1, 0},
        {"p6_attrs_reserve", 0, 1, 0x10000, PAGE_READWRITE, SEC_RESERVE, 0},
        {"p6_attrs_image_pagefile", 0, 1, 0x10000, PAGE_READONLY, SEC_IMAGE, 0},
        {"p6_attrs_large_pages", 0, 1, 0x10000, PAGE_READWRITE, SEC_COMMIT | SEC_LARGE_PAGES, 0},
        {"p7_file_bogus", 0, 0, 0, PAGE_READONLY, SEC_COMMIT, 1},
        {"p7_file_event", 0, 0, 0, PAGE_READONLY, SEC_COMMIT, 2},
        {"p7_file_pseudo_process", 0, 0, 0, PAGE_READONLY, SEC_COMMIT, 3},
        {"p7_file_baseline", 0, 0, 0, PAGE_READONLY, SEC_COMMIT, 4},
        {"p4_file_size_gt_readonly", 0, 1, 0x2000, PAGE_READONLY, SEC_COMMIT, 4},
    };
    unsigned i;
    for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
        HANDLE s = NULL, file = NULL, own = NULL;
        P_OBJECT_ATTRIBUTES oa;
        LARGE_INTEGER li;
        nts st;
        memset(&oa, 0, sizeof oa);
        li.QuadPart = cs[i].size;
        switch (cs[i].file) {
        case 1: file = (HANDLE)(ULONG_PTR)0x1234; break;
        case 2: file = own = CreateEventW(NULL, FALSE, FALSE, NULL); break;
        case 3: file = GetCurrentProcess(); break;
        case 4: file = own = new_file(0x1000); break;
        default: break;
        }
        st = pNtCreateSection(&s, SECTION_ALL_ACCESS, cs[i].oa ? &oa : NULL, cs[i].size_mode ? &li : NULL, cs[i].prot,
                              cs[i].attrs, file);
        L("9.nt_create", "api=NtCreateSection case=%s prot=%p attrs=%x -> status=%t", cs[i].what, cs[i].prot,
          cs[i].attrs, st);
        if (st >= 0) hclose(s);
        hclose(own);
    }
}

static void c9_other_params(void) {
    void *priv = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    HANDLE s;
    void *view = NULL;
    SIZE_T vsz = 0;
    nts st;
    /* NtUnmapViewOfSection */
    {
        static const struct {
            const char *what;
            ULONG_PTR proc;
            int target; /* 0 view, 1 NULL, 2 private, 3 free, 4 kernel, 5 image */
        } cs[] = {
            {"p1_process_bogus", 0x1234, 0}, {"p1_process_null", 0, 0}, {"p2_null", CURV, 1},
            {"p2_private", CURV, 2},         {"p2_free", CURV, 3},      {"p2_kernel", CURV, 4},
            {"p2_view_inner", CURV, 6},      {"p2_view", CURV, 0},
        };
        unsigned i;
        for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
            void *t = NULL;
            MEMORY_BASIC_INFORMATION before;
            SIZE_T before_len = 0;
            view = NULL;
            vsz = 0;
            st = pf_section(&s, 0x10000, PAGE_READWRITE);
            if (st >= 0) st = map(s, &view, &vsz, 0, PAGE_READWRITE);
            if (st < 0) {
                L("9.setup", "case=%s -> status=%t", cs[i].what, st);
                hclose(s);
                ExitProcess(0xFD);
            }
            switch (cs[i].target) {
            case 0: t = view; break;
            case 2: t = priv; break;
            /* Allocate/release AFTER the view, so the view cannot reuse
             * this address. Validate MEM_FREE immediately before the call. */
            case 3: t = (void *)free_area(0x10000); break;
            case 4: t = (void *)0xFFFF800000000000ull; break;
            case 6: t = (BYTE *)view + 0x1000; break;
            default: break;
            }
            memset(&before, 0, sizeof before);
            if (cs[i].target == 3) {
                st = pNtQueryVirtualMemory(CUR, t, K_MemoryBasicInformation, &before, sizeof before, &before_len);
                if (!t || st < 0 || before.State != MEM_FREE ||
                    ((ULONG_PTR)t >= (ULONG_PTR)view && (ULONG_PTR)t < (ULONG_PTR)view + vsz)) {
                    L("9.setup", "case=p2_free -> query_status=%t state=%x valid_free_target=0", st, before.State);
                    unmap(view);
                    hclose(s);
                    ExitProcess(0xFD);
                }
            }
            st = pNtUnmapViewOfSection((HANDLE)cs[i].proc, t);
            B("9.nt_unmap");
            A("api=NtUnmapViewOfSection case=%s", cs[i].what);
            if (cs[i].target == 3)
                A(" target=%X pre.state=%x outside_view=1", (u64)t, before.State);
            A(" -> status=%t", st);
            if (view) q(view);
            E();
            unmap(view);
            hclose(s);
        }
    }
    /* NtFlushVirtualMemory */
    {
        void *b;
        SIZE_T sz;
        P_IO_STATUS_BLOCK io;
        b = priv;
        sz = 0;
        st = pNtFlushVirtualMemory((HANDLE)(ULONG_PTR)0x1234, &b, &sz, &io);
        L("9.nt_flush", "api=NtFlushVirtualMemory case=p1_process_bogus -> status=%t", st);
        b = (void *)0xFFFF800000000000ull;
        sz = 0;
        st = pNtFlushVirtualMemory(CUR, &b, &sz, &io);
        L("9.nt_flush", "api=NtFlushVirtualMemory case=p2_base_kernel -> status=%t", st);
        b = NULL;
        sz = 0;
        st = pNtFlushVirtualMemory(CUR, &b, &sz, &io);
        L("9.nt_flush", "api=NtFlushVirtualMemory case=p2_base_null -> status=%t", st);
        b = priv;
        sz = (SIZE_T)0xFFFFFFFFFFFF0000ull;
        st = pNtFlushVirtualMemory(CUR, &b, &sz, &io);
        L("9.nt_flush", "api=NtFlushVirtualMemory case=p3_size_huge_private -> status=%t", st);
    }
    /* NtFreeVirtualMemory on private memory */
    {
        static const struct {
            const char *what;
            SIZE_T size;
            ULONG type;
        } cs[] = {
            {"p4_type_0", 0x1000, 0},
            {"p4_type_release_decommit", 0, MEM_RELEASE | MEM_DECOMMIT},
            {"p4_type_bit0", 0x1000, MEM_DECOMMIT | 1},
            {"p3_release_sized_inner", 0x1000, MEM_RELEASE},
        };
        unsigned i;
        for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
            void *b = priv ? (BYTE *)priv + 0x1000 : NULL;
            SIZE_T sz = cs[i].size;
            if (i < 3) b = priv;
            st = pNtFreeVirtualMemory(CUR, &b, &sz, cs[i].type);
            L("9.nt_free", "api=NtFreeVirtualMemory case=%s target=private -> status=%t", cs[i].what, st);
        }
        {
            void *b = (void *)0xFFFF800000000000ull;
            SIZE_T sz = 0;
            st = pNtFreeVirtualMemory(CUR, &b, &sz, MEM_RELEASE);
            L("9.nt_free", "api=NtFreeVirtualMemory case=p2_base_kernel -> status=%t", st);
        }
    }
    /* NtQueryVirtualMemory */
    {
        MEMORY_BASIC_INFORMATION m;
        SIZE_T len = 0;
        st = pNtQueryVirtualMemory(CUR, (void *)0xFFFF800000000000ull, K_MemoryBasicInformation, &m, sizeof m, &len);
        L("9.nt_query", "api=NtQueryVirtualMemory case=p2_base_kernel -> status=%t", st);
        st = pNtQueryVirtualMemory(CUR, priv, 99, &m, sizeof m, &len);
        L("9.nt_query", "api=NtQueryVirtualMemory case=p3_class_99 -> status=%t", st);
        st = pNtQueryVirtualMemory(CUR, priv, K_MemoryBasicInformation, &m, 8, &len);
        L("9.nt_query", "api=NtQueryVirtualMemory case=p5_length_8 -> status=%t", st);
    }
    if (priv) VirtualFree(priv, 0, MEM_RELEASE);
}

/* --- 10. Win32 codes of SECTION_PROTECTION and SECTION_TOO_BIG (and the other section statuses) */

static void c10_dos_codes(void) {
    static const ULONG ss[] = {
        0xC000004E, 0xC0000040, 0xC0000220, 0xC0000243, 0xC000011E, 0xC000001F, 0xC0000020, 0xC0000088,
        0xC000011F, 0xC0000019, 0xC0000018, 0xC0000045, 0xC00000BB, 0xC0000006, 0xC0000185, 0xC000007F,
        0xC0000021, 0xC000002D, 0xC00000A0, 0xC000009F, 0xC000001A, 0xC000001B, 0xC0000030, 0xC000000D,
        0xC00000EF, 0xC00000F0, 0xC00000F1, 0xC00000F2, 0xC00000F3, 0xC00000F4, 0xC00000F5, 0xC00000F6,
        0xC00000F7, 0xC00000F8, 0xC00000F9, 0xC00000FA, 0xC0000098, 0x40000000, 0xC0000024, 0xC0000022,
    };
    unsigned i;
    for (i = 0; i < sizeof ss / sizeof ss[0]; i++)
        L("10.dos", "api=RtlNtStatusToDosError status=%t -> err=%e", (nts)ss[i],
          (DWORD)pRtlNtStatusToDosError((nts)ss[i]));
}

static void c10_w32_codes(void) {
    HANDLE s, f, h;
    void *v, *base = NULL;
    SIZE_T size = 0;
    DWORD e;
    nts st;
    /* SECTION_PROTECTION: a handle with every map right on a read-only section. */
    st = pf_section(&s, 0x10000, PAGE_READONLY);
    if (st >= 0) {
        st = map(s, &base, &size, 0, PAGE_READWRITE);
        L("10.section_protection", "api=NtMapViewOfSection section=pagefile:READONLY:ALL_ACCESS view=READWRITE -> status=%t",
          st);
        if (st >= 0) unmap(base);
        SetLastError(0);
        v = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, 0);
        e = GetLastError();
        L("10.section_protection",
          "api=MapViewOfFile section=pagefile:READONLY:ALL_ACCESS access=FILE_MAP_WRITE -> ret=%X err=%e", (u64)v, e);
        if (v) UnmapViewOfFile(v);
        SetLastError(0);
        v = MapViewOfFile(s, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0, 0);
        e = GetLastError();
        L("10.section_protection",
          "api=MapViewOfFile section=pagefile:READONLY:ALL_ACCESS access=FILE_MAP_READ|EXECUTE -> ret=%X err=%e", (u64)v,
          e);
        if (v) UnmapViewOfFile(v);
        hclose(s);
    }
    /* SECTION_TOO_BIG: a read-only mapping larger than its file. */
    f = new_file(0x1000);
    if (f) {
        LARGE_INTEGER li;
        li.QuadPart = 0x2000;
        s = NULL;
        st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, &li, PAGE_READONLY, SEC_COMMIT, f);
        L("10.section_too_big", "api=NtCreateSection file=0x1000 size=0x2000 prot=READONLY -> status=%t", st);
        if (st >= 0) hclose(s);
        SetLastError(0);
        h = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0x2000, NULL);
        e = GetLastError();
        L("10.section_too_big", "api=CreateFileMappingW file=0x1000 size=0x2000 prot=READONLY -> ret=%X err=%e", (u64)h,
          e);
        hclose(h);
        SetLastError(0);
        h = CreateFileMappingW(f, NULL, PAGE_WRITECOPY, 0, 0x2000, NULL);
        e = GetLastError();
        L("10.section_too_big", "api=CreateFileMappingW file=0x1000 size=0x2000 prot=WRITECOPY -> ret=%X err=%e",
          (u64)h, e);
        hclose(h);
        hclose(f);
    }
    SetLastError(0);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0x7FFFFFFF, 0xFFFFFFFF, NULL);
    e = GetLastError();
    L("10.section_too_big", "api=CreateFileMappingW file=INVALID_HANDLE_VALUE size=0x7FFFFFFFFFFFFFFF prot=READWRITE -> "
                            "ret=%X err=%e",
      (u64)h, e);
    hclose(h);
    {
        LARGE_INTEGER li;
        li.QuadPart = 0x7FFFFFFFFFFFFFFFll;
        s = NULL;
        st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, &li, PAGE_READWRITE, SEC_COMMIT, NULL);
        L("10.section_too_big", "api=NtCreateSection pagefile size=0x7FFFFFFFFFFFFFFF prot=READWRITE -> status=%t", st);
        if (st >= 0) hclose(s);
    }
}

/* --- X. related D170 lines, cheap to observe in the same run */

static void cx_extras(void) {
    HANDLE f, s, h;
    DWORD e;
    nts st;
    /* An empty file with size 0. */
    f = new_file(0);
    if (f) {
        s = NULL;
        st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, NULL, PAGE_READONLY, SEC_COMMIT, f);
        L("X.empty_file", "api=NtCreateSection file=0 size=NULL prot=READONLY -> status=%t", st);
        if (st >= 0) hclose(s);
        SetLastError(0);
        h = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL);
        e = GetLastError();
        L("X.empty_file", "api=CreateFileMappingW file=0 size=0 prot=READONLY -> ret=%X err=%e", (u64)h, e);
        hclose(h);
        hclose(f);
    }
    /* Truncating and growing a mapped file. */
    f = new_file(0x2000);
    if (f) {
        void *base = NULL;
        SIZE_T size = 0;
        st = file_section(&s, f, PAGE_READWRITE);
        if (st >= 0) st = map(s, &base, &size, 0, PAGE_READONLY);
        if (st >= 0) {
            static const struct {
                const char *what;
                LONGLONG eof;
                int unmap_first;
            } cs[] = {{"shrink_mapped", 0x1000, 0}, {"same_size_mapped", 0x2000, 0}, {"grow_mapped", 0x3000, 0},
                      {"shrink_after_unmap", 0x1000, 1}};
            unsigned i;
            hclose(s);
            s = NULL;
            for (i = 0; i < sizeof cs / sizeof cs[0]; i++) {
                LARGE_INTEGER li;
                BOOL ok;
                if (cs[i].unmap_first) unmap(base), base = NULL;
                li.QuadPart = cs[i].eof;
                SetFilePointerEx(f, li, NULL, FILE_BEGIN);
                SetLastError(0);
                ok = SetEndOfFile(f);
                e = GetLastError();
                L("X.truncate", "api=SetEndOfFile case=%s eof=%X section_handle=closed -> ret=%u err=%e", cs[i].what,
                  (u64)cs[i].eof, (ULONG)ok, e);
            }
        } else {
            L("X.truncate", "setup -> status=%t", st);
        }
        unmap(base);
        hclose(s);
        hclose(f);
    }
    /* A name held by another object type. */
    {
        static WCHAR name[96];
        HANDLE ev;
        name[0] = 0;
        wcat(name, L"Local\\minwine-fmprobe-ev-");
        wcat_dec(name, GetCurrentProcessId());
        ev = CreateEventW(NULL, FALSE, FALSE, name);
        if (ev) {
            SetLastError(0);
            h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x1000, name);
            e = GetLastError();
            L("X.name_type", "api=CreateFileMappingW name=event's -> ret=%X err=%e", (u64)h, e);
            hclose(h);
            SetLastError(0);
            h = OpenFileMappingW(FILE_MAP_READ, FALSE, name);
            e = GetLastError();
            L("X.name_type", "api=OpenFileMappingW name=event's -> ret=%X err=%e", (u64)h, e);
            hclose(h);
            hclose(ev);
        }
    }
    /* Unmapping through an inner address. */
    {
        void *v;
        BOOL ok;
        h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x30000, NULL);
        v = h ? MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0) : NULL;
        if (v) {
            SetLastError(0);
            ok = UnmapViewOfFile((BYTE *)v + 0x1800);
            e = GetLastError();
            B("X.unmap_inner");
            A("api=UnmapViewOfFile addr=view+0x1800 -> ret=%u err=%e", (ULONG)ok, e);
            q(v);
            E();
            if (!ok) UnmapViewOfFile(v);
        }
        hclose(h);
    }
}

/* --- Y. Previously unobserved D170 cases (format 2, D175).
 * Checks below enforce fixture preconditions only. Windows return values
 * and observed bytes are recorded without a pass/fail expectation. */

static void require_setup(int condition, const char *operation) {
    if (!condition) {
        L("setup.failure", "operation=%s err=%e", operation, GetLastError());
        ExitProcess(0xFD);
    }
}

static u64 file_size(HANDLE f) {
    LARGE_INTEGER n;
    require_setup(GetFileSizeEx(f, &n), "GetFileSizeEx");
    return (u64)n.QuadPart;
}

static u64 file_position(HANDLE f) {
    LARGE_INTEGER zero, position;
    zero.QuadPart = 0;
    require_setup(SetFilePointerEx(f, zero, &position, FILE_CURRENT), "query_file_position");
    return (u64)position.QuadPart;
}

static void set_position(HANDLE f, LONGLONG offset) {
    LARGE_INTEGER n;
    n.QuadPart = offset;
    require_setup(SetFilePointerEx(f, n, NULL, FILE_BEGIN), "set_file_position");
}

static void cy_file_access(void) {
    static const ACCESS_MASK access[] = {
        0, FILE_READ_DATA, FILE_WRITE_DATA, FILE_READ_DATA | FILE_WRITE_DATA,
        FILE_EXECUTE, FILE_READ_DATA | FILE_EXECUTE,
        FILE_READ_DATA | FILE_WRITE_DATA | FILE_EXECUTE
    };
    HANDLE f = new_file(PG);
    unsigned i, j;
    require_setup(f != NULL, "access_file");
    for (i = 0; i < sizeof access / sizeof access[0]; i++) {
        HANDLE limited = CreateFileW(g_path, access[i], FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                     NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
        /* Opening the file is part of the observation: ACL failures are
         * reported rather than described as a section protection result. */
        if (limited == INVALID_HANDLE_VALUE) {
            L("Y.file_access_open", "access=%x -> err=%e", access[i], GetLastError());
            continue;
        }
        B("Y.file_access_open");
        A("api=CreateFileW desired_access=%x -> ret=1", access[i]);
        A_granted(limited);
        E();
        for (j = 1; j < sizeof k_prots / sizeof k_prots[0]; j++) {
            HANDLE s = NULL;
            nts st = file_section(&s, limited, k_prots[j]);
            L("Y.file_access_nt", "api=NtCreateSection file_access=%x prot=%p -> status=%t handle_nonnull=%u",
              access[i], k_prots[j], st, (ULONG)(s != NULL));
            if (st >= 0) hclose(s);
            SetLastError(0);
            s = CreateFileMappingW(limited, NULL, k_prots[j], 0, 0, NULL);
            {
                DWORD e = GetLastError();
                B("Y.file_access_w32");
                A("api=CreateFileMappingW file_access=%x prot=%p -> ret=%X err=%e", access[i], k_prots[j], (u64)s, e);
                A_granted(s);
                E();
            }
            hclose(s);
        }
        hclose(limited);
    }
    hclose(f);
}

/* Read a file-backed address without terminating the rest of the group on
 * an in-page fault (the file may not have been extended as expected). */
static void append_byte(const char *field, const void *address) {
    BYTE byte = 0;
    SIZE_T copied = 0;
    DWORD e;
    BOOL success;
    SetLastError(0);
    success = ReadProcessMemory(CUR, address, &byte, 1, &copied);
    e = GetLastError();
    A(" %s.read=%u %s.err=%e %s.byte=%x", field, (ULONG)(success && copied == 1), field, e, field, (ULONG)byte);
}

static void cy_file_extension(void) {
    static const ULONG protection[] = {PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READWRITE};
    unsigned api, i;
    for (api = 0; api < 2; api++) {
        for (i = 0; i < sizeof protection / sizeof protection[0]; i++) {
            HANDLE f = new_file(PG), s = NULL;
            LARGE_INTEGER maximum;
            nts st = 0;
            DWORD e = 0;
            BOOL success;
            void *v = NULL;
            SIZE_T size = 0;
            require_setup(f != NULL, "extension_file");
            set_position(f, 9);
            maximum.QuadPart = 3 * PG;
            if (api == 0) {
                st = pNtCreateSection(&s, SECTION_ALL_ACCESS, NULL, &maximum, protection[i], SEC_COMMIT, f);
                success = st >= 0;
            } else {
                SetLastError(0);
                s = CreateFileMappingW(f, NULL, protection[i], 0, 3 * PG, NULL);
                e = GetLastError();
                success = s != NULL;
            }
            B("Y.file_extension");
            A("api=%s initial_size=%x requested_size=%x prot=%p -> ", api ? "CreateFileMappingW" : "NtCreateSection",
              (ULONG)PG, (ULONG)(3 * PG), protection[i]);
            if (api) A("ret=%X err=%e", (u64)s, e);
            else A("status=%t", st);
            A(" file.size=%X file.position=%X", file_size(f), file_position(f));
            E();
            if (success) {
                st = map(s, &v, &size, 0, PAGE_READONLY);
                B("Y.extended_bytes");
                A("api=NtMapViewOfSection -> status=%t size=%X", st, (u64)size);
                if (st >= 0 && size >= 3 * PG) {
                    append_byte("original", v);
                    append_byte("extended_first", (BYTE *)v + PG);
                    append_byte("extended_last", (BYTE *)v + 3 * PG - 1);
                }
                E();
                unmap(v);
                hclose(s);
            }
            hclose(f);
        }
    }
}

/* Obtain the real NT object name instead of guessing the session directory. */
static void nt_object_name(HANDLE h, WCHAR *out, unsigned capacity) {
    P_UNICODE_STRING *name = (P_UNICODE_STRING *)g_qbuf;
    ULONG length = 0;
    unsigned i, n;
    nts st = pNtQueryObject(h, K_ObjectNameInformation, g_qbuf, sizeof g_qbuf, &length);
    require_setup(st >= 0, "ObjectNameInformation");
    n = name->Length / sizeof(WCHAR);
    require_setup(name->Buffer != NULL && n > 0 && n + 1 < capacity, "object_name_length");
    for (i = 0; i < n; i++) out[i] = name->Buffer[i];
    out[n] = 0;
}

static void object_attributes(P_OBJECT_ATTRIBUTES *oa, P_UNICODE_STRING *us, WCHAR *name) {
    unsigned n = 0;
    while (name[n]) n++;
    memset(oa, 0, sizeof *oa);
    us->Length = (USHORT)(n * sizeof(WCHAR));
    us->MaximumLength = us->Length + sizeof(WCHAR);
    us->Buffer = name;
    oa->Length = sizeof *oa;
    oa->ObjectName = us;
    oa->Attributes = 0x40; /* OBJ_CASE_INSENSITIVE */
}

static void observe_open(const char *what, ACCESS_MASK access, P_OBJECT_ATTRIBUTES *oa) {
    HANDLE h = NULL;
    nts st = pNtOpenSection(&h, access, oa);
    B("Y.nt_open");
    A("api=NtOpenSection case=%s access=%x -> status=%t handle_nonnull=%u", what, access, st, (ULONG)(h != NULL));
    if (st >= 0) A_granted(h);
    E();
    if (st >= 0) hclose(h);
}

static void cy_nt_open(void) {
    static const ACCESS_MASK access[] = {0, SECTION_QUERY, SECTION_MAP_READ, SECTION_MAP_WRITE,
        SECTION_MAP_EXECUTE, SECTION_MAP_EXECUTE_EXPLICIT, SYNCHRONIZE, SECTION_MAP_READ | SYNCHRONIZE,
        GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, GENERIC_ALL, MAXIMUM_ALLOWED};
    static WCHAR local[96], ntname[512], missing[528];
    P_UNICODE_STRING us;
    P_OBJECT_ATTRIBUTES oa;
    HANDLE s, h, event;
    void *v = NULL;
    SIZE_T size = 0;
    unsigned i;
    nts st;
    wcopy(local, L"Local\\minwine-fmprobe-direct-");
    wcat_dec(local, GetCurrentProcessId());
    s = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, GRAN, local);
    require_setup(s != NULL, "named_section");
    nt_object_name(s, ntname, sizeof ntname / sizeof ntname[0]);
    object_attributes(&oa, &us, ntname);
    for (i = 0; i < sizeof access / sizeof access[0]; i++) observe_open("existing", access[i], &oa);
    wcopy(missing, ntname);
    wcat(missing, L"-missing");
    object_attributes(&oa, &us, missing);
    observe_open("not_found", SECTION_MAP_READ, &oa);
    oa.ObjectName = NULL;
    observe_open("no_name", SECTION_MAP_READ, &oa);
    observe_open("null_attributes", SECTION_MAP_READ, NULL);

    /* An existing name's size/file arguments: observe the view's size,
     * not just the successful handle return. */
    SetLastError(0);
    h = CreateFileMappingW((HANDLE)(ULONG_PTR)0x1234, NULL, PAGE_READONLY, 0, 2 * GRAN, local);
    {
        DWORD e = GetLastError();
        L("Y.existing_arguments", "api=CreateFileMappingW file=bogus requested_size=%x -> ret=%X err=%e",
          (ULONG)(2 * GRAN), (u64)h, e);
    }
    if (h) {
        st = map(h, &v, &size, 0, PAGE_READONLY);
        B("Y.existing_size");
        A("api=NtMapViewOfSection size_in=0 -> status=%t size=%X", st, (u64)size);
        if (st >= 0) q(v);
        E();
        unmap(v); v = NULL;
        hclose(h);
    }
    size = 0;
    st = map(s, &v, &size, 0, PAGE_READWRITE);
    require_setup(st >= 0, "named_lifetime_view");
    ((volatile BYTE *)v)[0] = 0x5A;
    hclose(s);
    object_attributes(&oa, &us, ntname);
    observe_open("last_handle_closed_view_live", SECTION_MAP_READ, &oa);
    SetLastError(0);
    h = OpenFileMappingW(FILE_MAP_READ, FALSE, local);
    {
        DWORD e = GetLastError();
        L("Y.name_lifetime", "api=OpenFileMappingW last_handle=closed view=live -> ret=%X err=%e byte=%x",
          (u64)h, e, (ULONG)((volatile BYTE *)v)[0]);
    }
    hclose(h);
    unmap(v);
    observe_open("after_last_unmap", SECTION_MAP_READ, &oa);

    wcat(local, L"-event");
    event = CreateEventW(NULL, FALSE, FALSE, local);
    require_setup(event != NULL, "named_event");
    nt_object_name(event, ntname, sizeof ntname / sizeof ntname[0]);
    object_attributes(&oa, &us, ntname);
    observe_open("name_is_event", SECTION_MAP_READ, &oa);
    hclose(event);
}

static void cy_map_handles(void) {
    HANDLE f = new_file(PG), event = CreateEventW(NULL, FALSE, FALSE, NULL), stale = NULL;
    HANDLE handles[7];
    static const char *names[] = {"NULL", "bogus", "process_pseudo", "thread_pseudo", "file", "event", "stale_section"};
    unsigned i;
    require_setup(f != NULL && event != NULL, "map_handle_fixtures");
    require_setup(pf_section(&stale, GRAN, PAGE_READWRITE) >= 0, "stale_section");
    hclose(stale); /* No handle-creating operation follows until the stale check. */
    handles[0] = NULL; handles[1] = (HANDLE)(ULONG_PTR)0x1234;
    handles[2] = CUR; handles[3] = (HANDLE)(LONG_PTR)-2;
    handles[4] = f; handles[5] = event; handles[6] = stale;
    for (i = 0; i < sizeof handles / sizeof handles[0]; i++) {
        void *base = NULL;
        SIZE_T size = PG;
        nts st = map(handles[i], &base, &size, 0, PAGE_READONLY);
        L("Y.map_handle", "api=NtMapViewOfSection handle=%s -> status=%t base=%X size=%X",
          names[i], st, (u64)base, (u64)size);
        if (st >= 0) unmap(base);
    }
    hclose(event); hclose(f);
}

static void cy_noaccess_rights(void) {
    static const ACCESS_MASK rights[] = {0, SECTION_QUERY, SECTION_MAP_READ, SECTION_MAP_WRITE, SECTION_MAP_EXECUTE,
                                         SECTION_ALL_ACCESS};
    static const ULONG protections[] = {PAGE_NOACCESS, PAGE_READONLY, PAGE_WRITECOPY, PAGE_READWRITE};
    HANDLE f = new_file(GRAN);
    unsigned kind, i, j;
    require_setup(f != NULL, "noaccess_file");
    for (kind = 0; kind < 2; kind++) {
        for (i = 0; i < sizeof rights / sizeof rights[0]; i++) {
            HANDLE s = NULL;
            LARGE_INTEGER maximum;
            nts st;
            maximum.QuadPart = GRAN;
            st = pNtCreateSection(&s, rights[i], NULL, &maximum, PAGE_READWRITE, SEC_COMMIT, kind ? f : NULL);
            require_setup(st >= 0, "noaccess_section");
            for (j = 0; j < sizeof protections / sizeof protections[0]; j++) {
                void *v = NULL;
                SIZE_T size = PG;
                st = map(s, &v, &size, 0, protections[j]);
                B("Y.noaccess_rights");
                A("api=NtMapViewOfSection backing=%s desired_access=%x prot=%p -> status=%t size=%X",
                  kind ? "file" : "pagefile", rights[i], protections[j], st, (u64)size);
                if (st >= 0) q(v);
                E();
                if (st >= 0) unmap(v);
            }
            hclose(s);
        }
    }
    hclose(f);
}

static void cy_occupied_base(void) {
    HANDLE s = NULL;
    unsigned api;
    require_setup(pf_section(&s, GRAN, PAGE_READWRITE) >= 0, "occupied_section");
    for (api = 0; api < 2; api++) {
        void *occupied = VirtualAlloc(NULL, GRAN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), *base;
        SIZE_T size = PG;
        require_setup(occupied != NULL, "occupied_allocation");
        ((volatile BYTE *)occupied)[0] = 0xA5;
        base = occupied;
        if (api == 0) {
            nts st = map(s, &base, &size, 0, PAGE_READWRITE);
            B("Y.occupied_base");
            A("api=NtMapViewOfSection requested=occupied_private -> status=%t base=%X size=%X", st, (u64)base, (u64)size);
            q(occupied); first_byte(occupied); E();
            if (st >= 0) unmap(base);
        } else {
            DWORD e;
            SetLastError(0);
            base = MapViewOfFileEx(s, FILE_MAP_WRITE, 0, 0, PG, occupied);
            e = GetLastError();
            B("Y.occupied_base");
            A("api=MapViewOfFileEx requested=occupied_private -> ret=%X err=%e", (u64)base, e);
            q(occupied); first_byte(occupied); E();
            if (base) UnmapViewOfFile(base);
        }
        VirtualFree(occupied, 0, MEM_RELEASE);
    }
    hclose(s);
}

static void cy_flush_adjacent(void) {
    unsigned kind;
    for (kind = 0; kind < 2; kind++) {
        HANDLE f = new_file(2 * GRAN), other = new_file(2 * GRAN), s = NULL, t = NULL;
        void *a = NULL, *b = NULL;
        SIZE_T asz = GRAN, bsz = GRAN;
        unsigned attempt;
        require_setup(f != NULL && other != NULL, "adjacent_files");
        require_setup(file_section(&s, f, PAGE_READWRITE) >= 0, "adjacent_first_section");
        require_setup(file_section(&t, kind ? other : f, PAGE_READWRITE) >= 0, "adjacent_second_section");
        for (attempt = 0; attempt < 16; attempt++) {
            ULONG_PTR area = free_area(2 * GRAN);
            nts st;
            require_setup(area != 0, "adjacent_address_range");
            a = (void *)area; b = (void *)(area + GRAN);
            asz = GRAN; bsz = GRAN;
            st = map(s, &a, &asz, 0, PAGE_READWRITE);
            if (st < 0) { a = NULL; b = NULL; continue; }
            st = map(t, &b, &bsz, GRAN, PAGE_READWRITE);
            if (st >= 0) break;
            unmap(a); a = NULL; b = NULL;
        }
        require_setup(a && b && (BYTE *)b == (BYTE *)a + GRAN && asz == GRAN && bsz == GRAN, "adjacent_views");
        ((volatile BYTE *)a)[GRAN - 1] = 0x31;
        ((volatile BYTE *)b)[0] = 0x32;
        B("Y.adjacent_setup");
        A("backing=%s adjacent=1 first_size=%X second_size=%X", kind ? "different_files" : "same_file", (u64)asz, (u64)bsz);
        q(a); E();
        B("Y.adjacent_second"); q(b); E();
        nt_flush_case("Y.nt_flush_adjacent", kind ? "different_files" : "same_file", (BYTE *)a + GRAN - 0x800, PG, a);
        w32_flush_case("Y.w32_flush_adjacent", kind ? "different_files" : "same_file", (BYTE *)a + GRAN - 0x800, PG, a);
        nt_flush_case("Y.nt_flush_adjacent_zero", kind ? "different_files" : "same_file", (BYTE *)a + GRAN - 0x800, 0, a);
        w32_flush_case("Y.w32_flush_adjacent_zero", kind ? "different_files" : "same_file", (BYTE *)a + GRAN - 0x800, 0, a);
        L("Y.adjacent_after", "first_byte=%x second_byte=%x", (ULONG)((volatile BYTE *)a)[GRAN - 1], (ULONG)((volatile BYTE *)b)[0]);
        unmap(a); unmap(b); hclose(s); hclose(t); hclose(f); hclose(other);
    }
}

static void observe_file_byte(const char *phase, HANDLE f, ULONG offset) {
    BYTE value = 0;
    DWORD got = 0, e;
    BOOL success;
    set_position(f, offset);
    SetLastError(0);
    success = ReadFile(f, &value, 1, &got, NULL);
    e = GetLastError();
    L("Y.file_byte", "api=ReadFile phase=%s offset=%x -> ret=%u err=%e bytes=%u byte=%x",
      phase, offset, (ULONG)success, e, got, (ULONG)value);
}

static void cy_file_effects(void) {
    static WCHAR path[MAX_PATH + 64];
    HANDLE f, s = NULL, other = NULL, reader;
    void *a = NULL, *b = NULL, *c = NULL;
    SIZE_T asz = 0, bsz = 0, csz = 0;
    DWORD written;
    unsigned i;
    /* Persist until explicit deletion so readback remains possible after
     * every creating file/section handle and every view have been closed. */
    wcopy(path, g_dir); wcat(path, L"\\effects-");
    wcat_dec(path, GetCurrentProcessId()); wcat(path, L".bin");
    f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY, NULL);
    require_setup(f != INVALID_HANDLE_VALUE, "effects_file");
    memset(g_buf, 'A', sizeof g_buf);
    for (i = 0; i < 3; i++)
        require_setup(WriteFile(f, g_buf, sizeof g_buf, &written, NULL) && written == sizeof g_buf, "effects_initialize");
    set_position(f, 9);
    require_setup(file_section(&s, f, PAGE_READWRITE) >= 0, "effects_first_section");
    require_setup(file_section(&other, f, PAGE_READONLY) >= 0, "effects_independent_section");
    require_setup(map(s, &a, &asz, 0, PAGE_READWRITE) >= 0, "effects_write_view");
    require_setup(map(other, &b, &bsz, 0, PAGE_READONLY) >= 0, "effects_independent_read_view");
    require_setup(map(s, &c, &csz, 0, PAGE_WRITECOPY) >= 0, "effects_copy_view");
    L("Y.file_position", "phase=after_mapping -> position=%X", file_position(f));
    ((volatile BYTE *)a)[0x100] = 0x53;
    ((volatile BYTE *)c)[0x200] = 0x43;
    ((volatile BYTE *)a)[0x1100] = 0x62;
    ((volatile BYTE *)a)[0x2100] = 0x63;
    L("Y.view_effects", "shared_written=%x independent_view=%x cow_written=%x shared_at_cow=%x independent_at_cow=%x",
      (ULONG)((volatile BYTE *)a)[0x100], (ULONG)((volatile BYTE *)b)[0x100], (ULONG)((volatile BYTE *)c)[0x200],
      (ULONG)((volatile BYTE *)a)[0x200], (ULONG)((volatile BYTE *)b)[0x200]);
    reader = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                         NULL, OPEN_EXISTING, 0, NULL);
    require_setup(reader != INVALID_HANDLE_VALUE, "effects_read_handle");
    observe_file_byte("before_flush_shared", reader, 0x100);
    observe_file_byte("before_flush_cow", reader, 0x200);
    nt_flush_case("Y.effects_nt_flush_zero", "shared_file", (BYTE *)a + 0x1800, 0, a);
    w32_flush_case("Y.effects_w32_flush_zero", "shared_file", (BYTE *)a + 0x1800, 0, a);
    nt_flush_case("Y.effects_nt_flush_cow", "private_file", c, 0, c);
    L("Y.file_position", "phase=after_flush -> position=%X", file_position(f));
    hclose(reader); hclose(f); hclose(s); hclose(other);
    ((volatile BYTE *)a)[0x300] = 0x4C;
    L("Y.live_view", "all_creating_handles=closed -> independent_byte=%x", (ULONG)((volatile BYTE *)b)[0x300]);
    w32_flush_case("Y.effects_flush_after_close", "shared_file", a, 0, a);
    unmap(c); unmap(b); unmap(a);
    reader = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                         NULL, OPEN_EXISTING, 0, NULL);
    require_setup(reader != INVALID_HANDLE_VALUE, "effects_reopen");
    observe_file_byte("after_close_shared", reader, 0x100);
    observe_file_byte("after_close_cow", reader, 0x200);
    observe_file_byte("after_close_late_write", reader, 0x300);
    observe_file_byte("after_close_second_page", reader, 0x1100);
    observe_file_byte("after_close_third_page", reader, 0x2100);
    hclose(reader);
    require_setup(DeleteFileW(path), "effects_delete");
}

/* ============================================================ harness == */

struct group {
    const char *id;
    void (*fn)(void);
};

static const struct group k_groups[] = {
    {"1.alignment_nt", c1_alignment_nt},
    {"1.alignment_w32", c1_alignment_w32},
    {"2.past_end_nt", c2_past_end_nt},
    {"2.past_end_w32", c2_past_end_w32},
    {"2.pagefile_nosize", c2_pagefile_nosize},
    {"3.protect_matrix", c3_protect_matrix},
    {"3.protect_file", c3_protect_file},
    {"3.cow_write", c3_cow_write},
    {"4.free", c4_free},
    {"4.commit", c4_commit},
    {"5.flush_view", c5_flush_view},
    {"5.flush_other", c5_flush_other},
    {"6.map_access", c6_map_access},
    {"7.create_access", c7_create_access},
    {"7.named", c7_named},
    {"7.generic", c7_generic},
    {"7.type_info", c7_type_info},
    {"8.sections", c8_sections},
    {"8.views", c8_views},
    {"9.map_params", c9_map_params},
    {"9.create_params", c9_create_params},
    {"9.other_params", c9_other_params},
    {"10.dos_codes", c10_dos_codes},
    {"10.w32_codes", c10_w32_codes},
    {"X.extras", cx_extras},
    {"Y.file_access", cy_file_access},
    {"Y.file_extension", cy_file_extension},
    {"Y.nt_open", cy_nt_open},
    {"Y.map_handles", cy_map_handles},
    {"Y.noaccess_rights", cy_noaccess_rights},
    {"Y.occupied_base", cy_occupied_base},
    {"Y.flush_adjacent", cy_flush_adjacent},
    {"Y.file_effects", cy_file_effects},
};
#define NGROUPS (sizeof k_groups / sizeof k_groups[0])

static int resolve(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    int missing = 0;
    if (!nt) return -1;
#define R(n)                                                                                                         \
    do {                                                                                                             \
        p##n = (t_##n)(void (*)(void))GetProcAddress(nt, #n);                                                        \
        if (!p##n) missing++;                                                                                        \
    } while (0)
    R(NtCreateSection);
    R(NtOpenSection);
    R(NtMapViewOfSection);
    R(NtUnmapViewOfSection);
    R(NtAllocateVirtualMemory);
    R(NtFreeVirtualMemory);
    R(NtQueryVirtualMemory);
    R(NtFlushVirtualMemory);
    R(NtQueryObject);
    R(RtlGetVersion);
    R(RtlNtStatusToDosError);
#undef R
    return missing;
}

/* Index after "--one " in the command line, or -1. */
static int child_index(void) {
    const WCHAR *c = GetCommandLineW();
    for (; *c; c++) {
        if (c[0] == L'-' && c[1] == L'-' && c[2] == L'o' && c[3] == L'n' && c[4] == L'e' && c[5] == L' ') {
            int v = 0, any = 0;
            c += 6;
            while (*c == L' ') c++;
            while (*c >= L'0' && *c <= L'9') v = v * 10 + (*c++ - L'0'), any = 1;
            return any ? v : -1;
        }
    }
    return -1;
}

static void remove_dir(void) {
    static WIN32_FIND_DATAW fd;
    static WCHAR pat[MAX_PATH + 8], file[MAX_PATH * 2];
    HANDLE fh;
    unsigned left = 0;
    pat[0] = 0;
    wcat(pat, g_dir);
    wcat(pat, L"\\*");
    fh = FindFirstFileW(pat, &fd);
    if (fh != INVALID_HANDLE_VALUE) {
        do {
            if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
            file[0] = 0;
            wcat(file, g_dir);
            wcat(file, L"\\");
            wcat(file, fd.cFileName);
            if (!DeleteFileW(file)) left++;
        } while (FindNextFileW(fh, &fd));
        FindClose(fh);
    }
    INFO("cleanup leftover_files=%u rmdir=%u", left, (ULONG)RemoveDirectoryW(g_dir));
}

static void print_environment(void) {
    OSVERSIONINFOEXW v;
    SYSTEM_INFO si;
    nts st = (nts)0xC0000002; /* NOT_IMPLEMENTED: printed when RtlGetVersion is missing */
    memset(&v, 0, sizeof v);
    v.dwOSVersionInfoSize = sizeof v;
    if (pRtlGetVersion) st = pRtlGetVersion((OSVERSIONINFOW *)&v);
    INFO("probe=file_mapping format=2 groups=%u", (ULONG)NGROUPS);
    INFO("os source=RtlGetVersion status=%t major=%u minor=%u build=%u platform=%u sp=%u.%u suite=%x product=%u csd=%w",
         st, v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber, v.dwPlatformId, (ULONG)v.wServicePackMajor,
         (ULONG)v.wServicePackMinor, (ULONG)v.wSuiteMask, (ULONG)v.wProductType, v.szCSDVersion);
    GetSystemInfo(&si);
    INFO("memory page_size=%x granularity=%x min_app=%X max_app=%X", si.dwPageSize, si.dwAllocationGranularity,
         (u64)si.lpMinimumApplicationAddress, (u64)si.lpMaximumApplicationAddress);
    INFO("ntdll NtCreateSection=%u NtOpenSection=%u NtMapViewOfSection=%u NtUnmapViewOfSection=%u "
         "NtAllocateVirtualMemory=%u NtFreeVirtualMemory=%u NtQueryVirtualMemory=%u NtFlushVirtualMemory=%u "
         "NtQueryObject=%u RtlGetVersion=%u RtlNtStatusToDosError=%u",
         (ULONG)(pNtCreateSection != 0), (ULONG)(pNtOpenSection != 0), (ULONG)(pNtMapViewOfSection != 0),
         (ULONG)(pNtUnmapViewOfSection != 0), (ULONG)(pNtAllocateVirtualMemory != 0),
         (ULONG)(pNtFreeVirtualMemory != 0), (ULONG)(pNtQueryVirtualMemory != 0), (ULONG)(pNtFlushVirtualMemory != 0),
         (ULONG)(pNtQueryObject != 0), (ULONG)(pRtlGetVersion != 0), (ULONG)(pRtlNtStatusToDosError != 0));
}

static UINT harness(void) {
    static WCHAR self[MAX_PATH + 1], cmd[MAX_PATH * 2 + 32];
    STARTUPINFOW si;
    UINT nonzero = 0;
    unsigned i;
    DWORD n;
    HANDLE err = GetStdHandle(STD_ERROR_HANDLE);

    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    print_environment();

    n = GetTempPathW(MAX_PATH - 40, g_dir);
    if (n == 0 || n > MAX_PATH - 40) {
        INFO("fatal GetTempPathW err=%e", GetLastError());
        return 0xFF;
    }
    wcat(g_dir, L"minwine-fmprobe-");
    wcat_dec(g_dir, GetCurrentProcessId());
    if (!CreateDirectoryW(g_dir, NULL)) {
        INFO("fatal CreateDirectoryW err=%e", GetLastError());
        return 0xFF;
    }
    SetEnvironmentVariableW(L"MINWINE_FMPROBE_DIR", g_dir);
    INFO("tempdir created=1");

    n = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) {
        INFO("fatal GetModuleFileNameW err=%e", GetLastError());
        return 0xFF;
    }
    SetHandleInformation(g_out, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (err && err != INVALID_HANDLE_VALUE) SetHandleInformation(err, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);

    for (i = 0; i < NGROUPS; i++) {
        PROCESS_INFORMATION pi;
        DWORD code = 0xFFFFFFFF, w;
        int timed_out = 0;
        cmd[0] = 0;
        wcat(cmd, L"\"");
        wcat(cmd, self);
        wcat(cmd, L"\" --one ");
        wcat_dec(cmd, i);
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = NULL;
        si.hStdOutput = g_out;
        si.hStdError = err;
        memset(&pi, 0, sizeof pi);
        if (!CreateProcessW(self, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            INFO("fatal CreateProcessW group=%s err=%e", k_groups[i].id, GetLastError());
            nonzero++;
            continue;
        }
        w = WaitForSingleObject(pi.hProcess, 60000);
        if (w != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 0xDEAD);
            WaitForSingleObject(pi.hProcess, 10000);
            timed_out = 1;
        }
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        g_len = 0;
        str("RUN group=");
        str(k_groups[i].id);
        A(" index=%u exit=", i);
        hex8(code);
        if (timed_out) str(" timeout=1");
        E();
        if (code != 0 || timed_out) nonzero++;
    }
    remove_dir();
    g_len = 0;
    A("END groups=%u nonzero=%u", (ULONG)NGROUPS, nonzero);
    E();
    return nonzero;
}

void __stdcall probe_entry(void) {
    int idx, missing;
    g_out = GetStdHandle(STD_OUTPUT_HANDLE);
    missing = resolve();
    idx = child_index();
    if (idx >= 0) {
        /* Child: run one group. */
        DWORD n = GetEnvironmentVariableW(L"MINWINE_FMPROBE_DIR", g_dir, MAX_PATH);
        if (n == 0 || n >= MAX_PATH) {
            n = GetTempPathW(MAX_PATH, g_dir);
            if (n > 0 && n < MAX_PATH && g_dir[n - 1] == L'\\') g_dir[n - 1] = 0;
        }
        if (missing != 0 || (unsigned)idx >= NGROUPS) ExitProcess(0xFE);
        k_groups[idx].fn();
        ExitProcess(0);
    }
    if (missing != 0) {
        print_environment();
        INFO("fatal missing_ntdll_exports=%u", (ULONG)missing);
        ExitProcess(0xFF);
    }
    ExitProcess(harness());
}
