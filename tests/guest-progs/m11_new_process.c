// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1220: what a process that has only just been created answers, asked
// the moment CreateProcess returns: its image name (by the creator's handle
// and by one from OpenProcess), id, exit code, times, basic information,
// WoW64 state, and its place in the process lists. Once for a child that runs
// and once for one that is never resumed. Self-checking (D49, oracle = no):
// Learn documents each function without a "too early"; what it leaves open is
// an "observe" line, which never fails. No ids, times or paths are printed.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <winternl.h>
#include <psapi.h>
#include <tlhelp32.h>

static int fails;

static void check(const char *how, const char *what, int ok) {
    printf("%s-%s: %s\n", how, what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *how, const char *what, long long value, DWORD error) {
    printf("observe %s-%s: %lld %lu\n", how, what, value, (unsigned long)error);
}

typedef NTSTATUS(NTAPI *query_t)(HANDLE, int, void *, ULONG, ULONG *);

static WCHAR self[MAX_PATH];

static int in_enum(DWORD pid) {
    DWORD ids[2048], got = 0;
    if (!EnumProcesses(ids, sizeof ids, &got))
        return 0;
    for (DWORD i = 0; i < got / sizeof ids[0]; i++)
        if (ids[i] == pid)
            return 1;
    return 0;
}

// Toolhelp's entry: the file name without its path, and the creator.
static int in_toolhelp(DWORD pid) {
    PROCESSENTRY32W e = {.dwSize = sizeof e};
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    int found = 0;
    for (BOOL more = Process32FirstW(s, &e); more; more = Process32NextW(s, &e))
        if (e.th32ProcessID == pid)
            found = lstrcmpiW(e.szExeFile, wcsrchr(self, L'\\') + 1) == 0 &&
                    e.th32ParentProcessID == GetCurrentProcessId();
    CloseHandle(s);
    return found;
}

static int named(HANDLE p) {
    WCHAR name[MAX_PATH];
    DWORD n = MAX_PATH;
    return QueryFullProcessImageNameW(p, 0, name, &n) && n == (DWORD)lstrlenW(self) && lstrcmpiW(name, self) == 0;
}

static int device_named(HANDLE p) {
    WCHAR name[MAX_PATH], own[MAX_PATH];
    DWORD n = GetProcessImageFileNameW(p, name, MAX_PATH);
    return n != 0 && n == GetProcessImageFileNameW(GetCurrentProcess(), own, MAX_PATH) && lstrcmpiW(name, own) == 0;
}

static int created(const char *how, DWORD flags, PROCESS_INFORMATION *pi) {
    WCHAR line[MAX_PATH + 16];
    wsprintfW(line, L"\"%s\" child", self);
    STARTUPINFOW si = {.cb = sizeof si};
    BOOL ok = CreateProcessW(self, line, NULL, NULL, FALSE, flags, NULL, NULL, &si, pi);
    if (!ok)
        check(how, "created", 0);
    return ok;
}

static void ask(const char *how, DWORD flags) {
    PROCESS_INFORMATION pi;
    query_t query = (query_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationProcess");
    // One question for each new process, so that none profits from the time
    // the one before took.
    static const char *const names[] = {"image-name", "device-name", "id", "exit-code", "times", "basic", "wow64",
                                        "enum", "toolhelp", "open-image-name"};
    for (int q = 0; q < (int)(sizeof names / sizeof names[0]); q++) {
        if (!created(how, flags, &pi))
            return;
        int ok = 0;
        DWORD code = 0;
        FILETIME t[4];
        PROCESS_BASIC_INFORMATION b = {0};
        BOOL mine = 0, its = 1;
        HANDLE h;
        switch (q) {
        case 0: ok = named(pi.hProcess); break;
        case 1: ok = device_named(pi.hProcess); break;
        case 2: ok = GetProcessId(pi.hProcess) == pi.dwProcessId; break;
        case 3: ok = GetExitCodeProcess(pi.hProcess, &code) && code == STILL_ACTIVE; break;
        case 4:
            memset(t, 0xFF, sizeof t);
            ok = GetProcessTimes(pi.hProcess, &t[0], &t[1], &t[2], &t[3]) && (t[0].dwLowDateTime | t[0].dwHighDateTime);
            break;
        case 5:
            ok = query(pi.hProcess, 0, &b, sizeof b, NULL) == 0 && b.UniqueProcessId == pi.dwProcessId;
            break;
        case 6: ok = IsWow64Process(GetCurrentProcess(), &mine) && IsWow64Process(pi.hProcess, &its) && mine == its; break;
        case 7: ok = in_enum(pi.dwProcessId); break;
        case 8: ok = in_toolhelp(pi.dwProcessId); break;
        case 9:
            h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pi.dwProcessId);
            ok = h && named(h);
            CloseHandle(h);
            break;
        }
        check(how, names[q], ok);
        TerminateProcess(pi.hProcess, 7);
        WaitForSingleObject(pi.hProcess, INFINITE);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }

    // What nobody documents: other questions, and the name after the end.
    if (!created(how, flags, &pi))
        return;
    DWORD n = 0;
    SetLastError(0);
    BOOL ok = GetProcessHandleCount(pi.hProcess, &n);
    observe(how, "handle-count", ok, GetLastError());
    SetLastError(0);
    observe(how, "priority-class", GetPriorityClass(pi.hProcess), GetLastError());
    SetLastError(0);
    observe(how, "version", GetProcessVersion(pi.dwProcessId) != 0, GetLastError());
    PROCESS_MEMORY_COUNTERS m = {.cb = sizeof m};
    SetLastError(0);
    ok = GetProcessMemoryInfo(pi.hProcess, &m, sizeof m);
    observe(how, "memory", ok, GetLastError());
    TerminateProcess(pi.hProcess, 7);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 0;
    check(how, "ended-code", GetExitCodeProcess(pi.hProcess, &code) && code == 7);
    SetLastError(0);
    ok = named(pi.hProcess);
    observe(how, "ended-image-name", ok, GetLastError());
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        Sleep(60000);
        return 0;
    }
    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    ask("running", 0);
    ask("suspended", CREATE_SUSPENDED);
    printf("fails: %d\n", fails);
    return fails != 0;
}
