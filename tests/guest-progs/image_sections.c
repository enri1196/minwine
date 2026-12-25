// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// link: ntdll dbghelp
//
// M9 Task 46 (D445): image sections. CreateFileMapping(SEC_IMAGE) of a
// real DLL that llvm-mingw built (k32_dyndll.dll, staged beside the exe)
// and of small images this program writes itself into C:\work: an x64 DLL,
// an x86 (PE32) DLL, an x64 exe with its relocations stripped, and files
// that are not images. Checked: the view's layout against the file's own
// section table (headers and raw data at their RVAs, the rest zero),
// VirtualQuery's MEM_IMAGE, allocation base, PAGE_EXECUTE_WRITECOPY
// allocation protection and per-section protections, copy-on-write writes
// that never reach the file, placement at the image base and elsewhere with
// STATUS_IMAGE_NOT_AT_BASE, an x86 image mapped with
// STATUS_IMAGE_MACHINE_TYPE_MISMATCH and read through dbghelp's
// ImageNtHeader (Notepad++'s plugin check), SEC_IMAGE_NO_EXECUTE,
// NtQuerySection's basic and image information, the creation errors, the
// sharing refusals (a write open, DeleteFile) while a section or view
// lives, and LoadLibraryExW's LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR rules.
//
// Self-checking (D49): each value is printed and compared with D445's
// rule, "FAIL <label>" and the exit code count failures. Statuses print by
// name (statusname.h) and addresses as relations to the image base (no
// absolute values). Placement at the preferred base is minwine's rule;
// Windows relocates a dynamic-base image
// to its ASLR base instead (D445), so no Windows golden can come from
// this. It removes what it writes in C:\work.

#include "k32.h"
#include <dbghelp.h>

#include "statusname.h"

typedef LONG NTSTATUS;
__declspec(dllimport) NTSTATUS NTAPI NtMapViewOfSection(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *,
                                                        SIZE_T *, DWORD, ULONG, ULONG);
__declspec(dllimport) NTSTATUS NTAPI NtUnmapViewOfSection(HANDLE, void *);
__declspec(dllimport) NTSTATUS NTAPI NtQuerySection(HANDLE, DWORD, void *, SIZE_T, SIZE_T *);

#define STATUS_IMAGE_NOT_AT_BASE 0x40000003
#define STATUS_IMAGE_MACHINE_TYPE_MISMATCH 0x4000000E
#define STATUS_CONFLICTING_ADDRESSES 0xC0000018
#define STATUS_SECTION_NOT_IMAGE 0xC0000049
#define STATUS_INFO_LENGTH_MISMATCH 0xC0000004
#define SEC_FILE_ 0x800000
#define SEC_IMAGE_NO_EXECUTE_ 0x11000000
#define LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR_ 0x100
#define LOAD_LIBRARY_SEARCH_DEFAULT_DIRS_ 0x1000

static unsigned failures;

