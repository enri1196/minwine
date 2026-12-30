// level: kernel32-only
// link: user32 shell32 advapi32
//
// M11 (D1138): ShellExecute starts programs, and `runas` starts them
// elevated.
//
//   token    this process: TokenElevation, TokenElevationType, the
//            integrity level and the Administrators membership agree
//   ex       ShellExecuteExW: a program by its path, with parameters that
//            hold spaces and quotes, a directory, hProcess and hInstApp;
//            hProcess stays untouched without SEE_MASK_NOCLOSEPROCESS
//   lost     a directory that is not there, or an empty one: the program
//            starts in the caller's current directory (D1636, inferred)
//   class    a program under another extension: refused by itself, started
//            with SEE_MASK_CLASSNAME "exefile" (what Inno Setup does)
//   runas    the child is elevated, and so is that child's own child, which
//            CreateProcessW started
//   plain    ShellExecuteW and ShellExecuteA: greater than 32; a name found
//            in the directory asked for, without its extension
//   errors   a missing file, a file without a program class, an unknown
//            verb, a URL
//
// Self-checking, from Learn. The program runs itself as the child: its exit
// code reports what it saw.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shellapi.h>

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

typedef struct {
    DWORD elevated, type, level;
    BOOL admin;
} token_facts;

static BOOL query(HANDLE t, TOKEN_INFORMATION_CLASS c, void *p, DWORD size) {
    DWORD n = 0;
    return GetTokenInformation(t, c, p, size, &n);
}

static token_facts facts(void) {
    token_facts f = {9, 9, 0, 9};
    HANDLE t;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t))
        return f;
    query(t, TokenElevation, &f.elevated, sizeof f.elevated);
    query(t, TokenElevationType, &f.type, sizeof f.type);
    union {
        TOKEN_MANDATORY_LABEL l;
        BYTE b[64];
    } label;
    if (query(t, TokenIntegrityLevel, &label, sizeof label))
        f.level = *GetSidSubAuthority(label.l.Label.Sid, 0);
    CloseHandle(t);
    SID_IDENTIFIER_AUTHORITY nt = {SECURITY_NT_AUTHORITY};
    PSID admins;
    if (AllocateAndInitializeSid(&nt, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0, 0, 0, 0,
                                 &admins)) {
        CheckTokenMembership(NULL, admins, &f.admin);
        FreeSid(admins);
    }
    return f;
}

#define ELEVATED 0x100
static DWORD exit_of(HANDLE p) {
    DWORD code = 0xDEAD;
    if (p && WaitForSingleObject(p, 20000) == WAIT_OBJECT_0)
        GetExitCodeProcess(p, &code);
    if (p)
        CloseHandle(p);
    return code;
}

static WCHAR self[MAX_PATH], dir[MAX_PATH], temp[MAX_PATH], copy_exe[MAX_PATH], copy_tmp[MAX_PATH], text[MAX_PATH];

// A window (message-only: no display needed) shown with SW_SHOWDEFAULT follows the show command.
static BOOL hides(void) {
    HWND w = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 0, 0, 10, 10, HWND_MESSAGE, NULL, NULL, NULL);
    ShowWindow(w, SW_SHOWNA);
    BOOL shown = w && GetWindowLongW(w, GWL_STYLE) & WS_VISIBLE;
    ShowWindow(w, SW_SHOWDEFAULT);
    BOOL hidden = shown && !(GetWindowLongW(w, GWL_STYLE) & WS_VISIBLE);
    DestroyWindow(w);
    return hidden;
}

// The child: `<exe> child <what> ...`.
static DWORD child(int argc, WCHAR **argv) {
    token_facts f = facts();
    DWORD flag = f.elevated == 1 && f.type == TokenElevationTypeFull && f.level == SECURITY_MANDATORY_HIGH_RID &&
                         f.admin == TRUE
                     ? ELEVATED
                     : 0;
    if (!lstrcmpW(argv[2], L"args")) {
        WCHAR here[MAX_PATH];
        GetCurrentDirectoryW(MAX_PATH, here);
        STARTUPINFOW si = {.cb = sizeof si};
        GetStartupInfoW(&si);
        return flag | (argc == 5 && !lstrcmpW(argv[3], L"two words") && !lstrcmpW(argv[4], L"q\"q") ? 1 : 0) |
               (!lstrcmpiW(here, temp) ? 2 : 0) |
               ((si.dwFlags & STARTF_USESHOWWINDOW) && si.wShowWindow == SW_HIDE ? 4 : 0) | (hides() ? 8 : 0);
    }
    if (!lstrcmpW(argv[2], L"nest")) {
        WCHAR line[2 * MAX_PATH];
        wsprintfW(line, L"\"%s\" child leaf", self);
        STARTUPINFOW si = {.cb = sizeof si};
        PROCESS_INFORMATION pi;
        if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
            return 0;
        CloseHandle(pi.hThread);
        return flag | (exit_of(pi.hProcess) == (flag | 0x20) ? 0x10 : 0);
    }
    if (!lstrcmpW(argv[2], L"signal")) {
        HANDLE e = OpenEventW(EVENT_MODIFY_STATE, FALSE, argv[3]);
        return e && SetEvent(e) ? 0 : 1;
    }
    return flag | 0x20;
}

static SHELLEXECUTEINFOW info(const WCHAR *verb, const WCHAR *file, const WCHAR *params) {
    SHELLEXECUTEINFOW i = {0};
    i.cbSize = sizeof i;
    i.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | SEE_MASK_NO_CONSOLE;
    i.lpVerb = verb;
    i.lpFile = file;
    i.lpParameters = params;
    i.lpDirectory = dir;
    i.nShow = SW_HIDE;
    return i;
}

