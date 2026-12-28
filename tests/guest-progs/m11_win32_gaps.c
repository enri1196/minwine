// level: kernel32-only
// link: advapi32 user32 comdlg32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D798): the Win32 functions God of War 2018 and Ragnarok import that
// minwine lacked.
//
//   check profile-*     private profile files: write, read (quotes, a
//                       default, truncation), section names, sections,
//                       deletes, the Int form
//   check priority-*    SetPriorityClass/GetPriorityClass on this process,
//                       the background mode's errors
//   check debugbreak    DebugBreak raises STATUS_BREAKPOINT at an int3
//   check numa-*        GetNumaNodeProcessorMask agrees with the highest
//                       node and the system mask
//   check image-a-*     QueryFullProcessImageNameA and its size rules
//   check job-*         named jobs, the limit classes, a kill-on-close job
//                       ending a child when its last handle closes
//   check priv-*        LookupPrivilegeValueA/W, AdjustTokenPrivileges
//                       (ERROR_NOT_ALL_ASSIGNED), ImpersonateSelf
//   check cursor-info, last-input, dpi-*, hotkey-*   user32
//   check title-*       GetFileTitleA/W
//
// The child role ("child-sleep") sleeps 30 s and exits 77: the job must end
// it first. Self-checking (D49): "FAIL <what>" for each difference, the
// failure count as the exit code.

