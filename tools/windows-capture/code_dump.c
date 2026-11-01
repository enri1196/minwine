/*
 * Actual-Windows machine-code capture (M8b Task 11, D161).
 *
 * For each DLL/name pair in the input list, copies up to BYTES bytes starting
 * at the exported address into the output as hex, so the function's real code
 * can be disassembled afterwards and its signature read from evidence rather
 * than inferred from the name or an _o_ prefix. It NEVER calls an exported
 * function. The only memory it reads is the loaded module's own PE headers and
 * the bytes at each export, and every read is bounded three ways: by the
 * image's SizeOfImage, by the containing section's virtual extent, and by
 * VirtualQuery regions that are committed, readable, not guard pages and part
 * of the same image allocation. A read that would leave any of these stops.
 *
 * Build (MSVC, Developer Command Prompt):
 *   cl /nologo /W4 /WX /O2 code_dump.c /link version.lib
 * Run:
 *   code_dump.exe deferred-exports.txt code-dump.txt
 *
 * Input format: identical to export_probe.c (one "dll<TAB>name" pair per
 * line; blank lines and lines beginning with '#' are ignored).
 *
 * Output: '#' header lines for the OS and each DLL's path and file version,
 * then per export one line
 *   #fn<TAB>dll<TAB>name<TAB>rva=0x...<TAB>bytes=N<TAB>section=S<TAB>stop=R
 * followed by hex lines of 32 bytes each ("offset: xx xx ..."). stop is why
 * the copy ended: limit (BYTES reached), section, image, or region (the next
 * page was not a committed readable page of the image). Absent, forwarded
 * and load-failed exports get one "#fn" status line and no bytes; a forwarded
 * line names the module the address resolved into. Malformed input lines are
 * recorded as "#malformed". The exit code is 0 when every listed export was
 * recorded (absent and forwarded are data), 1 when a DLL failed to load, an
 * input line was malformed, a read was refused or the list was empty, and 2 on
 * usage or I/O errors.
 */

/* fopen/strncpy/_snprintf raise C4996 under /W4, which /WX makes fatal. */
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

#ifdef _MSC_VER
#pragma comment(lib, "version.lib")
#endif

#define BYTES 512u
#define LINE 32u

typedef LONG (WINAPI *RtlGetVersionFn)(PRTL_OSVERSIONINFOW);

static void print_os_version(FILE *out)
{
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    RtlGetVersionFn fn = ntdll ? (RtlGetVersionFn)GetProcAddress(ntdll, "RtlGetVersion") : NULL;
    RTL_OSVERSIONINFOW info;
    LONG status;

    if (fn == NULL) {
        fprintf(out, "#os\tunavailable\terror=%lu\n", (unsigned long)GetLastError());
        return;
    }
    memset(&info, 0, sizeof info);
    info.dwOSVersionInfoSize = sizeof info;
    status = fn(&info);
    if (status == 0) {
        fprintf(out, "#os\tmajor=%lu\tminor=%lu\tbuild=%lu\tplatform=%lu\n",
                (unsigned long)info.dwMajorVersion, (unsigned long)info.dwMinorVersion,
                (unsigned long)info.dwBuildNumber, (unsigned long)info.dwPlatformId);
    } else {
        fprintf(out, "#os\tunavailable\tstatus=0x%08lx\n", (unsigned long)status);
    }
}

