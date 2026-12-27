// level: crt
// link: user32
//
// M11, self-checking (P13, D1316): SetWinEventHook, and the events user32
// raises: in context and out of it, from this thread, another one and another
// process ("peer"), which is the program named in the first argument in the
// 32-bit case. Then shell hook windows. Learn says when a hook is called and
// what each event stands for; the order of the events of one change is native
// run r2's (52106714478, D1419), which also confirms the error codes.
#include "m11_b_p13.h"

typedef struct {
    HWINEVENTHOOK hook;
    DWORD event, thread, on, time;
    HWND hwnd;
    LONG object, child;
} Seen;
static Seen seen[512];
static int count;
static void CALLBACK note(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD t, DWORD time) {
    if (count < 512) seen[count++] = (Seen){h, e, t, GetCurrentThreadId(), time, w, o, c};
}
static int raised(DWORD event, HWND w, LONG object) {
    int n = 0;
    for (int i = 0; i < count; i++) n += seen[i].event == event && seen[i].hwnd == w && seen[i].object == object;
    return n;
}
/// 1-based place of the first; 0 for none.
static int place(DWORD event, HWND w) {
    for (int i = 0; i < count; i++)
        if (seen[i].event == event && seen[i].hwnd == w && seen[i].object == OBJID_WINDOW) return i + 1;
    return 0;
}
static void pump(void) {
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
static void show_seen(const char *when) {
    printf("%s:", when);
    for (int i = 0; i < count; i++) printf(" %lx/%ld", seen[i].event, seen[i].object);
    printf("\n");
}

static UINT shell_message;
static int created, destroyed, activated, redrawn, flashed;
static HWND watched;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == shell_message && shell_message && (HWND)lp == watched) {
        created += wp == HSHELL_WINDOWCREATED, destroyed += wp == HSHELL_WINDOWDESTROYED;
        activated += wp == HSHELL_WINDOWACTIVATED || wp == HSHELL_RUDEAPPACTIVATED;
        redrawn += wp == HSHELL_REDRAW, flashed += wp == HSHELL_FLASH;
    }
    if (m == WM_ENTERIDLE || m == WM_INITMENUPOPUP) PostMessageW(w, WM_CANCELMODE, 0, 0);
    return DefWindowProcW(w, m, wp, lp);
}
static HWND window(DWORD ex, DWORD style, HWND parent) {
    static ATOM a;
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"P13 events"};
    if (!a) a = RegisterClassW(&c);
    return CreateWindowExW(ex, c.lpszClassName, L"one", style, 10, 10, 200, 100, parent, NULL, c.hInstance, NULL);
}

static HANDLE go, done;
static HWINEVENTHOOK theirs;
static DWORD WINAPI raiser(void *arg) {
    (void)arg;
    // A window of its own: NULL raises nothing (run r2).
    NotifyWinEvent(0x4242, CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL), 7, 8);
    HANDLE e = done;
    int wrong_thread = !UnhookWinEvent(theirs) && GetLastError() == ERROR_INVALID_HANDLE;
    SetEvent(e);
    WaitForSingleObject(go, 10000);
    return wrong_thread;
}

static INT_PTR CALLBACK dialog(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    (void)wp, (void)lp;
    // Not at once: a dialog is shown when its queue runs dry.
    if (m == WM_INITDIALOG) SetTimer(w, 1, 50, NULL);
    if (m == WM_TIMER) EndDialog(w, 1);
    return 0;
}

/// A hook hears what is raised right after it was set.
static int soon(void) {
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, L"P13 events ready"), next = CreateEventW(NULL, FALSE, FALSE, L"P13 events next");
    HWND w = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    while (WaitForSingleObject(next, 5000) == WAIT_OBJECT_0) {
        NotifyWinEvent(0x4245, w, 0, 0);
        SetEvent(ready);
    }
    return 0;
}
static HANDLE start(const char *program, const char *mode) {
    char line[MAX_PATH + 16], dir[MAX_PATH];
    if (!program) return again(mode);
    GetModuleFileNameA(NULL, dir, sizeof dir), strcpy(strrchr(dir, '\\') + 1, program);
    snprintf(line, sizeof line, "\"%s\" %s", dir, mode);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi = {0};
    CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi);
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

