// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// Launcher plan phase 2 (docs/launcher-plan.md): a self-checking fixture of
// what a game launcher and its game do with each other, from the native
// observations of m9_launcher_probe (run r1 45891538951,
// docs/m9-evidence/launcher-probe-r1-windows; plan §6.2). The program is its
// own launcher: with no arguments it starts copies of itself in a role
// ("<role> <launcher pid>"); each child reports its sub-results as bits of
// its exit code (0x4C50xxxx), and the launcher prints one line per behaviour:
//
//   check B1 pass|fail <detail>   inherited event and full 32-bit exit code
//   check B2 ...                  named mutex, event, semaphore opened in a child
//   check B2-case ...             another case of the prefix or name is not found
//   check B3 ...                  named section shared both ways
//   check B4-find ...             the child finds the launcher's window
//   check B4-copydata ...         WM_COPYDATA from the child, data intact
//   check B4-post ...             a posted message from the child arrives
//   check B4-nested ...           the launcher sends back while the child waits
//   check B5 ...                  single-instance hand-over (mutex, window, WM_COPYDATA)
//   check B6 ...                  a named pipe made here, used by the child
//   check B7 ...                  OpenProcess on the launcher by id
//
// It exits with its failure count. Under minwine the case lists the checks
// D477 has not built yet as xfail (D478).

#include "m9probe.h"

static HMODULE user32_;
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define UnregisterClassW(...) UF(UnregisterClassW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define FindWindowW(...) UF(FindWindowW)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)

#define EXIT_BASE 0x4C500000u
#define WM_L_POST (WM_APP + 1)
#define WM_L_HELLO (WM_APP + 3)
#define WM_L_BACK (WM_APP + 4)

static DWORD self_pid, launcher_pid;
static int failures;

static void verdict(const char *id, int ok, const char *detail) {
    out("check ");
    out(id);
    out(ok ? " pass\n" : " fail ");
    if (!ok) {
        out(detail);
        out("\n");
        failures++;
    }
}

// ------------------------------------------------------------ names

static WCHAR nbufs_[8][96];
static unsigned nnext_l_;

/// "<prefix>mwl-<launcher pid>-<suffix>"
static const WCHAR *nm(const WCHAR *prefix, const char *suffix) {
    WCHAR *b = nbufs_[nnext_l_++ & 7];
    WCHAR *d = wput(b, prefix);
    d = wput(d, L"mwl-");
    d = wnum(d, launcher_pid);
    *d++ = '-';
    while (*suffix)
        *d++ = (WCHAR)*suffix++;
    *d = 0;
    return b;
}

// ------------------------------------------------------------ children

static PROCESS_INFORMATION cpi_;

static int start_child(const char *role, HANDLE inherit) {
    static WCHAR path[MAX_PATH];
    static WCHAR cmd[MAX_PATH + 96];
    GetModuleFileNameW(0, path, MAX_PATH);
    WCHAR *d = cmd;
    *d++ = '"';
    d = wput(d, path);
    *d++ = '"';
    *d++ = ' ';
    while (*role)
        *d++ = (WCHAR)*role++;
    *d++ = ' ';
    d = wnum(d, self_pid);
    *d++ = ' ';
    d = wnum(d, (unsigned long long)(ULONG_PTR)inherit);
    *d = 0;
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    zero(&cpi_, sizeof cpi_);
    return CreateProcessW(path, cmd, 0, 0, inherit != 0, 0, 0, 0, &si, &cpi_) != 0;
}

