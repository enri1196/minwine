// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// Launcher plan phase 1 (docs/launcher-plan.md): an observation-only probe of
// what a game launcher and its game do with each other, on native Windows and
// under minwine. The program is its own launcher: run with no arguments it
// starts copies of itself in a role ("<role> <launcher pid> <handle>") and
// prints their lines after each exits. No verdict and no golden: every line
// is "observe <name> <value...>" and the program exits 0. Process ids print as
// relations ("parent", "child", "self"), window handles as relations, object
// names never.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// - inherit (B1): an inherited event and the child's exit code;
// - names (B2, B3, B7): named mutex, event, semaphore and section created here
//   and opened by name in the child, with bare, Local\ and Global\ prefixes
//   and a different case; OpenProcess on the launcher by id;
// - window (B4): the child finds this process's window by class and title,
//   sends WM_COPYDATA, a sent and a posted message and a registered broadcast;
//   the launcher finds the child's window and sends back while the child is
//   blocked in its own send;
// - single (B5): a second copy finds the first through a named mutex and its
//   window and hands over its command line with WM_COPYDATA;
// - hung (phase 4 step 5): the child sends with SendMessageTimeout to a
//   launcher window whose thread stops reading messages for 7 s, with and
//   without SMTO_ABORTIFHUNG, before and after the 5 s that make a thread
//   hung; which timed-out sends the window procedure still gets later; the
//   last error of a broadcast post from the launcher and from the child.
//   Times print as "fast" (under 250 ms), "timeout" (within 400 ms of the
//   timeout) or milliseconds.
// The child's standard output is an inherited pipe, read by the launcher
// after the child exits, so the lines stay in a fixed order.

#include "m9probe.h"

static HMODULE user32_;
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define UnregisterClassW(...) UF(UnregisterClassW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)
#define FindWindowW(...) UF(FindWindowW)(__VA_ARGS__)
#define FindWindowExW(...) UF(FindWindowExW)(__VA_ARGS__)
#define EnumWindows(...) UF(EnumWindows)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define GetClassNameW(...) UF(GetClassNameW)(__VA_ARGS__)
#define GetWindowTextW(...) UF(GetWindowTextW)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define SendMessageTimeoutW(...) UF(SendMessageTimeoutW)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define TranslateMessage(...) UF(TranslateMessage)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define RegisterWindowMessageW(...) UF(RegisterWindowMessageW)(__VA_ARGS__)
#define InSendMessage(...) UF(InSendMessage)(__VA_ARGS__)
#define IsHungAppWindow(...) UF(IsHungAppWindow)(__VA_ARGS__)
#define SendNotifyMessageW(...) UF(SendNotifyMessageW)(__VA_ARGS__)
#define GetMessageW(...) UF(GetMessageW)(__VA_ARGS__)
#define PostThreadMessageW(...) UF(PostThreadMessageW)(__VA_ARGS__)

#define EXIT_INHERIT 0x4c500001u
#define EXIT_NAMES 0x4c500002u
#define EXIT_WINDOW 0x4c500003u
#define EXIT_SECOND 0x4c500004u
#define EXIT_SECOND_FIRST 0x4c500005u
#define EXIT_HUNG 0x4c500006u

#define WM_PROBE_POST (WM_APP + 1)
#define WM_PROBE_SENT (WM_APP + 2)
#define WM_PROBE_HELLO (WM_APP + 3)
#define WM_PROBE_BACK (WM_APP + 4)
#define WM_PROBE_SLOW (WM_APP + 5)

static DWORD self_pid, launcher_pid, child_pid;
static int is_child;

static const char *pid_rel(DWORD v) {
    if (v == 0)
        return "zero";
    if (v == self_pid)
        return "self";
    if (is_child && v == launcher_pid)
        return "parent";
    if (!is_child && child_pid && v == child_pid)
        return "child";
    return "other";
}

// ------------------------------------------------------------ names

static WCHAR nbufs_[8][96];
static unsigned nnext2_;

