// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: user32 gdi32
//
// M10 native observation (docs/zink-plan.md, slice 7): what D1085 and
// api/status.txt call inferred about SetWindowsHookExA, HeapWalk and
// GetGlyphOutlineA. One process per group:
//
//   hooks.*   the text a WH_CALLWNDPROC, WH_CALLWNDPROCRET and WH_GETMESSAGE
//             hook sees, for each form of the hook and of the sending function:
//             WM_SETTEXT, WM_GETTEXT's answer, WM_CHAR, a creation's names, and
//             strings of control messages (LB_ADDSTRING, EM_REPLACESEL)
//   global.*  a WH_GETMESSAGE hook for every thread, installed with this exe's
//             module: whether it installs, and whether it is called in this
//             thread, after a thread hook, and in another thread (native run
//             51442191743 did not call one)
//   cbt.*     HCBT_CREATEWND: the names each form sees, and what of the
//             CREATESTRUCT that the hook changes the window gets
//   heap.*    every entry of a walk of a private heap: flags, sizes, overhead,
//             region index and the distance from the entry before; the fields
//             each kind of entry writes; moveable blocks; bad arguments
//   glyph.*   GetGlyphOutlineA for characters with bits above the low byte
//   gl_exports.*   m10_gl_exports.exe selfcheck, if it is beside this exe: its
//             "saw" lines are the text
//
// A text is "ansi" or "unicode" by the bytes of an e acute and a euro sign: E9
// 80 in code page 1252, or 00E9 20AC. Observation only (m10_probe.h).
#include "m10_probe.h"

// ---------------------------------------------------------------- hooks.*

#define TEXT_A "\xe9\x80z"
#define TEXT_W L"\u00e9\u20acz"

static HWND target;
static const char *step_;
static int hook_ansi, changes;

/// What `p` holds, by its bytes.
static const char *kind(const void *p) {
    if (!p)
        return "NULL";
    if (IS_INTRESOURCE(p))
        return "an atom or a number";
    __try {
        if (memcmp(p, TEXT_A, 3) == 0)
            return "ansi";
        if (memcmp(p, TEXT_W, 6) == 0)
            return "unicode";
        if (memcmp(p, "M10Probe", 8) == 0)
            return "ansi class";
        if (memcmp(p, L"M10Probe", 16) == 0)
            return "unicode class";
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return "not memory";
    }
    return "other text";
}

static void see(const char *hook, UINT m, WPARAM wp, LPARAM lp, LRESULT r, int after) {
    switch (m) {
    case WM_SETTEXT:
    case LB_ADDSTRING:
    case EM_REPLACESEL:
        SAY("%s: %s hook sees %s", step_, hook, kind((const void *)lp));
        break;
    case WM_GETTEXT:
        if (after)
            SAY("%s: %s hook sees %s, result %lld, size %lld", step_, hook, kind((const void *)lp), (long long)r,
                (long long)wp);
        break;
    case WM_GETTEXTLENGTH:
        if (after)
            SAY("%s: %s hook sees a length of %lld", step_, hook, (long long)r);
        break;
    case WM_CHAR:
        SAY("%s: %s hook sees the character %llx", step_, hook, (unsigned long long)wp);
        break;
    case WM_NCCREATE:
    case WM_CREATE: {
        const CREATESTRUCTA *c = (const CREATESTRUCTA *)lp;
        SAY("%s: %s hook sees in %s the name %s, the class %s", step_, hook,
            m == WM_CREATE ? "WM_CREATE" : "WM_NCCREATE", kind(c->lpszName), kind(c->lpszClass));
        break;
    }
    }
}

