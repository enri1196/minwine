// level: crt
// link: user32
//
// M11, self-checking (P13, D1316): the hook functions older than
// SetWindowsHookEx, and CallMsgFilter. Which chain CallMsgFilter calls first,
// and that the second is skipped, is Microsoft Learn's; that SetWindowsHook
// hooks the calling thread, and returns NULL for its first hook of a type, is
// native run r2's (52106714478, D1419). The error codes are inferred: that run
// has others than minwine had, but does not show them.
#include "m11_b_p13.h"

static int got, sys, msgs, sys_answer, seen_code;
static WPARAM seen_char;
static LRESULT CALLBACK on_get(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION && ((MSG *)lp)->message == WM_APP) got++;
    return CallNextHookEx(NULL, code, wp, lp);
}
static LRESULT CALLBACK on_get_too(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION && ((MSG *)lp)->message == WM_APP) got += 100;
    return CallNextHookEx(NULL, code, wp, lp);
}
static LRESULT CALLBACK on_sys(int code, WPARAM wp, LPARAM lp) {
    (void)wp;
    sys++, seen_code = code, seen_char = ((MSG *)lp)->wParam;
    return sys_answer;
}
static LRESULT CALLBACK on_msg(int code, WPARAM wp, LPARAM lp) {
    (void)wp;
    msgs++, seen_code = code, seen_char = ((MSG *)lp)->wParam;
    return code == 7;
}
static int pump(void) {
    got = 0;
    PostThreadMessageW(GetCurrentThreadId(), WM_APP, 0, 0);
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    return got;
}
static DWORD WINAPI other(void *unused) {
    (void)unused;
    int n = pump();
    // Its own thread's hooks only.
    int none = !UnhookWindowsHook(WH_GETMESSAGE, on_get);
    return n == 0 && none;
}

int main(void) {
    HHOOK a = SetWindowsHookW(WH_GETMESSAGE, on_get);
    check("first-is-null", a == NULL);
    is("called", pump(), 1);
    HHOOK b = SetWindowsHookA(WH_GETMESSAGE, on_get_too);
    check("second-is-not", b != NULL);
    is("both", pump(), 101);
    HANDLE t = CreateThread(NULL, 0, other, NULL, 0, NULL);
    DWORD v = 0;
    WaitForSingleObject(t, 10000), GetExitCodeThread(t, &v), CloseHandle(t);
    check("this-thread-only", v == 1);
    minwine_own("unhook-other-type", !UnhookWindowsHook(WH_CBT, on_get) && GetLastError() == ERROR_HOOK_NOT_INSTALLED);
    check("unhook", UnhookWindowsHook(WH_GETMESSAGE, on_get));
    is("one-left", pump(), 100);
    minwine_own("unhook-again", !UnhookWindowsHook(WH_GETMESSAGE, on_get) && GetLastError() == ERROR_HOOK_NOT_INSTALLED);
    check("handle-gone", !UnhookWindowsHookEx(a));
    check("unhook-by-handle", UnhookWindowsHookEx(b) && !UnhookWindowsHook(WH_GETMESSAGE, on_get_too));
    is("none-left", pump(), 0);
    minwine_own("null-procedure", !SetWindowsHookW(WH_GETMESSAGE, NULL) && GetLastError() == ERROR_INVALID_FILTER_PROC);
    minwine_own("bad-type", !SetWindowsHookW(99, on_get) && GetLastError() == ERROR_INVALID_HOOK_FILTER);
    // The same procedure twice: one goes at a time.
    SetWindowsHookW(WH_GETMESSAGE, on_get), SetWindowsHookW(WH_GETMESSAGE, on_get);
    is("twice", pump(), 2);
    UnhookWindowsHook(WH_GETMESSAGE, on_get);
    is("once", pump(), 1);
    check("last", UnhookWindowsHook(WH_GETMESSAGE, on_get) && !UnhookWindowsHook(WH_GETMESSAGE, on_get));

    MSG m = {.message = WM_CHAR, .wParam = 'x'};
    check("filter-no-hook", !CallMsgFilterW(&m, 5));
    // WH_SYSMSGFILTER is global only (Learn), and a global hook is a DLL's.
    HMODULE dll = LoadLibraryA(sizeof(void *) == 8 ? "hook_dll.dll" : "m11_wow64_hook_dll.dll");
    void (*forward)(HOOKPROC) = (void (*)(HOOKPROC))(void *)GetProcAddress(dll, "hook_forward");
    if (forward) forward(on_sys);
    HHOOK s = SetWindowsHookExW(WH_SYSMSGFILTER, (HOOKPROC)(void *)GetProcAddress(dll, "hook_proc"), dll, 0);
    HHOOK f = SetWindowsHookExW(WH_MSGFILTER, on_msg, NULL, GetCurrentThreadId());
    if (!s || !f) printf("filter-hooks: %d %d, error %lu\n", !!s, !!f, GetLastError());
    check("filter-hooks", s && f);
    check("filter-both", !CallMsgFilterW(&m, 5) && sys == 1 && msgs == 1 && seen_code == 5);
    check("filter-second-answers", CallMsgFilterW(&m, 7) == TRUE && sys == 2 && msgs == 2);
    sys_answer = 3;
    check("filter-first-answers", CallMsgFilterW(&m, 7) == TRUE && sys == 3 && msgs == 2);
    sys_answer = 0;
    // A hook set by the W function sees an A caller's character in Unicode.
    m.wParam = 0x80;
    check("filter-ansi", !CallMsgFilterA(&m, 1) && seen_char == 0x20AC && m.wParam == 0x80);
    check("filter-plain-name", !(CallMsgFilter)(&m, 1) && seen_char == 0x20AC);
    check("filter-wide", !CallMsgFilterW(&m, 1) && seen_char == 0x80);
    UnhookWindowsHookEx(s), UnhookWindowsHookEx(f);
    printf("%d failures\n", failures);
    return failures;
}
