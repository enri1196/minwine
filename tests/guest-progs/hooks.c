// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// Window hooks (M9 Task 46, D442), self-checking (case hooks): the
// SetWindowsHookExW errors, UnhookWindowsHookEx, CallNextHookEx outside a
// hook, NotifyWinEvent; WH_GETMESSAGE's chain order (thread hooks, then
// global ones, newest first), PM_NOREMOVE and PM_REMOVE, a changed MSG,
// a hook that does not call CallNextHookEx, one that removes itself while
// it runs, a hook removed by another thread, a thread hook installed by
// another thread and gone with it; WH_CALLWNDPROC and WH_CALLWNDPROCRET
// around sends of this thread and another (not around DispatchMessage);
// WH_CBT's HCBT_CREATEWND (CBT_CREATEWND, a veto, a changed size),
// HCBT_DESTROYWND, HCBT_SETFOCUS, HCBT_ACTIVATE, HCBT_MINMAX and
// HCBT_SYSCOMMAND, each vetoed; WH_SYSMSGFILTER and WH_MSGFILTER in a
// dialog box's loop. Keyboard, mouse and low-level hooks are installed and
// removed only: their input needs SendInput (post-M9, D405) or a real
// device (the runtime's tests feed it, D442).
//
// With the argument `oracle` (case hooks_oracle, goldens from Wine 11.22)
// it runs only what needs no display, the errors and WH_GETMESSAGE with
// thread messages, and prints every value instead of comparing it.
//
// Prints "FAIL <name> got <value> want <value>" for a difference, then
// "hooks: pass|fail", and exits with the number of failures. Expected
// values are Learn's (SetWindowsHookEx, CallNextHookEx, CallWndProc,
// CallWndRetProc, GetMsgProc, CBTProc, MessageProc) and, for the error
// codes Learn does not name, D442's. No native run yet.

#include "k32.h"

static int failures;
static int oracle_mode;
static HMODULE self;
static DWORD main_tid;