static LRESULT CALLBACK call_hook(int code, WPARAM wp, LPARAM lp) {
    const CWPSTRUCT *c = (const CWPSTRUCT *)lp;
    if (code == HC_ACTION && (!target || c->hwnd == target))
        see("the call", c->message, c->wParam, c->lParam, 0, 0);
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK ret_hook(int code, WPARAM wp, LPARAM lp) {
    const CWPRETSTRUCT *c = (const CWPRETSTRUCT *)lp;
    if (code == HC_ACTION && (!target || c->hwnd == target))
        see("the return", c->message, c->wParam, c->lParam, c->lResult, 1);
    return CallNextHookEx(0, code, wp, lp);
}

static LRESULT CALLBACK get_hook(int code, WPARAM wp, LPARAM lp) {
    const MSG *m = (const MSG *)lp;
    if (code == HC_ACTION && m->message == WM_CHAR)
        see("the queue", m->message, m->wParam, m->lParam, 0, 0);
    return CallNextHookEx(0, code, wp, lp);
}

static HHOOK install(int id, HOOKPROC proc, int ansi) {
    return ansi ? SetWindowsHookExA(id, proc, NULL, GetCurrentThreadId())
                : SetWindowsHookExW(id, proc, NULL, GetCurrentThreadId());
}

static LRESULT tell(int ansi, UINT m, WPARAM wp, const void *a, const void *w) {
    return ansi ? SendMessageA(target, m, wp, (LPARAM)a) : SendMessageW(target, m, wp, (LPARAM)w);
}

static HWND make(int ansi, DWORD style, HWND parent) {
    return ansi ? CreateWindowExA(0, "M10ProbeA", TEXT_A, style, 1, 2, 130, 140, parent, 0, GetModuleHandleW(NULL), 0)
                : CreateWindowExW(0, L"M10ProbeW", TEXT_W, style, 1, 2, 130, 140, parent, 0, GetModuleHandleW(NULL), 0);
}

static HWND control(const char *class, DWORD style) {
    return CreateWindowExA(0, class, "", WS_POPUP | style, 1, 2, 130, 140, NULL, 0, GetModuleHandleW(NULL), 0);
}

static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

static void classes(void) {
    WNDCLASSA a = {0};
    WNDCLASSW w = {0};
    a.lpfnWndProc = proc_a, a.hInstance = GetModuleHandleW(NULL), a.lpszClassName = "M10ProbeA";
    w.lpfnWndProc = proc_w, w.hInstance = GetModuleHandleW(NULL), w.lpszClassName = L"M10ProbeW";
    SAY("classes: %d %d", RegisterClassA(&a) != 0, RegisterClassW(&w) != 0);
}

static void messages(int hook, int sender, int window) {
    static char step[64];
    char a[16];
    WCHAR w[16];
    MSG m;
#define STEP(what)                                                                                                     \
    (snprintf(step, sizeof step, "%s_hook.%s_window.%s.%s", hook ? "A" : "W", window ? "A" : "W",                      \
              sender ? "SendMessageA" : "SendMessageW", what),                                                         \
     step_ = step)
    STEP("create");
    target = NULL;
    HHOOK call = install(WH_CALLWNDPROC, call_hook, hook), ret = install(WH_CALLWNDPROCRET, ret_hook, hook);
    HHOOK queue = install(WH_GETMESSAGE, get_hook, hook);
    // The window's own creation, whose function follows `window`.
    HWND own = make(window, WS_POPUP, NULL);
    target = own;
    STEP("WM_SETTEXT");
    tell(sender, WM_SETTEXT, 0, TEXT_A, TEXT_W);
    STEP("WM_GETTEXT");
    long long r = tell(sender, WM_GETTEXT, 16, a, w);
    SAY("%s: the caller gets %s, result %lld", step_, kind(sender ? (void *)a : (void *)w), r);
    STEP("WM_CHAR");
    tell(sender, WM_CHAR, sender ? 0x80 : 0x20ac, NULL, NULL);
    STEP("posted WM_CHAR");
    if (sender) {
        PostMessageA(target, WM_CHAR, 0x80, 0);
        PeekMessageA(&m, target, WM_CHAR, WM_CHAR, PM_REMOVE);
    } else {
        PostMessageW(target, WM_CHAR, 0x20ac, 0);
        PeekMessageW(&m, target, WM_CHAR, WM_CHAR, PM_REMOVE);
    }
    SAY("%s: the message has %llx", step_, (unsigned long long)m.wParam);
    if (window) {
        STEP("LB_ADDSTRING");
        HWND other = target = control("LISTBOX", LBS_HASSTRINGS);
        tell(sender, LB_ADDSTRING, 0, TEXT_A, TEXT_W);
        DestroyWindow(other);
        STEP("EM_REPLACESEL");
        other = target = control("EDIT", 0);
        tell(sender, EM_REPLACESEL, 0, TEXT_A, TEXT_W);
        DestroyWindow(other);
    }
    target = own;
    UnhookWindowsHookEx(queue), UnhookWindowsHookEx(ret), UnhookWindowsHookEx(call);
    DestroyWindow(own);
#undef STEP
}

static void hooks(void) {
    classes();
    for (int i = 0; i < 8; i++)
        messages(i & 1, i >> 1 & 1, i >> 2 & 1);
}

// ---------------------------------------------------------------- global.*

static volatile LONG global_calls;

static LRESULT CALLBACK count_hook(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION && ((const MSG *)lp)->message == WM_CHAR)
        InterlockedIncrement(&global_calls);
    return CallNextHookEx(0, code, wp, lp);
}

