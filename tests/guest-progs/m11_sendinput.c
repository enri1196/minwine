// level: crt
// link: user32
//
// SendInput, keybd_event and mouse_event (D1208), into the program's own
// foreground window.
//
//   arguments   a cbSize that is not sizeof(INPUT); no inputs, no array, a
//               hardware input, an unknown type, as run 51756426351 has them
//               (D1263)
//   keys        a virtual key, a scan code, KEYEVENTF_UNICODE and a pair of
//               surrogates: the messages, their characters,
//               GetMessageExtraInfo, GetAsyncKeyState and its low bit
//   mouse       an absolute and a relative move, a click, both X buttons,
//               the wheels
//   hooks       WH_KEYBOARD_LL and WH_MOUSE_LL of the calling thread and of
//               another: the injected flags, dwExtraInfo, a refused event
//   older       keybd_event and mouse_event
//
// It is a self-check of what Microsoft documents and that run shows: each line is `label
// yes|no`, and the exit code is the number of `no` lines. What Microsoft
// leaves open is only shown, as `observe` lines. It needs no argument and
// injects nothing unless its own window has the foreground, and no click
// unless the pointer is over that window.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int failures;
static void check(const char *label, int ok) {
    printf("%s %s\n", label, ok ? "yes" : "no");
    failures += !ok;
}
static void observe(const char *label, long long a, long long b) {
    printf("observe %s %lld %lld\n", label, a, b);
}

#define EXTRA 0x4D57
#define SENTINEL 0x1234

typedef struct {
    UINT message;
    WPARAM wp;
    LPARAM lp, extra;
    LONG time;
} seen;
static seen log_[256];
static int logged;
static HWND window;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    int key = m >= WM_KEYFIRST && m <= WM_KEYLAST, mouse = m >= WM_MOUSEFIRST && m <= WM_MOUSELAST;
    if ((key || mouse) && logged < 256) {
        seen *s = &log_[logged++];
        s->message = m, s->wp = wp, s->lp = lp, s->extra = GetMessageExtraInfo(), s->time = GetMessageTime();
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static void pump(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    for (;;) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DWORD now = GetTickCount();
        if ((int)(end - now) <= 0) return;
        MsgWaitForMultipleObjects(0, NULL, FALSE, end - now, QS_ALLINPUT);
    }
}

// The first message `m` in the log from `from` on, or -1.
static int find(int from, UINT m) {
    for (int i = from; i < logged; i++)
        if (log_[i].message == m) return i;
    return -1;
}
static int count_of(UINT m) {
    int n = 0;
    for (int i = 0; i < logged; i++) n += log_[i].message == m;
    return n;
}

static int ours(void) {
    if (GetForegroundWindow() == window) return 1;
    printf("the program's window is not the foreground window: nothing injected\n");
    return 0;
}
static int over(void) {
    POINT p;
    return GetCursorPos(&p) && WindowFromPoint(p) == window;
}

static INPUT key(WORD vk, WORD scan, DWORD flags) {
    INPUT i;
    memset(&i, 0, sizeof i);
    i.type = INPUT_KEYBOARD;
    i.ki.wVk = vk, i.ki.wScan = scan, i.ki.dwFlags = flags, i.ki.dwExtraInfo = EXTRA;
    return i;
}
static INPUT mouse(LONG dx, LONG dy, DWORD data, DWORD flags) {
    INPUT i;
    memset(&i, 0, sizeof i);
    i.type = INPUT_MOUSE;
    i.mi.dx = dx, i.mi.dy = dy, i.mi.mouseData = data, i.mi.dwFlags = flags, i.mi.dwExtraInfo = EXTRA;
    return i;
}
static UINT send_(INPUT *in, UINT n) {
    logged = 0;
    SetLastError(SENTINEL);
    UINT r = SendInput(n, in, sizeof *in);
    DWORD e = GetLastError();
    if (r != n) observe("  stopped-at-error", r, e);
    return r;
}

