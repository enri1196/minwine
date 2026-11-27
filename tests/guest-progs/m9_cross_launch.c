// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// Launcher plan phase 3b (docs/launcher-plan.md, D421, D426): what two
// independently started programs of one user session share. The conformance
// case starts this program twice in one prefix (`second-launch`, D426):
//
//   first   makes a mutex, events, a section (holding its process id) and
//           a window, then waits (pumping messages) until the second is done;
//   second  finds them by name and acts on them, then signals "done".
//
// With no arguments (the native run) the program is the first and starts the
// second itself, as a child that inherits nothing: on Windows that reaches
// the same session namespace as a separate launch.
//
// One line per check; the first's ids and the second's differ:
//   check X-mutex     the first's mutex exists for the second (183)
//   check X-event     the second sets the first's event by name
//   check X-section   the second reads the first's token and process id
//   check X-process   the second opens the first's process by that id
//   check X-find      the second finds the first's window by class
//   check X-copydata  the first receives the second's WM_COPYDATA intact
//   check X-back      the first sees the second's write into the section
// Each role exits with its failure count.

#include "m9probe.h"

static HMODULE user32_;
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define FindWindowW(...) UF(FindWindowW)(__VA_ARGS__)
#define SendMessageTimeoutW(...) UF(SendMessageTimeoutW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)

#define N_MUTEX L"Local\\mwx-mutex"
#define N_READY L"Local\\mwx-ready"
#define N_DONE L"Local\\mwx-done"
#define N_SECTION L"Local\\mwx-section"
#define CLASS L"mwx-first-window"

static const char token_first[] = "FIRST-TOKEN";
static const char token_second[] = "SECOND-TOKEN";
static const char payload[] = "from-the-second";
static int failures, got_copydata;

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

static LRESULT CALLBACK first_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        COPYDATASTRUCT *cds = (COPYDATASTRUCT *)lp;
        int same = cds->dwData == 0x5eed && cds->cbData == sizeof payload && cds->lpData;
        for (unsigned i = 0; same && i < sizeof payload; i++)
            same &= ((const char *)cds->lpData)[i] == payload[i];
        got_copydata = same;
        return 1;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

/// The second role, started natively as a child of the first.
static HANDLE spawn_second(void) {
    static WCHAR path[MAX_PATH];
    static WCHAR cmd[MAX_PATH + 16];
    GetModuleFileNameW(0, path, MAX_PATH);
    WCHAR *d = cmd;
    *d++ = '"';
    d = wput(d, path);
    *d++ = '"';
    wput(d, L" second");
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    if (!CreateProcessW(path, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi))
        return 0;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

static void first(int spawn) {
    HANDLE mx = CreateMutexW(0, TRUE, N_MUTEX);
    HANDLE ready = CreateEventW(0, TRUE, FALSE, N_READY);
    HANDLE done = CreateEventW(0, TRUE, FALSE, N_DONE);
    HANDLE sec = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, N_SECTION);
    char *view = sec ? (char *)MapViewOfFile(sec, FILE_MAP_ALL_ACCESS, 0, 0, 4096) : 0;
    if (!mx || !ready || !done || !view) {
        verdict("X-back", 0, "setup failed");
        return;
    }
    cp_(view, token_first, sizeof token_first);
    *(DWORD *)(view + 32) = GetCurrentProcessId();
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = first_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = CLASS;
    HWND w = RegisterClassExW(&wc) ? CreateWindowExW(0, CLASS, CLASS, WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, 0, 0,
                                                     GetModuleHandleW(0), 0)
                                   : 0;
    // Everything is in place: the second may start acting.
    SetEvent(ready);
    HANDLE child = spawn ? spawn_second() : 0;
    // Wait for "done", pumping the window's messages.
    DWORD until = GetTickCount() + 60000;
    for (;;) {
        DWORD now = GetTickCount();
        DWORD r = MsgWaitForMultipleObjects(1, &done, FALSE, now < until ? until - now : 0, QS_ALLINPUT);
        if (r != WAIT_OBJECT_0 + 1)
            break;
        MSG m;
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
    }
    int same = 1;
    for (unsigned i = 0; i < sizeof token_second; i++)
        same &= view[64 + i] == token_second[i];
    verdict("X-back", same, "the second's write into the section is not seen");
    verdict("X-copydata", got_copydata, "the second's WM_COPYDATA did not arrive");
    if (child) {
        DWORD code = 0;
        WaitForSingleObject(child, 30000);
        GetExitCodeProcess(child, &code);
        failures += (int)code;
        CloseHandle(child);
    }
    if (w)
        DestroyWindow(w);
}

/// Open `name` with `open`, retrying while the first has not made it yet.
#define RETRY(expr)                                                                                                    \
    ({                                                                                                                 \
        HANDLE h_ = 0;                                                                                                 \
        for (int t_ = 0; t_ < 400 && !(h_ = (expr)); t_++)                                                             \
            Sleep(50);                                                                                                 \
        h_;                                                                                                            \
    })

static void second(void) {
    HANDLE ready = RETRY(OpenEventW(SYNCHRONIZE, FALSE, N_READY));
    if (!ready || WaitForSingleObject(ready, 20000) != WAIT_OBJECT_0) {
        verdict("X-mutex", 0, "the first's ready event was never found");
        return;
    }
    SetLastError(0);
    HANDLE mx = CreateMutexW(0, FALSE, N_MUTEX);
    verdict("X-mutex", mx && GetLastError() == ERROR_ALREADY_EXISTS, "the first's mutex is not seen");
    CloseHandle(mx);
    HANDLE sec = OpenFileMappingW(FILE_MAP_ALL_ACCESS, FALSE, N_SECTION);
    char *view = sec ? (char *)MapViewOfFile(sec, FILE_MAP_ALL_ACCESS, 0, 0, 4096) : 0;
    int same = view != 0;
    for (unsigned i = 0; view && i < sizeof token_first; i++)
        same &= view[i] == token_first[i];
    DWORD first_pid = view ? *(DWORD *)(view + 32) : 0;
    verdict("X-section", same && first_pid != 0, "the first's section is not seen");
    if (view)
        cp_(view + 64, token_second, sizeof token_second);
    HANDLE p = first_pid ? OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, first_pid) : 0;
    verdict("X-process", p && WaitForSingleObject(p, 0) == WAIT_TIMEOUT && GetProcessId(p) == first_pid,
            "the first's process cannot be opened by its id");
    CloseHandle(p);
    HWND w = FindWindowW(CLASS, 0);
    verdict("X-find", w != 0, "the first's window is not found");
    COPYDATASTRUCT cds = {0x5eed, sizeof payload, (void *)payload};
    DWORD_PTR res = 0;
    if (w)
        SendMessageTimeoutW(w, WM_COPYDATA, 0, (LPARAM)&cds, SMTO_ABORTIFHUNG, 5000, &res);
    HANDLE done = OpenEventW(EVENT_MODIFY_STATE, FALSE, N_DONE);
    verdict("X-event", done && SetEvent(done), "the first's done event cannot be set by name");
    CloseHandle(done);
}

void entry(void) {
    user32_ = LoadLibraryW(L"user32.dll");
    if (arg_at("second"))
        second();
    else
        first(!arg_at("first"));
    out(failures ? "m9 cross launch: fail\n" : "m9 cross launch: pass\n");
    ExitProcess((UINT)failures);
}