static void expect(const char *name, long long got, long long want) {
    if (oracle_mode) {
        out(name);
        out(" ");
        dec(got);
        out("\n");
        return;
    }
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static void zero(void *p, unsigned n) {
    volatile unsigned char *b = p;
    while (n--)
        *b++ = 0;
}

// ------------------------------------------------------------ the trace

static char trace[256];
static int ntrace;

static void mark(char c) {
    if (ntrace < (int)sizeof trace - 1)
        trace[ntrace++] = c;
    trace[ntrace] = 0;
}

static void reset(void) {
    ntrace = 0;
    trace[0] = 0;
}

/// The trace as a number for expect(): its letters' codes, base 128.
static long long code_of(const char *s) {
    long long v = 0;
    while (*s)
        v = v * 128 + *s++;
    return v;
}

static void expect_trace(const char *name, const char *want) {
    expect(name, code_of(trace), code_of(want));
}

static LRESULT CALLBACK nop_proc(int code, WPARAM wp, LPARAM lp) {
    return CallNextHookEx(0, code, wp, lp);
}

// A global hook needs the module of a DLL (D1094): hook_dll.dll's procedure
// calls `proc`. One at a time.
static HMODULE dll;
static HOOKPROC dll_proc;

static HHOOK global_hook(int id, HOOKPROC proc) {
    if (!dll) {
        dll = LoadLibraryW(L"hook_dll.dll");
        dll_proc = (HOOKPROC)(void *)GetProcAddress(dll, "hook_proc");
    }
    void (*forward)(HOOKPROC) = (void (*)(HOOKPROC))(void *)GetProcAddress(dll, "hook_forward");
    if (!forward || !dll_proc)
        return NULL;
    forward(proc);
    return SetWindowsHookExW(id, dll_proc, dll, 0);
}

// ------------------------------------------------------------ errors

static void error_cases(void) {
    HHOOK h;
    // An unknown type is ERROR_INVALID_HOOK_FILTER (D442); Wine 11.22
    // answers ERROR_INVALID_PARAMETER, and takes 15 (its own WinEvent hook
    // number).
    if (!oracle_mode) {
        SetLastError(0);
        h = SetWindowsHookExW(15, nop_proc, self, 0);
        expect("install-type-15", h != 0, 0);
        expect("install-type-15-error", GetLastError(), 1426);
        SetLastError(0);
        h = SetWindowsHookExW(-2, nop_proc, self, 0);
        expect("install-type-minus2-error", h ? 0 : GetLastError(), 1426);
        SetLastError(0);
        h = SetWindowsHookExW(8, nop_proc, self, 0);
        expect("install-type-hardware-error", h ? 0 : GetLastError(), 1426);
        // The exe is no module for a global hook (D1094); Wine 11.23 takes it.
        SetLastError(0);
        h = SetWindowsHookExW(WH_GETMESSAGE, nop_proc, self, 0);
        expect("install-global-exe-error", h ? 0 : GetLastError(), 1428);
        // A module that is not loaded, for a low-level hook too (D1097).
        static const int types[] = {WH_GETMESSAGE, WH_KEYBOARD_LL};
        for (int i = 0; i < 2; i++) {
            SetLastError(0);
            h = SetWindowsHookExW(types[i], nop_proc, (HMODULE)0x7ffe43210000, 0);
            expect(i ? "install-ll-no-such-module-error" : "install-global-no-such-module-error",
                   h ? 0 : GetLastError(), 126);
        }
        // A hook that is installed leaves 0 (D1097).
        SetLastError(5);
        h = global_hook(WH_GETMESSAGE, nop_proc);
        expect("install-global-dll", h != 0, 1);
        expect("install-global-dll-error", GetLastError(), 0);
        UnhookWindowsHookEx(h);
    }
    SetLastError(0);
    h = SetWindowsHookExW(WH_CBT, 0, 0, main_tid);
    expect("install-null-proc-error", h ? 0 : GetLastError(), 1427);
    SetLastError(0);
    h = SetWindowsHookExW(WH_JOURNALRECORD, nop_proc, self, 0);
    expect("install-journalrecord-error", h ? 0 : GetLastError(), 5);
    if (h)
        UnhookWindowsHookEx(h);
    SetLastError(0);
    h = SetWindowsHookExW(WH_KEYBOARD_LL, nop_proc, self, main_tid);
    expect("install-ll-thread-error", h ? 0 : GetLastError(), 1429);
    SetLastError(0);
    h = SetWindowsHookExW(WH_SYSMSGFILTER, nop_proc, self, main_tid);
    expect("install-sysmsgfilter-thread-error", h ? 0 : GetLastError(), 1429);
    SetLastError(0);
    h = SetWindowsHookExW(WH_CBT, nop_proc, 0, 0);
    expect("install-global-no-module-error", h ? 0 : GetLastError(), 1428);
    if (h)
        UnhookWindowsHookEx(h);
    SetLastError(0);
    h = SetWindowsHookExW(WH_CBT, nop_proc, 0, 0x7ffffff0);
    expect("install-bad-thread-error", h ? 0 : GetLastError(), 87);
    // A low-level hook needs no module.
    h = SetWindowsHookExW(WH_MOUSE_LL, nop_proc, 0, 0);
    expect("install-ll-no-module", h != 0, 1);
    expect("unhook-ll", UnhookWindowsHookEx(h), 1);
    SetLastError(0);
    expect("unhook-again", UnhookWindowsHookEx(h), 0);
    expect("unhook-again-error", GetLastError(), 1404);
    // NULL is no hook handle (D442); Wine 11.22 answers
    // ERROR_INVALID_PARAMETER (its handle 0 means "by type").
    if (!oracle_mode) {
        SetLastError(0);
        expect("unhook-null", UnhookWindowsHookEx(0), 0);
        expect("unhook-null-error", GetLastError(), 1404);
    }
    // Outside a hook procedure there is no next hook.
    expect("callnext-outside", CallNextHookEx(0, 0, 1, 2), 0);
    // No SetWinEventHook: nobody listens, nothing happens.
    NotifyWinEvent(EVENT_OBJECT_FOCUS, 0, OBJID_CLIENT, CHILDID_SELF);
    expect("notifywinevent-returns", 1, 1);
}

// ------------------------------------------------------------ WH_GETMESSAGE

static HHOOK g1, g2, g3;
static int g2_mode; // 0 pass on, 1 stop, 2 unhook itself then pass on
static WPARAM seen_remove[8];
static int nseen;
static DWORD hook_thread;

static LRESULT CALLBACK g1_proc(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (m->message >= WM_APP && m->message < WM_APP + 64) {
        mark('1');
        if (nseen < 8)
            seen_remove[nseen++] = wp;
        // GetMsgProc may change the message: PM_REMOVE's wParam grows.
        if (wp == PM_REMOVE && m->message == WM_APP + 1)
            m->wParam += 100;
    }
    return CallNextHookEx(g1, code, wp, lp);
}

static LRESULT CALLBACK g2_proc(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (m->message >= WM_APP && m->message < WM_APP + 64) {
        mark('2');
        if (g2_mode == 1)
            return 0;
        if (g2_mode == 2) {
            g2_mode = 0;
            expect("unhook-self-while-called", UnhookWindowsHookEx(g2), 1);
        }
    }
    return CallNextHookEx(g2, code, wp, lp);
}

static LRESULT CALLBACK g3_proc(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (m->message >= WM_APP && m->message < WM_APP + 64)
        mark('3');
    if (m->message == WM_QUIT)
        mark('q');
    return CallNextHookEx(g3, code, wp, lp);
}

static LRESULT CALLBACK other_proc(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (m->message >= WM_APP && m->message < WM_APP + 64) {
        mark('o');
        hook_thread = GetCurrentThreadId();
    }
    return CallNextHookEx(0, code, wp, lp);
}

static HHOOK other_hook;
static HANDLE go, done;

static DWORD WINAPI hooker(void *p) {
    (void)p;
    // A thread hook for the main thread, installed here; and the global
    // hook g3 removed here.
    other_hook = SetWindowsHookExW(WH_GETMESSAGE, other_proc, 0, main_tid);
    expect("unhook-other-threads-hook", UnhookWindowsHookEx(g3), 1);
    SetEvent(done);
    WaitForSingleObject(go, INFINITE);
    return 0;
}

static void post(UINT m, WPARAM wp) {
    PostThreadMessageW(main_tid, m, wp, 0);
}

static void getmessage_cases(void) {
    MSG msg;
    g1 = SetWindowsHookExW(WH_GETMESSAGE, g1_proc, 0, main_tid);
    g3 = global_hook(WH_GETMESSAGE, g3_proc);
    g2 = SetWindowsHookExW(WH_GETMESSAGE, g2_proc, 0, main_tid);
    expect("getmsg-installed", g1 && g2 && g3, 1);
    PeekMessageW(&msg, 0, 0, 0, PM_NOREMOVE); // the queue exists
    // Order: the thread's hooks newest first, then the global one.
    post(WM_APP + 1, 7);
    reset();
    nseen = 0;
    expect("peek-noremove", PeekMessageW(&msg, 0, WM_APP + 1, WM_APP + 1, PM_NOREMOVE), 1);
    expect("peek-noremove-wparam", msg.wParam, 7);
    expect_trace("getmsg-order", "213");
    expect("getmsg-noremove-flag", seen_remove[0], PM_NOREMOVE);
    reset();
    nseen = 0;
    expect("get", GetMessageW(&msg, 0, WM_APP + 1, WM_APP + 1), 1);
    expect("get-changed-wparam", msg.wParam, 107);
    expect("getmsg-remove-flag", seen_remove[0], PM_REMOVE);
    // A hook that does not call CallNextHookEx ends the chain.
    g2_mode = 1;
    post(WM_APP + 2, 0);
    reset();
    PeekMessageW(&msg, 0, WM_APP + 2, WM_APP + 2, PM_REMOVE);
    expect_trace("getmsg-stopped", "2");
    // A hook removing itself while it runs still reaches the next.
    g2_mode = 2;
    post(WM_APP + 3, 0);
    reset();
    PeekMessageW(&msg, 0, WM_APP + 3, WM_APP + 3, PM_REMOVE);
    expect_trace("getmsg-unhooked-while-called", "213");
    post(WM_APP + 4, 0);
    reset();
    PeekMessageW(&msg, 0, WM_APP + 4, WM_APP + 4, PM_REMOVE);
    expect_trace("getmsg-after-unhook", "13");
    // Another thread removes the global hook and hooks this thread.
    go = CreateEventW(0, TRUE, FALSE, 0);
    done = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, hooker, 0, 0, 0);
    WaitForSingleObject(done, INFINITE);
    expect("other-thread-hook-installed", other_hook != 0, 1);
    post(WM_APP + 5, 0);
    reset();
    PeekMessageW(&msg, 0, WM_APP + 5, WM_APP + 5, PM_REMOVE);
    expect_trace("getmsg-other-threads-hook", "o1");
    expect("other-threads-hook-runs-here", hook_thread == main_tid, 1);
    // Its hook goes with the thread that installed it (D442); Wine 11.22
    // keeps it.
    SetEvent(go);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (!oracle_mode) {
        post(WM_APP + 6, 0);
        reset();
        PeekMessageW(&msg, 0, WM_APP + 6, WM_APP + 6, PM_REMOVE);
        expect_trace("getmsg-installer-ended", "1");
        SetLastError(0);
        expect("unhook-ended-threads-hook", UnhookWindowsHookEx(other_hook), 0);
        expect("unhook-ended-threads-hook-error", GetLastError(), 1404);
    } else {
        UnhookWindowsHookEx(other_hook);
    }
    // WM_QUIT passes through the hook too.
    g3 = global_hook(WH_GETMESSAGE, g3_proc);
    PostQuitMessage(3);
    reset();
    expect("get-quit", GetMessageW(&msg, 0, 0, 0), 0);
    expect_trace("getmsg-quit", "q");
    UnhookWindowsHookEx(g1);
    UnhookWindowsHookEx(g3);
}