/// "<prefix>mwlp-<launcher pid>-<suffix>"
static const WCHAR *nm(const WCHAR *prefix, const char *suffix) {
    WCHAR *b = nbufs_[nnext2_++ & 7];
    WCHAR *d = wput(b, prefix);
    d = wput(d, L"mwlp-");
    d = wnum(d, launcher_pid);
    *d++ = '-';
    while (*suffix)
        *d++ = (WCHAR)*suffix++;
    *d = 0;
    return b;
}

/// The same name with its letters in upper case.
static const WCHAR *upper(const WCHAR *s) {
    WCHAR *b = nbufs_[nnext2_++ & 7];
    unsigned i = 0;
    for (; s[i]; i++)
        b[i] = s[i] >= 'a' && s[i] <= 'z' ? (WCHAR)(s[i] - 32) : s[i];
    b[i] = 0;
    return b;
}

// ------------------------------------------------------------ children

static PROCESS_INFORMATION cpi_;
static HANDLE cout_;

/// Start "<exe> <role> <launcher pid> <handle>" with its standard output
/// on an inherited pipe this process reads in `end_child`.
static int start_child(const char *role, HANDLE extra) {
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
    d = wnum(d, (unsigned long long)(ULONG_PTR)extra);
    *d = 0;

    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE r = 0, w = 0;
    if (!CreatePipe(&r, &w, &sa, 65536)) {
        obs("child-pipe-error", "", GetLastError());
        return 0;
    }
    SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = w;
    si.hStdError = w;
    zero(&cpi_, sizeof cpi_);
    SetLastError(0);
    BOOL ok = CreateProcessW(path, cmd, 0, 0, TRUE, 0, 0, 0, &si, &cpi_);
    obs2("child-created", "", ok, GetLastError());
    CloseHandle(w);
    if (!ok) {
        CloseHandle(r);
        return 0;
    }
    cout_ = r;
    child_pid = cpi_.dwProcessId;
    return 1;
}

/// Wait for the child (pumping messages when `pump`), copy its output to
/// ours, print its exit code against `expected`.
static void end_child(int pump, DWORD expected) {
    if (!cpi_.hProcess)
        return;
    DWORD w;
    if (pump) {
        DWORD until = GetTickCount() + 30000;
        for (;;) {
            DWORD now = GetTickCount();
            DWORD left = now < until ? until - now : 0;
            w = MsgWaitForMultipleObjects(1, &cpi_.hProcess, FALSE, left, QS_ALLINPUT);
            if (w != WAIT_OBJECT_0 + 1)
                break;
            MSG m;
            while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    } else {
        w = WaitForSingleObject(cpi_.hProcess, 30000);
    }
    if (w != WAIT_OBJECT_0) {
        obs("child-wait", "", w);
        TerminateProcess(cpi_.hProcess, 1);
        WaitForSingleObject(cpi_.hProcess, 5000);
    }
    static char b[16384];
    DWORD got = 0, total = 0;
    while (total < sizeof b && ReadFile(cout_, b + total, sizeof b - total, &got, 0) && got)
        total += got;
    out_n(b, total);
    DWORD code = 0;
    GetExitCodeProcess(cpi_.hProcess, &code);
    head("child-exit", "");
    hex(code);
    out(code == expected ? " expected\n" : " other\n");
    CloseHandle(cout_);
    CloseHandle(cpi_.hProcess);
    CloseHandle(cpi_.hThread);
    zero(&cpi_, sizeof cpi_);
    cout_ = 0;
    child_pid = 0;
}

// ------------------------------------------------------------ B1 inherit

static void family_inherit(void) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE ev = CreateEventW(&sa, TRUE, FALSE, 0);
    if (!start_child("inherit", ev))
        return;
    obs("inherited-event-set", "", WaitForSingleObject(ev, 20000));
    end_child(0, EXIT_INHERIT);
    CloseHandle(ev);
}