static void print_file_identity(FILE *out, const char *path)
{
    DWORD handle = 0;
    DWORD size = GetFileVersionInfoSizeA(path, &handle);
    void *block;
    VS_FIXEDFILEINFO *ffi = NULL;
    UINT len = 0;

    if (size == 0) {
        fprintf(out, "#file\t%s\tversion=unavailable\terror=%lu\n", path,
                (unsigned long)GetLastError());
        return;
    }
    block = HeapAlloc(GetProcessHeap(), 0, size);
    if (block == NULL) {
        fprintf(out, "#file\t%s\tversion=allocation-failed\n", path);
        return;
    }
    if (GetFileVersionInfoA(path, 0, size, block) &&
        VerQueryValueA(block, "\\", (LPVOID *)&ffi, &len) && ffi != NULL) {
        fprintf(out, "#file\t%s\tversion=%lu.%lu.%lu.%lu\n", path,
                (unsigned long)HIWORD(ffi->dwFileVersionMS), (unsigned long)LOWORD(ffi->dwFileVersionMS),
                (unsigned long)HIWORD(ffi->dwFileVersionLS), (unsigned long)LOWORD(ffi->dwFileVersionLS));
    } else {
        fprintf(out, "#file\t%s\tversion=query-failed\terror=%lu\n", path,
                (unsigned long)GetLastError());
    }
    HeapFree(GetProcessHeap(), 0, block);
}

/* Same System32-only loading rule as export_probe.c. */
static HMODULE load_system_dll(const char *dll, char *full_path, size_t full_size,
                               DWORD *load_error)
{
    char dir[MAX_PATH];
    UINT n = GetSystemDirectoryA(dir, sizeof dir);
    int written;
    HMODULE module;

    full_path[0] = '\0';
    if (n == 0 || n >= sizeof dir) {
        *load_error = n == 0 ? GetLastError() : ERROR_INSUFFICIENT_BUFFER;
        return NULL;
    }
    written = _snprintf(full_path, full_size, "%s\\%s", dir, dll);
    if (written < 0 || (size_t)written >= full_size) {
        /* MSVC _snprintf does not terminate on truncation; never load a cut path. */
        full_path[0] = '\0';
        *load_error = ERROR_FILENAME_EXCED_RANGE;
        return NULL;
    }
    module = LoadLibraryExA(full_path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
    *load_error = module == NULL ? GetLastError() : 0;
    return module;
}

/*
 * Locates the image's section table from the mapped headers. Returns NULL when
 * the headers are not a well-formed PE32+ image of the expected size. Only the
 * mapped header page(s) are read, and each structure is checked to lie inside
 * SizeOfHeaders before it is used.
 */
static const IMAGE_SECTION_HEADER *image_sections(ULONG_PTR base, WORD *count, ULONG_PTR *image_size)
{
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt;
    ULONG_PTR headers_end, table_end;

    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 ||
        (ULONG_PTR)dos->e_lfanew > 0x1000u - sizeof(IMAGE_NT_HEADERS64)) {
        return NULL;
    }
    nt = (const IMAGE_NT_HEADERS64 *)(base + (ULONG_PTR)dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE ||
        nt->OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC) {
        return NULL;
    }
    headers_end = base + nt->OptionalHeader.SizeOfHeaders;
    table_end = (ULONG_PTR)IMAGE_FIRST_SECTION(nt) +
                (ULONG_PTR)nt->FileHeader.NumberOfSections * sizeof(IMAGE_SECTION_HEADER);
    if (table_end > headers_end || nt->OptionalHeader.SizeOfHeaders > nt->OptionalHeader.SizeOfImage) {
        return NULL;
    }
    *count = nt->FileHeader.NumberOfSections;
    *image_size = nt->OptionalHeader.SizeOfImage;
    return IMAGE_FIRST_SECTION(nt);
}