/// Wait for the child, pumping messages when `pump`; its exit code, or 0
/// after a timeout.
static DWORD end_child(int pump) {
    DWORD w;
    if (pump) {
        DWORD until = GetTickCount() + 30000;
        for (;;) {
            DWORD now = GetTickCount();
            w = MsgWaitForMultipleObjects(1, &cpi_.hProcess, FALSE, now < until ? until - now : 0, QS_ALLINPUT);
            if (w != WAIT_OBJECT_0 + 1)
                break;
            MSG m;
            while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
                DispatchMessageW(&m);
        }
    } else {
        w = WaitForSingleObject(cpi_.hProcess, 30000);
    }
    DWORD code = 0;
    if (w == WAIT_OBJECT_0)
        GetExitCodeProcess(cpi_.hProcess, &code);
    else
        TerminateProcess(cpi_.hProcess, 1);
    CloseHandle(cpi_.hProcess);
    CloseHandle(cpi_.hThread);
    return code;
}

/// The child's bits, or 0 if it did not end with EXIT_BASE in the high half.
static DWORD bits(DWORD code) {
    return (code & 0xFFFF0000u) == EXIT_BASE ? code & 0xFFFFu : 0;
}

// ------------------------------------------------------------ B1

static void test_inherit(void) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE ev = CreateEventW(&sa, TRUE, FALSE, 0);
    if (!start_child("inherit", ev)) {
        verdict("B1", 0, "CreateProcess failed");
        return;
    }
    DWORD w = WaitForSingleObject(ev, 20000);
    DWORD code = end_child(0);
    verdict("B1", w == WAIT_OBJECT_0 && code == 0x8BADF00Du, "inherited event not set or exit code changed");
    CloseHandle(ev);
}

// ------------------------------------------------------------ B2, B3, B6, B7

#define NB_MUTEX 0x01
#define NB_EVENT 0x02
#define NB_SEM 0x04
#define NB_EXISTS 0x08
#define NB_SECTION 0x10
#define NB_PROCESS 0x20
#define NB_PIPE 0x40
#define NB_CASE 0x80

static const char token_l[] = "LAUNCHER-TOKEN-1";
static const char token_g[] = "GAME-TOKEN-0002";

static void test_names(void) {
    HANDLE mx = CreateMutexW(0, TRUE, nm(L"Local\\", "mutex"));
    HANDLE ev = CreateEventW(0, TRUE, FALSE, nm(L"", "event"));
    HANDLE sem = CreateSemaphoreW(0, 2, 5, nm(L"Local\\", "sem"));
    HANDLE sec = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, nm(L"Local\\", "section"));
    char *view = sec ? (char *)MapViewOfFile(sec, FILE_MAP_ALL_ACCESS, 0, 0, 4096) : 0;
    if (view)
        cp_(view, token_l, sizeof token_l);
    static WCHAR pipe[96];
    wput(wput(pipe, L"\\\\.\\pipe\\"), nm(L"", "pipe"));
    HANDLE p = CreateNamedPipeW(pipe, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 512, 512, 0, 0);
    if (!mx || !ev || !sem || !view || p == INVALID_HANDLE_VALUE) {
        verdict("B2", 0, "setup failed");
        return;
    }
    if (!start_child("names", 0)) {
        verdict("B2", 0, "CreateProcess failed");
        return;
    }
    // The pipe: connect overlapped, so a child that never connects ends the
    // wait with its exit instead of hanging here.
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    int pipe_ok = 0;
    BOOL c = ConnectNamedPipe(p, &ov);
    DWORD e = c ? 0 : GetLastError();
    if (c || e == ERROR_PIPE_CONNECTED || e == ERROR_IO_PENDING) {
        HANDLE hs[2] = {ov.hEvent, cpi_.hProcess};
        DWORD w = e == ERROR_IO_PENDING ? WaitForMultipleObjects(2, hs, FALSE, 20000) : WAIT_OBJECT_0;
        if (w == WAIT_OBJECT_0) {
            char b[4] = {0};
            DWORD got = 0;
            OVERLAPPED o2;
            zero(&o2, sizeof o2);
            o2.hEvent = ov.hEvent;
            ResetEvent(ov.hEvent);
            if ((ReadFile(p, b, 4, &got, &o2) || GetLastError() == ERROR_IO_PENDING) &&
                GetOverlappedResult(p, &o2, &got, TRUE) && got == 4 && b[0] == 'p' && b[1] == 'i') {
                ResetEvent(ov.hEvent);
                if ((WriteFile(p, "pong", 4, &got, &o2) || GetLastError() == ERROR_IO_PENDING) &&
                    GetOverlappedResult(p, &o2, &got, TRUE) && got == 4)
                    pipe_ok = 1;
            }
        } else {
            CancelIo(p);
        }
    }
    DWORD b = bits(end_child(0));
    LONG prev = -1;
    ReleaseSemaphore(sem, 1, &prev);
    int seen = 1;
    for (unsigned i = 0; i < sizeof token_g; i++)
        seen &= view[64 + i] == token_g[i];
    verdict("B2",
          (b & (NB_MUTEX | NB_EVENT | NB_SEM | NB_EXISTS)) == (NB_MUTEX | NB_EVENT | NB_SEM | NB_EXISTS) &&
              WaitForSingleObject(ev, 0) == WAIT_OBJECT_0 && prev == 3,
          "a named mutex, event or semaphore was not shared with the child");
    verdict("B2-case", b & NB_CASE, "a name in another case was found (Windows: case-sensitive)");
    verdict("B3", (b & NB_SECTION) && seen, "the named section was not shared both ways");
    verdict("B6", (b & NB_PIPE) && pipe_ok, "the named pipe exchange failed");
    verdict("B7", b & NB_PROCESS, "the child could not open the launcher's process by id");
    CloseHandle(ov.hEvent);
    CloseHandle(p);
    UnmapViewOfFile(view);
    CloseHandle(sec);
    CloseHandle(sem);
    CloseHandle(ev);
    ReleaseMutex(mx);
    CloseHandle(mx);
}

