/*
 * Standalone actual-Windows export capture probe (M8b Task 11, D160/D161).
 *
 * Records, for each DLL/name pair in the input list, whether the running
 * Windows system exports that name, its RVA relative to the module base, and
 * the Win32 error code. It also records the OS version and the file version
 * and path of each DLL it loads. It NEVER calls an exported function: private
 * signatures are not established, so calling one could mutate memory, raise an
 * exception or change floating-point state. Behavioural captures are separate
 * probes that require a verified signature per export.
 *
 * Build (MSVC, Developer Command Prompt):
 *   cl /nologo /W4 /WX /O2 export_probe.c /link version.lib
 * Run:
 *   export_probe.exe deferred-exports.txt capture-exports.tsv
 *
 * Input format: one "dll<TAB>name" pair per line; blank lines and lines
 * beginning with '#' are ignored. Output is tab-separated with '#' comment
 * lines for the environment header. Status is present (RVA given), forwarded
 * (GetProcAddress resolved into another module, so no RVA in this one), absent
 * or load-failed. The exit code is 1 if any DLL failed to load or any input
 * line was malformed, so an unusable capture does not pass silently.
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

/*
 * Loads a DLL from the System32 directory only (never the current directory).
 * full_path is always NUL-terminated on return; it is empty when no path could
 * be built. *load_error receives the Win32 error of the failed step, captured
 * before anything else can overwrite the thread's last-error value.
 */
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

static int probe_line(FILE *out, const char *dll, const char *name, HMODULE module,
                      DWORD load_error)
{
    FARPROC proc;
    HMODULE owner = NULL;
    DWORD err;

    if (module == NULL) {
        fprintf(out, "%s\t%s\tload-failed\t-\t%lu\n", dll, name, (unsigned long)load_error);
        return 1;
    }
    proc = GetProcAddress(module, name);
    if (proc == NULL) {
        err = GetLastError();
        fprintf(out, "%s\t%s\tabsent\t-\t%lu\n", dll, name, (unsigned long)err);
        return 0;
    }
    /* A forwarded export resolves into another module; an RVA against this
     * module's base would be meaningless. The address is only compared, never called. */
    if (!GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCSTR)(ULONG_PTR)proc, &owner)) {
        err = GetLastError();
        fprintf(out, "%s\t%s\tpresent\t-\t%lu\n", dll, name, (unsigned long)err);
        return 0;
    }
    if (owner != module) {
        fprintf(out, "%s\t%s\tforwarded\t-\t0\n", dll, name);
        return 0;
    }
    fprintf(out, "%s\t%s\tpresent\t0x%llx\t0\n", dll, name,
            (unsigned long long)((ULONG_PTR)proc - (ULONG_PTR)module));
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
        fprintf(stderr, "usage: export_probe <list> <output.tsv>\n");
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

    fprintf(out, "# export_probe: existence and RVA only; no exported function is called\n");
    print_os_version(out);

    while (fgets(line, sizeof line, in) != NULL) {
        char dll[64];
        char name[128];
        char *tab;
        size_t name_len;

        if (strchr(line, '\n') == NULL && !feof(in)) {
            /* Longer than the buffer: report it once and skip the rest, rather
             * than probing a truncated name or the tail as a separate line. */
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
        failures += probe_line(out, dll, name, module, load_error);
        probed++;
    }
    if (ferror(in)) {
        fprintf(out, "#malformed\tread error on input\n");
        failures++;
    }

    if (module != NULL) {
        FreeLibrary(module);
    }
    fprintf(out, "# summary: probed=%d\tfailed loads or malformed lines=%d\n", probed, failures);
    fclose(in);
    write_error = ferror(out);
    if (fclose(out) != 0) {
        write_error = 1;
    }
    if (write_error) {
        fprintf(stderr, "error writing %s\n", argv[2]);
        return 2;
    }
    /* Absences are data and exit 0; a failed load, malformed input or an empty
     * list means the capture is unusable, so it must not pass silently. */
    return (failures > 0 || probed == 0) ? 1 : 0;
}
