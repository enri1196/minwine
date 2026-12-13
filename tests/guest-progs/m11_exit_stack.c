// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// D853: a process that ends itself three calls deep, for minwine's exit
// report under MINWINE_EXIT_STACK=1 (the exiting thread's frames on stderr,
// `m11_exit_stack.exe+0x...` among them). The argument picks the end:
// - `exit` (default): ExitProcess(3);
// - `handle`: TerminateProcess with a real handle to itself, status 4;
// - `rtl`: ntdll's RtlExitUserProcess(6) called directly (found with
//   GetProcAddress), so the program's own frame is the report's frame 0
//   whatever minwine's DLLs inline;
// - `quiet`: what logs nothing: it starts itself as a `wait` child, ends the
//   child with TerminateProcess(child, 5) (another process), and then
//   ExitProcess(0) (status 0);
// - `wait`: the child, which sleeps until it is ended;
// - `filter` (D854): a top-level filter (SetUnhandledExceptionFilter) that
//   ends the process with TerminateProcess(-1, 7), then
//   RaiseException(0xE0001234, 0, 2, {0x1111, 0x2222}): minwine's filter
//   report must come before the program's filter runs;
// - `break` (D854): the same filter, then an `int3` with r12 holding
//   0x0123456789ABCDEF, as The Last of Us Part I's assert does.
// stdout shows only that the calls ran; the process's exit code is the
// status it chose.

#include "k32.h"

static volatile int depth;

__attribute__((noinline)) static int finish(const WCHAR *mode);

__attribute__((noinline, disable_tail_calls)) static int level3(const WCHAR *mode) {
    depth = 3;
    return finish(mode) + 1;
}

__attribute__((noinline, disable_tail_calls)) static int level2(const WCHAR *mode) {
    depth = 2;
    return level3(mode) + 1;
}

__attribute__((noinline, disable_tail_calls)) static int level1(const WCHAR *mode) {
    depth = 1;
    return level2(mode) + 1;
}

/// The last word of the command line.
static const WCHAR *last_arg(void) {
    const WCHAR *s = GetCommandLineW(), *word = s;
    for (; *s; s++)
        if (*s == L' ' && s[1] && s[1] != L' ')
            word = s + 1;
    return word;
}

static int is(const WCHAR *a, const char *b) {
    while (*a && *a == (WCHAR)*b)
        a++, b++;
    return *a == 0 && *b == 0;
}

/// Start this program again with the argument `wait`, and end it with
/// status 5: another process's end, which logs nothing.
static void end_a_child(void) {
    static WCHAR cmd[600];
    WCHAR path[260];
    DWORD n = GetModuleFileNameW(0, path, 260);
    DWORD k = 0;
    cmd[k++] = L'"';
    for (DWORD i = 0; i < n; i++)
        cmd[k++] = path[i];
    const WCHAR *tail = L"\" wait";
    for (int i = 0; tail[i]; i++)
        cmd[k++] = tail[i];
    cmd[k] = 0;
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(0, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi)) {
        result("child started", 0);
        return;
    }
    check("child ended", TerminateProcess(pi.hProcess, 5));
    WaitForSingleObject(pi.hProcess, 10000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    check("child status 5", code == 5);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

/// The program's top-level filter: it ends the process with 7, as a crash
/// reporter does, so the default action (D843's report) never runs.
static LONG WINAPI top_filter(EXCEPTION_POINTERS *p) {
    (void)p;
    out("top-level filter\n");
    TerminateProcess(GetCurrentProcess(), 7);
    out("unreachable: TerminateProcess returned\n");
    return EXCEPTION_CONTINUE_SEARCH;
}

__attribute__((noinline)) static int finish(const WCHAR *mode) {
    out("depth 3\n");
    if (is(mode, "wait")) {
        Sleep(60000);
        ExitProcess(1);
    } else if (is(mode, "handle")) {
        HANDLE self = OpenProcess(PROCESS_TERMINATE, FALSE, GetCurrentProcessId());
        TerminateProcess(self, 4);
        out("unreachable: TerminateProcess returned\n");
    } else if (is(mode, "rtl")) {
        typedef void(WINAPI * exit_fn)(ULONG);
        exit_fn rtl_exit = (exit_fn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlExitUserProcess");
        if (rtl_exit)
            rtl_exit(6);
        out("unreachable: no RtlExitUserProcess\n");
    } else if (is(mode, "filter")) {
        SetUnhandledExceptionFilter(top_filter);
        ULONG_PTR args[2] = {0x1111, 0x2222};
        RaiseException(0xE0001234, 0, 2, args);
        out("unreachable: RaiseException returned\n");
    } else if (is(mode, "break")) {
        SetUnhandledExceptionFilter(top_filter);
        register unsigned long long r12 __asm__("r12") = 0x0123456789ABCDEFull;
        __asm__ volatile("int3" : : "r"(r12) : "memory");
        out("unreachable: int3 returned\n");
    } else if (is(mode, "quiet")) {
        end_a_child();
        ExitProcess(0);
    } else {
        ExitProcess(3);
    }
    return 0;
}

int entry(void) {
    out("start\n");
    int r = level1(last_arg());
    out("unreachable: returned\n");
    return r;
}