static void child_names(void) {
    DWORD r = 0;
    HANDLE h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"Local\\", "mutex"));
    if (h && WaitForSingleObject(h, 0) == WAIT_TIMEOUT)
        r |= NB_MUTEX;
    CloseHandle(h);
    h = CreateMutexW(0, FALSE, nm(L"Local\\", "mutex"));
    if (h && GetLastError() == ERROR_ALREADY_EXISTS)
        r |= NB_EXISTS;
    CloseHandle(h);
    // Names are case-sensitive on Windows: another case of the prefix is
    // ERROR_PATH_NOT_FOUND, of the name ERROR_FILE_NOT_FOUND (probe run r2).
    {
        static WCHAR b[96];
        const WCHAR *n = nm(L"", "mutex");
        WCHAR *d = wput(b, L"Local\\");
        for (unsigned i = 0; n[i]; i++)
            *d++ = n[i] >= 'a' && n[i] <= 'z' ? (WCHAR)(n[i] - 32) : n[i];
        *d = 0;
        SetLastError(0);
        HANDLE u = OpenMutexW(SYNCHRONIZE, FALSE, b);
        DWORD eu = GetLastError();
        CloseHandle(u);
        SetLastError(0);
        HANDLE p = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"LOCAL\\", "mutex"));
        DWORD ep = GetLastError();
        CloseHandle(p);
        if (!u && eu == ERROR_FILE_NOT_FOUND && !p && ep == ERROR_PATH_NOT_FOUND)
            r |= NB_CASE;
    }
    h = OpenEventW(EVENT_MODIFY_STATE, FALSE, nm(L"Local\\", "event"));
    if (h && SetEvent(h))
        r |= NB_EVENT;
    CloseHandle(h);
    h = OpenSemaphoreW(SEMAPHORE_MODIFY_STATE, FALSE, nm(L"Local\\", "sem"));
    LONG prev = -1;
    if (h && ReleaseSemaphore(h, 1, &prev) && prev == 2)
        r |= NB_SEM;
    CloseHandle(h);
    h = OpenFileMappingW(FILE_MAP_ALL_ACCESS, FALSE, nm(L"Local\\", "section"));
    char *view = h ? (char *)MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, 4096) : 0;
    if (view) {
        int same = 1;
        for (unsigned i = 0; i < sizeof token_l; i++)
            same &= view[i] == token_l[i];
        cp_(view + 64, token_g, sizeof token_g);
        if (same)
            r |= NB_SECTION;
        UnmapViewOfFile(view);
    }
    CloseHandle(h);
    h = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, launcher_pid);
    if (h && WaitForSingleObject(h, 0) == WAIT_TIMEOUT && GetProcessId(h) == launcher_pid)
        r |= NB_PROCESS;
    CloseHandle(h);
    static WCHAR pipe[96];
    wput(wput(pipe, L"\\\\.\\pipe\\"), nm(L"", "pipe"));
    h = CreateFileW(pipe, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    if (h != INVALID_HANDLE_VALUE) {
        char b[4] = {0};
        DWORD got = 0;
        if (WriteFile(h, "ping", 4, &got, 0) && ReadFile(h, b, 4, &got, 0) && got == 4 && b[0] == 'p' && b[1] == 'o')
            r |= NB_PIPE;
        CloseHandle(h);
    }
    ExitProcess(EXIT_BASE | r);
}