static void want(const char *label, unsigned long long got, unsigned long long expected) {
    show(label, got);
    if (got != expected) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static void ok(const char *label, int yes) { want(label, yes != 0, 1); }

// An NTSTATUS, printed by its name (statusname.h).
static void want_status(const char *label, NTSTATUS got, NTSTATUS expected) {
    out(label);
    out(" ");
    out(nt_status_name(got));
    out("\n");
    if (got != expected) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static void error(const char *label, int failed, DWORD code) {
    DWORD e = GetLastError();
    ok(label, failed);
    want("  LastError", e, code);
}

// ------------------------------------------------------------ fixtures

static unsigned char image[0x600];

static void p16(unsigned o, unsigned short v) {
    image[o] = (unsigned char)v;
    image[o + 1] = (unsigned char)(v >> 8);
}
static void p32(unsigned o, unsigned v) {
    for (int i = 0; i < 4; i++)
        image[o + i] = (unsigned char)(v >> (8 * i));
}

/// A small image: headers 0x200 bytes, `.text` (RX, `ret`s) at 0x1000,
/// `.data` (RW, 0x1800 bytes, "DATA") at 0x2000, `.rdata` (R) at 0x4000,
/// SizeOfImage 0x5000; PE32 when `pe32`.
static void build(unsigned short machine, int pe32, unsigned long long base, unsigned short characteristics) {
    for (unsigned i = 0; i < sizeof image; i++)
        image[i] = 0;
    image[0] = 'M';
    image[1] = 'Z';
    p32(0x3C, 0x40);
    image[0x40] = 'P';
    image[0x41] = 'E';
    unsigned opt = pe32 ? 224 : 240;
    p16(0x44, machine);
    p16(0x46, 3);
    p16(0x54, (unsigned short)opt);
    p16(0x56, characteristics);
    unsigned o = 0x58;
    p16(o, pe32 ? 0x10b : 0x20b);
    p32(o + 4, 0x200);
    p32(o + 16, 0x1000);
    if (pe32) {
        p32(o + 28, (unsigned)base);
    } else {
        p32(o + 24, (unsigned)base);
        p32(o + 28, (unsigned)(base >> 32));
    }
    p32(o + 32, 0x1000);
    p32(o + 36, 0x200);
    p16(o + 40, 6);
    p16(o + 48, 6);
    p32(o + 56, 0x5000);
    p32(o + 60, 0x200);
    p16(o + 68, 3);
    p32(o + (pe32 ? 92 : 108), 16);
    // An export directory entry over .rdata, for ImageDirectoryEntryToData.
    p32(o + (pe32 ? 96 : 112), 0x4000);
    p32(o + (pe32 ? 100 : 116), 0x20);
    static const struct {
        char name[8];
        unsigned rva, vsize, raw, chars;
    } s[3] = {
        {".text", 0x1000, 0x10, 0x200, 0x60000020},
        {".data", 0x2000, 0x1800, 0x400, 0xC0000040},
        {".rdata", 0x4000, 0x20, 0x400, 0x40000040},
    };
    for (unsigned i = 0; i < 3; i++) {
        unsigned h = o + opt + 40 * i;
        for (int k = 0; k < 8; k++)
            image[h + k] = (unsigned char)s[i].name[k];
        p32(h + 8, s[i].vsize);
        p32(h + 12, s[i].rva);
        p32(h + 16, 0x200);
        p32(h + 20, s[i].raw);
        p32(h + 36, s[i].chars);
    }
    for (int i = 0; i < 0x10; i++)
        image[0x200 + i] = 0xC3;
    image[0x400] = 'D';
    image[0x401] = 'A';
    image[0x402] = 'T';
    image[0x403] = 'A';
}

static void write_file(const char *name, const void *data, DWORD n) {
    HANDLE f = CreateFileA(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    ok("fixture created", f != INVALID_HANDLE_VALUE);
    DWORD w = 0;
    if (n)
        ok("fixture written", WriteFile(f, data, n, &w, 0) && w == n);
    CloseHandle(f);
}

static HANDLE open_read(const char *name) {
    HANDLE f = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_ATTRIBUTE_READONLY, 0);
    ok("file opened for reading", f != INVALID_HANDLE_VALUE);
    return f;
}

static unsigned char file[0x10000];

static DWORD read_all(const char *name) {
    HANDLE f = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, 0, 0);
    DWORD n = 0;
    ReadFile(f, file, sizeof file, &n, 0);
    CloseHandle(f);
    return n;
}

static DWORD page_protection(DWORD c) {
    int r = (c & IMAGE_SCN_MEM_READ) != 0, w = (c & IMAGE_SCN_MEM_WRITE) != 0, x = (c & IMAGE_SCN_MEM_EXECUTE) != 0;
    if (w)
        return x ? PAGE_EXECUTE_WRITECOPY : PAGE_WRITECOPY;
    if (x)
        return r ? PAGE_EXECUTE_READ : PAGE_EXECUTE;
    return r ? PAGE_READONLY : PAGE_NOACCESS;
}

/// The view of an x64 image laid out from the file: headers and each
/// section's raw data at its RVA up to its rounded VirtualSize (D901), the
/// rest zero; each section's pages with
/// its protection; MEM_IMAGE throughout.
static void check_layout(const char *what, unsigned char *view, DWORD n) {
    out(what);
    out("\n");
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(file + *(DWORD *)(file + 0x3C));
    IMAGE_NT_HEADERS *mine = ImageNtHeader(view);
    ok("ImageNtHeader of the view", (unsigned char *)mine == view + ((unsigned char *)nt - file));
    want("  Machine", mine ? mine->FileHeader.Machine : 0, IMAGE_FILE_MACHINE_AMD64);
    MEMORY_BASIC_INFORMATION q;
    VirtualQuery(view, &q, sizeof q);
    ok("  header AllocationBase", q.AllocationBase == view);
    want("  header AllocationProtect", q.AllocationProtect, PAGE_EXECUTE_WRITECOPY);
    want("  header Protect", q.Protect, PAGE_READONLY);
    want("  header Type", q.Type, MEM_IMAGE);
    want("  header State", q.State, MEM_COMMIT);
    int same = 1;
    for (DWORD i = 0; i < nt->OptionalHeader.SizeOfHeaders && i < n; i++)
        same &= view[i] == file[i];
    ok("  headers copied", same);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    for (unsigned k = 0; k < nt->FileHeader.NumberOfSections; k++) {
        out("  section ");
        DWORD len = 0;
        while (len < 8 && s[k].Name[len])
            len++;
        out_n((const char *)s[k].Name, len);
        out("\n");
        DWORD vsize = s[k].Misc.VirtualSize ? s[k].Misc.VirtualSize : s[k].SizeOfRawData;
        DWORD end = (vsize + 0xFFF) & ~0xFFFu;
        DWORD raw = s[k].SizeOfRawData < end ? s[k].SizeOfRawData : end;
        int good = 1;
        for (DWORD i = 0; i < raw && s[k].PointerToRawData + i < n; i++)
            good &= view[s[k].VirtualAddress + i] == file[s[k].PointerToRawData + i];
        for (DWORD i = raw; i < end; i++)
            good &= view[s[k].VirtualAddress + i] == 0;
        ok("    raw data, then zero", good);
        VirtualQuery(view + s[k].VirtualAddress, &q, sizeof q);
        want("    Protect", q.Protect, page_protection(s[k].Characteristics));
        want("    Type", q.Type, MEM_IMAGE);
        ok("    AllocationBase", q.AllocationBase == view);
    }
}

// ------------------------------------------------------------ cases

static char dll_path[MAX_PATH];

static void real_dll(void) {
    DWORD n = GetModuleFileNameA(0, dll_path, MAX_PATH);
    while (n && dll_path[n - 1] != '\\')
        n--;
    const char *name = "k32_dyndll.dll";
    for (int i = 0; name[i]; i++)
        dll_path[n++] = name[i];
    dll_path[n] = 0;
    DWORD len = read_all(dll_path);
    ok("k32_dyndll.dll read", len > 0x400 && len < sizeof file);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(file + *(DWORD *)(file + 0x3C));
    HANDLE f = open_read(dll_path);
    // Notepad++'s plugin check: GENERIC_READ, PAGE_READONLY | SEC_IMAGE,
    // FILE_MAP_READ.
    HANDLE m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    ok("CreateFileMapping(SEC_IMAGE) of a real DLL", m != 0);
    // The file handle is not needed any more (nor its share mode).
    CloseHandle(f);
    unsigned char *v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
    ok("MapViewOfFile", v != 0);
    if (!v)
        return;
    ok("at the image base (D445)", (ULONG_PTR)v == nt->OptionalHeader.ImageBase);
    check_layout("real DLL layout", v, len);
    // dbghelp's directory helper over the view: its export directory.
    ULONG size = 0;
    void *exp = ImageDirectoryEntryToData(v, TRUE, IMAGE_DIRECTORY_ENTRY_EXPORT, &size);
    ok("ImageDirectoryEntryToData(EXPORT)",
       exp == v + nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT].VirtualAddress);
    want("  size", size, nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT].Size);
    // The file mapped as data: ImageRvaToVa finds the export directory's
    // raw bytes through the section table.
    HANDLE fd = open_read(dll_path);
    HANDLE dm = CreateFileMappingA(fd, 0, PAGE_READONLY, 0, 0, 0);
    unsigned char *data = MapViewOfFile(dm, FILE_MAP_READ, 0, 0, 0);
    ok("a data view of the DLL", data != 0);
    if (data) {
        DWORD rva = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT].VirtualAddress;
        IMAGE_SECTION_HEADER *last = 0;
        unsigned char *raw = ImageRvaToVa(ImageNtHeader(data), data, rva, &last);
        IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
        unsigned char *expect = 0;
        for (unsigned k = 0; k < nt->FileHeader.NumberOfSections; k++)
            if (rva >= s[k].VirtualAddress && rva - s[k].VirtualAddress < s[k].SizeOfRawData)
                expect = data + s[k].PointerToRawData + (rva - s[k].VirtualAddress);
        ok("ImageRvaToVa of the export directory", raw != 0 && raw == expect);
        ok("  its section header", last != 0);
        int same = 1;
        for (ULONG i = 0; raw && i < size; i++)
            same &= raw[i] == ((unsigned char *)exp)[i];
        ok("  the same bytes as the image view's", same);
        UnmapViewOfFile(data);
    }
    CloseHandle(dm);
    CloseHandle(fd);
    // A second view: elsewhere, with STATUS_IMAGE_NOT_AT_BASE.
    void *v2 = 0;
    SIZE_T vs = 0;
    NTSTATUS st = NtMapViewOfSection(m, GetCurrentProcess(), &v2, 0, 0, 0, &vs, 2, 0, PAGE_READONLY);
    want_status("second view status", st, STATUS_IMAGE_NOT_AT_BASE);
    ok("  elsewhere", v2 != 0 && v2 != v);
    want("  size: SizeOfImage", vs, (nt->OptionalHeader.SizeOfImage + 0xFFF) & ~0xFFFu);
    want("  unmapped", (DWORD)NtUnmapViewOfSection(GetCurrentProcess(), v2), 0);
    // While it lives: no write open, no delete.
    HANDLE w = CreateFileA(dll_path, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, 0, 0);
    error("write open of a mapped image", w == INVALID_HANDLE_VALUE, ERROR_SHARING_VIOLATION);
    if (w != INVALID_HANDLE_VALUE)
        CloseHandle(w);
    ok("UnmapViewOfFile", UnmapViewOfFile(v));
    MEMORY_BASIC_INFORMATION q;
    VirtualQuery(v, &q, sizeof q);
    want("unmapped: State", q.State, MEM_FREE);
    CloseHandle(m);
}

