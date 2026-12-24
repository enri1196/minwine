// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// The environment of a child process of the other width (D1131; Learn, "WOW64
// Implementation Details"): a 64-bit program starts the 32-bit build of this
// source, m11_wow64_environment.exe, which starts this one again. Each checks
// what its own variables say of the processor and the program folders. The
// parent also asks IsWow64Process of the child, before its first instruction
// (D1134).
#include <windows.h>
#ifdef __i386__
#include "nocrt32.h"
#endif

#ifdef __i386__
#define SELF "32-bit"
#define OTHER_IS_32 0
#define OTHER L"m11_environment_width.exe"
#else
#define SELF "64-bit"
#define OTHER_IS_32 1
#define OTHER L"m11_wow64_environment.exe"
#endif

static void out(const char *s) {
    DWORD n = 0, w;
    while (s[n])
        n++;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, n, &w, NULL);
}

// Is `name` as the process's width has it? `want` 0: not set.
static int show(const char *name, const char *want) {
    char v[300];
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    out(SELF " ");
    out(name);
    out(n ? "=" : " is not set");
    out(n ? v : "");
    int ok = n ? want && !lstrcmpA(v, want) : !want;
    out(ok ? ": ok\r\n" : ": FAIL\r\n");
    return !ok;
}

static const char *vars[][3] = {
    // The name, its value in a 64-bit process, and in a 32-bit one.
    {"PROCESSOR_ARCHITECTURE", "AMD64", "x86"},
    {"PROCESSOR_ARCHITEW6432", 0, "AMD64"},
    {"ProgramFiles", "C:\\Program Files", "C:\\Program Files (x86)"},
    {"ProgramFiles(x86)", "C:\\Program Files (x86)", "C:\\Program Files (x86)"},
    {"ProgramW6432", "C:\\Program Files", "C:\\Program Files"},
    {"CommonProgramFiles", "C:\\Program Files\\Common Files", "C:\\Program Files (x86)\\Common Files"},
    {"CommonProgramW6432", "C:\\Program Files\\Common Files", "C:\\Program Files\\Common Files"},
};

// Is `h` a process of the width it should have, for IsWow64Process and
// IsWow64Process2 (D1134)?
static int width(const char *what, HANDLE h, int is32) {
    typedef BOOL(WINAPI * two_fn)(HANDLE, USHORT *, USHORT *);
    two_fn two = (two_fn)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "IsWow64Process2");
    BOOL wow = 9;
    USHORT process = 9, native = 9;
    int ok = IsWow64Process(h, &wow) && wow == is32 && two && two(h, &process, &native) &&
             process == (is32 ? IMAGE_FILE_MACHINE_I386 : IMAGE_FILE_MACHINE_UNKNOWN) &&
             native == IMAGE_FILE_MACHINE_AMD64;
    out(SELF " sees ");
    out(what);
    out(is32 ? " as 32-bit" : " as 64-bit");
    out(ok ? ": ok\r\n" : ": FAIL\r\n");
    return !ok;
}

static int start(const WCHAR *exe, WCHAR step) {
    WCHAR line[64];
    int n = 0;
    while (exe[n]) {
        line[n] = exe[n];
        n++;
    }
    line[n++] = L' ';
    line[n++] = step;
    line[n] = 0;
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        out("CreateProcess failed\r\n");
        return 1;
    }
    int bad = width("the child", pi.hProcess, OTHER_IS_32);
    HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pi.dwProcessId);
    bad += width("the child, opened by its id", h, OTHER_IS_32);
    CloseHandle(h);
    ResumeThread(pi.hThread);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return (int)code + bad;
}

void entry(void) {
    // The step is the last character of the command line, '0' without one.
    const WCHAR *c = GetCommandLineW();
    while (c[0] && c[1])
        c++;
    WCHAR step = *c >= L'1' && *c <= L'2' ? *c : L'0';
    int code = 0;
    for (int i = 0; i < (int)(sizeof vars / sizeof *vars); i++)
        code += show(vars[i][0], vars[i][sizeof(void *) == 8 ? 1 : 2]);
    code += width("itself", GetCurrentProcess(), !OTHER_IS_32);
    if (step == L'0' || step == L'1')
        code += start(OTHER, step + 1);
    ExitProcess((UINT)code);
}