// ------------------------------------------------------------ windows

static HWND w1, w2;
static int veto_destroy, veto_focus, veto_activate, veto_minmax, veto_syscommand;
static int got_close, got_destroy, got_nccreate_after_cbt;
static int cbt_create_seen;

static LRESULT CALLBACK wnd_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    switch (m) {
    case WM_NCCREATE:
        if (cbt_create_seen)
            got_nccreate_after_cbt = 1;
        break;
    case WM_APP + 20:
        return 55;
    case WM_CLOSE:
        got_close = 1;
        return 0;
    case WM_DESTROY:
        got_destroy++;
        break;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static ATOM klass;

static HWND make(const WCHAR *name, int cx) {
    return CreateWindowExW(0, (LPCWSTR)(ULONG_PTR)klass, name, WS_OVERLAPPEDWINDOW, 10, 10, cx, 100, 0, 0, self, 0);
}

// WH_CALLWNDPROC and WH_CALLWNDPROCRET.
static int cwp_sender_here;
static LRESULT cwpret_result;
static WPARAM cwpret_wparam;

static LRESULT CALLBACK cwp_proc(int code, WPARAM wp, LPARAM lp) {
    CWPSTRUCT *c = (CWPSTRUCT *)lp;
    if (code == HC_ACTION && c->hwnd == w1 && c->message >= WM_APP + 20 && c->message <= WM_APP + 22) {
        cwp_sender_here = (int)wp;
        mark('c');
    }
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK cwpret_proc(int code, WPARAM wp, LPARAM lp) {
    CWPRETSTRUCT *c = (CWPRETSTRUCT *)lp;
    if (code == HC_ACTION && c->hwnd == w1 && c->message >= WM_APP + 20 && c->message <= WM_APP + 22) {
        cwpret_result = c->lResult;
        cwpret_wparam = wp;
        mark('r');
    }
    return CallNextHookEx(0, code, wp, lp);
}

static DWORD WINAPI sender(void *p) {
    (void)p;
    SendMessageW(w1, WM_APP + 20, 0, 0);
    return 0;
}

static void callwndproc_cases(void) {
    HHOOK a = SetWindowsHookExW(WH_CALLWNDPROC, cwp_proc, 0, main_tid);
    HHOOK b = SetWindowsHookExW(WH_CALLWNDPROCRET, cwpret_proc, 0, main_tid);
    reset();
    expect("send-result", SendMessageW(w1, WM_APP + 20, 0, 0), 55);
    expect_trace("cwp-order", "cr");
    expect("cwp-sender-is-this-thread", cwp_sender_here != 0, 1);
    expect("cwpret-result", cwpret_result, 55);
    expect("cwpret-wparam-nonzero", cwpret_wparam != 0, 1);
    // DispatchMessage of a posted message is no send.
    PostMessageW(w1, WM_APP + 21, 0, 0);
    MSG msg;
    reset();
    while (PeekMessageW(&msg, w1, WM_APP + 21, WM_APP + 21, PM_REMOVE))
        DispatchMessageW(&msg);
    expect_trace("cwp-not-for-dispatch", "");
    // Sent by another thread: called on this one, wParam 0.
    reset();
    HANDLE t = CreateThread(0, 0, sender, 0, 0, 0);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 5000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) {
        while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&msg);
    }
    CloseHandle(t);
    expect_trace("cwp-cross-thread", "cr");
    expect("cwp-sender-other-thread", cwp_sender_here, 0);
    UnhookWindowsHookEx(a);
    UnhookWindowsHookEx(b);
    reset();
    SendMessageW(w1, WM_APP + 20, 0, 0);
    expect_trace("cwp-after-unhook", "");
}