// ------------------------------------------------------------ B4

#define WB_FIND 0x01
#define WB_COPYDATA 0x02
#define WB_BACK 0x04
#define WB_HELLO 0x08

static const char payload[] = "hello-launch";
static int got_copydata, got_post, sent_back;

static LRESULT CALLBACK launcher_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        COPYDATASTRUCT *cds = (COPYDATASTRUCT *)lp;
        int same = cds->dwData == 0x1234 && cds->cbData == sizeof payload && cds->lpData;
        for (unsigned i = 0; same && i < sizeof payload; i++)
            same &= ((const char *)cds->lpData)[i] == payload[i];
        DWORD pid = 0;
        GetWindowThreadProcessId((HWND)wp, &pid);
        got_copydata = same && pid != self_pid && pid != 0;
        return 0x4c50;
    }
    if (msg == WM_L_POST) {
        got_post = wp == 7 && lp == 9;
        return 0;
    }
    if (msg == WM_L_HELLO) {
        sent_back = SendMessageW((HWND)wp, WM_L_BACK, 5, 6) == 99;
        return 77;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static int back_seen;
static LRESULT CALLBACK game_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_L_BACK) {
        back_seen = wp == 5 && lp == 6;
        return 99;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static HWND make_window(const WCHAR *cls, WNDPROC proc) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = cls;
    if (!RegisterClassExW(&wc))
        return 0;
    return CreateWindowExW(0, cls, cls, WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, 0, 0, GetModuleHandleW(0), 0);
}

static void test_window(void) {
    HWND w = make_window(nm(L"", "launcher"), launcher_proc);
    if (!w || !start_child("window", 0)) {
        const char *why = w ? "CreateProcess failed" : "this process could not create a window";
        verdict("B4-find", 0, why);
        verdict("B4-copydata", 0, why);
        verdict("B4-post", 0, why);
        verdict("B4-nested", 0, why);
        return;
    }
    DWORD b = bits(end_child(1));
    MSG m;
    while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
        DispatchMessageW(&m);
    verdict("B4-find", b & WB_FIND, "FindWindow in the child did not find the launcher's window");
    verdict("B4-copydata", (b & WB_COPYDATA) && got_copydata, "WM_COPYDATA did not arrive intact");
    verdict("B4-post", got_post, "the posted message did not arrive");
    verdict("B4-nested", (b & WB_BACK) && (b & WB_HELLO) && sent_back,
          "the send back to a child waiting in SendMessage failed");
    DestroyWindow(w);
    UnregisterClassW(nm(L"", "launcher"), GetModuleHandleW(0));
}

