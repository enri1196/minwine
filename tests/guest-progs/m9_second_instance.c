// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// Launcher plan phase 4b (docs/launcher-plan.md §6.3): the single-instance
// hand-overs of the two D242 targets that have one, made with the same calls
// in the same order as their sources at the pinned versions, so that what
// minwine lacks for them shows here before the programs themselves run.
//
//   Notepad++ 8.9.9 (winmain.cpp, NppBigSwitch.cpp): a named mutex; the
//   first's frame found by class; a restore message; IsZoomed and IsIconic
//   on it; a message-only sender window with ChangeWindowMessageFilterEx;
//   three WM_COPYDATA, each confirmed by the first with a send back to the
//   sender window (SMTO_ABORTIFHUNG | SMTO_BLOCK) after it checks the
//   sender: its process opened by id, its token's integrity level, and its
//   image path, which must be the first's own.
//
//   SumatraPDF 3.6.1 (SumatraStartup.cpp, SearchAndDDE.cpp, WinUtil.cpp): a
//   named section holding the first's process id; FindWindowEx over the
//   desktop's windows of the frame class for that process;
//   AllowSetForegroundWindow; OpenProcess(PROCESS_QUERY_INFORMATION); and a
//   WM_COPYDATA "DdeW" with the open command and wParam 0, answered TRUE.
//
// The conformance case starts it twice in one prefix (`second-launch`,
// D537): "first" makes the objects and windows and pumps until "done";
// "second" acts on them. Natively (no arguments) the first starts the
// second itself, as a child that inherits nothing. One "check <id>" line per
// behaviour; each role exits with its failure count.
//
//   check N-mutex      the second's CreateMutex on the first's name gives 183
//   check N-find       FindWindow by class finds the first's frame
//   check N-restore    a plain send to it returns the first's answer
//   check N-state      IsWindow 1, IsZoomed 0, IsIconic 0 on it
//   check N-msgonly    the second makes a message-only window
//   check N-msgonly-find     FindWindow in the first finds it (run r1:
//                            Windows does, from another process)
//   check N-msgonly-findex   ... and so does FindWindowEx with parent 0
//   check N-msgonly-desktop  FindWindowEx with the desktop window as parent
//                            does not
//   check N-msgonly-message  FindWindowEx with HWND_MESSAGE as parent does
//   check N-msgonly-enum     EnumWindows does not list it
//   check N-msgonly-parent   in the second: GetParent gives 0, and
//                            GetAncestor(GA_PARENT) a window that is not the
//                            desktop window
//   check N-filter     ChangeWindowMessageFilterEx on it returns TRUE
//   check N-process    the first opens the sender window's process by id
//   check N-token      ... and reads its integrity level (medium or more)
//   check N-image      ... and its image path, equal to the first's own
//   check N-confirm    the first's confirmation sends through the sender
//                      window succeed while the second waits in its send
//   check N-confirm-sender  the sender window gets all three
//   check N-data       the first gets the three payloads intact
//   check S-section    the second finds the first's process id by name
//   check S-find       FindWindowEx over the desktop finds the first's frame
//                      by class and process id
//   check S-talk       OpenProcess(PROCESS_QUERY_INFORMATION) on it works
//   check S-copydata   the open command arrives intact (in the first)
//   check S-copydata-answer  ... and is answered TRUE (in the second)

#include "m9probe.h"

