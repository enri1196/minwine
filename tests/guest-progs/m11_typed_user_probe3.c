// level: crt
// link: user32 gdi32 ole32
// cflags: -fms-extensions
//
// M11, D1499 (observation only): what runs D35 and D36 left open about user32's core:
// the last error of a window made hidden, by its style; a child in its parent's
// WM_NCDESTROY; a layered child's messages; which message numbers may not be posted;
// properties without a value; text sizes in one character set. Prints no address,
// handle or id.
#define USER_PROBES_ONLY
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused"
#include "m11_typed_user_probe2.c"
#pragma clang diagnostic pop

static int asks_kid(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (h != main_one || (m != WM_DESTROY && m != WM_NCDESTROY)) return 0;
    SetLastError(5);
    const BOOL there = IsWindow(kid);
    const HWND up = GetParent(kid);
    note(" %x: there %d parent %d/%lu", m, there, up == h, GetLastError());
    note(" child %d enumerated", GetWindow(h, GW_CHILD) != NULL);
    return 0;
}
static void kid_at_end(void) {
    act = asks_kid;
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
    DestroyWindow(main_one), told("the child");
}
static void hidden_errors(void) {
    static const DWORD all[] = {0, WS_POPUP, WS_POPUP | WS_CAPTION, WS_POPUP | WS_THICKFRAME, WS_POPUP | WS_BORDER, WS_POPUP | WS_SYSMENU | WS_CAPTION,
                                WS_CAPTION, WS_CHILD, WS_CHILD | WS_CAPTION, WS_CHILD | WS_THICKFRAME, WS_POPUP | WS_VSCROLL};
    main_one = make(NULL, WS_POPUP);
    for (int visible = 0; visible < 2; visible++)
        for (size_t i = 0; i < COUNT(all); i++) {
            const DWORD style = all[i] | (visible ? WS_VISIBLE : 0);
            SetLastError(5);
            HWND h = make(all[i] & WS_CHILD ? main_one : NULL, style);
            const DWORD made_with = GetLastError();
            SetLastError(5), DestroyWindow(h);
            say("%x: made %lu destroyed %lu", (unsigned)style, made_with, GetLastError());
        }
}
static int all_styles(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp, LRESULT *r UNUSED) {
    if (m == WM_STYLECHANGING || m == WM_STYLECHANGED) {
        const STYLESTRUCT *s = (void *)lp;
        note(" %x(%d %x %x)", m, (int)wp, (unsigned)s->styleOld, (unsigned)s->styleNew);
    } else
        note(" %x", m);
    return 0;
}
static void layered_kid(void) {
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD), act = all_styles;
    static const LONG ex[] = {WS_EX_LAYERED, WS_EX_LAYERED | WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST};
    for (size_t i = 0; i < COUNT(ex); i++) {
        SetLastError(5);
        LONG r = SetWindowLongW(kid, GWL_EXSTYLE, ex[i]);
        note(" -> %x/%lu", (unsigned)r, GetLastError()), printf("child %x", (unsigned)ex[i]), told("");
    }
    HWND k = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, L"probe", L"", WS_CHILD, 0, 0, 5, 5, main_one, NULL, NULL, NULL);
    *trace = 0, say("made layered %d ex %x", k != NULL, (unsigned)GetWindowLongW(k, GWL_EXSTYLE));
}
/// The message numbers for which `f` fails, as ranges with the error.
static void ranges(const char *what, BOOL (*f)(UINT)) {
    UINT from = 0;
    DWORD was = 0;
    for (UINT m = 0; m <= 0x400; m++) {
        SetLastError(5);
        const BOOL ok = m == 0x400 || f(m);
        const DWORD e = ok ? 0 : GetLastError() + 1;
        if (e == was) continue;
        if (was) note(" %x-%x:%lu", from, m - 1, was - 1);
        from = m, was = e;
    }
    told(what);
}
static HWND target;
static BOOL f_post(UINT m) {
    MSG q;
    const BOOL ok = PostMessageW(target, m, 0, 0);
    const DWORD e = GetLastError();
    while (PeekMessageW(&q, NULL, 0, 0, PM_REMOVE)) {}
    return SetLastError(e), ok;
}
static BOOL f_post_thread(UINT m) {
    MSG q;
    const BOOL ok = PostThreadMessageW(GetCurrentThreadId(), m, 0, 0);
    const DWORD e = GetLastError();
    while (PeekMessageW(&q, NULL, 0, 0, PM_REMOVE)) {}
    return SetLastError(e), ok;
}
static BOOL f_notify(UINT m) { return SendNotifyMessageW(target, m, 0, 0); }
static BOOL f_callback(UINT m) { return SendMessageCallbackW(target, m, 0, 0, sent_back, 0); }
static int swallows(HWND h UNUSED, UINT m UNUSED, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r) { return *r = 0, 1; }
/// A thread that no WM_QUIT ends.
static DWORD WINAPI stays(void *ready) {
    of_thread = make(NULL, WS_POPUP), SetEvent(ready);
    MSG m;
    for (;;) GetMessageW(&m, NULL, 0, 0), DispatchMessageW(&m);
}
static void not_posted(void) {
    HANDLE ready = event();
    start(stays, ready), WaitForSingleObject(ready, 5000);
    main_one = make(NULL, WS_POPUP), act = swallows;
    target = main_one, ranges("posted to the own window", f_post), ranges("posted to the thread", f_post_thread);
    ranges("notified, own", f_notify), ranges("with a callback, own", f_callback);
    target = of_thread, ranges("posted to another thread's window", f_post), ranges("notified", f_notify), ranges("with a callback", f_callback);
}
static void no_value(void) {
    main_one = make(NULL, WS_POPUP), each_mode = 0;
    WORKED(SetPropW(main_one, L"zero", NULL));
    WORKED(GetPropW(main_one, L"zero"));
    int n = EnumPropsW(main_one, each_prop);
    note(" -> %d", n), told("listed");
    WORKED(RemovePropW(main_one, L"zero"));
    WORKED(RemovePropW(main_one, L"zero"));
    n = EnumPropsW(main_one, each_prop), note(" -> %d", n), told("removed");
}
static void same_set(void) {
    static union {
        WCHAR w[100];
        char a[200];
    } b;
    static const WPARAM all[] = {0, 1, 3, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, (WPARAM)-1};
    HWND w = make(NULL, WS_POPUP), a = make_a(NULL, WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++) {
        memset(&b, 0, sizeof b), b.w[0] = 'z';
        int r = (int)DefWindowProcW(w, WM_GETTEXT, all[i], (LPARAM)b.w);
        note(" W %d [%.5ls]", r, b.w), memset(&b, 0, sizeof b), b.a[0] = 'z';
        r = (int)DefWindowProcA(a, WM_GETTEXT, all[i], (LPARAM)b.a);
        note(" A %d [%.5s]", r, b.a), printf("size %lld", (long long)all[i]), told("");
    }
    HRGN g = CreateRectRgn(0, 0, 5, 5);
    SetLastError(5);
    int k = GetUpdateRgn(GetDesktopWindow(), g, FALSE);
    say("GetUpdateRgn of the desktop: %d/%lu", k, GetLastError());
    RECT q;
    k = GetRgnBox(g, &q), say("what is there: %d", k);
}
static const Part third[] = {
    {"kid-at-end", kid_at_end, 0}, {"hidden-errors", hidden_errors, 0}, {"layered-kid", layered_kid, 0},
    {"not-posted", not_posted, 0}, {"no-value", no_value, 0},           {"same-set", same_set, 0},
};
int main(int argc, char **argv) {
    classes();
    (void)first_main;
    run_parts(third, COUNT(third), argc, argv);
    return 0;
}
