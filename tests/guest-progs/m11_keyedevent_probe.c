// level: crt
//
// M11 native observation (D977): two things the PlayStation PC SDK's packer
// (runtime.dll inside PsPcSdkAppMgr.exe and the other helpers) relies on
// right before its verdict 0xE111000D under minwine.
//
// 1. Keyed events. The packer issues ZwWaitForKeyedEvent through a raw
//    syscall with deliberately bad arguments and goes on only for the right
//    status (traced under minwine with gdb; the argument order is ReactOS'
//    and Microsoft documents none of it). The `ke.*` lines call the ntdll
//    exports NtCreateKeyedEvent, NtOpenKeyedEvent, NtWaitForKeyedEvent and
//    NtReleaseKeyedEvent with each argument bad on its own and in pairs, so
//    the order of the checks shows: handle, key alignment, timeout pointer.
//    The three calls the packer makes are `ke.wait.cur.key0.zero`,
//    `ke.wait.cur.key1.null` and `ke.wait.cur.key0.badtimeout`.
//
// 2. Exception dispatch into an image mapped only with
//    NtCreateSection(SEC_IMAGE) + NtMapViewOfSection, never loaded by the
//    loader: preloader.dll maps runtime.dll that way, and runtime.dll faults
//    on purpose inside a handler of its own. `seh.*` maps a second view of
//    this program's own file, calls a function in that view which faults
//    with a language-specific handler (.seh_handler) of its own, and prints
//    whether that handler ran. The function and its handler are position
//    independent, so the copy runs at any base. An unhandled-exception
//    filter (not a vectored handler, which would run before the frame's
//    handler) prints the exception when nothing in the copy handled it.
//
// Each case runs in a child process of its own (the program started again
// with the case's name), so a case that ends its process still leaves the
// others' lines; the parent prints each child's exit status. Output is
// unbuffered.
//
// Observation only: it prints statuses and relations, never an address,
// handle or pointer value. Every check line is "<case>.<what>: <value>".
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef LONG NTSTATUS_;
typedef struct {
    USHORT Length, MaximumLength;
    PWSTR Buffer;
} USTR;
typedef struct {
    ULONG Length;
    HANDLE RootDirectory;
    USTR *ObjectName;
    ULONG Attributes;
    PVOID SecurityDescriptor, SecurityQualityOfService;
} OA;