// Threads that set a process's first hooks all at once.
static DWORD WINAPI first_hook(void *gate) {
    WaitForSingleObject(gate, 10000);
    HWINEVENTHOOK h = SetWinEventHook(1, 2, NULL, note, 0, 0, 0);
    return h && UnhookWinEvent(h);
}
static int first_hooks(void) {
    HANDLE gate = CreateEventW(NULL, TRUE, FALSE, NULL), t[8];
    DWORD ok = 1, v;
    for (int i = 0; i < 8; i++) t[i] = CreateThread(NULL, 0, first_hook, gate, 0, NULL);
    Sleep(50), SetEvent(gate);
    for (int i = 0; i < 8; i++) WaitForSingleObject(t[i], 10000), GetExitCodeThread(t[i], &v), CloseHandle(t[i]), ok &= v;
    CloseHandle(gate);
    return ok;
}

static HWINEVENTHOOK more[8];
static int mores;
static void CALLBACK hooks_again(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD t, DWORD time) {
    (void)h, (void)e, (void)w, (void)o, (void)c, (void)t, (void)time;
    if (mores < 8) more[mores++] = SetWinEventHook(0x4246, 0x4246, GetModuleHandleW(NULL), hooks_again, GetCurrentProcessId(), 0, WINEVENT_INCONTEXT);
}