static void arguments(void) {
    INPUT in[3] = {key(VK_F24, 0, KEYEVENTF_KEYUP), key(VK_F24, 0, KEYEVENTF_KEYUP), key(VK_F24, 0, KEYEVENTF_KEYUP)};
    SetLastError(SENTINEL);
    UINT n = SendInput(1, in, sizeof *in - 1);
    DWORD e = GetLastError();
    check("a cbSize that is not sizeof(INPUT) inserts nothing", n == 0);
    observe("bad-size", n, e);
    SetLastError(SENTINEL);
    n = SendInput(0, in, sizeof *in);
    e = GetLastError();
    observe("no-inputs", n, e);
    check("no inputs is an invalid parameter", n == 0 && e == ERROR_INVALID_PARAMETER);
    SetLastError(SENTINEL);
    n = SendInput(1, NULL, sizeof *in);
    e = GetLastError();
    observe("no-array", n, e);
    check("no array, by width", n == 0 && e == (sizeof(void *) == 8 ? ERROR_NOACCESS : ERROR_INVALID_PARAMETER));
    in[1].type = INPUT_HARDWARE;
    SetLastError(SENTINEL);
    n = SendInput(3, in, sizeof *in);
    e = GetLastError();
    observe("hardware-second-of-3", n, e);
    check("a hardware input stops the call", n == 1 && e == ERROR_CALL_NOT_IMPLEMENTED);
    in[1].type = 7;
    SetLastError(SENTINEL);
    n = SendInput(3, in, sizeof *in);
    e = GetLastError();
    observe("unknown-type-second-of-3", n, e);
    check("an unknown type counts as inserted", n == 3 && e == SENTINEL);
    in[0].type = in[2].type = 7;
    SetLastError(SENTINEL);
    n = SendInput(3, in, sizeof *in);
    observe("unknown-type-all-3", n, GetLastError());
    in[0].type = INPUT_KEYBOARD;
    SetLastError(SENTINEL);
    n = SendInput(1, in, sizeof *in);
    observe("last-error-after-success", n, GetLastError());
    pump(50);
}

static DWORD WINAPI ask_a(void *unused) {
    (void)unused;
    return GetAsyncKeyState('A') & 1;
}