// WH_CBT.
static WPARAM cbt_wp[16];
static int cbt_code[16];
static int ncbt;
static HWND create_after;
static int create_cx;
static WCHAR create_class_first;
static BOOL activate_mouse;
static HWND activate_active;
static LPARAM focus_old, minmax_lp;

static LRESULT CALLBACK cbt_proc(int code, WPARAM wp, LPARAM lp) {
    if (ncbt < 16) {
        cbt_code[ncbt] = code;
        cbt_wp[ncbt] = wp;
        ncbt++;
    }
    switch (code) {
    case HCBT_CREATEWND: {
        CBT_CREATEWNDW *c = (CBT_CREATEWNDW *)lp;
        cbt_create_seen = 1;
        create_after = c->hwndInsertAfter;
        create_cx = c->lpcs->cx;
        if ((ULONG_PTR)c->lpcs->lpszClass == (ULONG_PTR)klass)
            create_class_first = 1;
        if (c->lpcs->lpszName && c->lpcs->lpszName[0] == L'v')
            return 1;
        if (c->lpcs->lpszName && c->lpcs->lpszName[0] == L'w')
            c->lpcs->cx = 333;
        break;
    }
    case HCBT_DESTROYWND:
        if (veto_destroy)
            return 1;
        break;
    case HCBT_SETFOCUS:
        focus_old = lp;
        if (veto_focus)
            return 1;
        break;
    case HCBT_ACTIVATE: {
        CBTACTIVATESTRUCT *s = (CBTACTIVATESTRUCT *)lp;
        activate_mouse = s->fMouse;
        activate_active = s->hWndActive;
        if (veto_activate)
            return 1;
        break;
    }
    case HCBT_MINMAX:
        minmax_lp = lp & 0xFFFF;
        if (veto_minmax)
            return 1;
        break;
    case HCBT_SYSCOMMAND:
        if (veto_syscommand)
            return 1;
        break;
    }
    return CallNextHookEx(0, code, wp, lp);
}