static void x64_image(void) {
    build(IMAGE_FILE_MACHINE_AMD64, 0, 0x180000000ull, 0x2022);
    write_file("img64.dll", image, sizeof image);
    read_all("img64.dll");
    HANDLE f = open_read("img64.dll");
    HANDLE m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    ok("CreateFileMapping(SEC_IMAGE) of img64.dll", m != 0);
    // MaximumSize and the protection have no effect on the section.
    unsigned char *v = MapViewOfFile(m, FILE_MAP_COPY, 0, 0, 0x1000);
    ok("MapViewOfFile(FILE_MAP_COPY)", v != 0);
    if (!v)
        return;
    ok("at its ImageBase", (ULONG_PTR)v == 0x180000000ull);
    check_layout("img64.dll layout", v, sizeof image);
    MEMORY_BASIC_INFORMATION q;
    VirtualQuery(v + 0x2000, &q, sizeof q);
    want("  .data RegionSize", q.RegionSize, 0x2000);
    // Copy-on-write: the view changes, the file never.
    v[0x2000] = 'd';
    want("  written view byte", v[0x2000], 'd');
    DWORD n = read_all("img64.dll");
    want("  file untouched", n == sizeof image && file[0x400] == 'D', 1);
    // NtQuerySection.
    SIZE_T got = 0;
    struct {
        void *base;
        ULONG attributes;
        LARGE_INTEGER size;
    } basic;
    want("NtQuerySection(Basic)", (DWORD)NtQuerySection(m, 0, &basic, sizeof basic, &got), 0);
    want("  length", got, 24);
    want("  AllocationAttributes", basic.attributes, SEC_FILE_ | SEC_IMAGE);
    want("  MaximumSize", basic.size.QuadPart, 0x5000);
    unsigned char info[0x40];
    want("NtQuerySection(Image)", (DWORD)NtQuerySection(m, 1, info, sizeof info, &got), 0);
    want("  length", got, 0x40);
    want("  TransferAddress - ImageBase", *(ULONG_PTR *)info - 0x180000000ull, 0x1000);
    want("  MaximumStackSize", *(SIZE_T *)(info + 0x10), 0);
    want("  SubSystemType", *(DWORD *)(info + 0x20), 3);
    want("  ImageCharacteristics", *(WORD *)(info + 0x2C), 0x2022);
    want("  Machine", *(WORD *)(info + 0x30), IMAGE_FILE_MACHINE_AMD64);
    want("  ImageContainsCode", info[0x32], 1);
    want("  ImageFileSize", *(DWORD *)(info + 0x38), sizeof image);
    want_status("  short buffer", NtQuerySection(m, 1, info, 0x3F, 0), STATUS_INFO_LENGTH_MISMATCH);
    // The section and the view refuse a write open and a delete; the view
    // outlives the section handle and keeps refusing.
    CloseHandle(f);
    HANDLE w = CreateFileA("img64.dll", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                           OPEN_EXISTING, 0, 0);
    error("write open while mapped", w == INVALID_HANDLE_VALUE, ERROR_SHARING_VIOLATION);
    error("DeleteFile while mapped", !DeleteFileA("img64.dll"), ERROR_ACCESS_DENIED);
    CloseHandle(m);
    error("DeleteFile with only a view", !DeleteFileA("img64.dll"), ERROR_ACCESS_DENIED);
    ok("UnmapViewOfFile", UnmapViewOfFile(v));
    w = CreateFileA("img64.dll", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    ok("write open after the last view", w != INVALID_HANDLE_VALUE);
    CloseHandle(w);
    ok("DeleteFile after the last view", DeleteFileA("img64.dll"));
}

static void x86_image(void) {
    build(IMAGE_FILE_MACHINE_I386, 1, 0x10000000, 0x2102);
    write_file("img32.dll", image, sizeof image);
    HANDLE f = open_read("img32.dll");
    HANDLE m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    ok("CreateFileMapping(SEC_IMAGE) of an x86 DLL", m != 0);
    void *v = 0;
    SIZE_T vs = 0;
    NTSTATUS st = NtMapViewOfSection(m, GetCurrentProcess(), &v, 0, 0, 0, &vs, 1, 0, PAGE_READONLY);
    want_status("NtMapViewOfSection of an x86 image", st, STATUS_IMAGE_MACHINE_TYPE_MISMATCH);
    ok("  at its ImageBase", (ULONG_PTR)v == 0x10000000);
    NtUnmapViewOfSection(GetCurrentProcess(), v);
    // MapViewOfFile counts the warning a success; the header is readable.
    unsigned char *mv = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
    ok("MapViewOfFile of an x86 image", mv != 0);
    IMAGE_NT_HEADERS *nt = mv ? ImageNtHeader(mv) : 0;
    want("  ImageNtHeader Machine", nt ? nt->FileHeader.Machine : 0, IMAGE_FILE_MACHINE_I386);
    want("  OptionalHeader.Magic", nt ? nt->OptionalHeader.Magic : 0, 0x10b);
    ULONG dsize = 0;
    void *dir = mv ? ImageDirectoryEntryToData(mv, TRUE, IMAGE_DIRECTORY_ENTRY_EXPORT, &dsize) : 0;
    ok("  ImageDirectoryEntryToData of a PE32 view", dir == mv + 0x4000);
    want("  size", dsize, 0x20);
    MEMORY_BASIC_INFORMATION q;
    VirtualQuery(mv + 0x1000, &q, sizeof q);
    want("  .text Protect", q.Protect, PAGE_EXECUTE_READ);
    want("  .text Type", q.Type, MEM_IMAGE);
    UnmapViewOfFile(mv);
    CloseHandle(m);
    // SEC_IMAGE_NO_EXECUTE: PAGE_READONLY only; no execute in the view.
    m = CreateFileMappingA(f, 0, PAGE_EXECUTE_READ | SEC_IMAGE_NO_EXECUTE_, 0, 0, 0);
    error("SEC_IMAGE_NO_EXECUTE with PAGE_EXECUTE_READ", m == 0, ERROR_INVALID_PARAMETER);
    m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE_NO_EXECUTE_, 0, 0, 0);
    ok("SEC_IMAGE_NO_EXECUTE", m != 0);
    mv = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
    ok("  mapped", mv != 0);
    VirtualQuery(mv + 0x1000, &q, sizeof q);
    want("  .text Protect", q.Protect, PAGE_READONLY);
    UnmapViewOfFile(mv);
    CloseHandle(m);
    CloseHandle(f);
    DeleteFileA("img32.dll");
}