static void child_inherit(HANDLE h) {
    RE("inherit", "set-event", SetEvent(h));
    ExitProcess(EXIT_INHERIT);
}

// ------------------------------------------------------------ B2, B3, B7 names

static const char token_launcher[] = "LAUNCHER-TOKEN-1";
static const char token_game[] = "GAME-TOKEN-0002";

static void family_names(void) {
    RE("names", "mutex-create", CreateMutexW(0, TRUE, nm(L"Local\\", "mutex")) != 0);
    HANDLE mx = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"Local\\", "mutex"));
    RE("names", "event-create", CreateEventW(0, TRUE, FALSE, nm(L"", "event")) != 0);
    HANDLE ev = OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, FALSE, nm(L"", "event"));
    HANDLE sem = CreateSemaphoreW(0, 2, 5, nm(L"Local\\", "sem"));
    obs2("names", "semaphore-create", sem != 0, GetLastError());
    HANDLE sec = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, nm(L"Local\\", "section"));
    obs2("names", "section-create", sec != 0, GetLastError());
    char *view = sec ? (char *)MapViewOfFile(sec, FILE_MAP_ALL_ACCESS, 0, 0, 4096) : 0;
    obs("names", "section-view", view != 0);
    if (view)
        cp_(view, token_launcher, sizeof token_launcher);

    if (!start_child("names", 0))
        return;
    end_child(0, EXIT_NAMES);

    obs("names", "event-after-child", ev ? WaitForSingleObject(ev, 0) : -1);
    LONG prev = -1;
    RE("names", "semaphore-release-after-child", ReleaseSemaphore(sem, 1, &prev));
    obs("names", "semaphore-previous-after-child", prev);
    int same = view != 0;
    for (unsigned i = 0; view && i < sizeof token_game; i++)
        same &= view[64 + i] == token_game[i];
    obs_s("names", "section-game-write", same ? "seen" : "not-seen");
    if (view)
        UnmapViewOfFile(view);
    CloseHandle(sec);
    CloseHandle(sem);
    CloseHandle(ev);
    ReleaseMutex(mx);
    CloseHandle(mx);
}

static void open_report(const char *what, HANDLE h) {
    head("names-child", what);
    dec(h != 0);
    out(" ");
    dec(GetLastError());
    out("\n");
}