static NTSTATUS_(NTAPI *pCreate)(HANDLE *, ACCESS_MASK, OA *, ULONG);
static NTSTATUS_(NTAPI *pOpen)(HANDLE *, ACCESS_MASK, OA *);
static NTSTATUS_(NTAPI *pWait)(HANDLE, PVOID, BOOLEAN, LARGE_INTEGER *);
static NTSTATUS_(NTAPI *pRelease)(HANDLE, PVOID, BOOLEAN, LARGE_INTEGER *);
static NTSTATUS_(NTAPI *pCreateSection)(HANDLE *, ACCESS_MASK, OA *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
static NTSTATUS_(NTAPI *pMapView)(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, ULONG,
                                  ULONG, ULONG);
static NTSTATUS_(NTAPI *pUnmapView)(HANDLE, PVOID);
static NTSTATUS_(NTAPI *pQueryObject)(HANDLE, ULONG, PVOID, ULONG, ULONG *);
static PVOID(NTAPI *pLookup)(ULONG64, ULONG64 *, PVOID);
static PVOID(NTAPI *pPcToFileHeader)(PVOID, PVOID *);

#define CUR ((HANDLE)(LONG_PTR)-1)
#define BAD_HANDLE ((HANDLE)(LONG_PTR)0x1234)
#define BAD_PTR ((LARGE_INTEGER *)(LONG_PTR)-10000)

static LARGE_INTEGER zero;
static LARGE_INTEGER short_wait = {.QuadPart = -10 * 1000 * 50}; // 50 ms

static void status(const char *name, NTSTATUS_ s) {
    printf("%s: 0x%08lX\n", name, (unsigned long)s);
}

static void type_name(const char *name, HANDLE h) {
    BYTE buf[512];
    ULONG len = 0;
    NTSTATUS_ s = pQueryObject(h, 2, buf, sizeof buf, &len); // ObjectTypeInformation
    if (s < 0) {
        printf("%s.type: query failed 0x%08lX\n", name, (unsigned long)s);
        return;
    }
    USTR *u = (USTR *)buf;
    printf("%s.type: %.*ls\n", name, (int)(u->Length / 2), u->Buffer);
}

static HANDLE ke;
static volatile LONG waiter_status = 0x7FFFFFFF;

static DWORD WINAPI waiter(void *key) {
    LARGE_INTEGER t = {.QuadPart = -10 * 1000 * 5000}; // 5 s
    waiter_status = pWait(ke, key, FALSE, &t);
    return 0;
}

static void keyed_events(void) {
    // The packer's three calls first, then each argument on its own.
    status("ke.wait.cur.key0.zero", pWait(CUR, (PVOID)0, FALSE, &zero));
    status("ke.wait.cur.key1.null", pWait(CUR, (PVOID)1, FALSE, NULL));
    status("ke.wait.cur.key0.badtimeout", pWait(CUR, (PVOID)0, FALSE, BAD_PTR));
    status("ke.wait.cur.key1.badtimeout", pWait(CUR, (PVOID)1, FALSE, BAD_PTR));
    status("ke.wait.cur.key2.zero", pWait(CUR, (PVOID)2, FALSE, &zero));
    status("ke.wait.cur.key1.zero", pWait(CUR, (PVOID)1, FALSE, &zero));
    status("ke.wait.bad.key0.zero", pWait(BAD_HANDLE, (PVOID)0, FALSE, &zero));
    status("ke.wait.bad.key1.zero", pWait(BAD_HANDLE, (PVOID)1, FALSE, &zero));
    status("ke.wait.bad.key0.badtimeout", pWait(BAD_HANDLE, (PVOID)0, FALSE, BAD_PTR));
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    status("ke.wait.event.key0.zero", pWait(ev, (PVOID)0, FALSE, &zero));
    status("ke.release.event.key0.zero", pRelease(ev, (PVOID)0, FALSE, &zero));
    CloseHandle(ev);
    // A NULL handle names the system's keyed event
    // (\KernelObjects\CritSecOutOfMemoryEvent on Windows).
    status("ke.wait.null.key0.zero", pWait(NULL, (PVOID)0, FALSE, &zero));
    status("ke.wait.null.key1.zero", pWait(NULL, (PVOID)1, FALSE, &zero));
    status("ke.release.null.key0.zero", pRelease(NULL, (PVOID)0, FALSE, &zero));
    status("ke.release.cur.key0.zero", pRelease(CUR, (PVOID)0, FALSE, &zero));
    status("ke.release.cur.key1.zero", pRelease(CUR, (PVOID)1, FALSE, &zero));
    status("ke.release.cur.key0.badtimeout", pRelease(CUR, (PVOID)0, FALSE, BAD_PTR));

    // A keyed event of the probe's own.
    status("ke.create", pCreate(&ke, 0x1F0003, NULL, 0)); // KEYEDEVENT_ALL_ACCESS
    type_name("ke.create", ke);
    status("ke.create.flags1", ({
               HANDLE h = NULL;
               NTSTATUS_ s = pCreate(&h, 0x1F0003, NULL, 1);
               if (h)
                   CloseHandle(h);
               s;
           }));
    status("ke.create.nullhandle", pCreate(NULL, 0x1F0003, NULL, 0));
    status("ke.wait.own.key0.zero", pWait(ke, (PVOID)0, FALSE, &zero));
    status("ke.wait.own.key0.short", pWait(ke, (PVOID)0, FALSE, &short_wait));
    status("ke.wait.own.key1.zero", pWait(ke, (PVOID)1, FALSE, &zero));
    status("ke.wait.own.key0.badtimeout", pWait(ke, (PVOID)0, FALSE, BAD_PTR));
    status("ke.release.own.key0.zero", pRelease(ke, (PVOID)0, FALSE, &zero));
    status("ke.release.own.key0.short", pRelease(ke, (PVOID)0, FALSE, &short_wait));
    status("ke.release.own.key1.zero", pRelease(ke, (PVOID)1, FALSE, &zero));

    // A waiter in another thread, then a release with the same key.
    HANDLE t = CreateThread(NULL, 0, waiter, (PVOID)0x40, 0, NULL);
    Sleep(300);
    status("ke.release.own.waited", pRelease(ke, (PVOID)0x40, FALSE, NULL));
    WaitForSingleObject(t, 10000);
    status("ke.waiter.status", waiter_status);
    CloseHandle(t);
    // A release first, a wait second: the release blocks until a waiter comes.
    t = CreateThread(NULL, 0, waiter, (PVOID)0x80, CREATE_SUSPENDED, NULL);
    waiter_status = 0x7FFFFFFF;
    LARGE_INTEGER rel = {.QuadPart = -10 * 1000 * 300}; // 300 ms
    status("ke.release.own.nowaiter.short", pRelease(ke, (PVOID)0x80, FALSE, &rel));
    ResumeThread(t);
    WaitForSingleObject(t, 10000);
    status("ke.waiter.after_timed_out_release", waiter_status);
    CloseHandle(t);

    // Access: a handle with KEYEDEVENT_WAIT only (1) cannot release, one
    // with KEYEDEVENT_WAKE only (2) cannot wait.
    HANDLE hw = NULL, hr = NULL;
    DuplicateHandle(GetCurrentProcess(), ke, GetCurrentProcess(), &hw, 1, FALSE, 0);
    DuplicateHandle(GetCurrentProcess(), ke, GetCurrentProcess(), &hr, 2, FALSE, 0);
    status("ke.release.waitonly.key0.zero", pRelease(hw, (PVOID)0, FALSE, &zero));
    status("ke.wait.waitonly.key0.zero", pWait(hw, (PVOID)0, FALSE, &zero));
    status("ke.wait.wakeonly.key0.zero", pWait(hr, (PVOID)0, FALSE, &zero));
    status("ke.release.wakeonly.key0.zero", pRelease(hr, (PVOID)0, FALSE, &zero));
    CloseHandle(hw);
    CloseHandle(hr);
    CloseHandle(ke);

    // The system's keyed event by name.
    static WCHAR path[] = L"\\KernelObjects\\CritSecOutOfMemoryEvent";
    USTR u = {sizeof path - 2, sizeof path, path};
    OA oa = {sizeof oa, NULL, &u, 0x40, NULL, NULL}; // OBJ_CASE_INSENSITIVE
    HANDLE sys = NULL;
    status("ke.open.critsec", pOpen(&sys, 0x1F0003, &oa));
    if (sys) {
        type_name("ke.open.critsec", sys);
        CloseHandle(sys);
    }
    status("ke.open.nullattr", pOpen(&sys, 0x1F0003, NULL));
}

// The faulting function and its language-specific handler, both position
// independent. The handler moves the context's RIP (CONTEXT+0xF8) to
// fault_resume and returns ExceptionContinueExecution (0); fault_func then
// returns 1. Without the handler the fault reaches the vectored handler.
__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl fault_func\n"
        ".globl fault_handler\n"
        ".def fault_handler; .scl 2; .type 32; .endef\n"
        "fault_handler:\n"
        "  lea rax, [rip + fault_resume]\n"
        "  mov [r8 + 0xF8], rax\n"
        "  lea rax, [rip + fault_handler_ran]\n"
        "  mov dword ptr [rax], 1\n"
        "  xor eax, eax\n"
        "  ret\n"
        ".def fault_func; .scl 2; .type 32; .endef\n"
        ".seh_proc fault_func\n"
        "fault_func:\n"
        "  sub rsp, 0x28\n"
        "  .seh_stackalloc 0x28\n"
        "  .seh_endprologue\n"
        "  .seh_handler fault_handler, @except\n"
        "  xor eax, eax\n"
        "  mov eax, [rax]\n"
        "  xor eax, eax\n"
        "  add rsp, 0x28\n"
        "  ret\n"
        "fault_resume:\n"
        "  mov eax, 1\n"
        "  add rsp, 0x28\n"
        "  ret\n"
        ".seh_endproc\n"
        ".data\n"
        ".globl fault_handler_ran\n"
        "fault_handler_ran: .long 0\n"
        ".text\n"
        ".att_syntax\n");