static DWORD WINAPI reader(void *arg) {
    MSG m;
    (void)arg;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    PostThreadMessageW(GetCurrentThreadId(), WM_CHAR, 'y', 0);
    GetMessageW(&m, NULL, WM_CHAR, WM_CHAR);
    return 0;
}

/// Whether a global hook of each type is taken, by its module.
static void types(HMODULE dll, HOOKPROC proc) {
    static const struct {
        int id;
        const char *name;
    } t[] = {{WH_MSGFILTER, "WH_MSGFILTER"},
             {WH_KEYBOARD, "WH_KEYBOARD"},
             {WH_GETMESSAGE, "WH_GETMESSAGE"},
             {WH_CALLWNDPROC, "WH_CALLWNDPROC"},
             {WH_CBT, "WH_CBT"},
             {WH_SYSMSGFILTER, "WH_SYSMSGFILTER"},
             {WH_MOUSE, "WH_MOUSE"},
             {WH_DEBUG, "WH_DEBUG"},
             {WH_SHELL, "WH_SHELL"},
             {WH_FOREGROUNDIDLE, "WH_FOREGROUNDIDLE"},
             {WH_CALLWNDPROCRET, "WH_CALLWNDPROCRET"},
             {WH_KEYBOARD_LL, "WH_KEYBOARD_LL"},
             {WH_MOUSE_LL, "WH_MOUSE_LL"}};
    const HMODULE modules[] = {NULL, GetModuleHandleW(NULL), dll, (HMODULE)(ULONG_PTR)0x7ffe43210000};
    static const char *const names[] = {"no module", "the exe", "a DLL", "no such module"};
    for (unsigned i = 0; i < sizeof t / sizeof t[0]; i++)
        for (int m = 0; m < 4; m++) {
            SetLastError(UNTOUCHED);
            HHOOK h = SetWindowsHookExW(t[i].id, proc, modules[m], 0);
            DWORD error = GetLastError();
            SAY("%s, %s: installed=%d error=%ld", t[i].name, names[m], h != NULL,
                h || error == UNTOUCHED ? -1L : (long)error);
            if (h)
                UnhookWindowsHookEx(h);
        }
}