#include "k32.h"
#include <commdlg.h>

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static int same_a(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int same_w(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// Whether the double-NUL list `l` holds the string `s`.
static int listed(const char *l, const char *s) {
    for (; *l; l += lstrlenA(l) + 1)
        if (same_a(l, s))
            return 1;
    return 0;
}

/// The arguments after the program's own path.
static const WCHAR *args(void) {
    const WCHAR *s = GetCommandLineW();
    if (*s == L'"') {
        s++;
        while (*s && *s != L'"')
            s++;
        if (*s)
            s++;
    } else {
        while (*s && *s != L' ')
            s++;
    }
    while (*s == L' ')
        s++;
    return s;
}

static char path[MAX_PATH + 32];
static char buf[256];

static void profile(void) {
    DWORD n = GetTempPathA(MAX_PATH, path);
    lstrcpyA(path + n, "m11_win32_gaps.ini");
    DeleteFileA(path);
    WCHAR wpath[MAX_PATH + 32];
    MultiByteToWideChar(CP_ACP, 0, path, -1, wpath, MAX_PATH + 32);
    verify("profile-write", WritePrivateProfileStringA("game", "res", "1920x1080", path));
    verify("profile-write-w", WritePrivateProfileStringW(L"game", L"vsync", L"1", wpath));
    verify("profile-write-quoted", WritePrivateProfileStringA("game", "name", "\"Kratos\"", path));
    verify("profile-read", GetPrivateProfileStringA("game", "res", "", buf, sizeof buf, path) == 9 &&
                               same_a(buf, "1920x1080"));
    verify("profile-quotes", GetPrivateProfileStringA("game", "name", "", buf, sizeof buf, path) == 6 &&
                                 same_a(buf, "Kratos"));
    verify("profile-default", GetPrivateProfileStringA("game", "nope", "def ", buf, sizeof buf, path) == 3 &&
                                  same_a(buf, "def"));
    verify("profile-truncated", GetPrivateProfileStringA("game", "res", "", buf, 5, path) == 4 && same_a(buf, "1920"));
    verify("profile-int", GetPrivateProfileIntA("game", "vsync", 0, path) == 1);
    WCHAR w[64];
    verify("profile-read-w", GetPrivateProfileStringW(L"game", L"res", L"", w, 64, wpath) == 9 &&
                                 same_w(w, L"1920x1080"));
    verify("profile-section-write", WritePrivateProfileSectionA("other", "a=1\0b=2\0", path));
    verify("profile-section-int", GetPrivateProfileIntA("other", "b", 0, path) == 2);
    DWORD got = GetPrivateProfileSectionNamesA(buf, sizeof buf, path);
    verify("profile-names", got > 0 && listed(buf, "game") && listed(buf, "other"));
    got = GetPrivateProfileSectionA("game", buf, sizeof buf, path);
    verify("profile-section", got > 0 && listed(buf, "res=1920x1080") && listed(buf, "vsync=1"));
    verify("profile-delete-key", WritePrivateProfileStringA("game", "vsync", 0, path) &&
                                     GetPrivateProfileIntA("game", "vsync", 5, path) == 5);
    verify("profile-delete-section", WritePrivateProfileStringA("other", 0, 0, path));
    GetPrivateProfileSectionNamesA(buf, sizeof buf, path);
    verify("  gone", listed(buf, "game") && !listed(buf, "other"));
    DeleteFileA(path);
}

static void priority(void) {
    HANDLE me = GetCurrentProcess();
    verify("priority-normal", GetPriorityClass(me) == NORMAL_PRIORITY_CLASS);
    verify("priority-set", SetPriorityClass(me, ABOVE_NORMAL_PRIORITY_CLASS) &&
                               GetPriorityClass(me) == ABOVE_NORMAL_PRIORITY_CLASS);
    SetLastError(0);
    // Bits that name no class are ignored beside one that does (native run 52289337856).
    verify("priority-invalid", !SetPriorityClass(me, 1) && GetLastError() == ERROR_INVALID_PARAMETER);
    verify("priority-background", SetPriorityClass(me, PROCESS_MODE_BACKGROUND_BEGIN));
    verify("  again", !SetPriorityClass(me, PROCESS_MODE_BACKGROUND_BEGIN) &&
                          GetLastError() == ERROR_PROCESS_MODE_ALREADY_BACKGROUND);
    // The class is normal while in the background mode (native run 52289337856).
    verify("  class", GetPriorityClass(me) == NORMAL_PRIORITY_CLASS);
    verify("  end", SetPriorityClass(me, PROCESS_MODE_BACKGROUND_END));
    verify("  end-again", !SetPriorityClass(me, PROCESS_MODE_BACKGROUND_END) &&
                              GetLastError() == ERROR_PROCESS_MODE_NOT_BACKGROUND);
    SetPriorityClass(me, NORMAL_PRIORITY_CLASS);
}

static volatile DWORD breaks;
static volatile int at_int3;

static LONG CALLBACK on_break(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != STATUS_BREAKPOINT)
        return EXCEPTION_CONTINUE_SEARCH;
    breaks++;
    at_int3 = *(BYTE *)e->ExceptionRecord->ExceptionAddress == 0xCC &&
              e->ContextRecord->Rip == (DWORD64)e->ExceptionRecord->ExceptionAddress;
    e->ContextRecord->Rip++;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void debug_break(void) {
    PVOID h = AddVectoredExceptionHandler(1, on_break);
    DebugBreak();
    RemoveVectoredExceptionHandler(h);
    verify("debugbreak", breaks == 1 && at_int3);
}

static void numa(void) {
    ULONG highest = 99;
    ULONGLONG mask = 0;
    DWORD_PTR own = 0, sys = 0;
    verify("numa-highest", GetNumaHighestNodeNumber(&highest) && highest < 64);
    verify("numa-node0", GetNumaNodeProcessorMask(0, &mask) && mask != 0);
    verify("numa-subset", GetProcessAffinityMask(GetCurrentProcess(), &own, &sys) && (mask & ~(ULONGLONG)sys) == 0);
    SetLastError(0);
    verify("numa-above", !GetNumaNodeProcessorMask((UCHAR)(highest + 1), &mask) &&
                             GetLastError() == ERROR_INVALID_PARAMETER);
}

static void image_a(void) {
    DWORD size = sizeof buf;
    verify("image-a", QueryFullProcessImageNameA(GetCurrentProcess(), 0, buf, &size));
    verify("  size", size == (DWORD)lstrlenA(buf) && size > 18);
    verify("  name", size > 18 && lstrcmpiA(buf + size - 18, "m11_win32_gaps.exe") == 0);
    WCHAR w[MAX_PATH];
    DWORD wsize = MAX_PATH;
    verify("  same-as-w", QueryFullProcessImageNameW(GetCurrentProcess(), 0, w, &wsize) && wsize == size);
    size = 4;
    SetLastError(0);
    verify("image-a-small", !QueryFullProcessImageNameA(GetCurrentProcess(), 0, buf, &size) &&
                                GetLastError() == ERROR_INSUFFICIENT_BUFFER);
}

/// `prefix` and this process's id in decimal, into `d`.
static void pid_name(WCHAR *d, const WCHAR *prefix) {
    while (*prefix)
        *d++ = *prefix++;
    WCHAR t[12];
    int k = 0;
    DWORD n = GetCurrentProcessId();
    do {
        t[k++] = (WCHAR)('0' + n % 10);
        n /= 10;
    } while (n);
    while (k)
        *d++ = t[--k];
    *d = 0;
}

static void jobs(void) {
    WCHAR name[64], ev[64];
    pid_name(name, L"m11gaps-job-");
    pid_name(ev, L"m11gaps-ev-");
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION x = {0};
    SetLastError(0);
    verify("job-not-in-one", !QueryInformationJobObject(0, JobObjectExtendedLimitInformation, &x, sizeof x, 0) &&
                                 GetLastError() == ERROR_INVALID_HANDLE);
    SetLastError(0xDEAD);
    HANDLE j = CreateJobObjectW(0, name);
    verify("job-create", j != 0 && GetLastError() == 0);
    HANDLE j2 = CreateJobObjectW(0, name);
    verify("job-create-existing", j2 != 0 && GetLastError() == ERROR_ALREADY_EXISTS);
    CloseHandle(j2);
    HANDLE o = OpenJobObjectW(JOB_OBJECT_QUERY, FALSE, name);
    DWORD rl = 0;
    verify("job-open", o != 0 && QueryInformationJobObject(o, JobObjectBasicLimitInformation, &x.BasicLimitInformation,
                                                           sizeof x.BasicLimitInformation, &rl) &&
                           rl == sizeof x.BasicLimitInformation);
    SetLastError(0);
    verify("job-open-no-set", !SetInformationJobObject(o, JobObjectBasicLimitInformation, &x.BasicLimitInformation,
                                                       sizeof x.BasicLimitInformation) &&
                                  GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(o);
    HANDLE e = CreateEventW(0, FALSE, FALSE, ev);
    SetLastError(0);
    verify("job-name-of-event", e && !CreateJobObjectW(0, ev) && GetLastError() == ERROR_INVALID_HANDLE);
    CloseHandle(e);

    x.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetLastError(0);
    verify("job-basic-extended-flag",
           !SetInformationJobObject(j, JobObjectBasicLimitInformation, &x.BasicLimitInformation,
                                    sizeof x.BasicLimitInformation) &&
               GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    verify("job-bad-length", !SetInformationJobObject(j, JobObjectExtendedLimitInformation, &x, sizeof x - 8) &&
                                 GetLastError() == ERROR_BAD_LENGTH);
    verify("job-set", SetInformationJobObject(j, JobObjectExtendedLimitInformation, &x, sizeof x));
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION y = {0};
    verify("job-query", QueryInformationJobObject(j, JobObjectExtendedLimitInformation, &y, sizeof y, 0) &&
                            y.BasicLimitInformation.LimitFlags == JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE);

    WCHAR cmd[MAX_PATH + 32];
    cmd[0] = L'"';
    DWORD n = GetModuleFileNameW(0, cmd + 1, MAX_PATH);
    lstrcpyW(cmd + 1 + n, L"\" child-sleep");
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi = {0};
    int started = CreateProcessW(0, cmd, 0, 0, FALSE, CREATE_SUSPENDED, 0, 0, &si, &pi);
    verify("job-child", started);
    if (!started) {
        CloseHandle(j);
        return;
    }
    verify("job-assign", AssignProcessToJobObject(j, pi.hProcess));
    ResumeThread(pi.hThread);
    verify("job-child-running", WaitForSingleObject(pi.hProcess, 200) == WAIT_TIMEOUT);
    CloseHandle(j);
    verify("job-kill-on-close", WaitForSingleObject(pi.hProcess, 10000) == WAIT_OBJECT_0);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    show("  child exit code", code);
    verify("  killed", code != 77 && code != STILL_ACTIVE);
    if (code == STILL_ACTIVE)
        TerminateProcess(pi.hProcess, 1);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

static void privileges(void) {
    LUID l = {0};
    verify("priv-lookup", LookupPrivilegeValueW(0, L"SeShutdownPrivilege", &l) && l.LowPart == 19 && l.HighPart == 0);
    verify("priv-lookup-a", LookupPrivilegeValueA(0, "sedebugprivilege", &l) && l.LowPart == 20);
    SetLastError(0);
    verify("priv-lookup-none", !LookupPrivilegeValueW(0, L"SeNoSuchPrivilege", &l) &&
                                   GetLastError() == ERROR_NO_SUCH_PRIVILEGE);

    HANDLE q = 0;
    TOKEN_PRIVILEGES tp = {1};
    LookupPrivilegeValueW(0, L"SeShutdownPrivilege", &tp.Privileges[0].Luid);
    tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    verify("priv-query-token", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &q));
    SetLastError(0);
    verify("priv-query-only", !AdjustTokenPrivileges(q, FALSE, &tp, 0, 0, 0) && GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(q);

    HANDLE t = 0;
    verify("priv-open", OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &t));
    struct {
        DWORD count;
        LUID_AND_ATTRIBUTES p[4];
    } prev = {0};
    DWORD rl = 0;
    SetLastError(0xDEAD);
    verify("priv-enable", AdjustTokenPrivileges(t, FALSE, &tp, sizeof prev, (PTOKEN_PRIVILEGES)&prev, &rl) &&
                              GetLastError() == ERROR_SUCCESS);
    verify("  previous", prev.count == 1 && prev.p[0].Luid.LowPart == 19 && prev.p[0].Attributes == 0 && rl == 16);
    TOKEN_PRIVILEGES debug = {1};
    LookupPrivilegeValueW(0, L"SeDebugPrivilege", &debug.Privileges[0].Luid);
    debug.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    SetLastError(0);
    verify("priv-not-held", AdjustTokenPrivileges(t, FALSE, &debug, 0, 0, 0) &&
                                GetLastError() == ERROR_NOT_ALL_ASSIGNED);
    SetLastError(0xDEAD);
    verify("priv-restore", AdjustTokenPrivileges(t, FALSE, (PTOKEN_PRIVILEGES)&prev, 0, 0, 0) &&
                               GetLastError() == ERROR_SUCCESS);
    CloseHandle(t);
    verify("priv-impersonate", ImpersonateSelf(SecurityImpersonation) && RevertToSelf());
}

static void user(void) {
    CURSORINFO ci = {sizeof ci};
    verify("cursor-info", GetCursorInfo(&ci) && (ci.flags & CURSOR_SHOWING));
    ci.cbSize = 0;
    SetLastError(0);
    verify("cursor-info-size", !GetCursorInfo(&ci) && GetLastError() == ERROR_INVALID_PARAMETER);
    LASTINPUTINFO li = {sizeof li};
    verify("last-input", GetLastInputInfo(&li) && li.dwTime <= GetTickCount());
    POINT pt = {10, 20};
    verify("dpi-bad-window", !LogicalToPhysicalPointForPerMonitorDPI((HWND)0x12340, &pt));
    verify("dpi-desktop", LogicalToPhysicalPointForPerMonitorDPI(GetDesktopWindow(), &pt) && pt.x == 10 &&
                              pt.y == 20 && PhysicalToLogicalPointForPerMonitorDPI(GetDesktopWindow(), &pt) &&
                              pt.x == 10);
    verify("hotkey-register", RegisterHotKey(0, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_F12));
    SetLastError(0);
    verify("hotkey-taken", !RegisterHotKey(0, 2, MOD_CONTROL | MOD_ALT, VK_F12) &&
                               GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED);
    verify("hotkey-unregister", UnregisterHotKey(0, 1));
    SetLastError(0);
    verify("hotkey-gone", !UnregisterHotKey(0, 1) && GetLastError() == ERROR_HOTKEY_NOT_REGISTERED);
}

static void titles(void) {
    WCHAR w[64];
    char a[64];
    verify("title-w", GetFileTitleW(L"C:\\games\\save.dat", w, 64) == 0 && same_w(w, L"save.dat"));
    verify("title-size", GetFileTitleW(L"C:\\games\\save.dat", 0, 0) == 9);
    verify("title-a-small", GetFileTitleA("dir/readme.txt", a, 4) == 11);
    verify("title-a", GetFileTitleA("dir/readme.txt", a, 64) == 0 && same_a(a, "readme.txt"));
    verify("title-invalid", GetFileTitleW(L"C:\\games\\", w, 64) < 0);
}

void entry(void) {
    const WCHAR *a = args();
    if (same_w(a, L"child-sleep")) {
        Sleep(30000);
        ExitProcess(77);
    }
    profile();
    priority();
    debug_break();
    numa();
    image_a();
    jobs();
    privileges();
    user();
    titles();
    ExitProcess(failures);
}
