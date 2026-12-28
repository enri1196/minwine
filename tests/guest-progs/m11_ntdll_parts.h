// What the self-checking programs of ntdll's typing share (M11, D1426 and
// after): each part in a process of its own, since some of them end it or stand
// for ever on a DLL that has the defect.
#pragma once
#define _WIN32_WINNT 0x0A00
#include <stdio.h>
#include <string.h>

#include "m11_guard.h"

#define UNUSED_FN __attribute__((unused)) static

static int failures;

UNUSED_FN void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// What a check that failed has found.
#define SAY(ok, ...) ((ok) ? (void)0 : (void)(printf("  "), printf(__VA_ARGS__), printf("\n")))

UNUSED_FN HANDLE start(LPTHREAD_START_ROUTINE f, void *arg) { return CreateThread(NULL, 0, f, arg, 0, NULL); }

/// Does thread or process `t` end within `ms`?
UNUSED_FN BOOL ends(HANDLE t, DWORD ms) { return WaitForSingleObject(t, ms) == WAIT_OBJECT_0; }

UNUSED_FN HANDLE event(BOOL manual) { return CreateEventA(NULL, manual, FALSE, NULL); }

UNUSED_FN FARPROC nt(const char *name) { return GetProcAddress(GetModuleHandleA("ntdll.dll"), name); }

/// A page that no access is allowed to.
UNUSED_FN void *no_page(void) { return VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_NOACCESS); }

/// A page whose first forbidden access `act` answers, after which it is writable.
static BYTE *page;
static void (*act)(void);
static int faults;

static LONG CALLBACK page_handler(EXCEPTION_POINTERS *e) {
    BYTE *at = (BYTE *)(e->ExceptionRecord->ExceptionInformation[1] & ~(ULONG_PTR)4095);
    DWORD old;
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !act || at != page || faults) return EXCEPTION_CONTINUE_SEARCH;
    VirtualProtect(at, 4096, PAGE_READWRITE, &old);
    faults++;
    act();
    return EXCEPTION_CONTINUE_EXECUTION;
}

UNUSED_FN void arm(BYTE *at, DWORD protection, void (*what)(void)) {
    DWORD old;
    faults = 0, act = what, page = at;
    VirtualProtect(page, 4096, protection, &old);
}

/// A fault that ends the process, without an address of this run.
static LONG WINAPI last_words(EXCEPTION_POINTERS *e) {
    HMODULE m = NULL;
    char name[MAX_PATH] = "?";
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       e->ExceptionRecord->ExceptionAddress, &m);
    if (m) GetModuleFileNameA(m, name, sizeof name);
    printf("  exception %#lx in %s\n", e->ExceptionRecord->ExceptionCode, strrchr(name, '\\') ? strrchr(name, '\\') + 1 : name);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 1);
    return EXCEPTION_EXECUTE_HANDLER;
}

/// `own`: Windows itself does not pass it, so only the argument `own` runs it.
typedef struct {
    const char *name;
    void (*run)(void);
    BOOL own;
} Part;

static void run_part(const char *name) {
    char path[MAX_PATH], line[MAX_PATH + 60];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    GetModuleFileNameA(NULL, path, sizeof path);
    sprintf(line, "\"%s\" part %s", path, name);
    if (!CreateProcessA(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return check(FALSE, name);
    if (!ends(pi.hProcess, 60000)) {
        printf("  part %s does not end\n", name);
        TerminateProcess(pi.hProcess, 1);
        ends(pi.hProcess, 10000);
    }
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    if (code) printf("part %s: exit code %#lx\n", name, code), failures++;
    fflush(stdout);
}

/// The parts that Windows passes too, or with `own` the others, each in its own
/// process; `part <name>` is one of them, in this process.
static int run_parts(const Part *parts, size_t n, int argc, char **argv) {
    BOOL own = argc == 2 && !strcmp(argv[1], "own");
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    SetUnhandledExceptionFilter(last_words);
    for (size_t i = 0; i < n; i++) {
        if (argc == 3 && !strcmp(argv[2], parts[i].name)) {
            AddVectoredExceptionHandler(1, page_handler);
            parts[i].run();
            fflush(stdout);
            // Threads that wait for ever may be left.
            TerminateProcess(GetCurrentProcess(), failures != 0);
        }
        if (argc != 3 && own == parts[i].own) run_part(parts[i].name);
    }
    printf("done failures=%d\n", failures);
    return failures != 0;
}