static void stripped_exe(void) {
    build(IMAGE_FILE_MACHINE_AMD64, 0, 0x150000000ull, 0x0023);
    write_file("strip.exe", image, sizeof image);
    HANDLE f = open_read("strip.exe");
    HANDLE m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    ok("CreateFileMapping(SEC_IMAGE) of a stripped exe", m != 0);
    void *v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
    ok("at its ImageBase", (ULONG_PTR)v == 0x150000000ull);
    void *v2 = 0;
    SIZE_T vs = 0;
    NTSTATUS st = NtMapViewOfSection(m, GetCurrentProcess(), &v2, 0, 0, 0, &vs, 1, 0, PAGE_READONLY);
    want_status("its base taken", st, STATUS_CONFLICTING_ADDRESSES);
    UnmapViewOfFile(v);
    CloseHandle(m);
    CloseHandle(f);
    DeleteFileA("strip.exe");
}

static void creation_errors(void) {
    static const char text[] = "twelve bytes";
    write_file("text.dll", text, 12);
    HANDLE f = open_read("text.dll");
    HANDLE m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    error("not an image (D281's status)", m == 0, ERROR_EXE_MACHINE_TYPE_MISMATCH);
    CloseHandle(f);
    DeleteFileA("text.dll");
    write_file("empty.dll", "", 0);
    f = open_read("empty.dll");
    m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    error("an empty file", m == 0, ERROR_FILE_INVALID);
    CloseHandle(f);
    DeleteFileA("empty.dll");
    build(IMAGE_FILE_MACHINE_AMD64, 0, 0x180000000ull, 0x2022);
    p32(0x58 + 56, 0x3000); // .data and .rdata past SizeOfImage
    write_file("bad.dll", image, sizeof image);
    f = open_read("bad.dll");
    m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE, 0, 0, 0);
    error("a bad image", m == 0, ERROR_BAD_EXE_FORMAT);
    m = CreateFileMappingA(f, 0, PAGE_READONLY | SEC_IMAGE | SEC_COMMIT, 0, 0, 0);
    error("SEC_IMAGE | SEC_COMMIT", m == 0, ERROR_INVALID_PARAMETER);
    CloseHandle(f);
    DeleteFileA("bad.dll");
    m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READONLY | SEC_IMAGE, 0, 0x1000, 0);
    error("an image without a file", m == 0, ERROR_BAD_EXE_FORMAT);
    // A section of a data file is not an image.
    write_file("data.bin", text, 12);
    f = open_read("data.bin");
    m = CreateFileMappingA(f, 0, PAGE_READONLY, 0, 0, 0);
    unsigned char info[0x40];
    want_status("NtQuerySection(Image) of a data section", NtQuerySection(m, 1, info, sizeof info, 0),
                STATUS_SECTION_NOT_IMAGE);
    CloseHandle(m);
    CloseHandle(f);
    DeleteFileA("data.bin");
}

static void dll_load_dir(void) {
    SetLastError(0);
    HMODULE h = LoadLibraryExA("k32_dyndll.dll", 0, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR_);
    error("DLL_LOAD_DIR with a bare name", h == 0, ERROR_INVALID_PARAMETER);
    h = LoadLibraryExA("..\\app\\k32_dyndll.dll", 0, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR_);
    error("DLL_LOAD_DIR with a relative path", h == 0, ERROR_INVALID_PARAMETER);
    h = LoadLibraryExA(dll_path, 0, LOAD_WITH_ALTERED_SEARCH_PATH | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS_);
    error("ALTERED_SEARCH_PATH with a search flag", h == 0, ERROR_INVALID_PARAMETER);
    h = LoadLibraryExA(dll_path, 0, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR_ | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS_);
    ok("DLL_LOAD_DIR | DEFAULT_DIRS with a full path", h != 0);
    if (h)
        ok("FreeLibrary", FreeLibrary(h));
}

void entry(void) {
    real_dll();
    x64_image();
    x86_image();
    stripped_exe();
    creation_errors();
    dll_load_dir();
    show("failures", failures);
    ExitProcess(failures);
}