static HMODULE user32_, advapi32_, kernel32_;
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define AF(name) ((__typeof__(&name))(void *)resolve(advapi32_, #name))
#define KF(name) ((__typeof__(&name))(void *)resolve(kernel32_, #name))
#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define FindWindowW(...) UF(FindWindowW)(__VA_ARGS__)
#define FindWindowExW(...) UF(FindWindowExW)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)
#define IsZoomed(...) UF(IsZoomed)(__VA_ARGS__)
#define IsIconic(...) UF(IsIconic)(__VA_ARGS__)
#define SetForegroundWindow(...) UF(SetForegroundWindow)(__VA_ARGS__)
#define AllowSetForegroundWindow(...) UF(AllowSetForegroundWindow)(__VA_ARGS__)
#define ChangeWindowMessageFilterEx(...) UF(ChangeWindowMessageFilterEx)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define GetDesktopWindow(...) UF(GetDesktopWindow)(__VA_ARGS__)
#define GetParent(...) UF(GetParent)(__VA_ARGS__)
#define GetAncestor(...) UF(GetAncestor)(__VA_ARGS__)
#define EnumWindows(...) UF(EnumWindows)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define SendMessageTimeoutW(...) UF(SendMessageTimeoutW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define OpenProcessToken(...) AF(OpenProcessToken)(__VA_ARGS__)
#define GetTokenInformation(...) AF(GetTokenInformation)(__VA_ARGS__)
#define GetSidSubAuthority(...) AF(GetSidSubAuthority)(__VA_ARGS__)
#define GetSidSubAuthorityCount(...) AF(GetSidSubAuthorityCount)(__VA_ARGS__)
#define QueryFullProcessImageNameW(...) KF(QueryFullProcessImageNameW)(__VA_ARGS__)

#define N_MUTEX L"Local\\mwsi-nppInstance"
#define N_DONE L"Local\\mwsi-done"
#define S_SECTION L"Local\\mwsi-SumatraPDF-0badf00d"
#define N_CLASS L"mwsi-Notepad++"
#define S_CLASS L"mwsi-SUMATRA_PDF_FRAME"
#define IPC_CLASS L"mwsi-NppIpcSenderWnd"

#define NPPM_RESTORE (WM_USER + 1000 + 0x5a) // a private message, as Notepad++'s is
#define CONFIRM_TAG 0x4e505043u              // the confirmation's dwData
#define CONFIRM_MAGIC 0x4e50504du            // the sender's answer to it
#define DDEW 0x44646557u                     // "DdeW"

static const WCHAR npp_cmdline[] = L"\"notepad++.exe\" B.txt";
static const WCHAR npp_files[] = L"\"Z:\\fixture\\B.txt\" ";
static const unsigned char npp_params[24] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20};
static const WCHAR sum_cmd[] = L"[Open(\"Z:\\fixture\\B.pdf\",0,1,0)]";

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

/// A digest of a payload: its tag, length and bytes folded (FNV-1a), as the
/// confirmation's data. Notepad++ uses SHA-256; any digest both sides agree
/// on exercises the same messages.
static unsigned long long digest(ULONG_PTR tag, const void *p, DWORD cb) {
    unsigned long long h = 0xcbf29ce484222325ull ^ tag ^ ((unsigned long long)cb << 32);
    for (DWORD i = 0; i < cb; i++)
        h = (h ^ ((const unsigned char *)p)[i]) * 0x100000001b3ull;
    return h;
}

static int wieq(const WCHAR *a, const WCHAR *b) {
    for (;; a++, b++) {
        WCHAR x = *a >= 'A' && *a <= 'Z' ? *a + 32 : *a;
        WCHAR y = *b >= 'A' && *b <= 'Z' ? *b + 32 : *b;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

// ------------------------------------------------------------ the first

static int n_process = 1, n_token = 1, n_image = 1, n_confirm = 1;
// The message-only window's lookups from the first, made at the first
// WM_COPYDATA (-1: not yet made).
static int mo_find = -1, mo_findex = -1, mo_desktop = -1, mo_message = -1, mo_enum = -1;
static unsigned n_seen;   // bit per payload received intact and confirmed
static int n_calls;       // WM_COPYDATA messages received
static int n_confirmed;   // confirmations answered with the magic value
static int s_copydata;

/// Notepad++'s isSenderTrusted, in the same order.
static int sender_trusted(HWND claimed) {
    if (!claimed || !IsWindow(claimed))
        return n_process = 0;
    DWORD pid = 0;
    if (!GetWindowThreadProcessId(claimed, &pid) || !pid || pid == GetCurrentProcessId())
        return n_process = 0;
    HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!p)
        return n_process = 0;
    int trusted = 0;
    HANDLE tok = 0;
    if (OpenProcessToken(p, TOKEN_QUERY, &tok)) {
        static BYTE buf[sizeof(TOKEN_MANDATORY_LABEL) + SECURITY_MAX_SID_SIZE];
        DWORD len = 0;
        if (GetTokenInformation(tok, TokenIntegrityLevel, buf, sizeof buf, &len)) {
            PTOKEN_MANDATORY_LABEL til = (PTOKEN_MANDATORY_LABEL)buf;
            PUCHAR count = GetSidSubAuthorityCount(til->Label.Sid);
            PDWORD rid = count && *count ? GetSidSubAuthority(til->Label.Sid, (DWORD)(*count - 1)) : 0;
            trusted = rid && *rid >= SECURITY_MANDATORY_MEDIUM_RID;
        }
        CloseHandle(tok);
    }
    if (!trusted) {
        n_token = 0;
        CloseHandle(p);
        return 0;
    }
    static WCHAR them[MAX_PATH], self[MAX_PATH];
    DWORD a = MAX_PATH, b = MAX_PATH;
    int same = QueryFullProcessImageNameW(p, 0, them, &a) &&
               QueryFullProcessImageNameW(GetCurrentProcess(), 0, self, &b) && wieq(them, self);
    CloseHandle(p);
    if (!same)
        n_image = 0;
    return same;
}

static HWND enum_target;
static int enum_seen;

static BOOL CALLBACK enum_proc(HWND h, LPARAM lp) {
    (void)lp;
    if (h == enum_target)
        enum_seen = 1;
    return TRUE;
}

/// How another process sees a message-only window: by FindWindow and
/// FindWindowEx with each parent, and by EnumWindows.
static void msgonly_lookups(HWND claimed) {
    mo_find = FindWindowW(IPC_CLASS, 0) == claimed;
    mo_findex = FindWindowExW(0, 0, IPC_CLASS, 0) == claimed;
    mo_desktop = FindWindowExW(GetDesktopWindow(), 0, IPC_CLASS, 0) == 0;
    mo_message = FindWindowExW(HWND_MESSAGE, 0, IPC_CLASS, 0) == claimed;
    enum_target = claimed;
    enum_seen = 0;
    mo_enum = EnumWindows(enum_proc, 0) && !enum_seen;
}

static LRESULT CALLBACK npp_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == NPPM_RESTORE)
        return 0; // "not in the system tray"
    if (msg == WM_COPYDATA) {
        HWND claimed = (HWND)wp;
        if (n_calls++ == 0 && claimed)
            msgonly_lookups(claimed);
        if (!sender_trusted(claimed))
            return TRUE;
        COPYDATASTRUCT *c = (COPYDATASTRUCT *)lp;
        if (!c || !c->lpData || !c->cbData)
            return TRUE;
        unsigned long long d = digest(c->dwData, c->lpData, c->cbData);
        COPYDATASTRUCT q = {CONFIRM_TAG, sizeof d, &d};
        DWORD_PTR res = 0;
        if (!SendMessageTimeoutW(claimed, WM_COPYDATA, (WPARAM)h, (LPARAM)&q, SMTO_ABORTIFHUNG | SMTO_BLOCK, 1000,
                                 &res) ||
            res != CONFIRM_MAGIC) {
            n_confirm = 0;
            return TRUE;
        }
        n_confirmed++;
        const void *want = c->dwData == 0 ? (const void *)npp_params
                           : c->dwData == 1 ? (const void *)npp_cmdline
                                            : (const void *)npp_files;
        DWORD cb = c->dwData == 0 ? sizeof npp_params : c->dwData == 1 ? sizeof npp_cmdline : sizeof npp_files;
        int same = c->dwData <= 2 && c->cbData == cb;
        for (DWORD i = 0; same && i < cb; i++)
            same &= ((const char *)c->lpData)[i] == ((const char *)want)[i];
        if (same)
            n_seen |= 1u << c->dwData;
        return TRUE;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static LRESULT CALLBACK sum_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        COPYDATASTRUCT *c = (COPYDATASTRUCT *)lp;
        if (!c || c->dwData != DDEW || wp)
            return FALSE;
        const WCHAR *cmd = (const WCHAR *)c->lpData;
        if (c->cbData < sizeof(WCHAR) || cmd[c->cbData / sizeof(WCHAR) - 1])
            return FALSE;
        s_copydata = weq(cmd, sum_cmd);
        return s_copydata ? TRUE : FALSE;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static HWND frame(const WCHAR *cls, WNDPROC proc) {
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
    HANDLE mx = CreateMutexW(0, FALSE, N_MUTEX);
    HANDLE done = CreateEventW(0, TRUE, FALSE, N_DONE);
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, sizeof(DWORD), S_SECTION);
    DWORD *pid = map ? (DWORD *)MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(DWORD)) : 0;
    HWND npp = frame(N_CLASS, npp_proc);
    HWND sum = frame(S_CLASS, sum_proc);
    if (!mx || !done || !pid || !npp || !sum) {
        verdict("N-data", 0, "the first's setup failed");
        return;
    }
    *pid = GetCurrentProcessId();
    UnmapViewOfFile(pid);
    HANDLE child = spawn ? spawn_second() : 0;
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
    int got = n_calls != 0;
    verdict("N-process", got && n_process, "the sender window's process was not opened by its id");
    verdict("N-token", got && n_process && n_token, "the sender's integrity level was not read");
    verdict("N-image", got && n_process && n_token && n_image, "the sender's image path is not the first's");
    verdict("N-confirm", got && n_confirm && n_confirmed == n_calls,
            "a WM_COPYDATA was not confirmed through the sender window");
    verdict("N-data", n_seen == 7, "the three payloads did not all arrive intact");
    verdict("N-msgonly-find", mo_find == 1, "FindWindow did not find the message-only window");
    verdict("N-msgonly-findex", mo_findex == 1, "FindWindowEx(0, ...) did not find the message-only window");
    verdict("N-msgonly-desktop", mo_desktop == 1, "FindWindowEx(desktop, ...) found the message-only window");
    verdict("N-msgonly-message", mo_message == 1, "FindWindowEx(HWND_MESSAGE, ...) did not find it");
    verdict("N-msgonly-enum", mo_enum == 1, "EnumWindows listed the message-only window");
    verdict("S-copydata", s_copydata, "the open command did not arrive intact");
    if (child) {
        DWORD code = 0;
        WaitForSingleObject(child, 30000);
        GetExitCodeProcess(child, &code);
        failures += (int)code;
        CloseHandle(child);
    }
    DestroyWindow(npp);
    DestroyWindow(sum);
}