static void child_names(void) {
    HANDLE h;
    // Mutex: owned by the launcher, so a zero wait times out.
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"Local\\", "mutex"));
    open_report("mutex-open-local", h);
    obs("names-child", "mutex-wait0", h ? WaitForSingleObject(h, 0) : -1);
    CloseHandle(h);
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"", "mutex"));
    open_report("mutex-open-bare", h);
    CloseHandle(h);
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"Global\\", "mutex"));
    open_report("mutex-open-global", h);
    CloseHandle(h);
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, upper(nm(L"Local\\", "mutex")));
    open_report("mutex-open-upper-case", h);
    CloseHandle(h);
    // Run r1 showed the line above fails with 3 on Windows; these separate the
    // prefix from the name (docs/launcher-plan.md §6.2).
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"LOCAL\\", "mutex"));
    open_report("mutex-open-upper-prefix", h);
    CloseHandle(h);
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"local\\", "mutex"));
    open_report("mutex-open-lower-prefix", h);
    CloseHandle(h);
    {
        // "Local\" then the name in upper case.
        WCHAR *b = nbufs_[nnext2_++ & 7];
        WCHAR *d = wput(b, L"Local\\");
        wput(d, upper(nm(L"", "mutex")));
        SetLastError(0);
        h = OpenMutexW(SYNCHRONIZE, FALSE, b);
        open_report("mutex-open-upper-name", h);
        CloseHandle(h);
    }
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, upper(nm(L"", "mutex")));
    open_report("mutex-open-upper-bare", h);
    CloseHandle(h);
    SetLastError(0);
    h = OpenEventW(SYNCHRONIZE, FALSE, upper(nm(L"", "event")));
    open_report("event-open-upper-bare", h);
    CloseHandle(h);
    SetLastError(0);
    h = OpenFileMappingW(FILE_MAP_READ, FALSE, upper(nm(L"", "section")));
    open_report("section-open-upper-bare", h);
    CloseHandle(h);
    SetLastError(0);
    h = CreateMutexW(0, FALSE, nm(L"Local\\", "mutex"));
    open_report("mutex-create-existing", h);
    CloseHandle(h);
    SetLastError(0);
    h = OpenMutexW(SYNCHRONIZE, FALSE, nm(L"Local\\", "absent"));
    open_report("mutex-open-absent", h);

    // Event, created with a bare name, opened with Local\.
    SetLastError(0);
    h = OpenEventW(EVENT_MODIFY_STATE, FALSE, nm(L"Local\\", "event"));
    open_report("event-open-local", h);
    RE("names-child", "event-set", SetEvent(h));
    CloseHandle(h);
    // Wrong type under the same name.
    SetLastError(0);
    h = OpenSemaphoreW(SEMAPHORE_MODIFY_STATE, FALSE, nm(L"", "event"));
    open_report("event-open-as-semaphore", h);
    CloseHandle(h);

    // Semaphore.
    SetLastError(0);
    h = OpenSemaphoreW(SEMAPHORE_MODIFY_STATE, FALSE, nm(L"Local\\", "sem"));
    open_report("semaphore-open", h);
    LONG prev = -1;
    RE("names-child", "semaphore-release", ReleaseSemaphore(h, 1, &prev));
    obs("names-child", "semaphore-previous", prev);
    CloseHandle(h);

    // Section: read the launcher's token, write ours.
    SetLastError(0);
    h = OpenFileMappingW(FILE_MAP_ALL_ACCESS, FALSE, nm(L"Local\\", "section"));
    open_report("section-open", h);
    char *view = h ? (char *)MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, 4096) : 0;
    obs("names-child", "section-view", view != 0);
    int same = view != 0;
    for (unsigned i = 0; view && i < sizeof token_launcher; i++)
        same &= view[i] == token_launcher[i];
    obs_s("names-child", "section-launcher-token", same ? "seen" : "not-seen");
    if (view) {
        cp_(view + 64, token_game, sizeof token_game);
        UnmapViewOfFile(view);
    }
    CloseHandle(h);
    SetLastError(0);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, nm(L"Local\\", "section"));
    open_report("section-create-existing", h);
    CloseHandle(h);

    // The launcher's process, by id.
    SetLastError(0);
    h = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, launcher_pid);
    open_report("process-open-launcher", h);
    obs("names-child", "process-launcher-wait0", h ? WaitForSingleObject(h, 0) : -1);
    obs_s("names-child", "process-launcher-id", pid_rel(h ? GetProcessId(h) : 0));
    CloseHandle(h);
    ExitProcess(EXIT_NAMES);
}

// ------------------------------------------------------------ B4 window

static HWND lwnd_;     // the launcher's window, in the launcher
static HWND gwnd_;     // the child's window, in the child
static UINT bcast_;    // RegisterWindowMessageW of the broadcast name
static int bcast_seen_, post_seen_;
static unsigned long long post_args_;

static const char copy_payload[] = "hello-launch";

static void copydata_report(const char *who, WPARAM wp, COPYDATASTRUCT *cds) {
    head(who, "copydata");
    out(numx(cds->dwData));
    out(" ");
    dec(cds->cbData);
    int same = cds->lpData != 0 && cds->cbData == sizeof copy_payload;
    for (unsigned i = 0; same && i < sizeof copy_payload; i++)
        same &= ((const char *)cds->lpData)[i] == copy_payload[i];
    out(same ? " match" : " differ");
    DWORD pid = 0;
    GetWindowThreadProcessId((HWND)wp, &pid);
    out(" sender-window-");
    out(IsWindow((HWND)wp) ? pid_rel(pid) : "invalid");
    out(" in-send=");
    dec(InSendMessage());
    out("\n");
}