static void global(void) {
    // hook_dll.dll beside the exe, whose procedure calls count_hook.
    HMODULE dll = LoadLibraryW(L"hook_dll.dll");
    HOOKPROC dll_proc = (HOOKPROC)(void *)GetProcAddress(dll, "hook_proc");
    void (*forward)(HOOKPROC) = (void (*)(HOOKPROC))(void *)GetProcAddress(dll, "hook_forward");
    SAY("the DLL: %d", dll && dll_proc && forward);
    if (!dll || !dll_proc || !forward)
        return;
    types(dll, dll_proc);
    forward(count_hook);
    for (int i = 0; i < 8; i++) {
        int ansi = i & 1, thread_hook = i >> 1 & 1, own = i >> 2 & 1;
        static char step[64];
        snprintf(step, sizeof step, "%s of %s, %s", ansi ? "A" : "W", own ? "the exe" : "a DLL",
                 thread_hook ? "with a thread hook" : "alone");
        step_ = step;
        MSG m;
        HHOOK t = thread_hook ? install(WH_GETMESSAGE, get_hook, 0) : NULL, h;
        HOOKPROC proc = own ? count_hook : dll_proc;
        HMODULE module = own ? GetModuleHandleW(NULL) : dll;
        SetLastError(UNTOUCHED);
        h = ansi ? SetWindowsHookExA(WH_GETMESSAGE, proc, module, 0) : SetWindowsHookExW(WH_GETMESSAGE, proc, module, 0);
        DWORD error = GetLastError();
        SAY("%s: installed=%d error=%ld", step, h != NULL, error == UNTOUCHED ? -1L : (long)error);
        global_calls = 0;
        PostThreadMessageW(GetCurrentThreadId(), WM_CHAR, 'x', 0);
        GetMessageW(&m, NULL, WM_CHAR, WM_CHAR);
        SAY("%s: calls in this thread: %ld", step, global_calls);
        global_calls = 0;
        HANDLE other = CreateThread(NULL, 0, reader, NULL, 0, NULL);
        WaitForSingleObject(other, 5000);
        CloseHandle(other);
        SAY("%s: calls in another thread: %ld", step, global_calls);
        if (h)
            CALL("unhook", UnhookWindowsHookEx(h));
        if (t)
            UnhookWindowsHookEx(t);
    }
}

// ---------------------------------------------------------------- cbt.*

static int parameter = 7;

static LRESULT CALLBACK cbt_hook(int code, WPARAM wp, LPARAM lp) {
    if (code != HCBT_CREATEWND)
        return CallNextHookEx(0, code, wp, lp);
    CREATESTRUCTA *c = ((CBT_CREATEWNDA *)lp)->lpcs;
    SAY("%s: the hook sees the name %s, the class %s, %d,%d %dx%d", step_, kind(c->lpszName), kind(c->lpszClass), c->x,
        c->y, c->cx, c->cy);
    if (changes) {
        c->x = 211, c->y = 212, c->cx = 277, c->cy = 255;
        c->style |= WS_BORDER;
        c->dwExStyle |= WS_EX_TOOLWINDOW;
        c->lpCreateParams = &parameter;
        c->lpszName = hook_ansi ? (const char *)"changed" : (const char *)L"changed";
    }
    return 0;
}

static LRESULT CALLBACK seen_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NCCREATE || m == WM_CREATE) {
        const CREATESTRUCTW *c = (const CREATESTRUCTW *)l;
        SAY("%s: %s has %d,%d %dx%d border=%d tool=%d parameter=%s name=%s", step_,
            m == WM_CREATE ? "WM_CREATE" : "WM_NCCREATE", c->x, c->y, c->cx, c->cy, (c->style & WS_BORDER) != 0,
            (c->dwExStyle & WS_EX_TOOLWINDOW) != 0, c->lpCreateParams == &parameter ? "the hook's" : "the caller's",
            c->lpszName && !IS_INTRESOURCE(c->lpszName) && wcscmp(c->lpszName, L"changed") == 0 ? "the hook's"
                                                                                                 : kind(c->lpszName));
    }
    return DefWindowProcW(h, m, w, l);
}