static int saw(int code, WPARAM wp) {
    for (int i = 0; i < ncbt; i++)
        if (cbt_code[i] == code && cbt_wp[i] == wp)
            return 1;
    return 0;
}

static int saw_code(int code) {
    for (int i = 0; i < ncbt; i++)
        if (cbt_code[i] == code)
            return 1;
    return 0;
}

static void cbt_cases(void) {
    HHOOK h = SetWindowsHookExW(WH_CBT, cbt_proc, 0, main_tid);
    expect("cbt-installed", h != 0, 1);
    // HCBT_CREATEWND: the window exists, before WM_NCCREATE, with its
    // CREATESTRUCT and hwndInsertAfter.
    ncbt = 0;
    cbt_create_seen = 0;
    got_nccreate_after_cbt = 0;
    HWND c = make(L"plain", 200);
    expect("cbt-create-made", c != 0, 1);
    expect("cbt-create-wparam", ncbt > 0 && cbt_code[0] == HCBT_CREATEWND && cbt_wp[0] == (WPARAM)c, 1);
    expect("cbt-create-before-nccreate", got_nccreate_after_cbt, 1);
    expect("cbt-create-class", create_class_first, 1);
    expect("cbt-create-cx", create_cx, 200);
    expect("cbt-create-insert-after-top", (long long)(ULONG_PTR)create_after, 0);
    // A veto: no window, no WM_DESTROY.
    got_destroy = 0;
    expect("cbt-create-veto", make(L"veto", 200) == 0, 1);
    expect("cbt-create-veto-no-destroy", got_destroy, 0);
    // A changed size.
    HWND wide = make(L"wide", 200);
    RECT r;
    GetWindowRect(wide, &r);
    expect("cbt-create-changed-cx", r.right - r.left, 333);
    // HCBT_DESTROYWND, vetoed then allowed.
    veto_destroy = 1;
    ncbt = 0;
    expect("cbt-destroy-veto", DestroyWindow(wide), 0);
    expect("cbt-destroy-veto-alive", IsWindow(wide) != 0, 1);
    expect("cbt-destroy-wparam", saw(HCBT_DESTROYWND, (WPARAM)wide), 1);
    veto_destroy = 0;
    got_destroy = 0;
    expect("cbt-destroy", DestroyWindow(wide), 1);
    expect("cbt-destroy-sent-wm-destroy", got_destroy, 1);
    // HCBT_ACTIVATE: SetActiveWindow, vetoed then allowed.
    HWND before = GetActiveWindow();
    veto_activate = 1;
    ncbt = 0;
    HWND target = before == w2 ? c : w2;
    expect("cbt-activate-veto", SetActiveWindow(target) == 0, 1);
    expect("cbt-activate-veto-kept", GetActiveWindow() == before, 1);
    expect("cbt-activate-wparam", saw(HCBT_ACTIVATE, (WPARAM)target), 1);
    expect("cbt-activate-fmouse", activate_mouse, 0);
    expect("cbt-activate-active", activate_active == before, 1);
    veto_activate = 0;
    SetActiveWindow(target);
    expect("cbt-activate", GetActiveWindow() == target, 1);
    // HCBT_SETFOCUS: (new focus, old focus), vetoed.
    HWND old = GetFocus();
    HWND to = old == w1 ? target : w1;
    veto_focus = 1;
    ncbt = 0;
    expect("cbt-setfocus-veto", SetFocus(to) == 0, 1);
    expect("cbt-setfocus-veto-kept", GetFocus() == old, 1);
    expect("cbt-setfocus-wparam", saw(HCBT_SETFOCUS, (WPARAM)to), 1);
    expect("cbt-setfocus-lparam", focus_old == (LPARAM)old, 1);
    veto_focus = 0;
    // HCBT_MINMAX: a minimize vetoed.
    veto_minmax = 1;
    ncbt = 0;
    ShowWindow(c, SW_MINIMIZE);
    expect("cbt-minmax-wparam", saw(HCBT_MINMAX, (WPARAM)c), 1);
    expect("cbt-minmax-lparam", minmax_lp, SW_MINIMIZE);
    expect("cbt-minmax-veto-not-iconic", IsIconic(c), 0);
    veto_minmax = 0;
    // HCBT_SYSCOMMAND: SC_CLOSE through DefWindowProc, vetoed.
    veto_syscommand = 1;
    got_close = 0;
    ncbt = 0;
    SendMessageW(c, WM_SYSCOMMAND, SC_CLOSE, 0);
    expect("cbt-syscommand-wparam", saw(HCBT_SYSCOMMAND, SC_CLOSE), 1);
    expect("cbt-syscommand-veto-no-close", got_close, 0);
    veto_syscommand = 0;
    SendMessageW(c, WM_SYSCOMMAND, SC_CLOSE, 0);
    expect("cbt-syscommand-close", got_close, 1);
    expect("cbt-no-skipped-without-input", saw_code(HCBT_KEYSKIPPED) || saw_code(HCBT_CLICKSKIPPED), 0);
    UnhookWindowsHookEx(h);
    DestroyWindow(c);
}