static LRESULT CALLBACK launcher_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        copydata_report("window", wp, (COPYDATASTRUCT *)lp);
        return 0x4c50;
    }
    if (msg == WM_PROBE_SENT) {
        obs2("window", "sent-args", (long long)wp, (long long)lp);
        return (LRESULT)(wp + lp);
    }
    if (msg == WM_PROBE_POST) {
        post_seen_++;
        post_args_ = (unsigned long long)wp * 1000 + (unsigned long long)lp;
        return 0;
    }
    if (msg == WM_PROBE_HELLO) {
        // The child is blocked in SendMessage to us: find its window and
        // send back to it.
        HWND g = (HWND)wp;
        HWND f = FindWindowW(nm(L"", "game-class"), 0);
        obs_s("window", "find-game-class", f == 0 ? "none" : f == g ? "same" : "other");
        DWORD pid = 0;
        DWORD tid = GetWindowThreadProcessId(g, &pid);
        obs_s("window", "game-window-process", pid_rel(pid));
        obs("window", "game-window-thread-nonzero", tid != 0);
        SetLastError(0);
        LRESULT r = SendMessageW(g, WM_PROBE_BACK, 5, 6);
        obs2("window", "send-back-result", (long long)r, GetLastError());
        return 77;
    }
    if (bcast_ && msg == bcast_) {
        bcast_seen_++;
        return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static LRESULT CALLBACK game_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_PROBE_BACK) {
        head("window-child", "back");
        dec((long long)wp);
        out(" ");
        dec((long long)lp);
        out(" in-send=");
        dec(InSendMessage());
        out("\n");
        return 99;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static HWND make_window(const WCHAR *cls, const WCHAR *title, WNDPROC proc) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = cls;
    if (!RegisterClassExW(&wc))
        return 0;
    // Top-level, never shown: FindWindow and EnumWindows still see it.
    return CreateWindowExW(0, cls, title, WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, 0, 0, GetModuleHandleW(0), 0);
}

static unsigned enum_count_;
static const WCHAR *enum_class_;
static BOOL CALLBACK count_class(HWND h, LPARAM lp) {
    (void)lp;
    static WCHAR c[96];
    if (GetClassNameW(h, c, 96) && weq(c, enum_class_))
        enum_count_++;
    return TRUE;
}

static void family_window(void) {
    bcast_ = RegisterWindowMessageW(nm(L"", "broadcast"));
    obs("window", "registered-message-nonzero", bcast_ >= 0xC000);
    lwnd_ = make_window(nm(L"", "launcher-class"), nm(L"", "launcher-title"), launcher_proc);
    obs("window", "created", lwnd_ != 0);
    if (!lwnd_)
        return;
    if (!start_child("window", 0))
        return;
    end_child(1, EXIT_WINDOW);
    // Posted and broadcast messages the child left in the queue.
    MSG m;
    while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
        DispatchMessageW(&m);
    obs("window", "post-seen", post_seen_);
    obs("window", "post-args", (long long)post_args_);
    obs("window", "broadcast-seen", bcast_seen_);
    DestroyWindow(lwnd_);
    UnregisterClassW(nm(L"", "launcher-class"), GetModuleHandleW(0));
}

