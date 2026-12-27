// What the debugger's test programs of D1326 share: a program debugs a copy of
// itself, started with a role.
#ifndef M11_B_P18_H
#define M11_B_P18_H
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;

static void check(const char *name, BOOL ok) {
    printf("%s: %s\n", name, ok ? "ok" : "FAILED");
    fflush(stdout);
    failures += !ok;
}

/// `got` is `want`, or both are printed.
static void is(const char *name, unsigned long long got, unsigned long long want) {
    if (got != want) printf("%s: 0x%llx, not 0x%llx\n", name, got, want);
    check(name, got == want);
}

#define WAIT_MS 20000
#ifndef DBG_REPLY_LATER
#define DBG_REPLY_LATER ((DWORD)0x40010001)
#endif
#ifdef _WIN64
#define PC(c) ((c).Rip)
#else
#define PC(c) ((c).Eip)
#endif

static PROCESS_INFORMATION child_;

/// Start this program (or `exe`) with `role`.
static BOOL start_exe(const char *exe, const char *role, DWORD flags) {
    char self[MAX_PATH], line[MAX_PATH + 80];
    if (!exe) GetModuleFileNameA(NULL, self, MAX_PATH), exe = self;
    snprintf(line, sizeof line, "\"%s\" %s", exe, role);
    STARTUPINFOA si = {sizeof si};
    return CreateProcessA(NULL, line, NULL, NULL, FALSE, flags, NULL, NULL, &si, &child_);
}

__attribute__((unused)) static BOOL start(const char *role, DWORD flags) { return start_exe(NULL, role, flags); }

/// Close the child's handles, whose end is waited for: its exit code.
__attribute__((unused)) static DWORD finish(void) {
    DWORD code = 0xDEADBEEF;
    if (WaitForSingleObject(child_.hProcess, WAIT_MS) == WAIT_OBJECT_0) GetExitCodeProcess(child_.hProcess, &code);
    else TerminateProcess(child_.hProcess, 0x7FFD);
    CloseHandle(child_.hThread);
    CloseHandle(child_.hProcess);
    return code;
}

static const char *event_name(DWORD code) {
    static const char *names[] = {"none",        "exception", "create-thread", "create-process", "exit-thread",
                                  "exit-process", "load-dll",  "unload-dll",    "output-string",  "rip"};
    return code < 10 ? names[code] : "unknown";
}

/// The next event, or a failure.
static BOOL next(DEBUG_EVENT *e) {
    memset(e, 0xCC, sizeof *e);
    if (WaitForDebugEvent(e, WAIT_MS)) return TRUE;
    printf("no event: error %lu\n", GetLastError());
    failures++;
    return FALSE;
}

static BOOL go_on(const DEBUG_EVENT *e, DWORD status) {
    return ContinueDebugEvent(e->dwProcessId, e->dwThreadId, status);
}

/// Go on to the next event `code` and past DLLs and threads; others are a
/// failure. False: there is none.
static BOOL until(DEBUG_EVENT *e, DWORD code) {
    while (next(e)) {
        if (e->dwDebugEventCode == code) return TRUE;
        if (e->dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) CloseHandle(e->u.LoadDll.hFile);
        BOOL plain = e->dwDebugEventCode == LOAD_DLL_DEBUG_EVENT || e->dwDebugEventCode == UNLOAD_DLL_DEBUG_EVENT ||
                     e->dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT || e->dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT;
        if (!plain) {
            printf("%s, not %s", event_name(e->dwDebugEventCode), event_name(code));
            if (e->dwDebugEventCode == EXCEPTION_DEBUG_EVENT)
                printf(" (0x%lx, chance %lu)", e->u.Exception.ExceptionRecord.ExceptionCode, e->u.Exception.dwFirstChance);
            printf("\n");
            failures++;
        }
        go_on(e, DBG_CONTINUE);
        if (e->dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) return FALSE;
    }
    return FALSE;
}

/// From a new process to its initial breakpoint, which is left to continue.
__attribute__((unused)) static BOOL to_breakpoint(DEBUG_EVENT *e) {
    if (!until(e, CREATE_PROCESS_DEBUG_EVENT)) return FALSE;
    CloseHandle(e->u.CreateProcessInfo.hFile);
    go_on(e, DBG_CONTINUE);
    return until(e, EXCEPTION_DEBUG_EVENT);
}

__attribute__((unused)) static BOOL exception_is(const DEBUG_EVENT *e, DWORD code, DWORD first) {
    const EXCEPTION_DEBUG_INFO *x = &e->u.Exception;
    BOOL is = e->dwDebugEventCode == EXCEPTION_DEBUG_EVENT;
    if (is && x->ExceptionRecord.ExceptionCode == code && x->dwFirstChance == first) return TRUE;
    printf("%s", event_name(e->dwDebugEventCode));
    if (is) printf(" 0x%lx, chance %lu", x->ExceptionRecord.ExceptionCode, x->dwFirstChance);
    if (e->dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) printf(" 0x%lx", e->u.ExitProcess.dwExitCode);
    printf(", not exception 0x%lx, chance %lu\n", code, first);
    return FALSE;
}

#endif