// WH_SYSMSGFILTER and WH_MSGFILTER in DialogBox's loop.
static int msgfilter_code = -1, sysmsgfilter_calls;
static UINT msgfilter_message;

static LRESULT CALLBACK sysmsgfilter_proc(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (code >= 0 && m->message == WM_APP + 30)
        sysmsgfilter_calls++;
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK msgfilter_proc(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (code >= 0 && m->message == WM_APP + 30) {
        msgfilter_code = code;
        msgfilter_message = m->message;
        EndDialog(m->hwnd, 42);
        return 1;
    }
    return CallNextHookEx(0, code, wp, lp);
}

static INT_PTR CALLBACK dlg_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    (void)wp;
    (void)lp;
    if (m == WM_INITDIALOG) {
        PostMessageW(h, WM_APP + 30, 0, 0);
        return TRUE;
    }
    if (m == WM_APP + 30)
        EndDialog(h, 7); // reached only without the filter
    return FALSE;
}

static void msgfilter_cases(void) {
    // An empty dialog: DLGTEMPLATE, no menu, the default class, no title.
    static WORD tpl[16];
    zero(tpl, sizeof tpl);
    DLGTEMPLATE *d = (DLGTEMPLATE *)tpl;
    d->style = WS_POPUP | WS_CAPTION;
    d->cx = 100;
    d->cy = 50;
    HHOOK s = global_hook(WH_SYSMSGFILTER, sysmsgfilter_proc);
    HHOOK m = SetWindowsHookExW(WH_MSGFILTER, msgfilter_proc, 0, main_tid);
    INT_PTR r = DialogBoxIndirectParamW(self, d, w1, dlg_proc, 0);
    expect("msgfilter-dialog-result", r, 42);
    expect("msgfilter-code-dialogbox", msgfilter_code, MSGF_DIALOGBOX);
    expect("msgfilter-message", msgfilter_message, WM_APP + 30);
    expect("sysmsgfilter-first", sysmsgfilter_calls, 1);
    UnhookWindowsHookEx(s);
    UnhookWindowsHookEx(m);
}