static void child_window(void) {
    HWND byc = FindWindowW(nm(L"", "launcher-class"), 0);
    HWND byt = FindWindowW(0, nm(L"", "launcher-title"));
    HWND byx = FindWindowExW(0, 0, nm(L"", "launcher-class"), nm(L"", "launcher-title"));
    obs("window-child", "find-by-class", byc != 0);
    obs_s("window-child", "find-by-title", byt == 0 ? "none" : byt == byc ? "same" : "other");
    obs_s("window-child", "find-ex", byx == 0 ? "none" : byx == byc ? "same" : "other");
    obs("window-child", "is-window", IsWindow(byc));
    DWORD pid = 0;
    GetWindowThreadProcessId(byc, &pid);
    obs_s("window-child", "launcher-window-process", pid_rel(pid));
    static WCHAR t[96];
    SetLastError(0);
    int n = GetWindowTextW(byc, t, 96);
    obs_s("window-child", "launcher-title", n > 0 && weq(t, nm(L"", "launcher-title")) ? "match" : "differ");
    n = GetClassNameW(byc, t, 96);
    obs_s("window-child", "launcher-class", n > 0 && weq(t, nm(L"", "launcher-class")) ? "match" : "differ");
    enum_class_ = nm(L"", "launcher-class");
    enum_count_ = 0;
    EnumWindows(count_class, 0);
    obs("window-child", "enum-launcher-windows", enum_count_);

    gwnd_ = make_window(nm(L"", "game-class"), nm(L"", "game-title"), game_proc);
    obs("window-child", "created", gwnd_ != 0);

    // While this thread waits in SendMessage, the launcher sends back to us.
    SetLastError(0);
    LRESULT r = SendMessageW(byc, WM_PROBE_HELLO, (WPARAM)gwnd_, 0);
    obs2("window-child", "hello-result", (long long)r, GetLastError());

    COPYDATASTRUCT cds = {0x1234, sizeof copy_payload, (void *)copy_payload};
    SetLastError(0);
    r = SendMessageW(byc, WM_COPYDATA, (WPARAM)gwnd_, (LPARAM)&cds);
    obs2("window-child", "copydata-result", (long long)r, GetLastError());

    DWORD_PTR res = 0;
    SetLastError(0);
    LRESULT ok = SendMessageTimeoutW(byc, WM_PROBE_SENT, 40, 2, SMTO_ABORTIFHUNG, 5000, &res);
    obs2("window-child", "sent-timeout", (long long)ok, GetLastError());
    obs("window-child", "sent-result", (long long)res);

    RE("window-child", "post", PostMessageW(byc, WM_PROBE_POST, 7, 9));
    UINT b = RegisterWindowMessageW(nm(L"", "broadcast"));
    RE("window-child", "broadcast-post", PostMessageW(HWND_BROADCAST, b, 0, 0));

    DestroyWindow(gwnd_);
    ExitProcess(EXIT_WINDOW);
}

// ------------------------------------------------------------ hung receiver

#define HUNG_STALL_MS 7000

static HWND hwnd_hung_;
static HANDLE hung_ready_, hung_stall_;
static unsigned hung_late_mask_; // bit n: WM_PROBE_SLOW with wParam n reached the procedure
static int hung_late_count_;

static LRESULT CALLBACK hung_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_PROBE_SLOW) {
        if (wp < 32)
            hung_late_mask_ |= 1u << wp;
        hung_late_count_++;
        return (LRESULT)(wp + 100);
    }
    return DefWindowProcW(h, msg, wp, lp);
}

/// The window's thread: it reads messages until the child sets the stall
/// event, then reads none for HUNG_STALL_MS, then reads them until WM_QUIT.
static DWORD WINAPI hung_thread(void *arg) {
    (void)arg;
    hwnd_hung_ = make_window(nm(L"", "hung-class"), nm(L"", "hung-title"), hung_proc);
    SetEvent(hung_ready_);
    MSG m;
    for (;;) {
        DWORD r = MsgWaitForMultipleObjects(1, &hung_stall_, FALSE, 30000, QS_ALLINPUT);
        if (r == WAIT_OBJECT_0)
            break;
        if (r != WAIT_OBJECT_0 + 1)
            return 1;
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
    }
    Sleep(HUNG_STALL_MS);
    while (GetMessageW(&m, 0, 0, 0) > 0)
        DispatchMessageW(&m);
    return 0;
}

static void elapsed(const char *a, const char *b, DWORD ms, DWORD timeout) {
    head(a, b);
    if (ms < 250)
        out("fast");
    else if (timeout && ms + 400 > timeout && ms < timeout + 400)
        out("timeout");
    else
        dec(ms);
    out("\n");
}