static void cbt(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = seen_proc, wc.hInstance = GetModuleHandleW(NULL), wc.lpszClassName = L"M10Probe";
    RegisterClassW(&wc);
    for (int i = 0; i < 8; i++) {
        char step[64];
        int sender = i >> 1 & 1;
        hook_ansi = i & 1, changes = i >> 2 & 1;
        snprintf(step, sizeof step, "%s_hook.%s%s", hook_ansi ? "A" : "W",
                 sender ? "CreateWindowExA" : "CreateWindowExW", changes ? ".changed" : "");
        step_ = step;
        HHOOK h = install(WH_CBT, cbt_hook, hook_ansi);
        HWND w = sender ? CreateWindowExA(0, "M10Probe", TEXT_A, WS_POPUP, 1, 2, 130, 140, 0, 0, wc.hInstance, 0)
                        : CreateWindowExW(0, L"M10Probe", TEXT_W, WS_POPUP, 1, 2, 130, 140, 0, 0, wc.hInstance, 0);
        UnhookWindowsHookEx(h);
        RECT r = {0};
        WCHAR text[32] = L"";
        GetWindowRect(w, &r);
        GetWindowTextW(w, text, 32);
        SAY("%s: the window has %ld,%ld %ldx%ld border=%d tool=%d name=%s", step, r.left, r.top, r.right - r.left,
            r.bottom - r.top, (GetWindowLongW(w, GWL_STYLE) & WS_BORDER) != 0,
            (GetWindowLongW(w, GWL_EXSTYLE) & WS_EX_TOOLWINDOW) != 0,
            wcscmp(text, L"changed") == 0 ? "the hook's" : kind(text));
        DestroyWindow(w);
    }
}

// ---------------------------------------------------------------- heap.*

static BYTE *blocks[6];

/// The bytes of the entry that a call wrote, given one filled with 0xCC.
static void written(const PROCESS_HEAP_ENTRY *e, char *out, size_t n) {
    const BYTE *b = (const BYTE *)e;
    out[0] = 0;
    for (unsigned i = 0; i < sizeof *e; i++) {
        unsigned first = i;
        while (i < sizeof *e && b[i] != 0xcc)
            i++;
        if (i > first)
            snprintf(out + strlen(out), n - strlen(out), " %u-%u", first, i - 1);
    }
}

static void walk(const char *what, HANDLE heap, int most) {
    PROCESS_HEAP_ENTRY e;
    BYTE *before = NULL;
    memset(&e, 0xcc, sizeof e);
    e.lpData = NULL;
    int n = 0, more;
    HeapLock(heap);
    for (; SetLastError(UNTOUCHED), (more = HeapWalk(heap, &e)) != 0; n++) {
        if (n >= most)
            continue;
        char bytes[96], which[32] = "";
        written(&e, bytes, sizeof bytes);
        for (int i = 0; i < 6; i++)
            if (blocks[i] && e.lpData == blocks[i])
                snprintf(which, sizeof which, " block %d", i);
        SAY("%s.%d:%s flags=%x data=%lu overhead=%u region=%u from_heap=%s from_last=%lld wrote%s", what, n, which,
            e.wFlags, e.cbData, e.cbOverhead, e.iRegionIndex,
            e.lpData == heap ? "0" : (BYTE *)e.lpData > (BYTE *)heap ? "above" : "below",
            before ? (long long)((BYTE *)e.lpData - before) : 0LL, bytes);
        if (e.wFlags & PROCESS_HEAP_REGION)
            SAY("%s.%d: committed=%lu uncommitted=%lu first=%lld last=%lld", what, n, e.Region.dwCommittedSize,
                e.Region.dwUnCommittedSize, (long long)((BYTE *)e.Region.lpFirstBlock - (BYTE *)e.lpData),
                (long long)((BYTE *)e.Region.lpLastBlock - (BYTE *)e.lpData));
        before = e.lpData;
        // The next entry's own writes, but for what the walk reads.
        memset(&e.Block, 0xcc, sizeof e.Block);
    }
    SAY("%s.end: %d entries, error=%lu, lpData %s, flags=%x", what, n, GetLastError(),
        !e.lpData ? "NULL" : e.lpData == before ? "the last entry's" : "another", e.wFlags);
    HeapUnlock(heap);
}