static void input_hook_cases(void) {
    static const int types[] = {WH_KEYBOARD, WH_MOUSE};
    for (int i = 0; i < 2; i++) {
        HHOOK h = SetWindowsHookExW(types[i], nop_proc, 0, main_tid);
        expect(i ? "mouse-hook-installed" : "keyboard-hook-installed", h != 0, 1);
        UnhookWindowsHookEx(h);
    }
    HHOOK k = SetWindowsHookExW(WH_KEYBOARD_LL, nop_proc, self, 0);
    expect("keyboard-ll-installed", k != 0, 1);
    UnhookWindowsHookEx(k);
    HHOOK f = SetWindowsHookExW(WH_FOREGROUNDIDLE, nop_proc, 0, main_tid);
    expect("foregroundidle-installed", f != 0, 1);
    UnhookWindowsHookEx(f);
    out("absent keyboard-mouse-input sendinput\n");
}

static void window_cases(void) {
    WNDCLASSW wc;
    zero(&wc, sizeof wc);
    wc.lpfnWndProc = wnd_proc;
    wc.hInstance = self;
    wc.lpszClassName = L"MinwineHooks";
    klass = RegisterClassW(&wc);
    w1 = make(L"one", 200);
    w2 = make(L"two", 200);
    expect("windows-made", w1 && w2, 1);
    ShowWindow(w1, SW_SHOW);
    ShowWindow(w2, SW_SHOW);
    callwndproc_cases();
    cbt_cases();
    msgfilter_cases();
    input_hook_cases();
    DestroyWindow(w2);
    DestroyWindow(w1);
}

/// The first argument after the program's name.
static const WCHAR *arg(void) {
    const WCHAR *c = GetCommandLineW();
    if (*c == L'"') {
        c++;
        while (*c && *c != L'"')
            c++;
        if (*c)
            c++;
    } else {
        while (*c && *c != L' ')
            c++;
    }
    while (*c == L' ')
        c++;
    return c;
}

void entry(void) {
    const WCHAR *a = arg();
    oracle_mode = a[0] == L'o' && a[1] == L'r' && a[2] == L'a' && a[3] == L'c' && a[4] == L'l' && a[5] == L'e';
    self = GetModuleHandleW(0);
    main_tid = GetCurrentThreadId();
    error_cases();
    getmessage_cases();
    if (oracle_mode) {
        out("hooks oracle: done\n");
        ExitProcess(0);
    }
    window_cases();
    out(failures ? "hooks: fail\n" : "hooks: pass\n");
    ExitProcess(failures);
}