static void family_hung(void) {
    UINT b = RegisterWindowMessageW(nm(L"", "broadcast"));
    RE("hung", "broadcast-post", PostMessageW(HWND_BROADCAST, b, 0, 0));
    RK("hung", "broadcast-post-preset", PostMessageW(HWND_BROADCAST, b, 0, 0));
    RK("hung", "broadcast-notify-preset", SendNotifyMessageW(HWND_BROADCAST, b, 0, 0));
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    hung_ready_ = CreateEventW(0, TRUE, FALSE, 0);
    hung_stall_ = CreateEventW(&sa, TRUE, FALSE, 0);
    DWORD tid = 0;
    HANDLE t = CreateThread(0, 0, hung_thread, 0, 0, &tid);
    if (!t || WaitForSingleObject(hung_ready_, 10000) != WAIT_OBJECT_0 || !hwnd_hung_) {
        obs("hung", "window", 0);
        return;
    }
    obs("hung", "window", 1);
    if (!start_child("hung", hung_stall_))
        return;
    end_child(1, EXIT_HUNG);
    // The window's thread reads again by now: let it take what is left.
    Sleep(500);
    PostThreadMessageW(tid, WM_QUIT, 0, 0);
    WaitForSingleObject(t, 10000);
    obs("hung", "late-count", hung_late_count_);
    obs_hex("hung", "late-mask", hung_late_mask_);
    CloseHandle(t);
    DestroyWindow(hwnd_hung_);
}

/// One SendMessageTimeout of WM_PROBE_SLOW with wParam `n`: the result, the
/// last error, the value and the time it took.
static void hung_send(const char *name, unsigned n, UINT flags, UINT timeout, HWND w) {
    DWORD_PTR res = 0xdead;
    SetLastError(0);
    DWORD t0 = GetTickCount();
    LRESULT ok = SendMessageTimeoutW(w, WM_PROBE_SLOW, n, 0, flags, timeout, &res);
    DWORD dt = GetTickCount() - t0;
    DWORD e = GetLastError();
    head("hung-child", name);
    dec((long long)ok);
    out(" ");
    dec(e);
    out(" ");
    out(res == 0xdead ? "untouched" : numx(res));
    out("\n");
    static char nb[64];
    char *d = nb;
    for (const char *q = name; *q; q++)
        *d++ = *q;
    for (const char *q = "-time"; *q; q++)
        *d++ = *q;
    *d = 0;
    elapsed("hung-child", nb, dt, timeout);
}

static void child_hung(HANDLE stall) {
    HWND w = FindWindowW(nm(L"", "hung-class"), 0);
    obs("hung-child", "found", w != 0);
    if (!w)
        ExitProcess(EXIT_HUNG);
    UINT b = RegisterWindowMessageW(nm(L"", "broadcast"));
    RE("hung-child", "broadcast-post", PostMessageW(HWND_BROADCAST, b, 0, 0));
    RK("hung-child", "broadcast-post-preset", PostMessageW(HWND_BROADCAST, b, 0, 0));
    obs("hung-child", "is-hung-reading", IsHungAppWindow(w));
    hung_send("reading-abortifhung", 1, SMTO_ABORTIFHUNG, 1000, w);
    // The window's thread stops reading messages now.
    SetEvent(stall);
    DWORD t0 = GetTickCount();
    hung_send("stalled-normal", 2, SMTO_NORMAL, 500, w);
    hung_send("stalled-abortifhung", 3, SMTO_ABORTIFHUNG, 1000, w);
    obs("hung-child", "is-hung-1500", IsHungAppWindow(w));
    // Past the 5 s after which Windows counts a thread that reads no
    // messages as hung.
    while (GetTickCount() - t0 < 5600)
        Sleep(50);
    obs("hung-child", "is-hung-5600", IsHungAppWindow(w));
    hung_send("hung-abortifhung", 4, SMTO_ABORTIFHUNG, 1000, w);
    hung_send("hung-normal", 5, SMTO_NORMAL, 300, w);
    hung_send("hung-notimeoutifnothung", 6, SMTO_NOTIMEOUTIFNOTHUNG, 300, w);
    // After the stall: the thread reads again.
    while (GetTickCount() - t0 < HUNG_STALL_MS + 800)
        Sleep(50);
    obs("hung-child", "is-hung-after", IsHungAppWindow(w));
    hung_send("after-abortifhung", 7, SMTO_ABORTIFHUNG, 1000, w);
    ExitProcess(EXIT_HUNG);
}

