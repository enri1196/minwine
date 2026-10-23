// The oracle's launcher (D41): runs a test program under Wine with the same
// fixed environment minwine gives it, instead of Wine's copy of the host
// environment. `cargo xtask oracle` builds it with llvm-mingw and runs
//
//     wine C:\minwine-oracle\launch.exe C:\app\<exe> [args...]
//
// with MINWINE_ENV_<NNN>_<NAME>=<value> in the Unix environment, NNN being
// the variable's position in minwine's sorted block. The child gets exactly
// those variables, in that order (Wine adds its own WINE* variables and
// sets SystemRoot), C:\work as its current directory, our std handles, and
// its command line as given. The launcher exits with the child's exit code.

typedef unsigned short wchar;
typedef int BOOL;
typedef unsigned long DWORD;
typedef void *HANDLE;

typedef struct {
    DWORD cb;
    wchar *lpReserved, *lpDesktop, *lpTitle;
    DWORD dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
    unsigned short wShowWindow, cbReserved2;
    void *lpReserved2;
    HANDLE hStdInput, hStdOutput, hStdError;
} STARTUPINFOW;

typedef struct {
    HANDLE hProcess, hThread;
    DWORD dwProcessId, dwThreadId;
} PROCESS_INFORMATION;

__declspec(dllimport) wchar *__stdcall GetEnvironmentStringsW(void);
__declspec(dllimport) wchar *__stdcall GetCommandLineW(void);
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) BOOL __stdcall SetHandleInformation(HANDLE, DWORD, DWORD);
__declspec(dllimport) BOOL __stdcall CreateProcessW(const wchar *, wchar *, void *, void *, BOOL, DWORD, void *,
                                                   const wchar *, STARTUPINFOW *, PROCESS_INFORMATION *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) BOOL __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) __attribute__((noreturn)) void __stdcall ExitProcess(unsigned);

#define MAX_VARS 256
static wchar block[65536];
static const wchar *vars[MAX_VARS];

static int starts_with(const wchar *s, const char *p) {
    while (*p)
        if (*s++ != (wchar)*p++)
            return 0;
    return 1;
}

static int compare(const wchar *a, const wchar *b) {
    for (int i = 0; i < 3; i++)
        if (a[i] != b[i])
            return a[i] - b[i];
    return 0;
}

void entry(void) {
    // MINWINE_ENV_<NNN>_<NAME>=<value>: keep "<NNN>_<NAME>=<value>".
    int n = 0;
    for (const wchar *e = GetEnvironmentStringsW(); *e; ) {
        if (starts_with(e, "MINWINE_ENV_") && n < MAX_VARS)
            vars[n++] = e + 12;
        while (*e)
            e++;
        e++;
    }
    for (int i = 1; i < n; i++)
        for (int j = i; j > 0 && compare(vars[j - 1], vars[j]) > 0; j--) {
            const wchar *t = vars[j];
            vars[j] = vars[j - 1];
            vars[j - 1] = t;
        }
    int len = 0;
    for (int i = 0; i < n; i++) {
        for (const wchar *p = vars[i] + 4; *p && len < 65530; p++)
            block[len++] = *p;
        block[len++] = 0;
    }
    block[len++] = 0;
    block[len] = 0;

    // The child's command line: ours without argv[0].
    wchar *cl = GetCommandLineW();
    if (*cl == '"') {
        for (cl++; *cl && *cl != '"'; cl++)
            ;
        if (*cl)
            cl++;
    } else {
        while (*cl && *cl != ' ' && *cl != '\t')
            cl++;
    }
    while (*cl == ' ' || *cl == '\t')
        cl++;

    STARTUPINFOW si;
    char *z = (char *)&si;
    for (unsigned i = 0; i < sizeof si; i++)
        z[i] = 0;
    si.cb = sizeof si;
    si.dwFlags = 0x100; // STARTF_USESTDHANDLES
    for (int i = 0; i < 3; i++)
        SetHandleInformation(GetStdHandle(-10 - i), 1, 1); // HANDLE_FLAG_INHERIT
    si.hStdInput = GetStdHandle(-10);
    si.hStdOutput = GetStdHandle(-11);
    si.hStdError = GetStdHandle(-12);
    PROCESS_INFORMATION pi;
    static const wchar work[] = {'C', ':', '\\', 'w', 'o', 'r', 'k', 0};
    // CREATE_UNICODE_ENVIRONMENT
    if (!CreateProcessW(0, cl, 0, 0, 1, 0x400, block, work, &si, &pi))
        ExitProcess(250);
    WaitForSingleObject(pi.hProcess, 0xFFFFFFFF);
    DWORD code = 251;
    GetExitCodeProcess(pi.hProcess, &code);
    ExitProcess(code);
}