static int readable_page(const MEMORY_BASIC_INFORMATION *mbi, ULONG_PTR base)
{
    DWORD protect = mbi->Protect & 0xffu;

    if (mbi->State != MEM_COMMIT || (ULONG_PTR)mbi->AllocationBase != base ||
        (mbi->Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0) {
        return 0;
    }
    return protect == PAGE_READONLY || protect == PAGE_READWRITE || protect == PAGE_WRITECOPY ||
           protect == PAGE_EXECUTE_READ || protect == PAGE_EXECUTE_READWRITE ||
           protect == PAGE_EXECUTE_WRITECOPY;
}

static int dump_export(FILE *out, const char *dll, const char *name, HMODULE module,
                       DWORD load_error)
{
    FARPROC proc;
    HMODULE owner = NULL;
    const IMAGE_SECTION_HEADER *sections;
    const IMAGE_SECTION_HEADER *section = NULL;
    unsigned char copy[BYTES];
    char section_name[IMAGE_SIZEOF_SHORT_NAME + 1];
    char owner_path[MAX_PATH];
    const char *stop = "limit";
    ULONG_PTR base, addr, image_size = 0, limit, rva;
    size_t got = 0, i;
    WORD count = 0;
    unsigned s;
    DWORD err;

    if (module == NULL) {
        fprintf(out, "#fn\t%s\t%s\tload-failed\terror=%lu\n", dll, name, (unsigned long)load_error);
        return 1;
    }
    proc = GetProcAddress(module, name);
    if (proc == NULL) {
        err = GetLastError();
        fprintf(out, "#fn\t%s\t%s\tabsent\terror=%lu\n", dll, name, (unsigned long)err);
        return 0;
    }
    base = (ULONG_PTR)module;
    addr = (ULONG_PTR)proc; /* compared and read as bytes, never called */
    if (!GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCSTR)addr, &owner)) {
        err = GetLastError();
        fprintf(out, "#fn\t%s\t%s\tno-owner\terror=%lu\n", dll, name, (unsigned long)err);
        return 1;
    }
    if (owner != module) {
        /* A forwarder resolved into another image; its bytes are not this DLL's code. */
        if (GetModuleFileNameA(owner, owner_path, sizeof owner_path) == 0) {
            strcpy(owner_path, "unknown");
        }
        owner_path[sizeof owner_path - 1] = '\0';
        fprintf(out, "#fn\t%s\t%s\tforwarded\tinto=%s\n", dll, name, owner_path);
        return 0;
    }
    sections = image_sections(base, &count, &image_size);
    if (sections == NULL || addr < base || addr - base >= image_size) {
        fprintf(out, "#fn\t%s\t%s\trefused\treason=headers-or-image-bounds\n", dll, name);
        return 1;
    }
    rva = addr - base;
    for (s = 0; s < count; s++) {
        ULONG_PTR start = sections[s].VirtualAddress;
        ULONG_PTR extent = sections[s].Misc.VirtualSize != 0 ? sections[s].Misc.VirtualSize
                                                             : sections[s].SizeOfRawData;
        if (rva >= start && rva - start < extent) {
            section = &sections[s];
            break;
        }
    }
    if (section == NULL) {
        fprintf(out, "#fn\t%s\t%s\trefused\treason=no-section\trva=0x%llx\n", dll, name,
                (unsigned long long)rva);
        return 1;
    }
    memcpy(section_name, section->Name, IMAGE_SIZEOF_SHORT_NAME);
    section_name[IMAGE_SIZEOF_SHORT_NAME] = '\0';
    {
        ULONG_PTR extent = section->Misc.VirtualSize != 0 ? section->Misc.VirtualSize
                                                          : section->SizeOfRawData;
        ULONG_PTR section_end = base + section->VirtualAddress + extent;
        ULONG_PTR image_end = base + image_size;

        limit = addr + BYTES;
        if (section_end < limit) {
            limit = section_end;
            stop = "section";
        }
        if (image_end < limit) {
            limit = image_end;
            stop = "image";
        }
    }
    /* Walk VirtualQuery regions so no byte outside a committed readable page is touched. */
    while (addr + got < limit) {
        MEMORY_BASIC_INFORMATION mbi;
        ULONG_PTR cursor = addr + got;
        ULONG_PTR region_end;
        size_t take;

        if (VirtualQuery((LPCVOID)cursor, &mbi, sizeof mbi) == 0 || !readable_page(&mbi, base)) {
            stop = "region";
            break;
        }
        region_end = (ULONG_PTR)mbi.BaseAddress + mbi.RegionSize;
        take = (size_t)((region_end < limit ? region_end : limit) - cursor);
        memcpy(copy + got, (const void *)cursor, take);
        got += take;
    }
    if (got == 0) {
        fprintf(out, "#fn\t%s\t%s\trefused\treason=unreadable\trva=0x%llx\n", dll, name,
                (unsigned long long)rva);
        return 1;
    }
    fprintf(out, "#fn\t%s\t%s\trva=0x%llx\tbytes=%lu\tsection=%s\tstop=%s\n", dll, name,
            (unsigned long long)rva, (unsigned long)got, section_name, stop);
    for (i = 0; i < got; i += LINE) {
        size_t j, end = i + LINE < got ? i + LINE : got;
        fprintf(out, "%04lx:", (unsigned long)i);
        for (j = i; j < end; j++) {
            fprintf(out, " %02x", (unsigned)copy[j]);
        }
        fprintf(out, "\n");
    }
    return 0;
}