static void child_window(void) {
    DWORD r = 0;
    HWND l = FindWindowW(nm(L"", "launcher"), 0);
    DWORD pid = 0;
    if (l)
        GetWindowThreadProcessId(l, &pid);
    if (l && pid == launcher_pid)
        r |= WB_FIND;
    HWND g = make_window(nm(L"", "game"), game_proc);
    if (l && g) {
        if (SendMessageW(l, WM_L_HELLO, (WPARAM)g, 0) == 77)
            r |= WB_HELLO;
        if (back_seen)
            r |= WB_BACK;
        COPYDATASTRUCT cds = {0x1234, sizeof payload, (void *)payload};
        if (SendMessageW(l, WM_COPYDATA, (WPARAM)g, (LPARAM)&cds) == 0x4c50)
            r |= WB_COPYDATA;
        PostMessageW(l, WM_L_POST, 7, 9);
    }
    if (g)
        DestroyWindow(g);
    ExitProcess(EXIT_BASE | r);
}

// ------------------------------------------------------------ B5

#define SB_EXISTS 0x01
#define SB_FOUND 0x02
#define SB_HANDED 0x04

static const char second_args[] = "open fileB.txt";
static int handed_over;

static LRESULT CALLBACK single_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        COPYDATASTRUCT *cds = (COPYDATASTRUCT *)lp;
        int same = cds->dwData == 0x5eed && cds->cbData == sizeof second_args && cds->lpData;
        for (unsigned i = 0; same && i < sizeof second_args; i++)
            same &= ((const char *)cds->lpData)[i] == second_args[i];
        handed_over = same;
        return 1;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void test_single(void) {
    HANDLE mx = CreateMutexW(0, FALSE, nm(L"Local\\", "single"));
    HWND w = make_window(nm(L"", "single"), single_proc);
    if (!mx || !w || !start_child("second", 0)) {
        verdict("B5", 0, w ? "setup or CreateProcess failed" : "this process could not create a window");
        return;
    }
    DWORD b = bits(end_child(1));
    verdict("B5", (b & (SB_EXISTS | SB_FOUND | SB_HANDED)) == (SB_EXISTS | SB_FOUND | SB_HANDED) && handed_over,
          "the second copy did not hand over to the first");
    DestroyWindow(w);
    UnregisterClassW(nm(L"", "single"), GetModuleHandleW(0));
    CloseHandle(mx);
}

static void child_second(void) {
    DWORD r = 0;
    HANDLE mx = CreateMutexW(0, FALSE, nm(L"Local\\", "single"));
    if (mx && GetLastError() == ERROR_ALREADY_EXISTS)
        r |= SB_EXISTS;
    HWND first = FindWindowW(nm(L"", "single"), 0);
    if (first)
        r |= SB_FOUND;
    COPYDATASTRUCT cds = {0x5eed, sizeof second_args, (void *)second_args};
    if (first && SendMessageW(first, WM_COPYDATA, 0, (LPARAM)&cds) == 1)
        r |= SB_HANDED;
    ExitProcess(EXIT_BASE | r);
}

// ------------------------------------------------------------ entry

static HANDLE child_args(int at) {
    const WCHAR *cl = GetCommandLineW();
    int k = at;
    launcher_pid = (DWORD)arg_num(k);
    while (cl[k] == ' ')
        k++;
    while (cl[k] >= '0' && cl[k] <= '9')
        k++;
    return (HANDLE)(ULONG_PTR)arg_num(k);
}

void entry(void) {
    user32_ = LoadLibraryW(L"user32.dll");
    self_pid = GetCurrentProcessId();
    int at;
    if ((at = arg_at("inherit"))) {
        HANDLE h = child_args(at);
        SetEvent(h);
        ExitProcess(0x8BADF00Du);
    }
    if ((at = arg_at("names"))) {
        child_args(at);
        child_names();
    }
    if ((at = arg_at("window"))) {
        child_args(at);
        child_window();
    }
    if ((at = arg_at("second"))) {
        child_args(at);
        child_second();
    }
    launcher_pid = self_pid;
    test_inherit();
    test_names();
    test_window();
    test_single();
    out(failures ? "m9 launcher: fail\n" : "m9 launcher: pass\n");
    ExitProcess((UINT)failures);
}
