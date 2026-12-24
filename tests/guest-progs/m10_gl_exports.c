// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
// link: user32 gdi32
//
// The functions Mesa's opengl32.dll and libgallium_wgl.dll import that
// minwine lacked (docs/zink-plan.md slice 2), and the A forms of
// ChangeDisplaySettings, which older OpenGL games call:
//   SetWindowsHookExA   SetWindowsHookExW's errors, thread and chain rules
//                       and UnhookWindowsHookEx, and the text an ANSI hook
//                       procedure sees (D1085): a window's names in
//                       HCBT_CREATEWND, WM_SETTEXT's and WM_GETTEXT's text
//                       and character messages, whichever function made them
//                       and through CallNextHookEx to a hook of the other
//                       character set
//   GetGlyphOutlineA    GetGlyphOutlineW for the code page's character
//   HeapWalk            every block of a private heap as HeapAlloc and
//                       HeapFree left it, regions and uncommitted ranges,
//                       ERROR_NO_MORE_ITEMS at the end, a bad handle
//   ChangeDisplaySettingsA, ...ExA   the W forms' answers for a DEVMODEA
//   DescribePixelFormat, GetPixelFormat   opengl32's WGL (D546)
//
// Windows are message-only ones (D543): no display is needed. Without an
// argument it prints what Learn documents and Wine 11.23 answers alike (case
// m10_gl_exports, a golden). With `selfcheck` it checks the rest itself
// (case m10_gl_exports_selfcheck): the text of D1085 and D1093 (Wine 11.23
// converts only a creation's names, and shows other text as it was sent),
// what the entries of a walk say of each region, moveable blocks, and what
// depends on minwine. Native run 51442191743 corrected the text of
// WM_GETTEXT, the WH_GETMESSAGE chain, the walk's regions and moveable
// blocks; what comes after its first access violation (HeapWalk(NULL), not
// called any more) run 51456555842 showed: of two return hooks of different
// character sets the second sees no usable text at WM_GETTEXT, the regions of a
// large heap are not all as those of a small one, and a global hook with the exe
// as its module is refused (D1094), so the golden mode's has a DLL's.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;
static HINSTANCE self;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

// ------------------------------------------------------------ hooks

// The text the hooks saw since clear(), in the order of the calls.
static char seen[1024];

static void clear(void) { seen[0] = 0; }

static void add(const char *what) {
    if (strlen(seen) + strlen(what) + 2 < sizeof seen) {
        strcat(seen, " ");
        strcat(seen, what);
    }
}

static void add_a(const char *tag, const char *s) {
    char b[256];
    int n = sprintf(b, "%s=a", tag);
    for (; s && *s && n < 240; s++)
        n += sprintf(b + n, ":%02x", (unsigned char)*s);
    add(b);
}

static void add_w(const char *tag, const WCHAR *s) {
    char b[256];
    int n = sprintf(b, "%s=w", tag);
    for (; s && *s && n < 240; s++)
        n += sprintf(b + n, ":%x", *s);
    add(b);
}

static void add_n(const char *tag, unsigned long long v) {
    char b[64];
    sprintf(b, "%s=%llx", tag, v);
    add(b);
}

static void saw(const char *what) { printf("%s:%s\n", what, seen); }

static void expect(const char *what, const char *want) {
    int ok = strcmp(seen, want) == 0;
    check(what, ok);
    if (!ok)
        printf("  saw %s\n  want%s\n", seen, want);
}

static HWND target; // only this window's messages are recorded

static void message_text(int ansi, HWND hwnd, UINT m, WPARAM wp, LPARAM lp, int after) {
    const char *t = ansi ? "A" : "W";
    if (hwnd != target)
        return;
    if (m == WM_GETTEXT && after) {
        // In the window's character set, whatever the hook's.
        if (IsWindowUnicode(hwnd))
            add_w(t, (const WCHAR *)lp);
        else
            add_a(t, (const char *)lp);
        add_n("size", wp);
    } else if (m == WM_SETTEXT || (lp && (m == LB_ADDSTRING || m == EM_REPLACESEL))) {
        if (ansi)
            add_a(t, (const char *)lp);
        else
            add_w(t, (const WCHAR *)lp);
    } else if (m == WM_CHAR) {
        add_n(t, wp);
    }
}