static int peer(void) {
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, L"P13 events ready"), next = CreateEventW(NULL, FALSE, FALSE, L"P13 events next");
    HWND w = window(0, WS_OVERLAPPEDWINDOW, NULL);
    int heard = IsWinEventHookInstalled(EVENT_OBJECT_CREATE);
    SetWindowTextW(w, heard ? L"heard" : L"unheard");
    NotifyWinEvent(0x4243, w, 5, 6);
    SetPropW(w, L"P13", (HANDLE)1);
    SetEvent(ready);
    WaitForSingleObject(next, 20000);
    ShowWindow(w, SW_SHOWNA);
    FLASHWINFO f = {sizeof f, w, FLASHW_CAPTION, 1, 0};
    FlashWindowEx(&f);
    DestroyWindow(w);
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "peer")) return peer();
    if (argc > 1 && !strcmp(argv[1], "soon")) return soon();
    check("first-hooks-at-once", first_hooks());
    HMODULE me = GetModuleHandleW(NULL);
    DWORD mine = GetCurrentThreadId(), pid = GetCurrentProcessId();
    check("null-procedure", !SetWinEventHook(1, 2, NULL, NULL, 0, 0, 0) && GetLastError() == ERROR_INVALID_FILTER_PROC);
    check("min-over-max", !SetWinEventHook(9, 8, NULL, note, 0, 0, 0) && GetLastError() == ERROR_INVALID_HOOK_FILTER);
    check("in-context-module", !SetWinEventHook(1, 2, NULL, note, 0, 0, WINEVENT_INCONTEXT) && GetLastError() == ERROR_HOOK_NEEDS_HMOD);
    check("none-installed", !IsWinEventHookInstalled(EVENT_OBJECT_FOCUS));
    check("unhook-nothing", !UnhookWinEvent(NULL));

    // Out of context: from the message loop, in order, on this thread.
    HWINEVENTHOOK out = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, note, pid, 0, WINEVENT_OUTOFCONTEXT);
    check("set", out && IsWinEventHookInstalled(EVENT_OBJECT_FOCUS));
    HWND w = window(0, WS_OVERLAPPEDWINDOW, NULL);
    DWORD before = GetTickCount();
    check("not-before-the-loop", !count);
    pump();
    check("create", raised(EVENT_OBJECT_CREATE, w, OBJID_WINDOW) == 1);
    check("arguments", seen[0].hook == out && seen[0].thread == mine && seen[0].on == mine && !seen[0].child && before - seen[0].time < 10000);
    count = 0;
    SetWindowPos(w, NULL, 30, 30, 240, 120, SWP_NOZORDER | SWP_NOACTIVATE), pump();
    check("location", raised(EVENT_OBJECT_LOCATIONCHANGE, w, OBJID_WINDOW) >= 1 && !raised(EVENT_OBJECT_SHOW, w, OBJID_WINDOW));
    count = 0;
    SetWindowTextW(w, L"two"), pump();
    check("name", raised(EVENT_OBJECT_NAMECHANGE, w, OBJID_WINDOW) == 1 && count == 1);
    count = 0;
    EnableWindow(w, FALSE), EnableWindow(w, FALSE), EnableWindow(w, TRUE), pump();
    check("state", raised(EVENT_OBJECT_STATECHANGE, w, OBJID_WINDOW) == 2);
    count = 0;
    ShowWindow(w, SW_SHOWNORMAL), SetFocus(w), pump();
    show_seen("observe show");
    // Shown, and only then the foreground window with the focus.
    check("show-first", place(EVENT_OBJECT_SHOW, w) == 1 && place(EVENT_SYSTEM_FOREGROUND, w) > 1 && seen[count - 1].event == EVENT_OBJECT_FOCUS);
    check("show", raised(EVENT_OBJECT_SHOW, w, OBJID_WINDOW) == 1);
    check("foreground", raised(EVENT_SYSTEM_FOREGROUND, w, OBJID_WINDOW) == 1);
    check("focus", raised(EVENT_OBJECT_FOCUS, w, OBJID_CLIENT) == 1);
    count = 0;
    SetCapture(w), ReleaseCapture(), pump();
    check("capture", place(EVENT_SYSTEM_CAPTURESTART, w) && place(EVENT_SYSTEM_CAPTUREEND, w) > place(EVENT_SYSTEM_CAPTURESTART, w));
    count = 0;
    CreateCaret(w, NULL, 2, 10), SetCaretPos(3, 3), ShowCaret(w), HideCaret(w), DestroyCaret(), pump();
    check("caret", raised(EVENT_OBJECT_CREATE, w, OBJID_CARET) == 1 && raised(EVENT_OBJECT_LOCATIONCHANGE, w, OBJID_CARET) == 1 &&
                       raised(EVENT_OBJECT_SHOW, w, OBJID_CARET) == 1 && raised(EVENT_OBJECT_HIDE, w, OBJID_CARET) == 1 &&
                       raised(EVENT_OBJECT_DESTROY, w, OBJID_CARET) == 1);
    count = 0;
    HMENU menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING, 1, L"item");
    TrackPopupMenu(menu, TPM_RETURNCMD, 40, 40, 0, w, NULL), pump();
    DestroyMenu(menu);
    int popups = 0, ends = 0;
    for (int i = 0; i < count; i++) popups += seen[i].event == EVENT_SYSTEM_MENUPOPUPSTART, ends += seen[i].event == EVENT_SYSTEM_MENUPOPUPEND;
    show_seen("observe menu");
    check("menu", raised(EVENT_SYSTEM_MENUSTART, w, OBJID_WINDOW) == 1 && raised(EVENT_SYSTEM_MENUEND, w, OBJID_WINDOW) == 1 && popups == 1 && ends == 1);
    count = 0;
    static const struct { DLGTEMPLATE t; WORD rest[3]; } d = {{WS_POPUP | WS_CAPTION, 0, 0, 0, 0, 60, 30}, {0}};
    INT_PTR answer = DialogBoxIndirectParamW(me, &d.t, w, dialog, 0);
    pump();
    popups = ends = 0;
    for (int i = 0; i < count; i++) popups += seen[i].event == EVENT_SYSTEM_DIALOGSTART, ends += seen[i].event == EVENT_SYSTEM_DIALOGEND;
    check("dialog", answer == 1 && popups == 1 && ends == 1);
    count = 0;
    ShowWindow(w, SW_MINIMIZE), ShowWindow(w, SW_RESTORE), pump();
    show_seen("observe minimize");
    check("minimize", place(EVENT_SYSTEM_MINIMIZESTART, w) && place(EVENT_SYSTEM_MINIMIZEEND, w) > place(EVENT_SYSTEM_MINIMIZESTART, w));
    HWND bar = window(0, WS_CHILD | WS_CAPTION | WS_VISIBLE, w);
    count = 0;
    PostMessageW(bar, WM_KEYDOWN, VK_RETURN, 0), SendMessageW(bar, WM_SYSCOMMAND, SC_MOVE, 0), pump();
    show_seen("observe move");
    check("move", place(EVENT_SYSTEM_MOVESIZESTART, bar) && place(EVENT_SYSTEM_MOVESIZEEND, bar) > place(EVENT_SYSTEM_MOVESIZESTART, bar));
    DestroyWindow(bar);
    HWND child = window(0, WS_CHILD | WS_VISIBLE, w), other = window(0, WS_OVERLAPPEDWINDOW, NULL);
    count = 0;
    SetParent(child, other), pump();
    check("parent", raised(EVENT_OBJECT_PARENTCHANGE, child, OBJID_WINDOW) == 1);
    count = 0;
    DestroyWindow(other), pump();
    show_seen("observe destroy");
    // A child goes with its parent, and without an event.
    check("destroy", count == 1 && raised(EVENT_OBJECT_DESTROY, other, OBJID_WINDOW) == 1);
    ShowWindow(w, SW_HIDE), pump();
    check("hide", raised(EVENT_OBJECT_HIDE, w, OBJID_WINDOW) == 1);
    count = 0;
    // One's own; a bad window's raises nothing.
    NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, w, 11, 12), NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, (HWND)(ULONG_PTR)0x7ff0ff, 1, 1);
    pump();
    check("one's own", count == 1 && seen[0].object == 11 && seen[0].child == 12 && seen[0].event == EVENT_OBJECT_VALUECHANGE);
    count = 0;
    NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, NULL, 1, 1), pump();
    check("own-no-window", !count);
    // What waits for a hook that is removed does not come.
    count = 0;
    NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, w, 1, 1);
    check("unhook", UnhookWinEvent(out) && !UnhookWinEvent(out));
    pump();
    check("nothing-after", !count && !IsWinEventHookInstalled(EVENT_OBJECT_FOCUS));

    // In context: at once, on the thread that raises.
    HWINEVENTHOOK in = SetWinEventHook(0x4240, 0x4250, me, note, pid, 0, WINEVENT_INCONTEXT);
    HWINEVENTHOOK not_mine = SetWinEventHook(0x4240, 0x4250, NULL, note, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNTHREAD);
    HWINEVENTHOOK not_us = SetWinEventHook(0x4240, 0x4250, NULL, note, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    check("in-context-set", in && not_mine && not_us && in != not_mine);
    NotifyWinEvent(0x4241, w, 1, 2);
    check("at-once", count == 1 && seen[0].hook == in && seen[0].child == 2);
    NotifyWinEvent(0x4251, w, 1, 2);
    check("out-of-range", count == 1);
    pump();
    check("own-thread-skipped", count == 1);
    // The events of a window are its thread's (Learn).
    count = 0, go = CreateEventW(NULL, FALSE, FALSE, NULL), done = CreateEventW(NULL, FALSE, FALSE, NULL), theirs = in;
    DWORD id, ok = 0;
    HANDLE t = CreateThread(NULL, 0, raiser, NULL, 0, &id);
    WaitForSingleObject(done, 10000);
    check("in-context-thread", count == 1 && seen[0].on == id && seen[0].thread == id && seen[0].object == 7);
    pump();
    check("out-of-context-thread", count == 2 && seen[1].hook == not_mine && seen[1].on == mine && seen[1].thread == id);
    SetEvent(go), WaitForSingleObject(t, 10000), GetExitCodeThread(t, &ok), CloseHandle(t);
    check("unhook-other-thread", ok == 1);
    check("unhook-all", UnhookWinEvent(in) && UnhookWinEvent(not_mine) && UnhookWinEvent(not_us));
    // One thread's events only.
    count = 0;
    HWINEVENTHOOK one = SetWinEventHook(0x4240, 0x4250, NULL, note, pid, mine, 0);
    t = CreateThread(NULL, 0, raiser, NULL, 0, &id);
    WaitForSingleObject(done, 10000), SetEvent(go), WaitForSingleObject(t, 10000), CloseHandle(t);
    NotifyWinEvent(0x4244, w, 0, 0), pump();
    check("thread-filter", count == 1 && seen[0].event == 0x4244);
    UnhookWinEvent(one);

    // A hook set for an event being told does not get that one.
    more[0] = SetWinEventHook(0x4246, 0x4246, me, hooks_again, pid, 0, WINEVENT_INCONTEXT), mores = 1;
    NotifyWinEvent(0x4246, w, 0, 0);
    is("hook-in-callback", mores, 2);
    for (int i = 0; i < mores; i++) UnhookWinEvent(more[i]);

    // Another process, and shell hook windows.
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, L"P13 events ready"), next = CreateEventW(NULL, FALSE, FALSE, L"P13 events next");
    count = 0;
    HWINEVENTHOOK all = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, note, 0, 0, WINEVENT_SKIPOWNPROCESS);
    HWINEVENTHOOK ours = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, note, pid, 0, 0);
    const char *program = argc > 1 ? argv[1] : NULL;
    HANDLE p = start(program, "peer");
    check("peer", p && WaitForSingleObject(ready, 20000) == WAIT_OBJECT_0);
    // Another process's events come some time after it raised them.
    for (int i = 0; i < 100 && !(count && seen[count - 1].event == 0x4243); i++) run_for(20, NULL);
    HWND them = FindWindowW(L"P13 events", L"heard");
    check("peer-hears", them != NULL);
    DWORD far_pid = 0, far_tid = GetWindowThreadProcessId(them, &far_pid);
    check("peer-create", raised(EVENT_OBJECT_CREATE, them, OBJID_WINDOW) == 1 && raised(EVENT_OBJECT_NAMECHANGE, them, OBJID_WINDOW) == 1);
    // Other programs raise events too on a real desktop.
    int theirs_own = 0, right = 1;
    for (int i = 0; i < count; i++) {
        theirs_own += seen[i].event == 0x4243 && seen[i].object == 5 && seen[i].child == 6;
        right &= seen[i].hook == all && seen[i].on == mine && (seen[i].hwnd != them || seen[i].thread == far_tid);
    }
    check("peer-own", theirs_own == 1);
    check("peer-thread", right && far_pid != pid);
    shell_message = RegisterWindowMessageW(L"SHELLHOOK"), watched = them;
    check("shell-register", RegisterShellHookWindow(w));
    check("shell-register-twice", !RegisterShellHookWindow(w));
    minwine_own("shell-not-mine", !RegisterShellHookWindow(them) && GetLastError() == ERROR_ACCESS_DENIED);
    check("shell-bad-window", !RegisterShellHookWindow(NULL) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    count = 0;
    SetEvent(next), WaitForSingleObject(p, 20000), CloseHandle(p);
    for (int i = 0; i < 100 && !(destroyed && count && seen[count - 1].event == EVENT_OBJECT_DESTROY); i++) run_for(20, NULL);
    show_seen("observe peer");
    check("peer-destroy", raised(EVENT_OBJECT_SHOW, them, OBJID_WINDOW) == 1 && raised(EVENT_OBJECT_DESTROY, them, OBJID_WINDOW) == 1);
    // Not so on Windows; the counts are for a later run.
    printf("observe peer shell: created %d, destroyed %d, activated %d, redrawn %d, flashed %d\n", created, destroyed, activated, redrawn, flashed);
    minwine_own("peer-shell", flashed == 1 && destroyed == 1 && !created);
    UnhookWinEvent(all), UnhookWinEvent(ours);
    p = start(program, "soon");
    int soon_heard = 0;
    for (int i = 0; i < 100; i++) {
        count = 0;
        Sleep(i % 4);
        HWINEVENTHOOK h = SetWinEventHook(0x4245, 0x4245, NULL, note, 0, 0, 0);
        SetEvent(next), WaitForSingleObject(ready, 10000);
        run_for(500, &count);
        soon_heard += count == 1;
        UnhookWinEvent(h);
    }
    is("heard-at-once", soon_heard, 100);
    TerminateProcess(p, 0), CloseHandle(p);
    // This process's: a window's text and end, but no tool window or owned one.
    HWND v = window(0, WS_OVERLAPPEDWINDOW, NULL);
    watched = v, created = destroyed = redrawn = 0;
    SetWindowTextW(v, L"three"), DestroyWindow(v), pump();
    check("shell-own", redrawn == 1 && destroyed == 1);
    v = window(WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, NULL);
    watched = v, destroyed = 0;
    DestroyWindow(v), pump();
    v = window(0, WS_OVERLAPPEDWINDOW, w), watched = v;
    DestroyWindow(v), pump();
    check("shell-not-these", !destroyed);
    check("shell-deregister", DeregisterShellHookWindow(w) && DeregisterShellHookWindow(w));
    v = window(0, WS_OVERLAPPEDWINDOW, NULL), watched = v;
    DestroyWindow(v), pump();
    check("shell-silent", !destroyed);
    DestroyWindow(w);
    printf("observe windows activated: %d\n", activated);
    printf("%d failures\n", failures);
    return failures;
}