int main(int argc, char **argv)
{
    FILE *in;
    FILE *out;
    char line[512];
    int failures = 0;
    int probed = 0;
    int write_error;
    char last_dll[64] = "";
    HMODULE module = NULL;
    DWORD load_error = 0;
    char full_path[MAX_PATH];

    if (argc != 3) {
        fprintf(stderr, "usage: code_dump <list> <output.txt>\n");
        return 2;
    }
    in = fopen(argv[1], "r");
    if (in == NULL) {
        fprintf(stderr, "cannot open %s\n", argv[1]);
        return 2;
    }
    out = fopen(argv[2], "w");
    if (out == NULL) {
        fprintf(stderr, "cannot open %s\n", argv[2]);
        fclose(in);
        return 2;
    }
    fprintf(out, "# code_dump: machine code bytes at each export; no exported function is called\n");
    print_os_version(out);

    while (fgets(line, sizeof line, in) != NULL) {
        char dll[64];
        char name[128];
        char *tab;
        size_t name_len;

        if (strchr(line, '\n') == NULL && !feof(in)) {
            /* Longer than the buffer: report once and skip the rest of the line. */
            int c;
            while ((c = fgetc(in)) != EOF && c != '\n') {
            }
            if (line[0] != '#') {
                fprintf(out, "#malformed\toverlong line\n");
                failures++;
            }
            continue;
        }
        if (line[0] == '#' || line[0] == '\n' || line[0] == '\r') {
            continue;
        }
        tab = strchr(line, '\t');
        name_len = tab == NULL ? 0 : strcspn(tab + 1, "\r\n");
        if (tab == NULL || tab == line || (size_t)(tab - line) >= sizeof dll ||
            name_len == 0 || name_len >= sizeof name) {
            fprintf(out, "#malformed\t%.*s\n", (int)strcspn(line, "\r\n"), line);
            failures++;
            continue;
        }
        memcpy(dll, line, (size_t)(tab - line));
        dll[tab - line] = '\0';
        memcpy(name, tab + 1, name_len);
        name[name_len] = '\0';

        if (strcmp(dll, last_dll) != 0) {
            if (module != NULL) {
                FreeLibrary(module);
                module = NULL;
            }
            module = load_system_dll(dll, full_path, sizeof full_path, &load_error);
            if (full_path[0] != '\0') {
                print_file_identity(out, full_path);
            } else {
                fprintf(out, "#file\t%s\tpath-unavailable\terror=%lu\n", dll,
                        (unsigned long)load_error);
            }
            strncpy(last_dll, dll, sizeof last_dll - 1);
            last_dll[sizeof last_dll - 1] = '\0';
        }
        failures += dump_export(out, dll, name, module, load_error);
        probed++;
    }
    if (ferror(in)) {
        fprintf(out, "#malformed\tread error on input\n");
        failures++;
    }
    if (module != NULL) {
        FreeLibrary(module);
    }
    fprintf(out, "# summary: probed=%d\tfailures=%d\n", probed, failures);
    fclose(in);
    write_error = ferror(out);
    if (fclose(out) != 0) {
        write_error = 1;
    }
    if (write_error) {
        fprintf(stderr, "error writing %s\n", argv[2]);
        return 2;
    }
    return (failures > 0 || probed == 0) ? 1 : 0;
}