static LRESULT CALLBACK call_a(int code, WPARAM wp, LPARAM lp) {
    CWPSTRUCT *c = (CWPSTRUCT *)lp;
    if (code == HC_ACTION)
        message_text(1, c->hwnd, c->message, c->wParam, c->lParam, 0);
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK call_w(int code, WPARAM wp, LPARAM lp) {
    CWPSTRUCT *c = (CWPSTRUCT *)lp;
    if (code == HC_ACTION)
        message_text(0, c->hwnd, c->message, c->wParam, c->lParam, 0);
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK ret_a(int code, WPARAM wp, LPARAM lp) {
    CWPRETSTRUCT *c = (CWPRETSTRUCT *)lp;
    if (code == HC_ACTION)
        message_text(1, c->hwnd, c->message, c->wParam, c->lParam, 1);
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK ret_w(int code, WPARAM wp, LPARAM lp) {
    CWPRETSTRUCT *c = (CWPRETSTRUCT *)lp;
    if (code == HC_ACTION)
        message_text(0, c->hwnd, c->message, c->wParam, c->lParam, 1);
    return CallNextHookEx(0, code, wp, lp);
}

static int veto, resize, restyle;

static LRESULT CALLBACK cbt_a(int code, WPARAM wp, LPARAM lp) {
    if (code == HCBT_CREATEWND) {
        CREATESTRUCTA *cs = ((CBT_CREATEWNDA *)lp)->lpcs;
        add_a("name", cs->lpszName);
        if (!IS_INTRESOURCE(cs->lpszClass))
            add_a("class", cs->lpszClass);
        if (resize) {
            cs->x = 11, cs->y = 12;
            cs->cx = 77, cs->cy = 55;
        }
        if (restyle) {
            cs->style |= WS_BORDER, cs->dwExStyle |= WS_EX_TOOLWINDOW;
            cs->lpCreateParams = &restyle, cs->lpszName = "other";
        }
        if (veto)
            return 1;
    }
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK cbt_w(int code, WPARAM wp, LPARAM lp) {
    if (code == HCBT_CREATEWND) {
        CREATESTRUCTW *cs = ((CBT_CREATEWNDW *)lp)->lpcs;
        add_w("name", cs->lpszName);
        add_n("cx", (unsigned)cs->cx);
        if (restyle) {
            cs->style |= WS_BORDER, cs->dwExStyle |= WS_EX_TOOLWINDOW;
            cs->lpCreateParams = &restyle, cs->lpszName = L"other";
        }
    }
    return CallNextHookEx(0, code, wp, lp);
}

// What WM_CREATE shows of a window whose hook changed its CREATESTRUCT.
static int as_asked, created_cx;

static LRESULT CALLBACK created_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NCCREATE || m == WM_CREATE) {
        const CREATESTRUCTW *c = (const CREATESTRUCTW *)l;
        as_asked += c->style == (LONG)WS_POPUP && c->dwExStyle == 0 && c->lpCreateParams == &as_asked &&
                    wcscmp(c->lpszName, L"asked") == 0;
        created_cx = c->cx;
    }
    return DefWindowProcW(h, m, w, l);
}

static WPARAM change_char;
static UINT change_from;

static LRESULT CALLBACK get_a(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (code == HC_ACTION && m->message == WM_CHAR)
        add_n("A", m->wParam);
    if (code == HC_ACTION && change_from && m->message == change_from) {
        m->message = WM_CHAR;
        m->wParam = change_char;
    }
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK get_w(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (code == HC_ACTION && m->message == WM_CHAR)
        add_n("W", m->wParam);
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK nop(int code, WPARAM wp, LPARAM lp) { return CallNextHookEx(0, code, wp, lp); }

// A global hook needs the module of a DLL (D1094): hook_dll.dll's procedure
// calls `proc`. One at a time.
#ifdef __i386__
#define HOOK_DLL L"m11_wow64_hook_dll.dll"
#else
#define HOOK_DLL L"hook_dll.dll"
#endif
static HMODULE dll;
static HOOKPROC dll_proc;

static HHOOK global_hook(int id, HOOKPROC proc) {
    if (!dll) {
        dll = LoadLibraryW(HOOK_DLL);
        dll_proc = (HOOKPROC)(void *)GetProcAddress(dll, "hook_proc");
    }
    void (*forward)(HOOKPROC) = (void (*)(HOOKPROC))(void *)GetProcAddress(dll, "hook_forward");
    if (!forward || !dll_proc)
        return NULL;
    forward(proc);
    return SetWindowsHookExA(id, dll_proc, dll, 0);
}

static LRESULT CALLBACK window_proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

static LRESULT CALLBACK ansi_proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcA(h, m, w, l); }

static HWND window(const WCHAR *name) {
    return CreateWindowExW(0, L"GlExports", name, WS_POPUP, 1, 2, 30, 40, HWND_MESSAGE, 0, self, 0);
}

static void install_error(const char *what, int id, HOOKPROC proc, HINSTANCE module, DWORD thread) {
    SetLastError(0xdeadbeef);
    HHOOK h = SetWindowsHookExA(id, proc, module, thread);
    printf("install %s: %s error=%lu\n", what, h ? "yes" : "no", h ? 0 : GetLastError());
    if (h)
        UnhookWindowsHookEx(h);
}

static void hook_errors(void) {
    DWORD tid = GetCurrentThreadId();
    install_error("NULL procedure", WH_CBT, NULL, NULL, tid);
    install_error("journal", WH_JOURNALRECORD, nop, self, 0);
    install_error("low-level for a thread", WH_KEYBOARD_LL, nop, self, tid);
    install_error("global without a module", WH_CBT, nop, NULL, 0);
    install_error("no such thread", WH_CBT, nop, NULL, 0x7ffffff0);
    install_error("low-level", WH_MOUSE_LL, nop, NULL, 0);
    HHOOK h = SetWindowsHookExA(WH_CBT, nop, NULL, tid);
    printf("unhook: %d\n", UnhookWindowsHookEx(h));
    SetLastError(0);
    BOOL again = UnhookWindowsHookEx(h);
    printf("unhook again: %d error=%lu\n", again, GetLastError());
}

static MSG next_message(int ansi) {
    MSG m;
    memset(&m, 0, sizeof m);
    if (ansi)
        PeekMessageA(&m, target, 0, 0, PM_REMOVE);
    else
        PeekMessageW(&m, target, 0, 0, PM_REMOVE);
    return m;
}

// An ANSI hook alone: the text of Unicode and ANSI callers.
static void hook_text(void) {
    DWORD tid = GetCurrentThreadId();
    HHOOK h = SetWindowsHookExA(WH_CBT, cbt_a, NULL, tid);
    clear();
    // U+20AC is 0x80 in code page 1252, U+3042 is not in it.
    target = window(L"caf\u00e9 \u20ac \u3042");
    saw("an A hook sees CreateWindowExW's names");
    WCHAR w[64];
    int n = GetWindowTextW(target, w, 64);
    printf("the window's text is unchanged: %d %d\n", n, wcscmp(w, L"caf\u00e9 \u20ac \u3042") == 0);
    clear();
    veto = 1;
    HWND none = window(L"veto");
    veto = 0;
    printf("a veto: %d\n", none == NULL);
    UnhookWindowsHookEx(h);
    clear();
    HWND other = window(L"unhooked");
    saw("after UnhookWindowsHookEx");
    DestroyWindow(other);

    h = SetWindowsHookExA(WH_CALLWNDPROC, call_a, NULL, tid);
    clear();
    SendMessageA(target, WM_SETTEXT, 0, (LPARAM) "\xe9\x80");
    saw("an A hook, SendMessageA");
    clear();
    SendMessageA(target, WM_CHAR, 0x80, 0);
    saw("an A hook, SendMessageA of a character");
    UnhookWindowsHookEx(h);

    h = SetWindowsHookExA(WH_GETMESSAGE, get_a, NULL, tid);
    clear();
    PostMessageA(target, WM_CHAR, 0xe9, 0);
    MSG m = next_message(1);
    saw("an A hook, PostMessageA and PeekMessageA");
    printf("the message: %x %llx\n", m.message, (unsigned long long)m.wParam);
    UnhookWindowsHookEx(h);
}

static DWORD WINAPI other_thread(void *arg) {
    MSG m;
    (void)arg;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    PostThreadMessageW(GetCurrentThreadId(), WM_CHAR, 'y', 0);
    PeekMessageW(&m, NULL, 0, 0, PM_REMOVE);
    return 0;
}

// A global A hook: after this thread's own hooks, and in every thread.
static void hook_scope(void) {
    HHOOK thread = SetWindowsHookExW(WH_GETMESSAGE, get_w, NULL, GetCurrentThreadId());
    HHOOK global = global_hook(WH_GETMESSAGE, get_a);
    clear();
    PostMessageW(target, WM_CHAR, 'x', 0);
    next_message(0);
    saw("a thread W hook, then a newer global A hook");
    clear();
    HANDLE h = CreateThread(NULL, 0, other_thread, NULL, 0, NULL);
    WaitForSingleObject(h, INFINITE);
    CloseHandle(h);
    saw("the global A hook in another thread");
    UnhookWindowsHookEx(global);
    clear();
    PostMessageW(target, WM_CHAR, 'z', 0);
    next_message(0);
    saw("the global A hook removed");
    UnhookWindowsHookEx(thread);
}

// What D1085 decides and Wine does otherwise or not at all.
static void hook_text_check(void) {
    DWORD tid = GetCurrentThreadId();
    target = window(L"x");
    HHOOK a = SetWindowsHookExA(WH_CALLWNDPROC, call_a, NULL, tid);
    clear();
    SendMessageW(target, WM_SETTEXT, 0, (LPARAM)L"\u00e9\u20ac");
    expect("an A hook, SendMessageW", " A=a:e9:80");
    clear();
    SendMessageW(target, WM_CHAR, 0x20ac, 0);
    expect("an A hook, SendMessageW of a character", " A=80");
    UnhookWindowsHookEx(a);

    HHOOK w = SetWindowsHookExW(WH_CALLWNDPROC, call_w, NULL, tid);
    clear();
    SendMessageA(target, WM_SETTEXT, 0, (LPARAM) "\xe9\x80");
    SendMessageA(target, WM_CHAR, 0x80, 0);
    expect("a W hook, SendMessageA", " W=w:e9:20ac W=20ac");
    // The A hook, newer, passes its ANSI text on; the W one gets Unicode.
    a = SetWindowsHookExA(WH_CALLWNDPROC, call_a, NULL, tid);
    clear();
    SendMessageW(target, WM_SETTEXT, 0, (LPARAM)L"\u20ac");
    SendMessageA(target, WM_SETTEXT, 0, (LPARAM) "\x80");
    expect("A, then W through CallNextHookEx", " A=a:80 W=w:20ac A=a:80 W=w:20ac");
    UnhookWindowsHookEx(w);
    w = SetWindowsHookExW(WH_CALLWNDPROC, call_w, NULL, tid);
    clear();
    SendMessageW(target, WM_SETTEXT, 0, (LPARAM)L"\u20ac");
    SendMessageA(target, WM_SETTEXT, 0, (LPARAM) "\x80");
    expect("W, then A through CallNextHookEx", " W=w:20ac A=a:80 W=w:20ac A=a:80");
    UnhookWindowsHookEx(a);
    UnhookWindowsHookEx(w);

    a = SetWindowsHookExA(WH_CALLWNDPROCRET, ret_a, NULL, tid);
    SetWindowTextW(target, L"r\u00e9\u20ac");
    clear();
    WCHAR b[8] = {0};
    LRESULT n = SendMessageW(target, WM_GETTEXT, 8, (LPARAM)b);
    // As the window's procedure gave it, in Unicode, the size in bytes.
    expect("an A return hook, WM_GETTEXT's answer", " A=w:72:e9:20ac size=10");
    check("the caller's buffer stays", n == 3 && wcscmp(b, L"r\u00e9\u20ac") == 0);
    clear();
    char s[8] = {0};
    n = SendMessageA(target, WM_GETTEXT, 8, (LPARAM)s);
    expect("an A return hook, an A caller", " A=w:72:e9:20ac size=8");
    check("the A caller's buffer", n == 3 && strcmp(s, "r\xe9\x80") == 0);

    // An ANSI window's text is ANSI for a W hook too. One hook at a time: what a
    // second one of the other set sees after CallNextHookEx is no text on
    // Windows (run 51456555842: a:20).
    UnhookWindowsHookEx(a);
    HWND unicode = target;
    target = CreateWindowExA(0, "GlExportsA", "r\xe9\x80", WS_POPUP, 1, 2, 30, 40, HWND_MESSAGE, 0, self, 0);
    w = SetWindowsHookExW(WH_CALLWNDPROCRET, ret_w, NULL, tid);
    clear();
    n = SendMessageW(target, WM_GETTEXT, 8, (LPARAM)b);
    expect("a W return hook of an ANSI window", " W=a:72:e9:80 size=8");
    check("its W caller's buffer", n == 3 && wcscmp(b, L"r\u00e9\u20ac") == 0);
    UnhookWindowsHookEx(w);
    a = SetWindowsHookExA(WH_CALLWNDPROCRET, ret_a, NULL, tid);
    clear();
    SendMessageW(target, WM_GETTEXT, 8, (LPARAM)b);
    expect("an A return hook of an ANSI window", " A=a:72:e9:80 size=10");
    DestroyWindow(target);
    UnhookWindowsHookEx(a);

    // The strings of a control's messages.
    a = SetWindowsHookExA(WH_CALLWNDPROC, call_a, NULL, tid);
    target = CreateWindowExW(0, L"LISTBOX", L"", WS_POPUP, 1, 2, 30, 40, 0, 0, self, 0);
    clear();
    SendMessageW(target, LB_ADDSTRING, 0, (LPARAM)L"\u00e9\u20ac");
    expect("an A hook, LB_ADDSTRING", " A=a:e9:80");
    check("the item", SendMessageW(target, LB_GETTEXT, 0, (LPARAM)b) == 2 && wcscmp(b, L"\u00e9\u20ac") == 0);
    DestroyWindow(target);
    target = CreateWindowExW(0, L"EDIT", L"", WS_POPUP, 1, 2, 30, 40, 0, 0, self, 0);
    clear();
    SendMessageW(target, EM_REPLACESEL, 0, (LPARAM)L"\u00e9\u20ac");
    expect("an A hook, EM_REPLACESEL", " A=a:e9:80");
    UnhookWindowsHookEx(a);
    w = SetWindowsHookExW(WH_CALLWNDPROC, call_w, NULL, tid);
    clear();
    SendMessageA(target, EM_REPLACESEL, 0, (LPARAM) "\xe9\x80");
    expect("a W hook, EM_REPLACESEL", " W=w:e9:20ac");
    UnhookWindowsHookEx(w);
    DestroyWindow(target);
    // A list that keeps no strings has the program's own values there.
    a = SetWindowsHookExA(WH_CALLWNDPROC, call_a, NULL, tid);
    HWND data = CreateWindowExW(0, L"LISTBOX", L"", WS_POPUP | LBS_OWNERDRAWFIXED, 1, 2, 30, 40, 0, 0, self, 0);
    SendMessageW(data, LB_ADDSTRING, 0, (LPARAM)0x7ffe00001234);
    check("an item that is no string", SendMessageW(data, LB_GETITEMDATA, 0, 0) == (LRESULT)0x7ffe00001234);
    DestroyWindow(data);
    UnhookWindowsHookEx(a);
    target = unicode;

    // The CBT chain: the A hook's size reaches the W hook and the window
    // (Learn, CBTProc: "By changing these values, a CBTProc hook function
    // can set the initial size and position of the window"; Wine 11.23
    // drops what an A hook changes).
    w = SetWindowsHookExW(WH_CBT, cbt_w, NULL, tid);
    a = SetWindowsHookExA(WH_CBT, cbt_a, NULL, tid);
    resize = 1;
    clear();
    HWND t = window(L"\u00e9");
    resize = 0;
    expect("HCBT_CREATEWND, A then W",
           " name=a:e9 class=a:47:6c:45:78:70:6f:72:74:73 name=w:e9 cx=4d");
    RECT r;
    GetWindowRect(t, &r);
    check("the A hook's size is the window's", r.right - r.left == 77 && r.bottom - r.top == 55);
    DestroyWindow(t);
    // Nothing else that a hook of either set writes there counts.
    restyle = resize = 1;
    t = CreateWindowExW(0, L"GlCreated", L"asked", WS_POPUP, 1, 2, 30, 40, 0, 0, self, &as_asked);
    restyle = resize = 0;
    check("WM_NCCREATE and WM_CREATE show what the program asked for", as_asked == 2 && created_cx == 77);
    GetWindowTextW(t, b, 8);
    check("and the window has it", wcscmp(b, L"asked") == 0 && !(GetWindowLongW(t, GWL_STYLE) & WS_BORDER) &&
                                       !(GetWindowLongW(t, GWL_EXSTYLE) & WS_EX_TOOLWINDOW));
    DestroyWindow(t);
    UnhookWindowsHookEx(a);
    UnhookWindowsHookEx(w);

    // WH_GETMESSAGE: queues hold Unicode; the hook may change the MSG.
    w = SetWindowsHookExW(WH_GETMESSAGE, get_w, NULL, tid);
    a = SetWindowsHookExA(WH_GETMESSAGE, get_a, NULL, tid);
    clear();
    PostMessageW(target, WM_CHAR, 0x20ac, 0);
    MSG m = next_message(0);
    // The W hook sees the MSG as the A hook had it. (Wine 11.23 shows the A
    // hook the Unicode character.)
    expect("WH_GETMESSAGE, A then W", " A=80 W=80");
    check("the message stays Unicode", m.wParam == 0x20ac);
    PostMessageW(target, WM_CHAR, 0x3042, 0);
    m = next_message(0);
    check("a character the code page lacks stays, too", m.wParam == 0x3042);
    clear();
    change_from = WM_APP, change_char = 0x80;
    PostMessageW(target, WM_APP, 0, 0);
    m = next_message(0);
    check("an A hook's character", m.message == WM_CHAR && m.wParam == 0x20ac);
    PostMessageW(target, WM_APP, 0, 0);
    m = next_message(1);
    check("an A hook's character, PeekMessageA", m.message == WM_CHAR && m.wParam == 0x80);
    change_from = 0;
    UnhookWindowsHookEx(a);
    UnhookWindowsHookEx(w);
    DestroyWindow(target);
}

// ------------------------------------------------------------ GetGlyphOutlineA

static int same_outline(HDC dc, UINT a, UINT w, UINT format) {
    static const MAT2 identity = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
    static BYTE x[8192], y[8192];
    GLYPHMETRICS ga, gw;
    memset(&ga, 0xcc, sizeof ga);
    memset(&gw, 0xcc, sizeof gw);
    memset(x, 0, sizeof x);
    memset(y, 0, sizeof y);
    DWORD ra = GetGlyphOutlineA(dc, a, format, &ga, sizeof x, x, &identity);
    DWORD rw = GetGlyphOutlineW(dc, w, format, &gw, sizeof y, y, &identity);
    return ra == rw && ra != GDI_ERROR && memcmp(&ga, &gw, sizeof ga) == 0 && memcmp(x, y, sizeof x) == 0;
}

static void glyph_outlines(void) {
    HDC dc = CreateCompatibleDC(NULL);
    HFONT f = CreateFontW(-32, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Arial");
    HGDIOBJ old = SelectObject(dc, f);
    printf("A of 'g' is W of 'g': %d\n", same_outline(dc, 'g', 'g', GGO_NATIVE));
    printf("A of 0xe9 is W of U+00E9: %d\n", same_outline(dc, 0xe9, 0xe9, GGO_NATIVE));
    printf("A of 0x80 is W of U+20AC: %d\n", same_outline(dc, 0x80, 0x20ac, GGO_NATIVE));
    printf("'g' is not 'h': %d\n", !same_outline(dc, 'g', 'h', GGO_NATIVE));
    printf("a bitmap: %d\n", same_outline(dc, 'g', 'g', GGO_GRAY8_BITMAP));
    WORD glyph[1] = {0};
    GetGlyphIndicesW(dc, L"g", 1, glyph, 0);
    printf("a glyph index: %d\n", same_outline(dc, glyph[0], glyph[0], GGO_NATIVE | GGO_GLYPH_INDEX));
    SelectObject(dc, old);
    DeleteObject(f);
    DeleteDC(dc);
}

// ------------------------------------------------------------ HeapWalk

// The entry at `p` of a whole walk of `heap`: 1 and the entry, or 0.
static int find(HANDLE heap, const void *p, PROCESS_HEAP_ENTRY *found) {
    PROCESS_HEAP_ENTRY e;
    int hit = 0;
    e.lpData = NULL;
    HeapLock(heap);
    while (HeapWalk(heap, &e))
        if (e.lpData == p && !(e.wFlags & (PROCESS_HEAP_REGION | PROCESS_HEAP_UNCOMMITTED_RANGE))) {
            *found = e;
            hit = 1;
        }
    HeapUnlock(heap);
    return hit;
}

static void heap_walk(void) {
    HANDLE heap = HeapCreate(0, 0, 0);
    PROCESS_HEAP_ENTRY e;
    BYTE *a = HeapAlloc(heap, 0, 24);
    BYTE *b = HeapAlloc(heap, 0, 1000);
    BYTE *big = HeapAlloc(heap, 0, 3 << 20);
    printf("a block: %d", find(heap, a, &e));
    printf(" busy=%d size=%lu\n", (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0, e.cbData);
    printf("another: %d", find(heap, b, &e));
    printf(" busy=%d size=%lu\n", (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0, e.cbData);
    printf("a large one: %d busy=%d\n", find(heap, big, &e), (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0);
    HeapFree(heap, 0, b);
    memset(&e, 0, sizeof e);
    printf("a freed block is not busy: %d\n", !find(heap, b, &e) || !(e.wFlags & PROCESS_HEAP_ENTRY_BUSY));
    HeapFree(heap, 0, big);
    printf("a freed large block is gone: %d\n", !find(heap, big, &e));

    e.lpData = NULL;
    printf("the first entry: %d region=%d heap=%d\n", HeapWalk(heap, &e), (e.wFlags & PROCESS_HEAP_REGION) != 0,
           e.lpData == heap);
    while (HeapWalk(heap, &e))
        ;
    printf("the end: error=%lu\n", GetLastError());
    HeapDestroy(heap);
}

// What the entries say of the regions of a heap with a few blocks (the sizes of
// m10_exports_probe's group heap, in both native runs).
static void heap_regions_check(void) {
    static const SIZE_T sizes[] = {24, 1000, 16, 40000, 600000, 3 << 20};
    HANDLE heap = HeapCreate(0, 0, 0);
    for (int i = 0; i < 6; i++)
        HeapAlloc(heap, 0, sizes[i]);
    PROCESS_HEAP_ENTRY e;
    int regions = 0, ok = 1;
    e.lpData = NULL;
    while (HeapWalk(heap, &e)) {
        if (!(e.wFlags & PROCESS_HEAP_REGION))
            continue;
        BYTE *at = e.lpData, *first = e.Region.lpFirstBlock, *last = e.Region.lpLastBlock;
        regions++;
        // cbData is the part before the first block.
        ok &= e.wFlags == PROCESS_HEAP_REGION && e.cbOverhead == 0 && e.iRegionIndex == 0 && first >= at + e.cbData &&
              first < last && last <= at + e.Region.dwCommittedSize + e.Region.dwUnCommittedSize;
    }
    check("what a region says", regions > 0 && ok);
    HeapDestroy(heap);
}

// Every block of a heap of many.
static void heap_walk_check(void) {
    enum { N = 3000 };
    static BYTE *p[N];
    HANDLE heap = HeapCreate(0, 0, 0);
    for (int i = 0; i < N; i++) {
        p[i] = HeapAlloc(heap, 0, 16 + 37 * (i % 97) + (i % 50 == 0 ? 100000 : 0));
        if (i % 3 == 1) {
            HeapFree(heap, 0, p[i - 1]);
            p[i - 1] = NULL;
        }
    }
    int live = 0;
    for (int i = 0; i < N; i++)
        live += p[i] != NULL;
    PROCESS_HEAP_ENTRY e;
    int regions = 0, ascending = 1, busy = 0, sized = 1, ranges = 0, ranges_ok = 1, fields = 1;
    BYTE *next = NULL, *end = NULL;
    DWORD uncommitted = 0;
    e.lpData = NULL;
    memset(&e.Block, 0xcc, sizeof e.Block);
    while (HeapWalk(heap, &e)) {
        BYTE *at = e.lpData;
        if (e.wFlags & PROCESS_HEAP_REGION) {
            // Not all of these are as in a small heap (run 51456555842): shown,
            // not checked.
            regions++;
            next = at + e.cbData;
            end = e.Region.lpLastBlock;
            uncommitted = e.Region.dwUnCommittedSize;
            printf("observe region %d: flags=%x data=%lu overhead=%u index=%u committed=%lu uncommitted=%lu first=%lld "
                   "last=%lld\n",
                   regions, e.wFlags, e.cbData, e.cbOverhead, e.iRegionIndex, e.Region.dwCommittedSize, uncommitted,
                   (long long)((BYTE *)e.Region.lpFirstBlock - at), (long long)(end - at));
        } else if (e.wFlags & PROCESS_HEAP_UNCOMMITTED_RANGE) {
            MEMORY_BASIC_INFORMATION m;
            VirtualQuery(at, &m, sizeof m);
            ranges_ok &= m.State == MEM_RESERVE && e.cbData <= uncommitted && e.cbOverhead == 0 &&
                         e.iRegionIndex == 0 && e.Region.dwCommittedSize == 0 && !e.Region.lpLastBlock;
            ranges++;
            ascending &= at >= next;
            next = at + e.cbData;
        } else {
            ascending &= at >= next && at + e.cbData <= end;
            next = at + e.cbData;
            // Only a busy block's reserved words are written, never hMem.
            const DWORD *words = (const DWORD *)&e.Block;
            int is_busy = e.wFlags == PROCESS_HEAP_ENTRY_BUSY;
            const int first = sizeof(HANDLE) / sizeof *words;
            for (int i = 0; i < (int)(sizeof e.Block / sizeof *words); i++)
                fields &= words[i] == (is_busy && i >= first && i < first + 3 ? 0 : 0xcccccccc);
            if (is_busy) {
                busy++;
                sized &= HeapSize(heap, 0, at) == e.cbData;
            }
        }
        memset(&e.Block, 0xcc, sizeof e.Block);
    }
    check("the walk ends", GetLastError() == ERROR_NO_MORE_ITEMS);
    check("more than one region", regions > 1);
    check("the blocks go up through their region", ascending);
    check("the fields a block has", fields);
    check("the busy blocks are the live ones", busy == live);
    check("their sizes are HeapSize's", sized);
    check("the uncommitted ranges", ranges_ok && ranges > 0);
    int found = 1;
    for (int i = 0; i < N; i += 101)
        found &= !p[i] || (find(heap, p[i], &e) && (e.wFlags & PROCESS_HEAP_ENTRY_BUSY));
    check("each live block is found", found);

    PROCESS_HEAP_ENTRY last;
    e.lpData = NULL;
    do
        last = e;
    while (HeapWalk(heap, &e));
    check("the end leaves the entry", memcmp(&last, &e, sizeof e) == 0);
    // (An lpData that is no entry, and a handle that is no heap, are access
    // violations on Windows: not asked.)
    // A heap of one size, full.
    HANDLE fixed = HeapCreate(0, 0, 0x10000);
    int n = 0, seen_busy = 0;
    while (HeapAlloc(fixed, 0, 100))
        n++;
    e.lpData = NULL;
    while (HeapWalk(fixed, &e))
        seen_busy += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    check("a full heap of one size", n > 100 && seen_busy == n);
    HeapDestroy(fixed);
    HeapDestroy(heap);

    // The process heap: LocalAlloc's moveable memory is a busy block like any
    // other, and blocks this thread's cache hands out and takes back (D393).
    HLOCAL h = LocalAlloc(LMEM_MOVEABLE, 40);
    void *data = LocalLock(h);
    int moveable = find(GetProcessHeap(), data, &e);
    check("a moveable block", moveable && e.wFlags == PROCESS_HEAP_ENTRY_BUSY && e.cbData == 40);
    PROCESS_HEAP_ENTRY after = e;
    check("the walk goes on from it", HeapWalk(GetProcessHeap(), &after) && after.lpData != e.lpData);
    LocalUnlock(h);
    LocalFree(h);
    void *small = HeapAlloc(GetProcessHeap(), 0, 40);
    check("a cached block handed out", find(GetProcessHeap(), small, &e) && e.wFlags == PROCESS_HEAP_ENTRY_BUSY &&
                                           e.cbData == 40);
    HeapFree(GetProcessHeap(), 0, small);
    check("and taken back", !find(GetProcessHeap(), small, &e) || e.wFlags == 0);
}

// ------------------------------------------------------------ ChangeDisplaySettingsA

static void display(void) {
    DEVMODEW w;
    DEVMODEA a;
    memset(&w, 0, sizeof w);
    memset(&a, 0, sizeof a);
    w.dmSize = sizeof w, a.dmSize = sizeof a;
    w.dmFields = a.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    w.dmPelsWidth = a.dmPelsWidth = 1;
    w.dmPelsHeight = a.dmPelsHeight = 1;
    LONG ra = ChangeDisplaySettingsA(&a, CDS_TEST), rw = ChangeDisplaySettingsW(&w, CDS_TEST);
    check("a mode nobody has", ra == rw && ra != DISP_CHANGE_SUCCESSFUL);
    a.dmSize = 100;
    w.dmSize = 100;
    ra = ChangeDisplaySettingsA(&a, CDS_TEST), rw = ChangeDisplaySettingsW(&w, CDS_TEST);
    check("a short DEVMODE", ra == rw && ra != DISP_CHANGE_SUCCESSFUL);
    a.dmSize = sizeof a, w.dmSize = sizeof w;
    ra = ChangeDisplaySettingsExA("\\\\.\\NOSUCH", &a, 0, CDS_TEST, 0);
    rw = ChangeDisplaySettingsExW(L"\\\\.\\NOSUCH", &w, 0, CDS_TEST, 0);
    check("no such device", ra == rw && ra == DISP_CHANGE_BADPARAM);
    DEVMODEA cur;
    memset(&cur, 0, sizeof cur);
    cur.dmSize = sizeof cur;
    if (!EnumDisplaySettingsA(NULL, ENUM_CURRENT_SETTINGS, &cur)) {
        ra = ChangeDisplaySettingsA(NULL, 0);
        check("no display", ra == ChangeDisplaySettingsW(NULL, 0));
        return;
    }
    DISPLAY_DEVICEA dd;
    memset(&dd, 0, sizeof dd);
    dd.cb = sizeof dd;
    check("the device", EnumDisplayDevicesA(NULL, 0, &dd, 0));
    check("the current mode", ChangeDisplaySettingsA(&cur, CDS_TEST) == DISP_CHANGE_SUCCESSFUL);
    check("on its device", ChangeDisplaySettingsExA(dd.DeviceName, &cur, 0, CDS_TEST, 0) == DISP_CHANGE_SUCCESSFUL);
    // Another mode, for this process, and back (D342).
    DEVMODEA m;
    int changed = 0;
    for (DWORD i = 0; !changed; i++) {
        memset(&m, 0, sizeof m);
        m.dmSize = sizeof m;
        if (!EnumDisplaySettingsA(NULL, i, &m))
            break;
        if (m.dmPelsWidth != cur.dmPelsWidth && m.dmBitsPerPel == cur.dmBitsPerPel)
            changed = ChangeDisplaySettingsA(&m, CDS_FULLSCREEN) == DISP_CHANGE_SUCCESSFUL;
    }
    check("another mode is set", changed && GetSystemMetrics(SM_CXSCREEN) == (int)m.dmPelsWidth);
    check("and reset", ChangeDisplaySettingsA(NULL, 0) == DISP_CHANGE_SUCCESSFUL &&
                           GetSystemMetrics(SM_CXSCREEN) == (int)cur.dmPelsWidth);
}

// ------------------------------------------------------------ pixel formats

// As opengl32's own WGL answers, or, when it has none (minwine before Mesa,
// D546), failing with the lookup's error (D905).
static void pixel_formats(void) {
    HDC dc = CreateCompatibleDC(NULL);
    PIXELFORMATDESCRIPTOR p;
    memset(&p, 0, sizeof p);
    SetLastError(0);
    int n = DescribePixelFormat(dc, 1, sizeof p, &p);
    DWORD en = GetLastError();
    SetLastError(0);
    int cur = GetPixelFormat(dc);
    DWORD ec = GetLastError();
    HMODULE gl = LoadLibraryW(L"opengl32.dll");
    int(WINAPI * describe)(HDC, int, UINT, PIXELFORMATDESCRIPTOR *) =
        gl ? (void *)GetProcAddress(gl, "wglDescribePixelFormat") : NULL;
    int(WINAPI * get)(HDC) = gl ? (void *)GetProcAddress(gl, "wglGetPixelFormat") : NULL;
    if (describe && get) {
        check("DescribePixelFormat is wglDescribePixelFormat", n == describe(dc, 1, sizeof p, &p));
        check("GetPixelFormat is wglGetPixelFormat", cur == get(dc));
    } else {
        DWORD error = gl ? ERROR_PROC_NOT_FOUND : ERROR_MOD_NOT_FOUND;
        check("DescribePixelFormat without a WGL", n == 0 && en == error);
        check("GetPixelFormat without a WGL", cur == 0 && ec == error);
    }
    DeleteDC(dc);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    self = GetModuleHandleW(NULL);
    WNDCLASSW wc;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = window_proc;
    wc.hInstance = self;
    wc.lpszClassName = L"GlExports";
    RegisterClassW(&wc);
    wc.lpfnWndProc = created_proc;
    wc.lpszClassName = L"GlCreated";
    RegisterClassW(&wc);
    WNDCLASSA wa;
    memset(&wa, 0, sizeof wa);
    wa.lpfnWndProc = ansi_proc;
    wa.hInstance = self;
    wa.lpszClassName = "GlExportsA";
    RegisterClassA(&wa);
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0) {
        hook_text_check();
        SetLastError(0);
        HHOOK h = SetWindowsHookExA(WH_GETMESSAGE, nop, self, 0);
        check("a global hook with the exe as its module", !h && GetLastError() == ERROR_HOOK_NEEDS_HMOD);
        heap_regions_check();
        heap_walk_check();
        display();
        pixel_formats();
        printf("m10 gl exports: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    hook_errors();
    hook_text();
    hook_scope();
    glyph_outlines();
    heap_walk();
    return 0;
}