static void keys(void) {
    if (!ours()) {
        check("foreground for the keys", 0);
        return;
    }
    INPUT a[2] = {key('A', 0x1E, 0), key('A', 0x1E, KEYEVENTF_KEYUP)};
    UINT n = send_(a, 1);
    SHORT held = GetAsyncKeyState('A');
    n += SendInput(1, a + 1, sizeof *a);
    observe("async-after-down", (held & 0x8000) != 0, held & 1);
    check("GetAsyncKeyState has the press", (held & 0x8000) && (held & 1));
    pump(100);
    int d = find(0, WM_KEYDOWN), c = find(0, WM_CHAR), u = find(0, WM_KEYUP);
    check("a key goes down and up", n == 2 && d == 0 && u > d && log_[d].wp == 'A' && log_[u].wp == 'A');
    check("it has the scan code given", d >= 0 && (log_[d].lp >> 16 & 0xFF) == 0x1E);
    check("its character follows", c > d && (log_[c].wp | 0x20) == 'a');
    check("GetMessageExtraInfo is dwExtraInfo", d >= 0 && log_[d].extra == EXTRA);
    held = GetAsyncKeyState('A');
    check("it is up again", !(held & 0x8000));
    // Learn's low bit: a press since the last call. Run 51756426351 has it
    // once, and whether a second question, a repeat, the message's removal or
    // another thread changes it is open (D1263).
    observe("async-low-bit-asked-before", held & 1, 0);
    SendInput(2, a, sizeof *a);
    held = GetAsyncKeyState('A');
    observe("async-low-bit-tapped-then-again", held & 1, GetAsyncKeyState('A') & 1);
    SendInput(2, a, sizeof *a);
    SendInput(2, a, sizeof *a);
    observe("async-low-bit-tapped-twice", GetAsyncKeyState('A') & 1, 0);
    SendInput(2, a, sizeof *a);
    pump(100);
    observe("async-low-bit-after-its-messages", GetAsyncKeyState('A') & 1, 0);
    SendInput(1, a, sizeof *a);
    GetAsyncKeyState('A');
    SendInput(1, a, sizeof *a);
    held = GetAsyncKeyState('A');
    observe("async-low-bit-of-a-repeat", held & 1, (held & 0x8000) != 0);
    SendInput(1, a + 1, sizeof *a);
    INPUT lock[2] = {key(VK_CAPITAL, 0x3A, 0), key(VK_CAPITAL, 0x3A, KEYEVENTF_KEYUP)};
    SendInput(2, lock, sizeof *lock);
    long long on = GetAsyncKeyState(VK_CAPITAL) & 1;
    pump(100);
    SendInput(2, lock, sizeof *lock);
    observe("async-low-bit-caps-lock-on-off", on, GetAsyncKeyState(VK_CAPITAL) & 1);
    pump(100);
    SendInput(2, a, sizeof *a);
    DWORD other = 9;
    HANDLE asks = CreateThread(NULL, 0, ask_a, NULL, 0, NULL);
    WaitForSingleObject(asks, 5000);
    GetExitCodeThread(asks, &other);
    CloseHandle(asks);
    observe("async-low-bit-another-thread-then-this", other, GetAsyncKeyState('A') & 1);
    pump(100);

    INPUT s[2] = {key(0, 0x39, KEYEVENTF_SCANCODE), key(0, 0x39, KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP)};
    n = send_(s, 2);
    pump(100);
    d = find(0, WM_KEYDOWN), c = find(0, WM_CHAR);
    check("a scan code is the layout's key", n == 2 && d >= 0 && log_[d].wp == VK_SPACE && c > d && log_[c].wp == ' ');

    INPUT w[6] = {
        key(0, 0xE9, KEYEVENTF_UNICODE),   key(0, 0xE9, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
        key(0, 0xD83D, KEYEVENTF_UNICODE), key(0, 0xDE00, KEYEVENTF_UNICODE),
        key(0, 0xD83D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP), key(0, 0xDE00, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
    };
    n = send_(w, 6);
    pump(100);
    d = find(0, WM_KEYDOWN);
    int c1 = find(0, WM_CHAR), c2 = find(c1 + 1, WM_CHAR), c3 = find(c2 + 1, WM_CHAR);
    check("KEYEVENTF_UNICODE is VK_PACKET", n == 6 && d >= 0 && log_[d].wp == VK_PACKET);
    check("and its characters", count_of(WM_CHAR) == 3 && c3 > 0 && log_[c1].wp == 0xE9 && log_[c2].wp == 0xD83D &&
                                    log_[c3].wp == 0xDE00);

    INPUT shift[4] = {key(VK_RSHIFT, 0x36, 0), key('A', 0x1E, 0), key('A', 0x1E, KEYEVENTF_KEYUP),
                      key(VK_RSHIFT, 0x36, KEYEVENTF_KEYUP)};
    n = send_(shift, 1);
    observe("right-shift-async-right-left", (GetAsyncKeyState(VK_RSHIFT) & 0x8000) != 0,
            (GetAsyncKeyState(VK_LSHIFT) & 0x8000) != 0);
    n += SendInput(3, shift + 1, sizeof *shift);
    pump(100);
    c = find(0, WM_CHAR);
    int caps = GetKeyState(VK_CAPITAL) & 1;
    check("Shift changes the character", n == 4 && c >= 0 && log_[c].wp == (WPARAM)(caps ? 'a' : 'A'));

    INPUT t = key(VK_F24, 0, 0);
    t.ki.time = 0x01020304;
    send_(&t, 1);
    pump(50);
    d = find(0, WM_KEYDOWN);
    observe("time-stamp-given-is-the-message-time", d >= 0 && log_[d].time == 0x01020304, 0);
    t.ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(1, &t, sizeof t);
    pump(50);
}

static POINT middle(void) {
    RECT r;
    GetClientRect(window, &r);
    POINT p = {r.right / 2, r.bottom / 2};
    ClientToScreen(window, &p);
    return p;
}
// Screen pixel `v` of `size` as an absolute coordinate.
static LONG absolute(LONG v, int size) { return (LONG)(((long long)v * 65536 + size - 1) / size); }

static int move_to(POINT p) {
    INPUT m = mouse(absolute(p.x, GetSystemMetrics(SM_CXSCREEN)), absolute(p.y, GetSystemMetrics(SM_CYSCREEN)), 0,
                    MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE);
    UINT n = send_(&m, 1);
    pump(150);
    return n == 1;
}

static void pointer(void) {
    if (!ours()) {
        check("foreground for the mouse", 0);
        return;
    }
    POINT p = middle(), q = {0, 0};
    int moved = move_to(p);
    GetCursorPos(&q);
    int m = find(0, WM_MOUSEMOVE);
    check("an absolute move puts the cursor there", moved && abs(q.x - p.x) <= 1 && abs(q.y - p.y) <= 1);
    check("the window sees it with its dwExtraInfo", m >= 0 && log_[m].extra == EXTRA);
    observe("absolute-off-by", q.x - p.x, q.y - p.y);
    observe("moves-seen", count_of(WM_MOUSEMOVE), 0);
    INPUT r = mouse(3, 2, 0, MOUSEEVENTF_MOVE);
    POINT q2 = {0, 0};
    check("a relative move is inserted", send_(&r, 1) == 1);
    pump(150);
    GetCursorPos(&q2);
    observe("relative-3-2-moves", q2.x - q.x, q2.y - q.y);
    if (!over()) {
        check("the pointer is over the window", 0);
        return;
    }
    INPUT c[2] = {mouse(0, 0, 0, MOUSEEVENTF_LEFTDOWN), mouse(0, 0, 0, MOUSEEVENTF_LEFTUP)};
    UINT n = send_(c, 1);
    int state = GetAsyncKeyState(VK_LBUTTON), held = (state & 0x8000) != 0;
    n += SendInput(1, c + 1, sizeof *c);
    pump(100);
    int d = find(0, WM_LBUTTONDOWN), u = find(0, WM_LBUTTONUP);
    POINT at = q2;
    ScreenToClient(window, &at);
    check("a click at the cursor", n == 2 && d >= 0 && u > d && log_[d].lp == MAKELPARAM(at.x, at.y));
    check("with its dwExtraInfo", d >= 0 && u >= 0 && log_[d].extra == EXTRA && log_[u].extra == EXTRA);
    observe("async-button-after-down", held, state & 1);
    INPUT x[2] = {mouse(0, 0, XBUTTON1 | XBUTTON2, MOUSEEVENTF_XDOWN), mouse(0, 0, XBUTTON1 | XBUTTON2, MOUSEEVENTF_XUP)};
    n = send_(x, 2);
    pump(100);
    check("both X buttons in one input", n == 2 && count_of(WM_XBUTTONDOWN) == 2 && count_of(WM_XBUTTONUP) == 2);
    INPUT wheel[2] = {mouse(0, 0, (DWORD)-WHEEL_DELTA, MOUSEEVENTF_WHEEL), mouse(0, 0, WHEEL_DELTA, MOUSEEVENTF_HWHEEL)};
    n = send_(wheel, 2);
    pump(100);
    int v = find(0, WM_MOUSEWHEEL), h = find(0, WM_MOUSEHWHEEL);
    check("the wheels", n == 2 && v >= 0 && GET_WHEEL_DELTA_WPARAM(log_[v].wp) == -WHEEL_DELTA && h >= 0 &&
                            GET_WHEEL_DELTA_WPARAM(log_[h].wp) == WHEEL_DELTA);
}

static struct {
    int calls, refuse;
    KBDLLHOOKSTRUCT k;
    MSLLHOOKSTRUCT m;
} hooked;
static LRESULT CALLBACK key_hook(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION) {
        hooked.k = *(KBDLLHOOKSTRUCT *)lp;
        hooked.calls++;
        if (hooked.refuse) return 1;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}
static LRESULT CALLBACK mouse_hook(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION) {
        hooked.m = *(MSLLHOOKSTRUCT *)lp;
        hooked.calls++;
        if (hooked.refuse) return 1;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static void with_hooks(const char *whose) {
    char label[96];
    if (!ours()) {
        check("foreground for the hooks", 0);
        return;
    }
    INPUT b[2] = {key('B', 0x30, 0), key('B', 0x30, KEYEVENTF_KEYUP)};
    hooked.calls = 0, hooked.refuse = 0;
    UINT n = send_(b, 2);
    snprintf(label, sizeof label, "%s hook sees both events before SendInput returns", whose);
    check(label, n == 2 && hooked.calls == 2);
    pump(100);
    snprintf(label, sizeof label, "%s hook sees LLKHF_INJECTED and dwExtraInfo", whose);
    check(label, hooked.k.vkCode == 'B' && hooked.k.scanCode == 0x30 && hooked.k.dwExtraInfo == EXTRA &&
                     (hooked.k.flags & (LLKHF_INJECTED | LLKHF_UP)) == (LLKHF_INJECTED | LLKHF_UP));
    snprintf(label, sizeof label, "%s hook lets the key pass", whose);
    check(label, count_of(WM_KEYDOWN) == 1 && count_of(WM_KEYUP) == 1);
    hooked.calls = 0, hooked.refuse = 1;
    n = send_(b, 2);
    pump(100);
    observe("refused-inserted-calls", n, hooked.calls);
    snprintf(label, sizeof label, "%s hook refuses the key", whose);
    check(label, count_of(WM_KEYDOWN) == 0 && !(GetAsyncKeyState('B') & 0x8000));
    INPUT u = key(0, 0xE9, KEYEVENTF_UNICODE);
    send_(&u, 1);
    pump(50);
    observe("unicode-in-hook-vk-scan", hooked.k.vkCode, hooked.k.scanCode);
    hooked.refuse = 0;

    if (over()) {
        INPUT m = mouse(1, 0, 0, MOUSEEVENTF_MOVE);
        hooked.calls = 0;
        n = send_(&m, 1);
        snprintf(label, sizeof label, "%s hook sees LLMHF_INJECTED and dwExtraInfo", whose);
        check(label, n == 1 && hooked.calls >= 1 && (hooked.m.flags & LLMHF_INJECTED) && hooked.m.dwExtraInfo == EXTRA);
        pump(100);
    }
}

static HANDLE ready;
static DWORD WINAPI hook_thread(void *unused) {
    (void)unused;
    HHOOK k = SetWindowsHookExW(WH_KEYBOARD_LL, key_hook, GetModuleHandleW(NULL), 0);
    HHOOK m = SetWindowsHookExW(WH_MOUSE_LL, mouse_hook, GetModuleHandleW(NULL), 0);
    SetEvent(ready);
    MSG msg;
    while (GetMessageW(&msg, NULL, 0, 0) > 0) DispatchMessageW(&msg);
    UnhookWindowsHookEx(k);
    UnhookWindowsHookEx(m);
    return k && m;
}

static void hooks(void) {
    HHOOK k = SetWindowsHookExW(WH_KEYBOARD_LL, key_hook, GetModuleHandleW(NULL), 0);
    HHOOK m = SetWindowsHookExW(WH_MOUSE_LL, mouse_hook, GetModuleHandleW(NULL), 0);
    with_hooks("this thread's");
    UnhookWindowsHookEx(k);
    UnhookWindowsHookEx(m);
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    DWORD tid, code = 0;
    HANDLE t = CreateThread(NULL, 0, hook_thread, NULL, 0, &tid);
    WaitForSingleObject(ready, 5000);
    with_hooks("another thread's");
    PostThreadMessageW(tid, WM_QUIT, 0, 0);
    WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &code);
    check("the other thread had both hooks", code == 1);
}

static void older(void) {
    if (!ours()) {
        check("foreground for the older functions", 0);
        return;
    }
    logged = 0;
    keybd_event('C', 0x2E, 0, EXTRA);
    keybd_event('C', 0x2E, KEYEVENTF_KEYUP, EXTRA);
    pump(100);
    int d = find(0, WM_KEYDOWN), u = find(0, WM_KEYUP);
    check("keybd_event", d >= 0 && u > d && log_[d].wp == 'C' && log_[d].extra == EXTRA);
    if (!over()) return;
    logged = 0;
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, EXTRA);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, EXTRA);
    mouse_event(MOUSEEVENTF_WHEEL, 0, 0, WHEEL_DELTA, EXTRA);
    pump(100);
    int w = find(0, WM_MOUSEWHEEL);
    d = find(0, WM_LBUTTONDOWN), u = find(0, WM_LBUTTONUP);
    check("mouse_event", d >= 0 && u > d && log_[d].extra == EXTRA && w > u &&
                             GET_WHEEL_DELTA_WPARAM(log_[w].wp) == WHEEL_DELTA);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSW c;
    memset(&c, 0, sizeof c);
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.hCursor = LoadCursorW(NULL, (const WCHAR *)IDC_ARROW);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    c.lpszClassName = L"m11_sendinput";
    RegisterClassW(&c);
    window = CreateWindowExW(WS_EX_TOPMOST, c.lpszClassName, L"SendInput", WS_OVERLAPPEDWINDOW, 100, 100, 480, 320, NULL,
                             NULL, c.hInstance, NULL);
    ShowWindow(window, SW_SHOWNORMAL);
    SetForegroundWindow(window);
    for (int i = 0; i < 50 && GetForegroundWindow() != window; i++) pump(100);
    pump(300);
    arguments();
    keys();
    pointer();
    hooks();
    older();
    DestroyWindow(window);
    printf("failures %d\n", failures);
    return failures;
}
