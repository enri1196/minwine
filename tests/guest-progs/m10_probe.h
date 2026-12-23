// What the native probes of M10 share (m10_gl_probe.c, m10_dxgi_hidden_probe.c,
// m10_exports_probe.c): result lines of a call with its last error, and groups
// that run in processes of their own, so that a crash or a hang ends one group.
//
// Observation only: values, last errors, comparisons and times; never an
// address, a handle value, a pid or a path.
#ifndef M10_PROBE_H
#define M10_PROBE_H

#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

#include "statusname.h"

// A last error no function sets: "-" in the output.
#define UNTOUCHED 0xDEAD

static char prefix_[96];

/// `<prefix>.<name>: <r> error=<last error>`.
__attribute__((unused)) static void result(const char *name, long long r, DWORD error) {
    if (error == UNTOUCHED)
        printf("%s.%s: %lld error=-\n", prefix_, name, r);
    else
        printf("%s.%s: %lld error=%lu\n", prefix_, name, r, error);
}

// One call: its result as a number, or the exception it raised.
#define CALL(name, expr)                                                                                               \
    do {                                                                                                               \
        SetLastError(UNTOUCHED);                                                                                       \
        __try {                                                                                                        \
            long long r_ = (long long)(expr);                                                                          \
            result(name, r_, GetLastError());                                                                          \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            printf("%s.%s: exception %s\n", prefix_, name, nt_status_name((long)GetExceptionCode()));                  \
        }                                                                                                              \
    } while (0)

// The same for a call whose result is a handle or a pointer: 1 or 0.
#define MADE(name, expr) CALL(name, (expr) != NULL)

/// `<prefix>.<text>`, in one write: threads print, and a step may crash.
__attribute__((unused, format(printf, 1, 2))) static void SAY(const char *format, ...) {
    char text[1024];
    va_list args;
    va_start(args, format);
    vsnprintf(text, sizeof text, format, args);
    va_end(args);
    printf("%s.%s\n", prefix_, text);
}

/// Run `exe` with `args` in `dir` (NULL: this one); say how it ended.
__attribute__((unused)) static void child(const char *exe, const char *args, const char *dir, const char *label) {
    char line[MAX_PATH + 128];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    snprintf(line, sizeof line, "\"%s\" %s", exe, args);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    // A crash ends the child, with no dialog to wait for (inherited).
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (!CreateProcessA(exe, line, NULL, NULL, TRUE, 0, NULL, dir, &si, &pi)) {
        printf("%s: not started, error=%lu\n", label, GetLastError());
        return;
    }
    if (WaitForSingleObject(pi.hProcess, 30000) == WAIT_TIMEOUT) {
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, 5000);
        printf("%s: stopped after 30 s\n", label);
    } else {
        GetExitCodeProcess(pi.hProcess, &code);
        if (code < 0x10000)
            printf("%s: exit %lu\n", label, code);
        else
            printf("%s: exit %s\n", label, nt_status_name((long)code));
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

#endif