static void heap(void) {
    HANDLE h = HeapCreate(0, 0, 0);
    walk("empty", h, 20);
    static const SIZE_T sizes[6] = {24, 1000, 16, 40000, 600000, 3 << 20};
    for (int i = 0; i < 6; i++)
        blocks[i] = HeapAlloc(h, 0, sizes[i]);
    walk("blocks", h, 40);
    HeapFree(h, 0, blocks[1]);
    HeapFree(h, 0, blocks[5]);
    blocks[5] = NULL;
    walk("freed", h, 40);

    HeapDestroy(h);
    memset(blocks, 0, sizeof blocks);

    h = HeapCreate(HEAP_NO_SERIALIZE, 0x10000, 0x40000);
    blocks[0] = HeapAlloc(h, 0, 100);
    walk("fixed", h, 20);
    HeapDestroy(h);
}

// Each of these may end the process.

static void heap_from(int what) {
    HANDLE h = HeapCreate(0, 0, 0);
    BYTE *block = HeapAlloc(h, 0, 24);
    HeapAlloc(h, 0, 1000);
    PROCESS_HEAP_ENTRY e = {0};
    e.lpData = what == 2 ? (void *)&e : block + (what == 1);
    e.wFlags = what == 0 ? 0 : PROCESS_HEAP_ENTRY_BUSY;
    CALL("walk", HeapWalk(h, &e));
    SAY("entry: %s flags=%x data=%lu", (BYTE *)e.lpData == block ? "the block" : "another", e.wFlags, e.cbData);
}

static void heap_from_no_flags(void) { heap_from(0); }
static void heap_from_inside(void) { heap_from(1); }
static void heap_from_elsewhere(void) { heap_from(2); }
static void heap_from_busy(void) { heap_from(3); }

static void heap_null(void) {
    PROCESS_HEAP_ENTRY e = {0};
    CALL("walk", HeapWalk(NULL, &e));
}

static void heap_null_entry(void) { CALL("walk", HeapWalk(GetProcessHeap(), NULL)); }

static void heap_destroyed(void) {
    PROCESS_HEAP_ENTRY e = {0};
    HANDLE h = HeapCreate(0, 0, 0);
    HeapDestroy(h);
    CALL("walk", HeapWalk(h, &e));
}

static void heap_moveable(void) {
    HANDLE h = GetProcessHeap();
    PROCESS_HEAP_ENTRY e;
    for (int i = 0; i < 2; i++) {
        HLOCAL m = i ? GlobalAlloc(GMEM_MOVEABLE, 40) : LocalAlloc(LMEM_MOVEABLE, 40);
        void *data = i ? GlobalLock(m) : LocalLock(m);
        int found = 0, n = 0;
        memset(&e, 0xcc, sizeof e);
        e.lpData = NULL;
        HeapLock(h);
        while (HeapWalk(h, &e)) {
            n++;
            if (e.lpData == data) {
                found = 1;
                SAY("%s: flags=%x data=%lu overhead=%u hMem=%s reserved=%lx,%lx,%lx", i ? "global" : "local", e.wFlags,
                    e.cbData, e.cbOverhead, e.Block.hMem == m ? "the handle" : e.Block.hMem ? "another value" : "NULL",
                    e.Block.dwReserved[0], e.Block.dwReserved[1], e.Block.dwReserved[2]);
            }
            memset(&e.Block, 0xcc, sizeof e.Block);
        }
        DWORD error = GetLastError();
        HeapUnlock(h);
        SAY("%s: found=%d error=%lu more_than_ten=%d", i ? "global" : "local", found, error, n > 10);
    }
}