// ------------------------------------------------------------ B5 single instance

static const char second_args[] = "open fileB.txt";
static int single_seen_;

static LRESULT CALLBACK single_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        COPYDATASTRUCT *cds = (COPYDATASTRUCT *)lp;
        int same = cds->lpData != 0 && cds->cbData == sizeof second_args;
        for (unsigned i = 0; same && i < sizeof second_args; i++)
            same &= ((const char *)cds->lpData)[i] == second_args[i];
        head("single", "handover");
        out(numx(cds->dwData));
        out(same ? " match" : " differ");
        out("\n");
        (void)wp;
        single_seen_++;
        return 1;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void family_single(void) {
    SetLastError(0);
    HANDLE mx = CreateMutexW(0, FALSE, nm(L"Local\\", "single"));
    obs2("single", "first-mutex", mx != 0, GetLastError());
    HWND w = make_window(nm(L"", "single-class"), nm(L"", "single-title"), single_proc);
    obs("single", "created", w != 0);
    if (!w)
        return;
    if (!start_child("second", 0))
        return;
    end_child(1, EXIT_SECOND);
    obs("single", "handovers", single_seen_);
    DestroyWindow(w);
    UnregisterClassW(nm(L"", "single-class"), GetModuleHandleW(0));
    CloseHandle(mx);
}

static void child_second(void) {
    SetLastError(0);
    HANDLE mx = CreateMutexW(0, FALSE, nm(L"Local\\", "single"));
    DWORD e = GetLastError();
    obs2("single-child", "mutex", mx != 0, e);
    if (e != ERROR_ALREADY_EXISTS) {
        obs_s("single-child", "instance", "first");
        ExitProcess(EXIT_SECOND_FIRST);
    }
    obs_s("single-child", "instance", "second");
    HWND first = FindWindowW(nm(L"", "single-class"), 0);
    obs("single-child", "find-first", first != 0);
    COPYDATASTRUCT cds = {0x5eed, sizeof second_args, (void *)second_args};
    SetLastError(0);
    LRESULT r = SendMessageW(first, WM_COPYDATA, 0, (LPARAM)&cds);
    obs2("single-child", "handover-result", (long long)r, GetLastError());
    ExitProcess(EXIT_SECOND);
}

// ------------------------------------------------------------ entry

/// "<role> <launcher pid> <handle>": the numbers after `at`.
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
    tr_init();
    user32_ = LoadLibraryW(L"user32.dll");
    self_pid = GetCurrentProcessId();
    int at;
    if ((at = arg_at("inherit"))) {
        is_child = 1;
        child_inherit(child_args(at));
    }
    if ((at = arg_at("names"))) {
        is_child = 1;
        child_args(at);
        child_names();
    }
    if ((at = arg_at("window"))) {
        is_child = 1;
        child_args(at);
        child_window();
    }
    if ((at = arg_at("hung"))) {
        is_child = 1;
        child_hung(child_args(at));
    }
    if ((at = arg_at("second"))) {
        is_child = 1;
        child_args(at);
        child_second();
    }
    launcher_pid = self_pid;
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    if (fam("inherit", family_inherit) && fam("names", family_names) && fam("window", family_window) &&
        fam("single", family_single) && fam("hung", family_hung))
        out("observe done\n");
    ExitProcess(0);
}