static BOOL refused(SHELLEXECUTEINFOW i, DWORD_PTR code, DWORD error) {
    SetLastError(0);
    return !ShellExecuteExW(&i) && (DWORD_PTR)i.hInstApp == code && GetLastError() == error && !i.hProcess;
}

static void ex(token_facts f) {
    DWORD flag = f.elevated == 1 ? ELEVATED : 0;
    SHELLEXECUTEINFOW i = info(NULL, copy_exe, L"child args \"two words\" q\\\"q");
    check("ex.started", ShellExecuteExW(&i) && (DWORD_PTR)i.hInstApp > 32 && i.hProcess);
    DWORD saw = exit_of(i.hProcess);
    check("ex.child-arguments", saw & 1);
    check("ex.child-directory", saw & 2);
    check("ex.child-show", saw & 4);
    check("ex.child-window", saw & 8);
    check("ex.child-token", (saw & ELEVATED) == flag);
    WCHAR before[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, before);
    SetCurrentDirectoryW(temp);
    static const struct {
        const char *name;
        const WCHAR *dir;
    } lost[] = {{"lost.relative", L"m11-no-such-directory"},
                {"lost.absolute", L"C:\\m11-no-such-directory"},
                {"lost.a-file", copy_exe},
                {"lost.empty", L""}};
    for (int n = 0; n < 4; n++) {
        i = info(NULL, copy_exe, L"child args");
        i.lpDirectory = lost[n].dir;
        check(lost[n].name, ShellExecuteExW(&i) && exit_of(i.hProcess) & 2);
    }
    SetCurrentDirectoryW(before);

    i = info(L"open", copy_exe, L"child leaf");
    i.fMask &= ~SEE_MASK_NOCLOSEPROCESS;
    check("ex.no-handle", ShellExecuteExW(&i) && !i.hProcess);

    i = info(L"open", copy_tmp, L"child leaf");
    check("class.none", refused(i, SE_ERR_NOASSOC, ERROR_NO_ASSOCIATION));
    i.fMask |= SEE_MASK_CLASSNAME;
    i.lpClass = L"exefile";
    check("class.exefile", ShellExecuteExW(&i) && exit_of(i.hProcess) == (flag | 0x20));

    i = info(L"runas", copy_exe, L"child nest");
    check("runas.started", ShellExecuteExW(&i) && i.hProcess);
    check("runas.elevated", exit_of(i.hProcess) == (ELEVATED | 0x10));
}

static void plain(void) {
    HANDLE e = CreateEventW(NULL, FALSE, FALSE, L"m11-shell-execute");
    DWORD_PTR r = (DWORD_PTR)ShellExecuteW(NULL, L"open", copy_exe, L"child signal m11-shell-execute", NULL, SW_HIDE);
    check("plain.wide", r > 32 && WaitForSingleObject(e, 20000) == WAIT_OBJECT_0);
    char narrow_dir[MAX_PATH];
    WideCharToMultiByte(CP_ACP, 0, temp, -1, narrow_dir, MAX_PATH, NULL, NULL);
    r = (DWORD_PTR)ShellExecuteA(NULL, NULL, "m11-se-copy", "child signal m11-shell-execute", narrow_dir, SW_HIDE);
    check("plain.ansi-in-directory", r > 32 && WaitForSingleObject(e, 20000) == WAIT_OBJECT_0);
    CloseHandle(e);
}

static void errors(void) {
    check("errors.missing", refused(info(NULL, L"C:\\no-such-file.exe", NULL), SE_ERR_FNF, ERROR_FILE_NOT_FOUND));
    check("errors.document", refused(info(NULL, text, NULL), SE_ERR_NOASSOC, ERROR_NO_ASSOCIATION));
    check("errors.verb", refused(info(L"frobnicate", copy_exe, NULL), SE_ERR_NOASSOC, ERROR_NO_ASSOCIATION));
    check("errors.url", refused(info(NULL, L"nobody-has-this:x", NULL), SE_ERR_NOASSOC, ERROR_NO_ASSOCIATION));
    SetLastError(0);
    DWORD_PTR r = (DWORD_PTR)ShellExecuteW(NULL, NULL, L"C:\\no-such-file.exe", NULL, NULL, SW_HIDE);
    check("errors.shellexecutew", r == SE_ERR_FNF && GetLastError() == ERROR_FILE_NOT_FOUND);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    GetTempPathW(MAX_PATH, temp);
    lstrcpyW(dir, temp);
    // The child compares its directory without the trailing backslash.
    temp[lstrlenW(temp) - 1] = 0;
    int argc;
    WCHAR **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (argc > 2 && !lstrcmpW(argv[1], L"child"))
        ExitProcess(child(argc, argv));

    wsprintfW(copy_exe, L"%s\\m11-se-copy.exe", temp);
    wsprintfW(copy_tmp, L"%s\\m11-se-copy.tmp", temp);
    wsprintfW(text, L"%s\\m11-se.m11doc", temp);
    BOOL made = CopyFileW(self, copy_exe, FALSE) && CopyFileW(self, copy_tmp, FALSE) && CopyFileW(self, text, FALSE);
    check("setup", made);
    token_facts f = facts();
    check("token.agrees", f.elevated == 1 ? f.type == TokenElevationTypeFull && f.level == SECURITY_MANDATORY_HIGH_RID && f.admin == TRUE
                                          : f.elevated == 0 && f.type != TokenElevationTypeFull && f.level == SECURITY_MANDATORY_MEDIUM_RID && f.admin == FALSE);
    ex(f);
    plain();
    errors();
    // A child just started may still hold its file for a moment.
    for (int i = 0; i < 50 && !DeleteFileW(copy_exe); i++)
        Sleep(20);
    DeleteFileW(copy_tmp);
    DeleteFileW(text);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails != 0);
}
