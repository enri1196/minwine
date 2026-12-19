// level: crt
//
// M11 native observation (D978): does Windows run a language-specific
// handler inside a DLL image mapped only with NtCreateSection(SEC_IMAGE) +
// NtMapViewOfSection, never loaded by the loader, when the mapping is made
// the way the PS PC SDK's preloader.dll maps runtime.dll?
//
// Run 50316184658 (m11_keyedevent_probe, seh.mapped) showed no for this
// program's own EXE image mapped with ViewShare and PAGE_EXECUTE_READ.
// preloader.dll differs (traced under minwine with gdb, inferred to matter
// or not): it maps a DLL, from a TLS callback during process start-up, with
// AllocationType MEM_DIFFERENT_IMAGE_BASE_OK (0x800000), Win32Protect
// PAGE_EXECUTE_WRITECOPY and a requested base near ntdll; and the fault is
// in a leaf without an unwind entry, called from a function whose entry
// names the handler. m11_mapdll_lib.dll (beside this program) has that
// shape; its `mapdll_entry` returns 1 when the handler ran, 0 when the
// fault did not happen.
//
//   loaded              LoadLibrary (the control)
//   map.plain           ViewShare, PAGE_EXECUTE_READ, no base, from main
//   map.preloader       ViewUnmap, MEM_DIFFERENT_IMAGE_BASE_OK,
//                       PAGE_EXECUTE_WRITECOPY, base 4 GiB below ntdll
//   map.preloader.tls   the same, done and called in a TLS callback
//   map.preloader.nobase  the same without a requested base
//   tls.map.main.call     mapped in the TLS callback, called from main
//   tls.map.thread.call   mapped in the TLS callback, called from a thread
//                         main starts
//   main.map.threadattach.call  mapped from main, called in the TLS
//                         callback of a new thread (DLL_THREAD_ATTACH,
//                         under the loader lock, after start-up)
//
// Run 50464881772 showed the handler runs only in map.preloader.tls; the
// last three cases tell what about it matters.
//
// Each case runs in a child process of its own (the program started again
// with the case's name); the parent prints each child's exit status. An
// unhandled-exception filter prints the code when nothing handled it.
//
// Observation only: statuses and relations, never an address or handle.
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef LONG NTSTATUS_;
static NTSTATUS_(NTAPI *pCreateSection)(HANDLE *, ACCESS_MASK, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
static NTSTATUS_(NTAPI *pMapView)(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, ULONG,
                                  ULONG, ULONG);
static PVOID(NTAPI *pLookup)(ULONG64, ULONG64 *, PVOID);
static PVOID(NTAPI *pPcToFileHeader)(PVOID, PVOID *);

static const char *current = "start";

static LONG WINAPI on_unhandled(EXCEPTION_POINTERS *e) {
    printf("%s.unhandled: 0x%08lX\n", current, (unsigned long)e->ExceptionRecord->ExceptionCode);
    fflush(stdout);
    ExitProcess(0xE0000001);
    return EXCEPTION_CONTINUE_SEARCH;
}

static void resolve(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    *(FARPROC *)&pCreateSection = GetProcAddress(nt, "NtCreateSection");
    *(FARPROC *)&pMapView = GetProcAddress(nt, "NtMapViewOfSection");
    *(FARPROC *)&pLookup = GetProcAddress(nt, "RtlLookupFunctionEntry");
    *(FARPROC *)&pPcToFileHeader = GetProcAddress(nt, "RtlPcToFileHeader");
}

// The export `name` of the image at `base`, read from its export directory.
static BYTE *export_of(BYTE *base, const char *name) {
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!d.VirtualAddress)
        return NULL;
    IMAGE_EXPORT_DIRECTORY *ex = (IMAGE_EXPORT_DIRECTORY *)(base + d.VirtualAddress);
    DWORD *names = (DWORD *)(base + ex->AddressOfNames);
    WORD *ords = (WORD *)(base + ex->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(base + ex->AddressOfFunctions);
    for (DWORD i = 0; i < ex->NumberOfNames; i++)
        if (!strcmp((char *)base + names[i], name))
            return base + funcs[ords[i]];
    return NULL;
}

static void call_in(const char *name, BYTE *base, int loaded) {
    current = name;
    BYTE *entry = export_of(base, "mapdll_entry");
    BYTE *outer = export_of(base, "mapdll_outer");
    printf("%s.export_found: %s\n", name, entry && outer ? "yes" : "no");
    if (!entry || !outer)
        return;
    ULONG64 image_base = 0;
    PVOID fe = pLookup((ULONG64)outer, &image_base, NULL);
    printf("%s.lookup_function_entry: %s\n", name, !fe ? "null" : (BYTE *)image_base == base ? "found, the view" : "found, other");
    PVOID hdr = NULL;
    pPcToFileHeader(entry, &hdr);
    printf("%s.pc_to_file_header: %s\n", name, !hdr ? "null" : (BYTE *)hdr == base ? "the view" : "other");
    printf("%s.loaded_module: %s\n", name, loaded ? "yes" : "no");
    int r = ((int (*)(void))entry)();
    printf("%s.handler_ran: %s\n", name, r == 1 ? "yes" : r == 0 ? "no fault" : "other");
}

static BYTE *map_view(const char *name, int preloader, int with_base) {
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    WCHAR *slash = wcsrchr(path, L'\\');
    wcscpy(slash + 1, L"m11_mapdll_lib.dll");
    HANDLE fh = CreateFileW(path, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    printf("%s.file_opened: %s\n", name, fh != INVALID_HANDLE_VALUE ? "yes" : "no");
    HANDLE sec = NULL;
    NTSTATUS_ s = pCreateSection(&sec, SECTION_ALL_ACCESS, NULL, NULL,
                                 preloader ? PAGE_EXECUTE_WRITECOPY : PAGE_EXECUTE_READ, SEC_IMAGE, fh);
    printf("%s.create_section: 0x%08lX\n", name, (unsigned long)s);
    if (s < 0)
        return NULL;
    PVOID view = NULL;
    if (with_base) {
        ULONG_PTR nt = (ULONG_PTR)GetModuleHandleW(L"ntdll.dll");
        view = (PVOID)((nt - 0x100000000ull) & ~(ULONG_PTR)0xFFFF);
    }
    SIZE_T size = 0;
    s = preloader ? pMapView(sec, (HANDLE)(LONG_PTR)-1, &view, 0, 0, NULL, &size, 2 /* ViewUnmap */, 0x800000,
                             PAGE_EXECUTE_WRITECOPY)
                  : pMapView(sec, (HANDLE)(LONG_PTR)-1, &view, 0, 0, NULL, &size, 1 /* ViewShare */, 0,
                             PAGE_EXECUTE_READ);
    printf("%s.map_view: 0x%08lX\n", name, (unsigned long)s);
    return s < 0 ? NULL : (BYTE *)view;
}

static void map_case(const char *name, int preloader, int with_base) {
    BYTE *view = map_view(name, preloader, with_base);
    if (view)
        call_in(name, view, 0);
}

// The view a later step calls: mapped in one place, called in another, so
// "during process start-up", "in a TLS callback" and "under the loader
// lock" can be told apart.
static BYTE *g_view;
static volatile LONG call_on_thread_attach;

static DWORD WINAPI plain_thread(void *arg) {
    (void)arg;
    return 0;
}

static DWORD WINAPI calling_thread(void *name) {
    call_in((const char *)name, g_view, 0);
    return 0;
}

static int tls_case;

static void NTAPI tls_callback(PVOID h, DWORD reason, PVOID r) {
    (void)h;
    (void)r;
    if (reason == DLL_THREAD_ATTACH && call_on_thread_attach) {
        call_on_thread_attach = 0;
        call_in("main.map.threadattach.call", g_view, 0);
        return;
    }
    if (reason != DLL_PROCESS_ATTACH)
        return;
    const char *cmd = GetCommandLineA();
    if (strstr(cmd, " map.preloader.tls")) {
        setvbuf(stdout, NULL, _IONBF, 0);
        resolve();
        SetUnhandledExceptionFilter(on_unhandled);
        tls_case = 1;
        map_case("map.preloader.tls", 1, 1);
    } else if (strstr(cmd, " tls.map.main.call")) {
        // Mapped during start-up, called after it (from main).
        setvbuf(stdout, NULL, _IONBF, 0);
        resolve();
        g_view = map_view("tls.map.main.call", 1, 1);
    } else if (strstr(cmd, " tls.map.thread.call")) {
        setvbuf(stdout, NULL, _IONBF, 0);
        resolve();
        g_view = map_view("tls.map.thread.call", 1, 1);
    }
}

// The CRT's TLS directory is linked only when something refers to it.
extern const IMAGE_TLS_DIRECTORY64 _tls_used;
__attribute__((used)) const void *m11_mapdll_tls_ref = &_tls_used;
__attribute__((section(".CRT$XLB"), used)) PIMAGE_TLS_CALLBACK m11_mapdll_tls = tls_callback;

static const char *const CASES[] = {"loaded",
                                    "map.plain",
                                    "map.preloader",
                                    "map.preloader.tls",
                                    "map.preloader.nobase",
                                    "tls.map.main.call",
                                    "tls.map.thread.call",
                                    "main.map.threadattach.call"};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    resolve();
    if (argc > 1) {
        if (tls_case)
            return 0;
        SetUnhandledExceptionFilter(on_unhandled);
        if (!strcmp(argv[1], "loaded")) {
            HMODULE m = LoadLibraryW(L"m11_mapdll_lib.dll");
            printf("loaded.load_library: %s\n", m ? "yes" : "no");
            if (m)
                call_in("loaded", (BYTE *)m, 1);
        } else if (!strcmp(argv[1], "map.plain"))
            map_case("map.plain", 0, 0);
        else if (!strcmp(argv[1], "map.preloader"))
            map_case("map.preloader", 1, 1);
        else if (!strcmp(argv[1], "map.preloader.nobase"))
            map_case("map.preloader.nobase", 1, 0);
        else if (!strcmp(argv[1], "tls.map.main.call")) {
            if (g_view)
                call_in("tls.map.main.call", g_view, 0);
        } else if (!strcmp(argv[1], "tls.map.thread.call")) {
            if (g_view) {
                HANDLE t = CreateThread(NULL, 0, calling_thread, (void *)"tls.map.thread.call", 0, NULL);
                WaitForSingleObject(t, 30000);
            }
        } else if (!strcmp(argv[1], "main.map.threadattach.call")) {
            // Mapped from main, called in the TLS callback of a new thread's
            // DLL_THREAD_ATTACH: under the loader lock, after start-up.
            g_view = map_view("main.map.threadattach.call", 1, 1);
            if (g_view) {
                call_on_thread_attach = 1;
                HANDLE t = CreateThread(NULL, 0, plain_thread, NULL, 0, NULL);
                WaitForSingleObject(t, 30000);
            }
        }
        return 0;
    }
    char self[MAX_PATH];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (size_t i = 0; i < sizeof CASES / sizeof CASES[0]; i++) {
        char line[MAX_PATH + 64];
        snprintf(line, sizeof line, "\"%s\" %s", self, CASES[i]);
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            printf("%s.started: no (error %lu)\n", CASES[i], (unsigned long)GetLastError());
            continue;
        }
        DWORD code = 0;
        if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 1);
            printf("%s.exit: timeout\n", CASES[i]);
        } else {
            GetExitCodeProcess(pi.hProcess, &code);
            printf("%s.exit: 0x%08lX\n", CASES[i], (unsigned long)code);
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    printf("done\n");
    return 0;
}