int fault_func(void);
extern volatile LONG fault_handler_ran;

static const char *current = "start";

static LONG WINAPI on_exception(EXCEPTION_POINTERS *e) {
    printf("%s.unhandled_by_image: 0x%08lX\n", current, (unsigned long)e->ExceptionRecord->ExceptionCode);
    fflush(stdout);
    ExitProcess(0xE0000001);
    return EXCEPTION_CONTINUE_SEARCH;
}

static void seh_in(const char *name, BYTE *base, int mapped) {
    current = name;
    BYTE *self = (BYTE *)GetModuleHandleW(NULL);
    int (*f)(void) = (int (*)(void))(base + ((BYTE *)fault_func - self));
    volatile LONG *ran = (volatile LONG *)(base + ((BYTE *)&fault_handler_ran - self));
    ULONG64 image_base = 0;
    PVOID entry = pLookup((ULONG64)f, &image_base, NULL);
    printf("%s.lookup_function_entry: %s\n", name, entry ? "found" : "null");
    if (entry)
        printf("%s.lookup_image_base: %s\n", name, (BYTE *)image_base == base ? "the view" : "other");
    PVOID hdr = NULL;
    pPcToFileHeader((PVOID)f, &hdr);
    printf("%s.pc_to_file_header: %s\n", name, !hdr ? "null" : (BYTE *)hdr == base ? "the view" : "other");
    printf("%s.loaded_module: %s\n", name, mapped ? "no" : "yes");
    int r = f();
    printf("%s.handler_ran: %s\n", name, *ran ? "yes" : "no");
    printf("%s.returned: %d\n", name, r);
}