// ------------------------------------------------------------ the second

static int ipc_confirmed;
static unsigned long long ipc_expect[3];

static LRESULT CALLBACK ipc_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COPYDATA) {
        COPYDATASTRUCT *c = (COPYDATASTRUCT *)lp;
        if (c && c->lpData && c->dwData == CONFIRM_TAG && c->cbData == sizeof(unsigned long long))
            for (int i = 0; i < 3; i++)
                if (ipc_expect[i] && ipc_expect[i] == *(const unsigned long long *)c->lpData) {
                    ipc_expect[i] = 0; // one-shot
                    ipc_confirmed++;
                    return CONFIRM_MAGIC;
                }
        return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void second_npp(void) {
    SetLastError(0);
    HANDLE mx = CreateMutexW(0, FALSE, N_MUTEX);
    verdict("N-mutex", mx && GetLastError() == ERROR_ALREADY_EXISTS, "the first's mutex is not seen");
    HWND w = FindWindowW(N_CLASS, 0);
    for (int i = 0; !w && i < 5; i++) {
        Sleep(100);
        w = FindWindowW(N_CLASS, 0);
    }
    verdict("N-find", w != 0, "the first's frame is not found by class");
    if (!w) {
        const char *rest[] = {"N-restore", "N-state", "N-msgonly", "N-msgonly-parent", "N-filter", "N-confirm-sender"};
        for (unsigned i = 0; i < 6; i++)
            verdict(rest[i], 0, "the first's frame is not found");
        return;
    }
    SetLastError(0);
    LRESULT tray = SendMessageW(w, NPPM_RESTORE, 0, 0);
    verdict("N-restore", tray == 0 && GetLastError() == 0, "the restore message got no answer");
    verdict("N-state", IsWindow(w) && !IsZoomed(w) && !IsIconic(w), "IsWindow, IsZoomed or IsIconic differ");
    SetForegroundWindow(w); // the result depends on the session's foreground; not checked

    WNDCLASSW wc;
    zero(&wc, sizeof wc);
    wc.lpfnWndProc = ipc_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = IPC_CLASS;
    HWND ipc = UF(RegisterClassW)(&wc) ? CreateWindowExW(0, IPC_CLASS, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0,
                                                         GetModuleHandleW(0), 0)
                                       : 0;
    verdict("N-msgonly", ipc != 0, "no message-only window");
    HWND up = ipc ? GetAncestor(ipc, GA_PARENT) : 0;
    verdict("N-msgonly-parent", ipc && !GetParent(ipc) && up && up != GetDesktopWindow(),
            "GetParent or GetAncestor(GA_PARENT) of the message-only window differ");
    verdict("N-filter", ipc && ChangeWindowMessageFilterEx(ipc, WM_COPYDATA, MSGFLT_ALLOW, 0) != 0,
            "ChangeWindowMessageFilterEx failed (or no window)");
    if (!ipc) {
        verdict("N-confirm-sender", 0, "no sender window");
        return;
    }
    COPYDATASTRUCT p = {0, sizeof npp_params, (void *)npp_params};
    COPYDATASTRUCT l = {1, sizeof npp_cmdline, (void *)npp_cmdline};
    COPYDATASTRUCT f = {2, sizeof npp_files, (void *)npp_files};
    const COPYDATASTRUCT *all[3] = {&p, &l, &f};
    for (int i = 0; i < 3; i++)
        ipc_expect[i] = digest(all[i]->dwData, all[i]->lpData, all[i]->cbData);
    for (int i = 0; i < 3; i++)
        SendMessageW(w, WM_COPYDATA, (WPARAM)ipc, (LPARAM)all[i]);
    verdict("N-confirm-sender", ipc_confirmed == 3, "the sender window did not get the three confirmations");
    DestroyWindow(ipc);
}

static void second_sumatra(void) {
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, sizeof(DWORD), S_SECTION);
    int existed = map && GetLastError() == ERROR_ALREADY_EXISTS;
    DWORD *pid = map ? (DWORD *)MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(DWORD)) : 0;
    DWORD prev = pid ? *pid : 0;
    verdict("S-section", existed && prev != 0 && prev != GetCurrentProcessId(),
            "the first's process id is not found by name");
    if (pid)
        UnmapViewOfFile(pid);
    CloseHandle(map);
    HWND w = 0, found = 0;
    while ((w = FindWindowExW(HWND_DESKTOP, w, S_CLASS, 0)) != 0) {
        DWORD p = 0;
        GetWindowThreadProcessId(w, &p);
        if (p == prev) {
            AllowSetForegroundWindow(prev); // not checked, as for SetForegroundWindow
            found = w;
            break;
        }
    }
    verdict("S-find", found != 0, "FindWindowEx over the desktop does not find the first's frame");
    HANDLE h = prev ? OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, prev) : 0;
    verdict("S-talk", h != 0, "OpenProcess(PROCESS_QUERY_INFORMATION) on the first failed");
    CloseHandle(h);
    if (!found)
        return;
    COPYDATASTRUCT c = {DDEW, sizeof sum_cmd, (void *)sum_cmd};
    LRESULT r = SendMessageW(found, WM_COPYDATA, 0, (LPARAM)&c);
    verdict("S-copydata-answer", r == TRUE, "the open command was not answered TRUE");
}

static void second(void) {
    HANDLE done = 0;
    for (int t = 0; t < 400 && !(done = OpenEventW(EVENT_MODIFY_STATE, FALSE, N_DONE)); t++)
        Sleep(50);
    if (!done) {
        verdict("N-mutex", 0, "the first never started");
        return;
    }
    // The first's windows exist once its event does, but give it a moment
    // to reach its message loop.
    for (int t = 0; t < 100 && !FindWindowW(S_CLASS, 0); t++)
        Sleep(50);
    second_npp();
    second_sumatra();
    SetEvent(done);
    CloseHandle(done);
}

void entry(void) {
    user32_ = LoadLibraryW(L"user32.dll");
    advapi32_ = LoadLibraryW(L"advapi32.dll");
    kernel32_ = GetModuleHandleW(L"kernel32.dll");
    if (arg_at("second"))
        second();
    else
        first(!arg_at("first"));
    out(failures ? "m9 second instance: fail\n" : "m9 second instance: pass\n");
    ExitProcess((UINT)failures);
}