// ---------------------------------------------------------------- glyph.*

static HDC glyph_dc;

static DWORD outline(int ansi, UINT c, GLYPHMETRICS *g, BYTE *b) {
    static const MAT2 identity = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
    memset(g, 0, sizeof *g);
    memset(b, 0, 8192);
    return ansi ? GetGlyphOutlineA(glyph_dc, c, GGO_NATIVE, g, 8192, b, &identity)
                : GetGlyphOutlineW(glyph_dc, c, GGO_NATIVE, g, 8192, b, &identity);
}

static void glyph(void) {
    static const UINT chars[] = {0x41,   0xe9,   0x80,   0x141,  0x1e9,    0x4100,     0x4142,
                                 0x8081, 0xe941, 0x41e9, 0x20ac, 0x10041,  0x12340067, 0xffffffe9};
    static const UINT wide[] = {0x41, 0x42, 0x67, 0xe9, 0xc1, 0x20ac, 0x81, 0x141, 0x1e9, 0x4100, 0};
    static BYTE x[8192], y[8192];
    GLYPHMETRICS ga, gw;
    glyph_dc = CreateCompatibleDC(NULL);
    HFONT f = CreateFontW(-32, 0, 0, 0, FW_NORMAL, 0, 0, 0, ANSI_CHARSET, 0, 0, 0, 0, L"Arial");
    SelectObject(glyph_dc, f);
    for (unsigned i = 0; i < sizeof chars / sizeof chars[0]; i++) {
        SetLastError(UNTOUCHED);
        DWORD r = outline(1, chars[i], &ga, x), error = GetLastError();
        char same[128] = "";
        for (unsigned j = 0; r != GDI_ERROR && j < sizeof wide / sizeof wide[0]; j++)
            if (outline(0, wide[j], &gw, y) == r && !memcmp(&ga, &gw, sizeof ga) && !memcmp(x, y, sizeof x))
                snprintf(same + strlen(same), sizeof same - strlen(same), " U+%04X", wide[j]);
        SAY("A.%x: %s error=%ld is%s", chars[i], r == GDI_ERROR ? "GDI_ERROR" : "drawn",
            error == UNTOUCHED ? -1L : (long)error, same[0] ? same : " none of them");
    }
}

static const struct {
    const char *name;
    void (*run)(void);
} groups[] = {{"hooks", hooks},
              {"global", global},
              {"cbt", cbt},
              {"heap", heap},
              {"heap_from_no_flags", heap_from_no_flags},
              {"heap_from_busy", heap_from_busy},
              {"heap_from_inside", heap_from_inside},
              {"heap_from_elsewhere", heap_from_elsewhere},
              {"heap_null", heap_null},
              {"heap_null_entry", heap_null_entry},
              {"heap_destroyed", heap_destroyed},
              {"heap_moveable", heap_moveable},
              {"glyph", glyph}};

int main(int argc, char **argv) {
    char self[MAX_PATH], label[64];
    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameA(NULL, self, sizeof self);
    for (unsigned i = 0; i < sizeof groups / sizeof groups[0]; i++) {
        if (argc > 1 && strcmp(argv[1], groups[i].name) == 0) {
            snprintf(prefix_, sizeof prefix_, "%s", groups[i].name);
            groups[i].run();
        } else if (argc <= 1) {
            snprintf(label, sizeof label, "%s.end", groups[i].name);
            child(self, groups[i].name, NULL, label);
        }
    }
    if (argc > 1)
        return 0;
    printf("code page: %u\n", GetACP());
    strcpy(strrchr(self, '\\') + 1, "m10_gl_exports.exe");
    if (GetFileAttributesA(self) != INVALID_FILE_ATTRIBUTES)
        child(self, "selfcheck", NULL, "gl_exports.end");
    else
        printf("gl_exports: not beside the exe\n");
    return 0;
}