static void seh_mapped(const char *name, int map_twice) {
    WCHAR file[MAX_PATH];
    GetModuleFileNameW(NULL, file, MAX_PATH);
    HANDLE fh = CreateFileW(file, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    printf("%s.file_opened: %s\n", name, fh != INVALID_HANDLE_VALUE ? "yes" : "no");
    HANDLE sec = NULL;
    status("seh.create_section", pCreateSection(&sec, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, NULL,
                                                NULL, PAGE_EXECUTE_READ, SEC_IMAGE, fh));
    PVOID view = NULL;
    SIZE_T size = 0;
    NTSTATUS_ s = pMapView(sec, CUR, &view, 0, 0, NULL, &size, 1 /* ViewShare */, 0, PAGE_EXECUTE_READ);
    status("seh.map_view", s);
    if (s < 0)
        return;
    if (map_twice) {
        // A second view, so the first is not the only copy at a new base.
        PVOID v2 = NULL;
        SIZE_T z2 = 0;
        status("seh.map_view2", pMapView(sec, CUR, &v2, 0, 0, NULL, &z2, 1, 0, PAGE_EXECUTE_READ));
    }
    // fault_handler_ran sits in .data, which a SEC_IMAGE view maps
    // copy-on-write; the handler writes the view's own copy.
    seh_in(name, view, 1);
}

static const char *const CASES[] = {"keyed", "seh.loaded", "seh.mapped", "seh.mapped2"};

static void run_case(const char *name) {
    SetUnhandledExceptionFilter(on_exception);
    if (!strcmp(name, "keyed"))
        keyed_events();
    else if (!strcmp(name, "seh.loaded"))
        seh_in(name, (BYTE *)GetModuleHandleW(NULL), 0);
    else if (!strcmp(name, "seh.mapped"))
        seh_mapped(name, 0);
    else if (!strcmp(name, "seh.mapped2"))
        seh_mapped(name, 1);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    *(FARPROC *)&pCreate = GetProcAddress(nt, "NtCreateKeyedEvent");
    *(FARPROC *)&pOpen = GetProcAddress(nt, "NtOpenKeyedEvent");
    *(FARPROC *)&pWait = GetProcAddress(nt, "NtWaitForKeyedEvent");
    *(FARPROC *)&pRelease = GetProcAddress(nt, "NtReleaseKeyedEvent");
    *(FARPROC *)&pCreateSection = GetProcAddress(nt, "NtCreateSection");
    *(FARPROC *)&pMapView = GetProcAddress(nt, "NtMapViewOfSection");
    *(FARPROC *)&pUnmapView = GetProcAddress(nt, "NtUnmapViewOfSection");
    *(FARPROC *)&pQueryObject = GetProcAddress(nt, "NtQueryObject");
    *(FARPROC *)&pLookup = GetProcAddress(nt, "RtlLookupFunctionEntry");
    *(FARPROC *)&pPcToFileHeader = GetProcAddress(nt, "RtlPcToFileHeader");
    if (argc > 1) {
        if (!strcmp(argv[1], "keyed") && (!pCreate || !pOpen || !pWait || !pRelease)) {
            printf("%s.exports: missing\n", argv[1]);
            return 2;
        }
        run_case(argv[1]);
        return 0;
    }
    printf("exports.keyed_events: %s\n", pCreate && pOpen && pWait && pRelease ? "yes" : "no");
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
