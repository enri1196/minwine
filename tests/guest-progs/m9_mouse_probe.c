// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 28 (D428): an observation-only probe of the mouse on native
// Windows: metrics and settings, the cursor functions (GetCursorPos,
// SetCursorPos, ClipCursor, ShowCursor, the physical variants, the
// double-click time), TrackMouseEvent, the raw-input device queries and
// registration rules, and, through SendInput, the mouse messages, their
// routing, activation, double clicks, the wheel, capture, the message
// point and time, the mouse buttons' key state, and raw input's records
// and their lifetimes. No verdict and no golden: every line is
// "observe <name> <value...>" and the program exits 0.
//
// Windows print as tags ("A", "B", "C", "N", "E", "W", "0", "x"), never as
// values; device and raw-input handles print as relations ("zero",
// "same", "other"). Points print relative to a window's client origin:
// "x,y" for client coordinates a message carries, "sX,Y" for screen
// coordinates it carries (converted here), so the lines do not depend on
// where the window manager put the frame. Message traces are
// "<window>.<message>[:args]" in order from the probe's own procedures.
//
// Injected input is guarded (D428, Task 27's runner shut down twice when
// injected keys reached the desktop): before each SendInput the probe's
// process must own the foreground window and the window under the point
// the event acts at; otherwise it prints "sendinput-refused" once and
// sends nothing. The families that click run only after `si-check` saw an
// injected move reach the probe's own window. Every button pressed is
// released before the windows go.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// basics (metrics, SystemParametersInfo, double-click time, ShowCursor,
// cursor position, ClipCursor), track (TrackMouseEvent and
// _TrackMouseEvent), rawinfo (device list and info, registration rules),
// si-check, clicks, wheel, capture and rawsi (WM_INPUT, GetRawInputData and
// GetRawInputBuffer), and (run r4) menubar and popupmenu: the menu bar's
// loop and TrackPopupMenu driven by the mouse.

#include "m9probe.h"

static HMODULE user32_, comctl32_;
// NEXTRAWINPUTBLOCK aligns with QWORD, which the headers leave undeclared.
typedef unsigned long long QWORD;
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define UpdateWindow(...) UF(UpdateWindow)(__VA_ARGS__)
#define SetForegroundWindow(...) UF(SetForegroundWindow)(__VA_ARGS__)
#define GetForegroundWindow(...) UF(GetForegroundWindow)(__VA_ARGS__)
#define SetFocus(...) UF(SetFocus)(__VA_ARGS__)
#define GetFocus(...) UF(GetFocus)(__VA_ARGS__)
#define GetActiveWindow(...) UF(GetActiveWindow)(__VA_ARGS__)
#define EnableWindow(...) UF(EnableWindow)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define TranslateMessage(...) UF(TranslateMessage)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define GetQueueStatus(...) UF(GetQueueStatus)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define GetWindowRect(...) UF(GetWindowRect)(__VA_ARGS__)
#define GetClientRect(...) UF(GetClientRect)(__VA_ARGS__)
#define ClientToScreen(...) UF(ClientToScreen)(__VA_ARGS__)
#define WindowFromPoint(...) UF(WindowFromPoint)(__VA_ARGS__)
#define ChildWindowFromPointEx(...) UF(ChildWindowFromPointEx)(__VA_ARGS__)
#define GetAncestor(...) UF(GetAncestor)(__VA_ARGS__)
#define GetCursorPos(...) UF(GetCursorPos)(__VA_ARGS__)
#define SetCursorPos(...) UF(SetCursorPos)(__VA_ARGS__)
#define GetPhysicalCursorPos(...) UF(GetPhysicalCursorPos)(__VA_ARGS__)
#define SetPhysicalCursorPos(...) UF(SetPhysicalCursorPos)(__VA_ARGS__)
#define ClipCursor(...) UF(ClipCursor)(__VA_ARGS__)
#define GetClipCursor(...) UF(GetClipCursor)(__VA_ARGS__)
#define ShowCursor(...) UF(ShowCursor)(__VA_ARGS__)
#define SetCursor(...) UF(SetCursor)(__VA_ARGS__)
#define GetCursor(...) UF(GetCursor)(__VA_ARGS__)
#define LoadCursorW(...) UF(LoadCursorW)(__VA_ARGS__)
#define GetDoubleClickTime(...) UF(GetDoubleClickTime)(__VA_ARGS__)
#define SetDoubleClickTime(...) UF(SetDoubleClickTime)(__VA_ARGS__)
#define GetSystemMetrics(...) UF(GetSystemMetrics)(__VA_ARGS__)
#define SystemParametersInfoW(...) UF(SystemParametersInfoW)(__VA_ARGS__)
#define TrackMouseEvent(...) UF(TrackMouseEvent)(__VA_ARGS__)
#define SendInput(...) UF(SendInput)(__VA_ARGS__)
#define GetKeyState(...) UF(GetKeyState)(__VA_ARGS__)
#define GetAsyncKeyState(...) UF(GetAsyncKeyState)(__VA_ARGS__)
#define GetMessagePos(...) UF(GetMessagePos)(__VA_ARGS__)
#define GetMessageTime(...) UF(GetMessageTime)(__VA_ARGS__)
#define GetMessageExtraInfo(...) UF(GetMessageExtraInfo)(__VA_ARGS__)
#define SetCapture(...) UF(SetCapture)(__VA_ARGS__)
#define ReleaseCapture(...) UF(ReleaseCapture)(__VA_ARGS__)
#define GetCapture(...) UF(GetCapture)(__VA_ARGS__)
#define RegisterRawInputDevices(...) UF(RegisterRawInputDevices)(__VA_ARGS__)
#define GetRegisteredRawInputDevices(...) UF(GetRegisteredRawInputDevices)(__VA_ARGS__)
#define GetRawInputData(...) UF(GetRawInputData)(__VA_ARGS__)
#define GetRawInputBuffer(...) UF(GetRawInputBuffer)(__VA_ARGS__)
#define GetRawInputDeviceList(...) UF(GetRawInputDeviceList)(__VA_ARGS__)
#define GetRawInputDeviceInfoA(...) UF(GetRawInputDeviceInfoA)(__VA_ARGS__)
#define GetRawInputDeviceInfoW(...) UF(GetRawInputDeviceInfoW)(__VA_ARGS__)
#define ValidateRect(...) UF(ValidateRect)(__VA_ARGS__)
#define SetWindowLongPtrW(...) UF(SetWindowLongPtrW)(__VA_ARGS__)
#define GetWindowLongPtrW(...) UF(GetWindowLongPtrW)(__VA_ARGS__)
#define GetDpiForSystem(...) UF(GetDpiForSystem)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)
#define GetDesktopWindow(...) UF(GetDesktopWindow)(__VA_ARGS__)
#define ScreenToClient(...) UF(ScreenToClient)(__VA_ARGS__)
#define GetClassNameW(...) UF(GetClassNameW)(__VA_ARGS__)
#define SetWindowPos(...) UF(SetWindowPos)(__VA_ARGS__)
#define GetWindowLongW(...) UF(GetWindowLongW)(__VA_ARGS__)
#define CreateMenu(...) UF(CreateMenu)(__VA_ARGS__)
#define CreatePopupMenu(...) UF(CreatePopupMenu)(__VA_ARGS__)
#define AppendMenuW(...) UF(AppendMenuW)(__VA_ARGS__)
#define SetMenu(...) UF(SetMenu)(__VA_ARGS__)
#define DestroyMenu(...) UF(DestroyMenu)(__VA_ARGS__)
#define TrackPopupMenu(...) UF(TrackPopupMenu)(__VA_ARGS__)
#define GetMenuBarInfo(...) UF(GetMenuBarInfo)(__VA_ARGS__)
#define GetMenuItemRect(...) UF(GetMenuItemRect)(__VA_ARGS__)
#define GetGUIThreadInfo(...) UF(GetGUIThreadInfo)(__VA_ARGS__)

typedef BOOL(WINAPI *track_fn)(LPTRACKMOUSEEVENT);

static HINSTANCE inst;

// ------------------------------------------------------------ window tags

static HWND tag_h[16];
static const char *tag_n[16];
static void tag_set(HWND h, const char *n) {
    for (int i = 0; i < 16; i++)
        if (!tag_h[i] || tag_h[i] == h) {
            tag_h[i] = h;
            tag_n[i] = n;
            return;
        }
}
static void tags_reset(void) {
    for (int i = 0; i < 16; i++)
        tag_h[i] = 0;
}
static const char *wtag(HWND h) {
    if (!h)
        return "0";
    for (int i = 0; i < 16; i++)
        if (tag_h[i] == h)
            return tag_n[i];
    return "x";
}

/// Menus print as tags too (run r4's menu families).
static HMENU mtag_h[8];
static const char *mtag_n[8];
static void mtag_set(HMENU h, const char *n) {
    for (int i = 0; i < 8; i++)
        if (!mtag_h[i] || mtag_h[i] == h) {
            mtag_h[i] = h;
            mtag_n[i] = n;
            return;
        }
}
static const char *mtag(HMENU h) {
    if (!h)
        return "0";
    for (int i = 0; i < 8; i++)
        if (mtag_h[i] == h)
            return mtag_n[i];
    return "x";
}

// ------------------------------------------------------------ points

static POINT origin(HWND h) {
    POINT p = {0, 0};
    ClientToScreen(h, &p);
    return p;
}
static POINT screen_of(HWND h, int x, int y) {
    POINT o = origin(h);
    POINT p = {o.x + x, o.y + y};
    return p;
}
/// "x,y" of screen point `p` relative to `h`'s client origin.
static const char *rel_pt(HWND h, POINT p) {
    static char b[4][48];
    static unsigned k;
    char *s = b[k++ & 3];
    POINT o = origin(h);
    const char *x = num(p.x - o.x), *y = num(p.y - o.y);
    unsigned n = 0;
    while (*x)
        s[n++] = *x++;
    s[n++] = ',';
    while (*y)
        s[n++] = *y++;
    s[n] = 0;
    return s;
}
static POINT cursor(void) {
    POINT p = {0, 0};
    GetCursorPos(&p);
    return p;
}

// ------------------------------------------------------------ trace

static char tb_[240];
static unsigned tk_;
static void tb_reset(void) {
    tk_ = 0;
    tb_[0] = 0;
}
static void tb_s(const char *s) {
    while (*s && tk_ < sizeof tb_ - 1)
        tb_[tk_++] = *s++;
    tb_[tk_] = 0;
}
static void tb_n(long long v) {
    tb_s(num(v));
}
static void tb_x(unsigned long long v) {
    tb_s(numx(v));
}
static void tb_client(LPARAM lp) {
    tb_n((short)LOWORD(lp));
    tb_s(",");
    tb_n((short)HIWORD(lp));
}
static void tb_screen(HWND h, LPARAM lp) {
    POINT p = {(short)LOWORD(lp), (short)HIWORD(lp)};
    tb_s("s");
    tb_s(rel_pt(h, p));
}

/// The mouse buttons' down bits (left, right, middle, X1, X2) as GetKeyState
/// (`async` 0) or GetAsyncKeyState (1) answers them.
static int buttons(int async) {
    static const int vk[5] = {VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2};
    int m = 0;
    for (int i = 0; i < 5; i++)
        if ((async ? GetAsyncKeyState(vk[i]) : GetKeyState(vk[i])) < 0)
            m |= 1 << i;
    return m;
}

/// Extra details on button and wheel messages: the message point, its
/// time's distance from now, the buttons' key state, the extra info.
static int trace_details;
static void tb_details(HWND h) {
    if (!trace_details)
        return;
    DWORD pos = GetMessagePos();
    POINT p = {(short)LOWORD(pos), (short)HIWORD(pos)};
    tb_s(",p");
    tb_s(rel_pt(h, p));
    LONG t = GetMessageTime();
    tb_s((LONG)GetTickCount() - t <= 1000 && (LONG)GetTickCount() - t >= 0 ? ",tnow" : ",tfar");
    tb_s(",k");
    tb_n(buttons(0));
    tb_s(",a");
    tb_n(buttons(1));
    LPARAM e = GetMessageExtraInfo();
    if (e) {
        tb_s(",e");
        tb_x((unsigned long long)e);
    }
}

static const char *mname(UINT m) {
    switch (m) {
    case WM_MOUSEMOVE: return "move";
    case WM_LBUTTONDOWN: return "ldown";
    case WM_LBUTTONUP: return "lup";
    case WM_LBUTTONDBLCLK: return "ldbl";
    case WM_RBUTTONDOWN: return "rdown";
    case WM_RBUTTONUP: return "rup";
    case WM_RBUTTONDBLCLK: return "rdbl";
    case WM_MBUTTONDOWN: return "mdown";
    case WM_MBUTTONUP: return "mup";
    case WM_MBUTTONDBLCLK: return "mdbl";
    case WM_XBUTTONDOWN: return "xdown";
    case WM_XBUTTONUP: return "xup";
    case WM_XBUTTONDBLCLK: return "xdbl";
    case WM_MOUSEWHEEL: return "wheel";
    case WM_MOUSEHWHEEL: return "hwheel";
    case WM_NCMOUSEMOVE: return "ncmove";
    case WM_NCLBUTTONDOWN: return "ncldown";
    case WM_NCLBUTTONUP: return "nclup";
    case WM_NCLBUTTONDBLCLK: return "ncldbl";
    case WM_NCRBUTTONDOWN: return "ncrdown";
    case WM_NCRBUTTONUP: return "ncrup";
    case WM_NCMBUTTONDOWN: return "ncmdown";
    case WM_NCMBUTTONUP: return "ncmup";
    case WM_NCXBUTTONDOWN: return "ncxdown";
    case WM_NCXBUTTONUP: return "ncxup";
    }
    return 0;
}

static void trace_msg(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    tb_reset();
    tb_s(wtag(h));
    tb_s(".");
    const char *n = mname(m);
    if (n) {
        tb_s(n);
        tb_s(":");
        tb_x(wp);
        tb_s(",");
        int screen = m == WM_MOUSEWHEEL || m == WM_MOUSEHWHEEL || (m >= WM_NCMOUSEMOVE && m <= WM_NCXBUTTONDBLCLK);
        if (screen)
            tb_screen(h, lp);
        else
            tb_client(lp);
        if (m != WM_MOUSEMOVE && m != WM_NCMOUSEMOVE)
            tb_details(h);
        tr(tb_);
        return;
    }
    switch (m) {
    case WM_SETCURSOR:
        tb_s("setcur:");
        tb_s(wtag((HWND)wp));
        tb_s(",");
        tb_n((short)LOWORD(lp));
        tb_s(",");
        tb_x(HIWORD(lp));
        break;
    case WM_MOUSEACTIVATE:
        tb_s("mact:");
        tb_s(wtag((HWND)wp));
        tb_s(",");
        tb_n((short)LOWORD(lp));
        tb_s(",");
        tb_x(HIWORD(lp));
        break;
    case WM_ACTIVATE:
        tb_s("act:");
        tb_n(LOWORD(wp));
        tb_s(",");
        tb_s(wtag((HWND)lp));
        break;
    case WM_ACTIVATEAPP: tb_s("actapp:"); tb_n(wp != 0); break;
    case WM_NCACTIVATE: tb_s("ncact:"); tb_n(wp != 0); break;
    case WM_SETFOCUS: tb_s("setfocus:"); tb_s(wtag((HWND)wp)); break;
    case WM_KILLFOCUS: tb_s("killfocus:"); tb_s(wtag((HWND)wp)); break;
    case WM_CAPTURECHANGED: tb_s("capchg:"); tb_s(wtag((HWND)lp)); break;
    case WM_MOUSELEAVE: tb_s("leave"); break;
    case WM_NCMOUSELEAVE: tb_s("ncleave"); break;
    case WM_MOUSEHOVER:
        tb_s("hover:");
        tb_x(wp);
        tb_s(",");
        tb_client(lp);
        break;
    case WM_NCMOUSEHOVER:
        tb_s("nchover:");
        tb_n((LONG)wp);
        tb_s(",");
        tb_screen(h, lp);
        break;
    case WM_CONTEXTMENU:
        tb_s("ctxmenu:");
        tb_s(wtag((HWND)wp));
        tb_s(",");
        tb_screen(h, lp);
        break;
    case WM_APPCOMMAND:
        tb_s("appcmd:");
        tb_s(wtag((HWND)wp));
        tb_s(",");
        tb_x((unsigned long long)lp);
        break;
    case WM_PARENTNOTIFY:
        tb_s("pnot:");
        tb_x(wp);
        if (LOWORD(wp) >= WM_MOUSEFIRST && LOWORD(wp) <= WM_MOUSELAST) {
            tb_s(",");
            tb_client(lp);
        }
        break;
    case WM_VSCROLL:
    case WM_HSCROLL:
        tb_s(m == WM_VSCROLL ? "vscroll:" : "hscroll:");
        tb_n(LOWORD(wp));
        break;
    // The command, then the low four bits when set (r4: "+5" is HTMENU).
    case WM_SYSCOMMAND:
        tb_s("syscmd:");
        tb_x(wp & 0xFFF0);
        if (wp & 0xF) {
            tb_s("+");
            tb_n((LONG)(wp & 0xF));
        }
        break;
    case WM_ENTERMENULOOP: tb_s("entermenu:"); tb_n(wp != 0); break;
    case WM_EXITMENULOOP: tb_s("exitmenu:"); tb_n(wp != 0); break;
    case WM_INITMENU: tb_s("initmenu:"); tb_s(mtag((HMENU)wp)); break;
    case WM_INITMENUPOPUP:
        tb_s("initpopup:");
        tb_s(mtag((HMENU)wp));
        tb_s(",");
        tb_n(LOWORD(lp));
        tb_s(",");
        tb_n(HIWORD(lp));
        break;
    case WM_UNINITMENUPOPUP: tb_s("uninitpopup:"); tb_s(mtag((HMENU)wp)); break;
    case WM_MENUSELECT:
        tb_s("menusel:");
        tb_x(LOWORD(wp));
        tb_s(",");
        tb_x(HIWORD(wp));
        tb_s(",");
        tb_s(mtag((HMENU)lp));
        break;
    case WM_COMMAND: tb_s("cmd:"); tb_x(wp); break;
    case WM_INPUT_DEVICE_CHANGE: tb_s("devchg:"); tb_n((LONG)wp); break;
    case WM_KEYDOWN:
    case WM_KEYUP:
    case WM_SYSKEYDOWN:
    case WM_SYSKEYUP:
        tb_s(m == WM_KEYDOWN ? "kdown:" : m == WM_KEYUP ? "kup:" : m == WM_SYSKEYDOWN ? "skdown:" : "skup:");
        tb_x(wp);
        break;
    case WM_CANCELMODE: tb_s("cancelmode"); break;
    default:
        if (m >= 0x8000 && m < 0xC000) {
            tb_s("u");
            tb_x(m);
            break;
        }
        return;
    }
    tr(tb_);
}

// ------------------------------------------------------------ raw input

static BYTE rawbuf_[1024];
/// A check run on the WM_INPUT handle after DefWindowProc.
static int raw_after_def_;
static int raw_after_def_result_;

static void tb_raw(HWND h, WPARAM wp, HRAWINPUT hr) {
    tb_reset();
    tb_s(wtag(h));
    tb_s(".input:");
    tb_n((LONG)GET_RAWINPUT_CODE_WPARAM(wp));
    UINT size = sizeof rawbuf_;
    UINT got = GetRawInputData(hr, RID_INPUT, rawbuf_, &size, sizeof(RAWINPUTHEADER));
    if (got == (UINT)-1) {
        tb_s(",err");
        tb_n(GetLastError());
        tr(tb_);
        return;
    }
    RAWINPUT *r = (RAWINPUT *)rawbuf_;
    tb_s(",n");
    tb_n(got);
    tb_s(",hs");
    tb_n(r->header.dwSize);
    tb_s(",dev-");
    tb_s(r->header.hDevice ? "other" : "zero");
    tb_s(",wp-");
    tb_s(r->header.wParam == wp ? "same" : "other");
    if (r->header.dwType == RIM_TYPEMOUSE) {
        RAWMOUSE *m = &r->data.mouse;
        tb_s(",m,f");
        tb_x(m->usFlags);
        tb_s(",b");
        tb_x(m->usButtonFlags);
        tb_s(",d");
        tb_n((SHORT)m->usButtonData);
        tb_s(",r");
        tb_x(m->ulRawButtons);
        if (m->usFlags & MOUSE_MOVE_ABSOLUTE) {
            tb_s(",abs");
            tb_s(m->lLastX >= 0 && m->lLastX <= 65535 && m->lLastY >= 0 && m->lLastY <= 65535 ? "-in" : "-out");
        } else {
            tb_s(",x");
            tb_n(m->lLastX);
            tb_s(",y");
            tb_n(m->lLastY);
        }
        tb_s(",e");
        tb_x(m->ulExtraInformation);
    } else if (r->header.dwType == RIM_TYPEKEYBOARD) {
        RAWKEYBOARD *k = &r->data.keyboard;
        tb_s(",k,mk");
        tb_x(k->MakeCode);
        tb_s(",f");
        tb_x(k->Flags);
        tb_s(",vk");
        tb_x(k->VKey);
        tb_s(",msg");
        tb_x(k->Message);
        tb_s(",e");
        tb_x(k->ExtraInformation);
    } else {
        tb_s(",t");
        tb_n(r->header.dwType);
    }
    tr(tb_);
}

// ------------------------------------------------------------ windows

#define F_NOACT 1
#define F_EAT 2
#define F_NODEF 4
/// WM_SYSCOMMAND goes to DefWindowProc (run r4: the menu bar's loop).
#define F_SYSDEF 8

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    LONG_PTR f = GetWindowLongPtrW(h, GWLP_USERDATA);
    switch (m) {
    case WM_NCHITTEST: {
        LRESULT r = DefWindowProcW(h, m, wp, lp);
        tb_reset();
        tb_s(wtag(h));
        tb_s(".nchit:");
        tb_screen(h, lp);
        tb_s("=");
        tb_n((LONG)r);
        tr(tb_);
        return r;
    }
    case WM_INPUT: {
        tb_raw(h, wp, (HRAWINPUT)lp);
        if (f & F_NODEF)
            return 0;
        LRESULT r = DefWindowProcW(h, m, wp, lp);
        if (raw_after_def_) {
            UINT size = sizeof rawbuf_;
            raw_after_def_result_ = (int)GetRawInputData((HRAWINPUT)lp, RID_INPUT, rawbuf_, &size, sizeof(RAWINPUTHEADER));
            if (raw_after_def_result_ == -1)
                raw_after_def_result_ = -(int)GetLastError();
        }
        return r;
    }
    }
    trace_msg(h, m, wp, lp);
    switch (m) {
    case WM_MOUSEACTIVATE:
        if (f & F_EAT)
            return MA_NOACTIVATEANDEAT;
        if (f & F_NOACT)
            return MA_NOACTIVATE;
        break;
    // Traced, never passed on: no menu loop, move loop or shell command
    // (run r4's menu window M passes WM_SYSCOMMAND on).
    case WM_SYSCOMMAND:
        if (f & F_SYSDEF)
            break;
        return 0;
    case WM_CONTEXTMENU:
        return 0;
    case WM_APPCOMMAND:
        return TRUE;
    case WM_PAINT:
        ValidateRect(h, 0);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static int registered_;
static void register_classes(void) {
    if (registered_)
        return;
    registered_ = 1;
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = inst;
    wc.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.style = CS_DBLCLKS;
    wc.lpszClassName = L"M9MsD";
    RegisterClassExW(&wc);
    wc.style = 0;
    wc.lpszClassName = L"M9MsN";
    RegisterClassExW(&wc);
}

static HWND make_top(const char *tag, const WCHAR *cls, int x, int y) {
    HWND h = CreateWindowExW(0, cls, L"m9 mouse probe", WS_OVERLAPPEDWINDOW, x, y, 320, 240, 0, 0, inst, 0);
    tag_set(h, tag);
    return h;
}
static HWND make_child(HWND parent, const char *tag, const WCHAR *cls, DWORD style, int x, int y, int w, int hgt) {
    HWND h = CreateWindowExW(0, cls, L"", WS_CHILD | WS_VISIBLE | style, x, y, w, hgt, parent, 0, inst, 0);
    tag_set(h, tag);
    return h;
}

/// Retrieve and dispatch for `ms` milliseconds.
static void pump_w(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            if (m.message == WM_QUIT) {
                tr("quit");
                continue;
            }
            // Thread timers (r1: thread WM_TIMERs throughout, not the
            // probe's) are dispatched untraced; other thread messages traced.
            if (!m.hwnd && m.message != WM_TIMER) {
                tb_reset();
                tb_s("thr.");
                tb_x(m.message);
                tr(tb_);
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DWORD now = GetTickCount();
        if ((int)(end - now) <= 0)
            break;
        MsgWaitForMultipleObjects(0, 0, FALSE, end - now, QS_ALLINPUT);
    }
}

// ------------------------------------------------------------ SendInput, guarded

static int si_ok_;
static int si_refused_;
static int held_;

static int ours(HWND h) {
    DWORD pid = 0;
    if (!h)
        return 0;
    GetWindowThreadProcessId(h, &pid);
    return pid == GetCurrentProcessId();
}
/// "sendinput-refused <why>" once per traced sequence (run r2: the
/// sequence's name follows on its trace line).
static int refuse(const char *why) {
    if (!si_refused_++)
        obs_s("sendinput-refused", "", why);
    return 0;
}
static const char *owner_of(HWND h) {
    return !h ? "none" : ours(h) ? "ours" : "other";
}
/// May an event acting at screen point `p` be injected? The foreground
/// window and the top-level window at `p` must be the process's own
/// (WindowFromPoint skips a disabled window; the desktop's child at the
/// point does not).
static int safe_at(POINT p) {
    if (!ours(GetForegroundWindow()))
        return refuse("not-foreground");
    HWND w = WindowFromPoint(p);
    if (w && ours(GetAncestor(w, GA_ROOT)))
        return 1;
    HWND d = GetDesktopWindow();
    POINT q = p;
    ScreenToClient(d, &q);
    HWND top = ChildWindowFromPointEx(d, q, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
    if (top && top != d && ours(top))
        return 1;
    if (!si_refused_) {
        head("sendinput-refused-detail", "");
        out("wfp-");
        out(owner_of(w ? GetAncestor(w, GA_ROOT) : 0));
        out(" top-");
        out(top == d ? "desktop" : owner_of(top));
        out("\n");
    }
    return refuse("outside");
}

static const DWORD downs_[5] = {MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_XDOWN,
                                MOUSEEVENTF_XDOWN};
static const DWORD ups_[5] = {MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_XUP,
                              MOUSEEVENTF_XUP};

/// One mouse event: `flags` with `data` (wheel delta or X button) and a
/// relative move (`dx`, `dy`); guarded at the point it acts at.
static UINT send_mouse(DWORD flags, DWORD data, LONG dx, LONG dy, ULONG_PTR extra) {
    POINT p = cursor();
    if (flags & MOUSEEVENTF_MOVE) {
        p.x += dx;
        p.y += dy;
    }
    // A release alone is always sent: a button the probe pressed goes up.
    const DWORD ups = MOUSEEVENTF_LEFTUP | MOUSEEVENTF_RIGHTUP | MOUSEEVENTF_MIDDLEUP | MOUSEEVENTF_XUP;
    int only_up = (flags & ups) && !(flags & ~ups);
    if (!only_up && !safe_at(p))
        return 0;
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dx = dx;
    in.mi.dy = dy;
    in.mi.mouseData = data;
    in.mi.dwFlags = flags;
    in.mi.dwExtraInfo = extra;
    for (int i = 0; i < 5; i++) {
        int x = i >= 3 ? (int)(data == (DWORD)(i - 2)) : 1;
        if ((flags & downs_[i]) && x)
            held_ |= 1 << i;
        if ((flags & ups_[i]) && x)
            held_ &= ~(1 << i);
    }
    return SendInput(1, &in, sizeof in);
}
/// An absolute move to screen point `p` over the virtual desktop.
static UINT send_abs(POINT p) {
    if (!safe_at(p))
        return 0;
    int vx = GetSystemMetrics(SM_XVIRTUALSCREEN), vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int vw = GetSystemMetrics(SM_CXVIRTUALSCREEN), vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dx = (LONG)(((long long)(p.x - vx) * 65536 + vw / 2) / vw);
    in.mi.dy = (LONG)(((long long)(p.y - vy) * 65536 + vh / 2) / vh);
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    return SendInput(1, &in, sizeof in);
}
static void press(int b) {
    send_mouse(downs_[b], b == 3 ? XBUTTON1 : b == 4 ? XBUTTON2 : 0, 0, 0, 0);
}
static void release(int b) {
    send_mouse(ups_[b], b == 3 ? XBUTTON1 : b == 4 ? XBUTTON2 : 0, 0, 0, 0);
}
static void click(int b) {
    press(b);
    release(b);
}
static UINT send_key(WORD vk, WORD sc, DWORD flags) {
    if (!ours(GetForegroundWindow()))
        return refuse("not-foreground");
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.wScan = sc;
    in.ki.dwFlags = flags;
    return SendInput(1, &in, sizeof in);
}
/// Every button and modifier the probe pressed goes up.
static void release_all(void) {
    for (int b = 0; b < 5; b++)
        if (held_ & (1 << b))
            release(b);
    send_key(VK_SHIFT, 0x2A, KEYEVENTF_KEYUP);
    send_key(VK_CONTROL, 0x1D, KEYEVENTF_KEYUP);
}

/// Place the cursor at client point (x, y) of `h`.
static void move_to(HWND h, int x, int y) {
    POINT p = screen_of(h, x, y);
    SetCursorPos(p.x, p.y);
}

/// Runs r1 and r2: in `clicks`, another process's window covered B's
/// point. Print what is at client point (x, y) of `w` (the root window's
/// owner, class and topmost style), raise `w` without activating it and
/// print again (run r3).
static void uncover(HWND w, int x, int y, const char *name) {
    for (int pass = 0; pass < 2; pass++) {
        POINT p = screen_of(w, x, y);
        HWND f = WindowFromPoint(p);
        HWND r = f ? GetAncestor(f, GA_ROOT) : 0;
        head("cover", name);
        out(pass ? "after-raise " : "before ");
        out(r == w ? "self" : owner_of(r));
        if (r && r != w && !ours(r)) {
            int n = GetClassNameW(r, wbuf, 200);
            out(" class ");
            put_name(wbuf, n > 0 ? (unsigned)n : 0);
            out((GetWindowLongW(r, GWL_EXSTYLE) & WS_EX_TOPMOST) ? " topmost" : " normal");
        }
        out("\n");
        if (pass || r == w)
            return;
        SetWindowPos(w, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        pump_w(100);
    }
}

/// A family that injects input: absent where user32 has no SendInput
/// (minwine: post-M9), skipped until si-check saw input arrive.
static int fam_si(const char *name, void (*f)(void), int needs_check) {
    if (!has_export(user32_, "SendInput")) {
        obs_s("family-absent", name, "sendinput");
        return 1;
    }
    if (needs_check && !si_ok_) {
        obs_s("family-skipped", name, "si-check");
        return 1;
    }
    return fam(name, f);
}

static void seq(const char *name, DWORD ms) {
    pump_w(ms);
    obs_trace("t", name);
    si_refused_ = 0;
}

// ------------------------------------------------------------ basics

static void obs_rect(const char *a, const RECT *r) {
    head(a, "");
    out(num(r->left));
    out(",");
    out(num(r->top));
    out(",");
    out(num(r->right));
    out(",");
    out(num(r->bottom));
    out("\n");
}

static void spi(const char *name, UINT action) {
    UINT v = 0;
    SetLastError(0);
    BOOL ok = SystemParametersInfoW(action, 0, &v, 0);
    head("spi", name);
    out(num(ok));
    out(" ");
    out(num((long long)v));
    out(" ");
    out(num(GetLastError()));
    out("\n");
}

static void family_basics(void) {
    obs("system-dpi", "", GetDpiForSystem());
    static const struct {
        const char *n;
        int i;
    } sm[] = {{"cxdoubleclk", SM_CXDOUBLECLK}, {"cydoubleclk", SM_CYDOUBLECLK}, {"cmousebuttons", SM_CMOUSEBUTTONS},
              {"mousepresent", SM_MOUSEPRESENT}, {"mousewheelpresent", SM_MOUSEWHEELPRESENT},
              {"mousehwheelpresent", SM_MOUSEHORIZONTALWHEELPRESENT}, {"swapbutton", SM_SWAPBUTTON},
              {"cxdrag", SM_CXDRAG}, {"cydrag", SM_CYDRAG}, {"cxcursor", SM_CXCURSOR}, {"cycursor", SM_CYCURSOR},
              {"remotesession", SM_REMOTESESSION}, {"digitizer", SM_DIGITIZER}, {"maximumtouches", SM_MAXIMUMTOUCHES},
              {"cmonitors", SM_CMONITORS}};
    for (unsigned i = 0; i < sizeof sm / sizeof sm[0]; i++)
        obs("sm", sm[i].n, GetSystemMetrics(sm[i].i));
    spi("wheelscrolllines", SPI_GETWHEELSCROLLLINES);
    spi("wheelscrollchars", SPI_GETWHEELSCROLLCHARS);
    spi("mousehovertime", SPI_GETMOUSEHOVERTIME);
    spi("mousehoverwidth", SPI_GETMOUSEHOVERWIDTH);
    spi("mousehoverheight", SPI_GETMOUSEHOVERHEIGHT);
    spi("mousespeed", SPI_GETMOUSESPEED);
    spi("mousewheelrouting", 0x201C);
    spi("mousetrails", SPI_GETMOUSETRAILS);
    spi("mousesonar", SPI_GETMOUSESONAR);
    {
        int v[3] = {0, 0, 0};
        RE("spi-mouse", "", SystemParametersInfoW(SPI_GETMOUSE, 0, v, 0));
        head("spi-mouse-values", "");
        out(num(v[0]));
        out(",");
        out(num(v[1]));
        out(",");
        out(num(v[2]));
        out("\n");
    }

    // The double-click time (a system setting: restored at the end).
    UINT was = GetDoubleClickTime();
    obs("dblclk-time", "", was);
    RE("dblclk-set-600", "", SetDoubleClickTime(600));
    obs("dblclk-after-600", "", GetDoubleClickTime());
    RE("dblclk-set-0", "", SetDoubleClickTime(0));
    obs("dblclk-after-0", "", GetDoubleClickTime());
    RE("dblclk-set-6000", "", SetDoubleClickTime(6000));
    obs("dblclk-after-6000", "", GetDoubleClickTime());
    RE("dblclk-set-50", "", SetDoubleClickTime(50));
    obs("dblclk-after-50", "", GetDoubleClickTime());
    RE("dblclk-set-0xffffffff", "", SetDoubleClickTime(0xFFFFFFFF));
    obs("dblclk-after-0xffffffff", "", GetDoubleClickTime());
    SetDoubleClickTime(was);
    obs("dblclk-restored", "", GetDoubleClickTime() == was);

    // ShowCursor's count.
    RE("showcursor-false-1", "", ShowCursor(FALSE));
    RE("showcursor-false-2", "", ShowCursor(FALSE));
    RE("showcursor-true-1", "", ShowCursor(TRUE));
    RE("showcursor-true-2", "", ShowCursor(TRUE));
    RE("showcursor-true-3", "", ShowCursor(TRUE));
    RE("showcursor-false-3", "", ShowCursor(FALSE));
    {
        HCURSOR c = GetCursor();
        obs_s("getcursor-start", "", c ? "set" : "zero");
        HCURSOR old = SetCursor(0);
        obs_s("setcursor-null-old", "", old == c ? "same" : old ? "other" : "zero");
        obs_s("getcursor-after-null", "", GetCursor() ? "set" : "zero");
        SetCursor(c);
    }

    // The cursor position.
    {
        POINT p;
        RE("getcursorpos", "", GetCursorPos(&p));
        RE("getcursorpos-null", "", GetCursorPos(0));
        RE("getphysicalcursorpos-null", "", GetPhysicalCursorPos(0));
        POINT q;
        GetPhysicalCursorPos(&q);
        obs_s("physical-vs-logical", "", p.x == q.x && p.y == q.y ? "same" : "other");
        int vx = GetSystemMetrics(SM_XVIRTUALSCREEN), vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        int vw = GetSystemMetrics(SM_CXVIRTUALSCREEN), vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        RE("setcursorpos-100", "", SetCursorPos(vx + 100, vy + 100));
        POINT r = cursor();
        head("cursor-after-100", "");
        out(num(r.x - vx));
        out(",");
        out(num(r.y - vy));
        out("\n");
        RE("setcursorpos-outside", "", SetCursorPos(vx - 500, vy + vh + 500));
        r = cursor();
        head("cursor-after-outside", "");
        out(num(r.x - vx));
        out(",");
        out(num(r.y - vy - vh));
        out("\n");
        RE("setphysicalcursorpos-120", "", SetPhysicalCursorPos(vx + 120, vy + 120));
        r = cursor();
        head("cursor-after-physical-120", "");
        out(num(r.x - vx));
        out(",");
        out(num(r.y - vy));
        out("\n");
        (void)vw;
    }

    // ClipCursor.
    {
        int vx = GetSystemMetrics(SM_XVIRTUALSCREEN), vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        int vw = GetSystemMetrics(SM_CXVIRTUALSCREEN), vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        RECT c;
        RE("getclip", "", GetClipCursor(&c));
        obs_s("getclip-start-is-virtual-screen", "",
              c.left == vx && c.top == vy && c.right == vx + vw && c.bottom == vy + vh ? "yes" : "no");
        RE("getclip-null", "", GetClipCursor(0));
        RECT a = {vx + 100, vy + 100, vx + 200, vy + 150};
        RE("clip-a", "", ClipCursor(&a));
        GetClipCursor(&c);
        RECT rc = {c.left - vx, c.top - vy, c.right - vx, c.bottom - vy};
        obs_rect("getclip-after-a", &rc);
        SetCursorPos(vx + 10, vy + 10);
        POINT p = cursor();
        head("cursor-clipped-low", "");
        out(num(p.x - vx));
        out(",");
        out(num(p.y - vy));
        out("\n");
        SetCursorPos(vx + 500, vy + 500);
        p = cursor();
        head("cursor-clipped-high", "");
        out(num(p.x - vx));
        out(",");
        out(num(p.y - vy));
        out("\n");
        RECT e = {vx + 150, vy + 120, vx + 150, vy + 120};
        RE("clip-empty", "", ClipCursor(&e));
        GetClipCursor(&c);
        rc = (RECT){c.left - vx, c.top - vy, c.right - vx, c.bottom - vy};
        obs_rect("getclip-after-empty", &rc);
        p = cursor();
        head("cursor-after-empty", "");
        out(num(p.x - vx));
        out(",");
        out(num(p.y - vy));
        out("\n");
        RECT inv = {vx + 200, vy + 150, vx + 100, vy + 100};
        RE("clip-inverted", "", ClipCursor(&inv));
        GetClipCursor(&c);
        rc = (RECT){c.left - vx, c.top - vy, c.right - vx, c.bottom - vy};
        obs_rect("getclip-after-inverted", &rc);
        RECT big = {vx - 1000, vy - 1000, vx + vw + 1000, vy + vh + 1000};
        RE("clip-beyond", "", ClipCursor(&big));
        GetClipCursor(&c);
        obs_s("getclip-after-beyond-is-virtual-screen", "",
              c.left == vx && c.top == vy && c.right == vx + vw && c.bottom == vy + vh ? "yes" : "no");
        RE("clip-a-again", "", ClipCursor(&a));
        RE("clip-null", "", ClipCursor(0));
        GetClipCursor(&c);
        obs_s("getclip-after-null-is-virtual-screen", "",
              c.left == vx && c.top == vy && c.right == vx + vw && c.bottom == vy + vh ? "yes" : "no");
        // Does an activation change or a window's destruction end a clip?
        register_classes();
        HWND w1 = make_top("A", L"M9MsD", 40, 40);
        HWND w2 = make_top("B", L"M9MsN", 400, 40);
        ShowWindow(w1, SW_SHOW);
        ShowWindow(w2, SW_SHOW);
        SetForegroundWindow(w1);
        pump_w(200);
        ClipCursor(&a);
        SetForegroundWindow(w2);
        pump_w(200);
        GetClipCursor(&c);
        obs_s("clip-after-activate-other", "", c.left == a.left && c.right == a.right ? "kept" : "reset");
        ClipCursor(&a);
        DestroyWindow(w2);
        pump_w(200);
        GetClipCursor(&c);
        obs_s("clip-after-destroy-active", "", c.left == a.left && c.right == a.right ? "kept" : "reset");
        // r1: after the empty clip, inverted, beyond and even a valid rect
        // failed with 5 (no window of the probe then); again in the
        // foreground.
        obs_s("clip-fg-foreground", "", owner_of(GetForegroundWindow()));
        RE("clip-fg-empty", "", ClipCursor(&e));
        RE("clip-fg-inverted", "", ClipCursor(&inv));
        GetClipCursor(&c);
        rc = (RECT){c.left - vx, c.top - vy, c.right - vx, c.bottom - vy};
        obs_rect("getclip-after-fg-inverted", &rc);
        RE("clip-fg-beyond", "", ClipCursor(&big));
        GetClipCursor(&c);
        obs_s("getclip-after-fg-beyond-is-virtual-screen", "",
              c.left == vx && c.top == vy && c.right == vx + vw && c.bottom == vy + vh ? "yes" : "no");
        RE("clip-fg-a", "", ClipCursor(&a));
        ShowWindow(w1, SW_MINIMIZE);
        pump_w(200);
        GetClipCursor(&c);
        obs_s("clip-after-minimize", "", c.left == a.left && c.right == a.right ? "kept" : "reset");
        ClipCursor(0);
        DestroyWindow(w1);
        pump_w(50);
        tr_clear();
        tags_reset();
        __try {
            SetLastError(0);
            BOOL r = ClipCursor((RECT *)(ULONG_PTR)0x10);
            obs2("clip-bad-pointer", "", r, GetLastError());
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("clip-bad-pointer-exception", "", GetExceptionCode());
        }
        __try {
            SetLastError(0);
            BOOL r = GetCursorPos((POINT *)(ULONG_PTR)0x10);
            obs2("getcursorpos-bad-pointer", "", r, GetLastError());
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("getcursorpos-bad-pointer-exception", "", GetExceptionCode());
        }
        ClipCursor(0);
    }
}

// ------------------------------------------------------------ track

static void tme_run(const char *a, track_fn f, HWND h, DWORD flags, DWORD hover, DWORD size) {
    TRACKMOUSEEVENT t;
    zero(&t, sizeof t);
    t.cbSize = size;
    t.dwFlags = flags;
    t.hwndTrack = h;
    t.dwHoverTime = hover;
    SetLastError(0);
    BOOL r = f(&t);
    obs2(a, "", r, GetLastError());
}
static void tme_query(const char *a, track_fn f) {
    TRACKMOUSEEVENT t;
    zero(&t, sizeof t);
    t.cbSize = sizeof t;
    t.dwFlags = TME_QUERY;
    SetLastError(0);
    BOOL r = f(&t);
    head(a, "");
    out(num(r));
    out(" ");
    out(num(GetLastError()));
    out(" flags ");
    out(numx(t.dwFlags));
    out(" hwnd ");
    out(wtag(t.hwndTrack));
    out(" hover ");
    out(num((long long)t.dwHoverTime));
    out(" size ");
    out(num(t.cbSize));
    out("\n");
}

static void track_with(const char *p, track_fn f) {
    char n[64];
#define NM(s)                                                                                                          \
    do {                                                                                                               \
        unsigned k_ = 0;                                                                                               \
        for (const char *q_ = p; *q_;)                                                                                 \
            n[k_++] = *q_++;                                                                                           \
        for (const char *q_ = s; *q_;)                                                                                 \
            n[k_++] = *q_++;                                                                                           \
        n[k_] = 0;                                                                                                     \
    } while (0)
    register_classes();
    HWND a = make_top("A", L"M9MsD", 40, 40);
    HWND b = make_top("B", L"M9MsN", 400, 40);
    HWND c = make_child(a, "C", L"M9MsD", WS_BORDER, 10, 10, 140, 100);
    ShowWindow(a, SW_SHOW);
    ShowWindow(b, SW_SHOW);
    SetForegroundWindow(a);
    move_to(b, 100, 100);
    pump_w(300);
    tr_clear();
    NM("-size0");
    tme_run(n, f, a, TME_LEAVE, 0, 0);
    NM("-size-big");
    tme_run(n, f, a, TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT) + 8);
    NM("-badwnd");
    tme_run(n, f, (HWND)(ULONG_PTR)0x1234, TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT));
    NM("-nullwnd");
    tme_run(n, f, 0, TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT));
    NM("-unknown-flag");
    tme_run(n, f, a, TME_LEAVE | 0x100, 0, sizeof(TRACKMOUSEEVENT));
    NM("-noflags");
    tme_run(n, f, a, 0, 0, sizeof(TRACKMOUSEEVENT));
    NM("-query-none");
    tme_query(n, f);
    // The cursor is over B: tracking A's leave ends at once.
    NM("-leave-outside");
    tme_run(n, f, a, TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT));
    NM("leave-outside");
    seq(n, 200);
    // Over A, then onto B.
    move_to(a, 250, 150);
    pump_w(200);
    tr_clear();
    NM("-leave-a");
    tme_run(n, f, a, TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT));
    NM("-query-leave");
    tme_query(n, f);
    move_to(b, 100, 100);
    NM("leave-a-to-b");
    seq(n, 300);
    NM("-query-after-leave");
    tme_query(n, f);
    // Over A, onto its child C.
    move_to(a, 250, 150);
    pump_w(200);
    tr_clear();
    NM("-leave-a2");
    tme_run(n, f, a, TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT));
    move_to(c, 30, 30);
    NM("leave-a-to-child");
    seq(n, 300);
    // Hover, the default time; then a cancel.
    move_to(a, 250, 150);
    pump_w(200);
    tr_clear();
    NM("-hover-default");
    tme_run(n, f, a, TME_HOVER, HOVER_DEFAULT, sizeof(TRACKMOUSEEVENT));
    NM("-query-hover");
    tme_query(n, f);
    NM("hover-default");
    seq(n, 900);
    NM("-hover-100-cancel");
    tme_run(n, f, a, TME_HOVER | TME_LEAVE, 100, sizeof(TRACKMOUSEEVENT));
    NM("-cancel-hover");
    tme_run(n, f, a, TME_HOVER | TME_CANCEL, 0, sizeof(TRACKMOUSEEVENT));
    NM("-query-after-cancel");
    tme_query(n, f);
    NM("after-cancel");
    seq(n, 400);
    NM("-cancel-leave");
    tme_run(n, f, a, TME_LEAVE | TME_CANCEL, 0, sizeof(TRACKMOUSEEVENT));
    NM("-hover-0");
    tme_run(n, f, a, TME_HOVER, 0, sizeof(TRACKMOUSEEVENT));
    NM("hover-0");
    seq(n, 700);
    // Non-client tracking over a client area: NCMOUSELEAVE at once?
    NM("-nonclient-leave");
    tme_run(n, f, a, TME_LEAVE | TME_NONCLIENT, 0, sizeof(TRACKMOUSEEVENT));
    NM("nonclient-leave");
    seq(n, 300);
    // Tracking a window of another thread is refused?
    NM("-desktop");
    tme_run(n, f, GetAncestor(a, GA_PARENT), TME_LEAVE, 0, sizeof(TRACKMOUSEEVENT));
    tr_clear();
    DestroyWindow(a);
    DestroyWindow(b);
    pump_w(50);
    tr_clear();
    tags_reset();
#undef NM
}

static BOOL WINAPI tme_user32(LPTRACKMOUSEEVENT t) {
    return TrackMouseEvent(t);
}
static void family_track(void) {
    track_with("tme", tme_user32);
    track_fn cc = comctl32_ ? (track_fn)(void *)GetProcAddress(comctl32_, "_TrackMouseEvent") : 0;
    if (cc)
        track_with("cctme", cc);
    else
        obs_s("cctme", "", "absent");
}

// ------------------------------------------------------------ rawinfo

static void rid_info(const char *what, HANDLE dev) {
    UINT n = 0;
    SetLastError(0);
    UINT r = GetRawInputDeviceInfoW(dev, RIDI_DEVICENAME, 0, &n);
    obs2("ridi-name-size-w", what, (int)r, GetLastError());
    obs("ridi-name-chars-w", what, n);
    UINT na = 0;
    GetRawInputDeviceInfoA(dev, RIDI_DEVICENAME, 0, &na);
    obs("ridi-name-chars-a", what, na);
    if (n && n < 512) {
        UINT k = 512;
        r = GetRawInputDeviceInfoW(dev, RIDI_DEVICENAME, wbuf, &k);
        obs("ridi-name-w-result", what, (int)r);
        obs_s("ridi-name-w-prefix", what,
              wbuf[0] == '\\' && wbuf[1] == '\\' && wbuf[2] == '?' && wbuf[3] == '\\' ? "\\\\?\\" : "other");
        unsigned len = wlen(wbuf);
        obs("ridi-name-w-len", what, len);
    }
    UINT small = 2;
    SetLastError(0);
    r = GetRawInputDeviceInfoW(dev, RIDI_DEVICENAME, wbuf, &small);
    obs2("ridi-name-small", what, (int)r, GetLastError());
    obs("ridi-name-small-size", what, small);
    RID_DEVICE_INFO info;
    zero(&info, sizeof info);
    info.cbSize = sizeof info;
    UINT sz = sizeof info;
    SetLastError(0);
    r = GetRawInputDeviceInfoW(dev, RIDI_DEVICEINFO, &info, &sz);
    obs2("ridi-info", what, (int)r, GetLastError());
    obs("ridi-info-size", what, sz);
    obs("ridi-info-type", what, info.dwType);
    if (info.dwType == RIM_TYPEMOUSE) {
        obs("ridi-mouse-id", what, info.mouse.dwId);
        obs("ridi-mouse-buttons", what, info.mouse.dwNumberOfButtons);
        obs("ridi-mouse-rate", what, info.mouse.dwSampleRate);
        obs("ridi-mouse-hwheel", what, info.mouse.fHasHorizontalWheel);
    } else if (info.dwType == RIM_TYPEKEYBOARD) {
        obs("ridi-kbd-type", what, info.keyboard.dwType);
        obs("ridi-kbd-subtype", what, info.keyboard.dwSubType);
        obs("ridi-kbd-mode", what, info.keyboard.dwKeyboardMode);
        obs("ridi-kbd-fkeys", what, info.keyboard.dwNumberOfFunctionKeys);
        obs("ridi-kbd-indicators", what, info.keyboard.dwNumberOfIndicators);
        obs("ridi-kbd-keys", what, info.keyboard.dwNumberOfKeysTotal);
    }
    RID_DEVICE_INFO bad;
    zero(&bad, sizeof bad);
    bad.cbSize = 0;
    sz = sizeof bad;
    SetLastError(0);
    r = GetRawInputDeviceInfoW(dev, RIDI_DEVICEINFO, &bad, &sz);
    obs2("ridi-info-cbsize0", what, (int)r, GetLastError());
    sz = 4;
    info.cbSize = sizeof info;
    SetLastError(0);
    r = GetRawInputDeviceInfoW(dev, RIDI_DEVICEINFO, &info, &sz);
    obs2("ridi-info-small", what, (int)r, GetLastError());
    obs("ridi-info-small-size", what, sz);
    sz = 0;
    SetLastError(0);
    r = GetRawInputDeviceInfoW(dev, RIDI_PREPARSEDDATA, 0, &sz);
    obs2("ridi-preparsed-size", what, (int)r, GetLastError());
    obs("ridi-preparsed-bytes", what, sz);
    sz = 0;
    SetLastError(0);
    r = GetRawInputDeviceInfoW(dev, 0x12345, 0, &sz);
    obs2("ridi-bad-command", what, (int)r, GetLastError());
}

static void reg(const char *a, USHORT page, USHORT usage, DWORD flags, HWND h, UINT size) {
    RAWINPUTDEVICE d = {page, usage, flags, h};
    SetLastError(0);
    BOOL r = RegisterRawInputDevices(&d, 1, size);
    obs2(a, "", r, GetLastError());
}
static void registered(const char *a) {
    RAWINPUTDEVICE d[16];
    UINT n = 16;
    SetLastError(0);
    UINT r = GetRegisteredRawInputDevices(d, &n, sizeof d[0]);
    head(a, "");
    out(num((int)r));
    out(" ");
    out(num(GetLastError()));
    for (UINT i = 0; i < r && i < 16; i++) {
        out(" ");
        out(num(d[i].usUsagePage));
        out("/");
        out(num(d[i].usUsage));
        out("/");
        out(numx(d[i].dwFlags));
        out("/");
        out(wtag(d[i].hwndTarget));
    }
    out("\n");
}

/// A hidden window of another thread, alive for 1.5 s.
static DWORD WINAPI other_thread_window(void *p) {
    HWND *out_h = p;
    *out_h = CreateWindowExW(0, L"M9MsN", L"m9 mouse other", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, 0, 0, inst, 0);
    Sleep(1500);
    DestroyWindow(*out_h);
    return 0;
}

static void family_rawinfo(void) {
    RAWINPUTDEVICELIST l[32];
    UINT n = 0;
    SetLastError(0);
    UINT r = GetRawInputDeviceList(0, &n, sizeof l[0]);
    obs2("ridl-count-query", "", (int)r, GetLastError());
    UINT total = n;
    SetLastError(0);
    r = GetRawInputDeviceList(0, &n, sizeof l[0] - 1);
    obs2("ridl-bad-size", "", (int)r, GetLastError());
    SetLastError(0);
    r = GetRawInputDeviceList(l, 0, sizeof l[0]);
    obs2("ridl-null-count", "", (int)r, GetLastError());
    UINT k = 0;
    SetLastError(0);
    r = GetRawInputDeviceList(l, &k, sizeof l[0]);
    obs2("ridl-small", "", (int)r, GetLastError());
    obs("ridl-small-count", "", k);
    k = 32;
    SetLastError(0);
    r = GetRawInputDeviceList(l, &k, sizeof l[0]);
    obs2("ridl-list", "", (int)r, GetLastError());
    obs("ridl-list-count-unchanged", "", k == 32);
    int mice = 0, kbds = 0, hids = 0;
    HANDLE first_mouse = 0, first_kbd = 0;
    for (UINT i = 0; i < r && i < 32; i++) {
        if (l[i].dwType == RIM_TYPEMOUSE) {
            if (!mice++)
                first_mouse = l[i].hDevice;
        } else if (l[i].dwType == RIM_TYPEKEYBOARD) {
            if (!kbds++)
                first_kbd = l[i].hDevice;
        } else
            hids++;
    }
    obs("ridl-total", "", total);
    obs("ridl-mice", "", mice);
    obs("ridl-keyboards", "", kbds);
    obs("ridl-hid", "", hids);
    if (first_mouse)
        rid_info("mouse", first_mouse);
    if (first_kbd)
        rid_info("keyboard", first_kbd);
    {
        UINT sz = 0;
        SetLastError(0);
        UINT x = GetRawInputDeviceInfoW((HANDLE)(ULONG_PTR)0x1234, RIDI_DEVICENAME, 0, &sz);
        obs2("ridi-bad-handle", "", (int)x, GetLastError());
        SetLastError(0);
        x = GetRawInputDeviceInfoW(0, RIDI_DEVICENAME, 0, &sz);
        obs2("ridi-null-handle", "", (int)x, GetLastError());
    }

    // Registration rules.
    register_classes();
    HWND a = make_top("A", L"M9MsD", 40, 40);
    UINT s = sizeof(RAWINPUTDEVICE);
    registered("reg-list-start");
    reg("reg-mouse", 1, 2, 0, 0, s);
    registered("reg-list-mouse");
    reg("reg-mouse-again-hwnd", 1, 2, 0, a, s);
    registered("reg-list-mouse-hwnd");
    reg("reg-bad-size", 1, 2, 0, 0, s - 1);
    reg("reg-bad-size-big", 1, 2, 0, 0, s + 8);
    {
        SetLastError(0);
        BOOL x = RegisterRawInputDevices(0, 1, s);
        obs2("reg-null", "", x, GetLastError());
        RAWINPUTDEVICE d = {1, 2, 0, 0};
        SetLastError(0);
        x = RegisterRawInputDevices(&d, 0, s);
        obs2("reg-count0", "", x, GetLastError());
    }
    reg("reg-remove-with-hwnd", 1, 2, RIDEV_REMOVE, a, s);
    reg("reg-inputsink-no-hwnd", 1, 2, RIDEV_INPUTSINK, 0, s);
    reg("reg-inputsink-hwnd", 1, 2, RIDEV_INPUTSINK, a, s);
    registered("reg-list-inputsink");
    reg("reg-exinputsink-hwnd", 1, 2, RIDEV_EXINPUTSINK, a, s);
    reg("reg-inputsink-exinputsink", 1, 2, RIDEV_INPUTSINK | RIDEV_EXINPUTSINK, a, s);
    reg("reg-capturemouse-alone", 1, 2, RIDEV_CAPTUREMOUSE, a, s);
    reg("reg-capturemouse-nolegacy-no-hwnd", 1, 2, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, 0, s);
    reg("reg-capturemouse-nolegacy", 1, 2, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, a, s);
    registered("reg-list-capturemouse");
    reg("reg-nolegacy", 1, 2, RIDEV_NOLEGACY, 0, s);
    reg("reg-nohotkeys-mouse", 1, 2, RIDEV_NOHOTKEYS, 0, s);
    reg("reg-appkeys-mouse", 1, 2, RIDEV_APPKEYS, 0, s);
    reg("reg-appkeys-keyboard-alone", 1, 6, RIDEV_APPKEYS, 0, s);
    reg("reg-appkeys-keyboard-nolegacy", 1, 6, RIDEV_APPKEYS | RIDEV_NOLEGACY, 0, s);
    reg("reg-capturemouse-keyboard", 1, 6, RIDEV_CAPTUREMOUSE | RIDEV_NOLEGACY, a, s);
    reg("reg-keyboard", 1, 6, 0, 0, s);
    reg("reg-unknown-flag", 1, 2, 0x2, 0, s);
    reg("reg-unknown-flag-high", 1, 2, 0x80000000, 0, s);
    reg("reg-page0", 0, 2, 0, 0, s);
    reg("reg-usage0", 1, 0, 0, 0, s);
    reg("reg-pageonly-usage", 1, 2, RIDEV_PAGEONLY, 0, s);
    reg("reg-pageonly", 1, 0, RIDEV_PAGEONLY, 0, s);
    reg("reg-exclude", 1, 4, RIDEV_EXCLUDE, 0, s);
    reg("reg-exclude-hwnd", 1, 5, RIDEV_EXCLUDE, a, s);
    reg("reg-gamepad-sink-devnotify", 1, 5, RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, a, s);
    reg("reg-joystick-sink-devnotify", 1, 4, RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, a, s);
    reg("reg-vendor-page", 0xFF00, 1, 0, 0, s);
    reg("reg-bad-hwnd", 1, 2, 0, (HWND)(ULONG_PTR)0x1234, s);
    registered("reg-list-many");
    {
        HWND other = 0;
        HANDLE th = CreateThread(0, 0, other_thread_window, &other, 0, 0);
        for (int i = 0; i < 100 && !other; i++)
            Sleep(10);
        tag_set(other, "O");
        reg("reg-other-thread-hwnd", 1, 2, 0, other, s);
        registered("reg-list-other-thread");
        WaitForSingleObject(th, 5000);
        CloseHandle(th);
        registered("reg-list-other-thread-gone");
    }
    {
        // Two devices in one call, one bad: is the good one kept?
        RAWINPUTDEVICE d[2] = {{1, 2, 0, 0}, {1, 6, RIDEV_REMOVE, a}};
        SetLastError(0);
        BOOL x = RegisterRawInputDevices(d, 2, s);
        obs2("reg-two-one-bad", "", x, GetLastError());
        registered("reg-list-two-one-bad");
    }
    reg("reg-remove-mouse", 1, 2, RIDEV_REMOVE, 0, s);
    reg("reg-remove-mouse-again", 1, 2, RIDEV_REMOVE, 0, s);
    reg("reg-remove-keyboard", 1, 6, RIDEV_REMOVE, 0, s);
    reg("reg-remove-never", 1, 7, RIDEV_REMOVE, 0, s);
    registered("reg-list-after-removes");
    {
        RAWINPUTDEVICE d[16];
        UINT cnt = 0;
        SetLastError(0);
        UINT x = GetRegisteredRawInputDevices(0, &cnt, sizeof d[0]);
        obs2("regd-query", "", (int)x, GetLastError());
        obs("regd-query-count", "", cnt);
    }
    // A registered window destroyed: does its registration go?
    HWND w = make_top("W", L"M9MsD", 40, 40);
    reg("reg-mouse-w", 1, 2, 0, w, s);
    DestroyWindow(w);
    registered("reg-list-after-destroy-target");
    // Clean up: remove every page/usage pair still registered.
    {
        RAWINPUTDEVICE d[16];
        UINT cnt = 16;
        UINT x = GetRegisteredRawInputDevices(d, &cnt, sizeof d[0]);
        for (UINT i = 0; i < x && i < 16; i++) {
            RAWINPUTDEVICE rm = {d[i].usUsagePage, d[i].usUsage, RIDEV_REMOVE, 0};
            if (d[i].dwFlags & RIDEV_PAGEONLY)
                rm.dwFlags |= RIDEV_PAGEONLY;
            RegisterRawInputDevices(&rm, 1, s);
        }
        registered("reg-list-end");
    }
    // GetRawInputData and GetRawInputBuffer without input.
    {
        UINT sz = 0;
        SetLastError(0);
        UINT x = GetRawInputData(0, RID_INPUT, 0, &sz, sizeof(RAWINPUTHEADER));
        obs2("rid-null-handle", "", (int)x, GetLastError());
        SetLastError(0);
        x = GetRawInputData((HRAWINPUT)(ULONG_PTR)0x1234, RID_INPUT, 0, &sz, sizeof(RAWINPUTHEADER));
        obs2("rid-bad-handle", "", (int)x, GetLastError());
        sz = sizeof rawbuf_;
        SetLastError(0);
        x = GetRawInputBuffer(0, &sz, sizeof(RAWINPUTHEADER));
        obs2("rib-empty-query", "", (int)x, GetLastError());
        obs("rib-empty-query-size", "", sz);
        sz = sizeof rawbuf_;
        SetLastError(0);
        x = GetRawInputBuffer((RAWINPUT *)rawbuf_, &sz, sizeof(RAWINPUTHEADER));
        obs2("rib-empty", "", (int)x, GetLastError());
        SetLastError(0);
        x = GetRawInputBuffer((RAWINPUT *)rawbuf_, &sz, 16);
        obs2("rib-bad-header", "", (int)x, GetLastError());
        SetLastError(0);
        x = GetRawInputBuffer((RAWINPUT *)rawbuf_, 0, sizeof(RAWINPUTHEADER));
        obs2("rib-null-size", "", (int)x, GetLastError());
    }
    DestroyWindow(a);
    pump_w(50);
    tr_clear();
    tags_reset();
}

// ------------------------------------------------------------ si-check

static HWND A_, B_, C_;

/// The windows the SendInput families use: A (CS_DBLCLKS) with child C
/// (CS_DBLCLKS, bordered, a vertical scroll bar) and a static S, and B
/// (no CS_DBLCLKS) beside it.
static void make_windows(void) {
    register_classes();
    A_ = make_top("A", L"M9MsD", 40, 40);
    B_ = make_top("B", L"M9MsN", 400, 40);
    C_ = make_child(A_, "C", L"M9MsD", WS_BORDER | WS_VSCROLL, 10, 10, 140, 100);
    make_child(A_, "S", L"STATIC", SS_LEFT, 180, 10, 80, 30);
    ShowWindow(B_, SW_SHOW);
    ShowWindow(A_, SW_SHOW);
    UpdateWindow(A_);
    UpdateWindow(B_);
    SetForegroundWindow(A_);
    SetFocus(A_);
    pump_w(300);
    tr_clear();
}
static void end_windows(void) {
    release_all();
    pump_w(100);
    ReleaseCapture();
    tr_clear();
    obs("buttons-at-end", "", buttons(1));
    DestroyWindow(A_);
    DestroyWindow(B_);
    pump_w(50);
    tr_clear();
    tags_reset();
}

static void family_si_check(void) {
    make_windows();
    obs_s("sic-foreground", "", wtag(GetForegroundWindow()));
    move_to(A_, 250, 150);
    pump_w(200);
    tr_clear();
    POINT t = screen_of(A_, 260, 160);
    SetLastError(0);
    UINT r = send_abs(t);
    obs2("sic-send-abs", "", r, GetLastError());
    pump_w(300);
    POINT c = cursor();
    head("sic-landed", "");
    out(num(c.x - t.x));
    out(",");
    out(num(c.y - t.y));
    out("\n");
    obs_trace("t", "sic-abs");
    SetLastError(0);
    r = send_mouse(MOUSEEVENTF_MOVE, 0, 5, 0, 0x1234);
    obs2("sic-send-rel", "", r, GetLastError());
    pump_w(300);
    POINT d = cursor();
    head("sic-rel-moved", "");
    out(num(d.x - c.x));
    out(",");
    out(num(d.y - c.y));
    out("\n");
    obs_trace("t", "sic-rel");
    int dx = c.x - t.x, dy = c.y - t.y;
    si_ok_ = r == 1 && GetForegroundWindow() == A_ && dx >= -1 && dx <= 1 && dy >= -1 && dy <= 1;
    obs("sic-ok", "", si_ok_);
    end_windows();
}

// ------------------------------------------------------------ clicks

static void family_clicks(void) {
    make_windows();
    trace_details = 1;
    int dbl = (int)GetDoubleClickTime();
    int cx = GetSystemMetrics(SM_CXDOUBLECLK), cy = GetSystemMetrics(SM_CYDOUBLECLK);
    // Moves: SetCursorPos over A, then three without pumping.
    move_to(A_, 250, 150);
    seq("move-a", 200);
    move_to(A_, 251, 150);
    move_to(A_, 252, 151);
    move_to(A_, 253, 152);
    Sleep(100);
    {
        DWORD st = GetQueueStatus(QS_MOUSEMOVE);
        obs_hex("move-status", "", st);
        MSG m;
        int n = 0;
        while (PeekMessageW(&m, 0, WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE)) {
            n++;
            if (n == 1)
                obs_s("move-coalesced-pt", "", rel_pt(A_, m.pt));
        }
        obs("move-coalesced-count", "", n);
    }
    tr_clear();
    // A left click in the active window.
    move_to(A_, 250, 150);
    pump_w(100);
    tr_clear();
    press(0);
    {
        MsgWaitForMultipleObjects(0, 0, FALSE, 500, QS_MOUSEBUTTON);
        obs_hex("click-status-down", "", GetQueueStatus(QS_MOUSEBUTTON | QS_MOUSEMOVE));
        obs("click-async-before-get", "", GetAsyncKeyState(VK_LBUTTON) < 0);
        obs("click-keystate-before-get", "", GetKeyState(VK_LBUTTON));
        MSG m;
        obs("click-peek-noremove", "", PeekMessageW(&m, 0, WM_LBUTTONDOWN, WM_LBUTTONDOWN, PM_NOREMOVE));
        obs("click-keystate-after-noremove", "", GetKeyState(VK_LBUTTON));
        if (PeekMessageW(&m, 0, WM_LBUTTONDOWN, WM_LBUTTONDOWN, PM_REMOVE)) {
            obs("click-keystate-after-remove", "", GetKeyState(VK_LBUTTON));
            obs_s("click-msg-pt", "", rel_pt(A_, m.pt));
            obs("click-msg-time-close", "", (LONG)GetTickCount() - (LONG)m.time <= 1000);
            DispatchMessageW(&m);
        }
    }
    release(0);
    seq("click-a", 300);
    obs("click-keystate-after-up", "", GetKeyState(VK_LBUTTON));
    // Every button, X buttons, a right click while the left is held.
    click(1);
    seq("click-right", 300);
    click(2);
    seq("click-middle", 300);
    click(3);
    seq("click-x1", 300);
    click(4);
    seq("click-x2", 300);
    press(0);
    click(1);
    release(0);
    seq("click-left-held-right", 300);
    send_key(VK_SHIFT, 0x2A, 0);
    send_key(VK_CONTROL, 0x1D, 0);
    click(0);
    send_key(VK_CONTROL, 0x1D, KEYEVENTF_KEYUP);
    send_key(VK_SHIFT, 0x2A, KEYEVENTF_KEYUP);
    seq("click-shift-ctrl", 300);
    // r1 used the pen signature 0xFF515700 here; every later click on B was
    // refused (a pen feedback window over it, probably). A plain value now.
    pump_w(dbl + 100);
    tr_clear();
    send_mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0x1234);
    send_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0x1234);
    seq("click-extrainfo", 300);
    // Double clicks.
    move_to(A_, 250, 150);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    click(0);
    seq("dbl-a", 300);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    click(0);
    click(0);
    seq("triple-a", 300);
    pump_w(dbl + 100);
    tr_clear();
    click(1);
    click(1);
    seq("dbl-right-a", 300);
    pump_w(dbl + 100);
    tr_clear();
    click(3);
    click(3);
    seq("dbl-x1-a", 300);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    Sleep((DWORD)dbl + 100);
    click(0);
    seq("dbl-late-a", 300);
    {
        // The second click moved by (dx, dy): where does the rectangle end?
        static const int off[][2] = {{1, 0}, {-1, 0}, {2, 0}, {-2, 0}, {0, 1}, {0, 2}, {0, -2}, {1, 1}, {2, 2}};
        static const char *const nm[] = {"dbl-moved-1-0",  "dbl-moved-m1-0", "dbl-moved-2-0",
                                         "dbl-moved-m2-0", "dbl-moved-0-1",  "dbl-moved-0-2",
                                         "dbl-moved-0-m2", "dbl-moved-1-1",  "dbl-moved-2-2"};
        for (unsigned i = 0; i < sizeof off / sizeof off[0]; i++) {
            pump_w(dbl + 100);
            move_to(A_, 250, 150);
            pump_w(50);
            tr_clear();
            click(0);
            move_to(A_, 250 + off[i][0], 150 + off[i][1]);
            click(0);
            seq(nm[i], 250);
        }
    }
    pump_w(dbl + 100);
    move_to(A_, 250, 150);
    tr_clear();
    click(0);
    move_to(A_, 250 + cx / 2, 150 + cy / 2);
    click(0);
    seq("dbl-inside-rect", 300);
    pump_w(dbl + 100);
    move_to(A_, 250, 150);
    tr_clear();
    click(0);
    move_to(A_, 250 + cx / 2 + 1, 150);
    click(0);
    seq("dbl-outside-rect-x", 300);
    pump_w(dbl + 100);
    move_to(A_, 250, 150);
    tr_clear();
    click(0);
    move_to(A_, 250, 150 + cy / 2 + 1);
    click(0);
    seq("dbl-outside-rect-y", 300);
    pump_w(dbl + 100);
    move_to(A_, 250, 150);
    tr_clear();
    click(0);
    click(1);
    click(0);
    seq("dbl-other-button-between", 300);
    pump_w(dbl + 100);
    move_to(C_, 40, 40);
    tr_clear();
    click(0);
    click(0);
    seq("dbl-child", 300);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    move_to(A_, 250, 150);
    click(0);
    seq("dbl-child-then-parent", 300);
    // B has no CS_DBLCLKS; the first click there also activates it.
    pump_w(dbl + 100);
    move_to(B_, 150, 120);
    pump_w(100);
    uncover(B_, 150, 120, "click-activates-b");
    tr_clear();
    click(0);
    seq("click-activates-b", 400);
    obs_s("after-click-b-foreground", "", wtag(GetForegroundWindow()));
    obs_s("after-click-b-focus", "", wtag(GetFocus()));
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    click(0);
    seq("dbl-b-no-class-style", 300);
    // Activation by a click in a child of the inactive A.
    move_to(C_, 40, 40);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    seq("click-activates-a-via-child", 400);
    obs_s("after-click-c-focus", "", wtag(GetFocus()));
    // MA_NOACTIVATE and MA_NOACTIVATEANDEAT.
    SetWindowLongPtrW(B_, GWLP_USERDATA, F_NOACT);
    move_to(B_, 150, 120);
    pump_w(dbl + 100);
    uncover(B_, 150, 120, "click-b-noactivate");
    tr_clear();
    click(0);
    seq("click-b-noactivate", 400);
    obs_s("after-noactivate-foreground", "", wtag(GetForegroundWindow()));
    SetWindowLongPtrW(B_, GWLP_USERDATA, F_EAT);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    seq("click-b-eat", 400);
    obs_s("after-eat-foreground", "", wtag(GetForegroundWindow()));
    SetWindowLongPtrW(B_, GWLP_USERDATA, 0);
    // A disabled window.
    EnableWindow(B_, FALSE);
    pump_w(dbl + 100);
    uncover(B_, 150, 120, "click-disabled-b");
    tr_clear();
    click(0);
    seq("click-disabled-b", 400);
    EnableWindow(B_, TRUE);
    // The static (HTTRANSPARENT), the child's border and scroll bar.
    SetForegroundWindow(A_);
    SetFocus(A_);
    pump_w(200);
    move_to(A_, 200, 20);
    pump_w(dbl + 100);
    tr_clear();
    click(0);
    seq("click-static", 300);
    {
        RECT wr;
        GetWindowRect(C_, &wr);
        SetCursorPos(wr.left, wr.top + 50);
        pump_w(dbl + 100);
        tr_clear();
        click(0);
        seq("click-child-border", 300);
        int sb = GetSystemMetrics(SM_CXVSCROLL);
        SetCursorPos(wr.right - 1 - sb / 2, wr.bottom - 1 - sb / 2 - 1);
        pump_w(dbl + 100);
        tr_clear();
        click(0);
        seq("click-child-vscroll-down-arrow", 500);
    }
    // The message point of a posted message: at the post or at retrieval?
    move_to(A_, 250, 150);
    pump_w(100);
    PostMessageW(A_, 0x8001, 0, 0);
    move_to(A_, 100, 120);
    {
        MSG m;
        if (PeekMessageW(&m, A_, 0x8001, 0x8001, PM_REMOVE)) {
            obs_s("posted-pt", "", rel_pt(A_, m.pt));
            DWORD pos = GetMessagePos();
            POINT p = {(short)LOWORD(pos), (short)HIWORD(pos)};
            obs_s("posted-getmessagepos", "", rel_pt(A_, p));
        } else {
            obs_s("posted-pt", "", "none");
        }
    }
    pump_w(100);
    tr_clear();
    trace_details = 0;
    end_windows();
}

// ------------------------------------------------------------ wheel

static void family_wheel(void) {
    make_windows();
    trace_details = 1;
    move_to(A_, 250, 150);
    pump_w(100);
    tr_clear();
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    seq("wheel-up-a", 300);
    send_mouse(MOUSEEVENTF_WHEEL, (DWORD)-120, 0, 0, 0);
    seq("wheel-down-a", 300);
    send_mouse(MOUSEEVENTF_WHEEL, 30, 0, 0, 0);
    send_mouse(MOUSEEVENTF_WHEEL, 30, 0, 0, 0);
    seq("wheel-fractions-a", 300);
    send_mouse(MOUSEEVENTF_WHEEL, 240, 0, 0, 0);
    seq("wheel-240-a", 300);
    send_mouse(MOUSEEVENTF_HWHEEL, 120, 0, 0, 0);
    seq("hwheel-right-a", 300);
    send_mouse(MOUSEEVENTF_HWHEEL, (DWORD)-120, 0, 0, 0);
    seq("hwheel-left-a", 300);
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    {
        MSG m;
        int n = 0;
        MsgWaitForMultipleObjects(0, 0, FALSE, 300, QS_MOUSEBUTTON);
        Sleep(100);
        while (PeekMessageW(&m, 0, WM_MOUSEWHEEL, WM_MOUSEWHEEL, PM_REMOVE)) {
            if (!n++)
                obs_hex("wheel-three-first-wp", "", m.wParam);
        }
        obs("wheel-three-count", "", n);
    }
    tr_clear();
    // Routing: the focus in A, the cursor over its child C, over B.
    move_to(C_, 40, 40);
    pump_w(100);
    tr_clear();
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    seq("wheel-over-child-focus-a", 300);
    move_to(B_, 150, 120);
    pump_w(100);
    tr_clear();
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    seq("wheel-over-b-focus-a", 300);
    obs_s("wheel-over-b-foreground", "", wtag(GetForegroundWindow()));
    send_mouse(MOUSEEVENTF_HWHEEL, 120, 0, 0, 0);
    seq("hwheel-over-b-focus-a", 300);
    SetFocus(C_);
    move_to(A_, 250, 150);
    pump_w(100);
    tr_clear();
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    seq("wheel-over-a-focus-child", 300);
    SetFocus(A_);
    // Under capture: the wheel goes to the capture window?
    SetCapture(A_);
    move_to(B_, 150, 120);
    pump_w(100);
    tr_clear();
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    seq("wheel-over-b-capture-a", 300);
    ReleaseCapture();
    pump_w(100);
    tr_clear();
    trace_details = 0;
    end_windows();
}

// ------------------------------------------------------------ capture

static void family_capture(void) {
    make_windows();
    trace_details = 1;
    // A press in A, a drag onto B, a release there, without SetCapture.
    move_to(A_, 250, 150);
    pump_w(100);
    tr_clear();
    press(0);
    pump_w(100);
    move_to(B_, 100, 100);
    pump_w(100);
    release(0);
    seq("drag-a-to-b-no-capture", 300);
    obs_s("drag-no-capture-getcapture", "", wtag(GetCapture()));
    // The same with SetCapture(A) on the press.
    SetForegroundWindow(A_);
    move_to(A_, 250, 150);
    pump_w(200);
    tr_clear();
    press(0);
    pump_w(100);
    SetCapture(A_);
    move_to(B_, 100, 100);
    pump_w(100);
    release(0);
    seq("drag-a-to-b-capture", 300);
    obs_s("drag-capture-getcapture", "", wtag(GetCapture()));
    // Negative client coordinates: left of and above A, over another
    // process's window or the desktop. r1: with no button down A got no
    // move there; now the left button is held (pressed in A; its release
    // there reaches A through the capture and clicks nothing).
    {
        ReleaseCapture();
        SetForegroundWindow(A_);
        move_to(A_, 250, 150);
        pump_w(200);
        tr_clear();
        press(0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 500, QS_MOUSEBUTTON);
        pump_w(50);
        SetCapture(A_);
        POINT o = origin(A_);
        SetCursorPos(o.x - 30, o.y - 20);
        MSG m;
        int got = 0;
        DWORD end = GetTickCount() + 400;
        while ((int)(end - GetTickCount()) > 0) {
            if (PeekMessageW(&m, A_, WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE)) {
                obs_hex("capture-negative-lparam", "", (unsigned long long)m.lParam);
                obs_hex("capture-negative-wparam", "", m.wParam);
                obs_s("capture-negative-pt", "", rel_pt(A_, m.pt));
                got = 1;
                break;
            }
            MsgWaitForMultipleObjects(0, 0, FALSE, 50, QS_MOUSEMOVE);
        }
        if (!got)
            obs_s("capture-negative-lparam", "", "none");
        release(0);
        seq("capture-negative-release", 300);
        obs_s("capture-negative-after-getcapture", "", wtag(GetCapture()));
        ReleaseCapture();
        move_to(A_, 250, 150);
        pump_w(100);
        tr_clear();
    }
    // A click on B while A has the capture (refused by the guard if the
    // point is not the process's).
    move_to(B_, 100, 100);
    pump_w(100);
    tr_clear();
    click(0);
    seq("click-b-capture-a", 300);
    obs_s("click-b-capture-a-foreground", "", wtag(GetForegroundWindow()));
    obs_s("click-b-capture-a-getcapture", "", wtag(GetCapture()));
    ReleaseCapture();
    seq("release-capture", 200);
    // SetCapture from a child; capture moved to another window.
    SetCapture(C_);
    SetCapture(A_);
    seq("capture-c-then-a", 200);
    ReleaseCapture();
    pump_w(100);
    tr_clear();
    // The capture window destroyed.
    {
        HWND d = make_top("D", L"M9MsD", 60, 60);
        SetCapture(d);
        DestroyWindow(d);
        seq("capture-destroyed", 200);
        obs_s("capture-after-destroy", "", wtag(GetCapture()));
    }
    // A press in A, then the window under the cursor changes (B shown on top).
    trace_details = 0;
    end_windows();
}

// ------------------------------------------------------------ menus by mouse (r4)

// A script of mouse steps another thread sends while a menu loop holds the
// window's thread (Task 27's keyboard probe did the same with keys). Each
// step first moves to its target, when it has one, then acts.
enum { A_MOVE, A_DOWN, A_UP, A_CLICK, A_RCLICK };
enum { T_NONE, T_BAR, T_POP, T_CLIENT, T_B };
typedef struct {
    BYTE act, target, menu;
    signed char item;
    WORD ms;
} mstep_t;

static HWND mw_, mb_;
static HMENU mn_[6];
static const mstep_t *ms_seq_;
static unsigned ms_n_;
static DWORD ms_tid_;
static volatile LONG ms_left_, ms_norect_;

static int in_menu(DWORD tid) {
    GUITHREADINFO g;
    zero(&g, sizeof g);
    g.cbSize = sizeof g;
    if (!GetGUIThreadInfo(tid, &g))
        return 0;
    return (g.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)) != 0;
}

/// The screen point step `s` acts at: a bar item's centre, a shown popup
/// item's centre, M's client away from the popups, or B's client.
static int step_point(const mstep_t *s, POINT *p) {
    RECT r;
    switch (s->target) {
    case T_BAR: {
        MENUBARINFO mb;
        zero(&mb, sizeof mb);
        mb.cbSize = sizeof mb;
        if (!GetMenuBarInfo(mw_, OBJID_MENU, s->item + 1, &mb))
            return 0;
        r = mb.rcBar;
        break;
    }
    case T_POP:
        if (!GetMenuItemRect(0, mn_[s->menu], (UINT)s->item, &r))
            return 0;
        break;
    case T_CLIENT: *p = screen_of(mw_, 300, 170); return 1;
    case T_B: *p = screen_of(mb_, 100, 80); return 1;
    default: return 0;
    }
    p->x = (r.left + r.right) / 2;
    p->y = (r.top + r.bottom) / 2;
    return 1;
}

static DWORD WINAPI menu_sender(void *unused) {
    (void)unused;
    Sleep(250);
    for (unsigned i = 0; i < ms_n_; i++) {
        const mstep_t *s = &ms_seq_[i];
        if (s->target) {
            POINT p;
            if (!step_point(s, &p)) {
                InterlockedIncrement(&ms_norect_);
                continue;
            }
            send_abs(p);
            Sleep(80);
        }
        switch (s->act) {
        case A_DOWN: press(0); break;
        case A_UP: release(0); break;
        case A_CLICK:
            press(0);
            Sleep(50);
            release(0);
            break;
        case A_RCLICK:
            press(1);
            Sleep(50);
            release(1);
            break;
        }
        Sleep(s->ms ? s->ms : 200);
    }
    Sleep(300);
    LONG left = 0;
    for (int i = 0; i < 4 && in_menu(ms_tid_); i++) {
        left = 1;
        send_key(VK_ESCAPE, 0x01, 0);
        send_key(VK_ESCAPE, 0x01, KEYEVENTF_KEYUP);
        Sleep(150);
    }
    InterlockedExchange(&ms_left_, left);
    return 0;
}

static HANDLE menu_start(const mstep_t *s, unsigned n) {
    SetForegroundWindow(mw_);
    move_to(mw_, 300, 170);
    pump_w(200);
    tr_clear();
    si_refused_ = 0;
    ms_seq_ = s;
    ms_n_ = n;
    ms_tid_ = GetCurrentThreadId();
    InterlockedExchange(&ms_left_, 0);
    InterlockedExchange(&ms_norect_, 0);
    return CreateThread(0, 0, menu_sender, 0, 0, 0);
}

static void menu_end(HANDLE th) {
    while (WaitForSingleObject(th, 0) != WAIT_OBJECT_0)
        pump_w(50);
    pump_w(250);
    CloseHandle(th);
    release_all();
}

static void menu_trace(void) {
    out("left-open=");
    dec(InterlockedCompareExchange(&ms_left_, 0, 0));
    out(" norect=");
    dec(InterlockedCompareExchange(&ms_norect_, 0, 0));
    out(" fg=");
    out(wtag(GetForegroundWindow()));
    out(" cap=");
    out(wtag(GetCapture()));
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

/// The menu bar's loop driven by mouse steps.
static void mbar_case(const char *name, const mstep_t *s, unsigned n) {
    HANDLE th = menu_start(s, n);
    menu_end(th);
    head("mm", name);
    menu_trace();
}
#define MM(name, ...)                                                                                                  \
    do {                                                                                                               \
        static const mstep_t s_[] = {__VA_ARGS__};                                                                     \
        mbar_case(name, s_, sizeof s_ / sizeof s_[0]);                                                                 \
    } while (0)

/// TrackPopupMenu(P) at M's client point (40, 40) with `flags`, driven by
/// mouse steps: its result and error, then the trace.
static void mpop_case(const char *name, UINT flags, const mstep_t *s, unsigned n) {
    HANDLE th = menu_start(s, n);
    POINT o = screen_of(mw_, 40, 40);
    SetLastError(0);
    UINT_PTR r = (UINT_PTR)TrackPopupMenu(mn_[3], flags, o.x, o.y, 0, mw_, 0);
    DWORD e = GetLastError();
    menu_end(th);
    head("pmm", name);
    dec((long long)r);
    out(" ");
    dec(e);
    out(" ");
    menu_trace();
}
#define PMM(name, flags, ...)                                                                                          \
    do {                                                                                                               \
        static const mstep_t s_[] = {__VA_ARGS__};                                                                     \
        mpop_case(name, flags, s_, sizeof s_ / sizeof s_[0]);                                                          \
    } while (0)

#define CLICK_BAR(i) {A_CLICK, T_BAR, 0, i, 0}
#define MOVE_BAR(i) {A_MOVE, T_BAR, 0, i, 0}
#define CLICK_POP(m, i) {A_CLICK, T_POP, m, i, 0}
#define MOVE_POP(m, i, ms) {A_MOVE, T_POP, m, i, ms}
#define CLICK_AT(t) {A_CLICK, t, 0, 0, 0}

/// Window M (a menu bar: File, Edit, Help) and window B beside it; the
/// menus are mn_[0] file (Open, Save, separator, Recent >, Gray, Exit),
/// [1] edit (Copy, Paste), [2] recent (One, Two), [3] P for
/// TrackPopupMenu (One, Two, Gray, separator, Sub >), [4] its Sub (S1, S2).
static void menu_windows(void) {
    register_classes();
    tags_reset();
    for (int i = 0; i < 8; i++)
        mtag_h[i] = 0;
    mw_ = CreateWindowExW(0, L"M9MsN", L"m9 mouse probe menus", WS_OVERLAPPEDWINDOW, 60, 60, 420, 280, 0, 0, inst, 0);
    tag_set(mw_, "M");
    SetWindowLongPtrW(mw_, GWLP_USERDATA, F_SYSDEF);
    mb_ = make_top("B", L"M9MsN", 520, 60);
    HMENU bar = CreateMenu();
    for (int i = 0; i < 5; i++)
        mn_[i] = CreatePopupMenu();
    AppendMenuW(mn_[0], MF_STRING, 100, L"&Open");
    AppendMenuW(mn_[0], MF_STRING, 101, L"&Save");
    AppendMenuW(mn_[0], MF_SEPARATOR, 0, 0);
    AppendMenuW(mn_[0], MF_POPUP, (UINT_PTR)mn_[2], L"&Recent");
    AppendMenuW(mn_[0], MF_STRING | MF_GRAYED, 102, L"&Gray");
    AppendMenuW(mn_[0], MF_STRING, 103, L"E&xit");
    AppendMenuW(mn_[1], MF_STRING, 110, L"&Copy");
    AppendMenuW(mn_[1], MF_STRING, 111, L"&Paste");
    AppendMenuW(mn_[2], MF_STRING, 130, L"&One");
    AppendMenuW(mn_[2], MF_STRING, 131, L"&Two");
    AppendMenuW(mn_[3], MF_STRING, 201, L"&One");
    AppendMenuW(mn_[3], MF_STRING, 202, L"&Two");
    AppendMenuW(mn_[3], MF_STRING | MF_GRAYED, 203, L"&Gray");
    AppendMenuW(mn_[3], MF_SEPARATOR, 0, 0);
    AppendMenuW(mn_[3], MF_POPUP, (UINT_PTR)mn_[4], L"&Sub");
    AppendMenuW(mn_[4], MF_STRING, 211, L"S&1");
    AppendMenuW(mn_[4], MF_STRING, 212, L"S&2");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)mn_[0], L"&File");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)mn_[1], L"&Edit");
    AppendMenuW(bar, MF_STRING, 120, L"&Help");
    SetMenu(mw_, bar);
    mtag_set(bar, "bar");
    mtag_set(mn_[0], "file");
    mtag_set(mn_[1], "edit");
    mtag_set(mn_[2], "recent");
    mtag_set(mn_[3], "P");
    mtag_set(mn_[4], "sub");
    ShowWindow(mb_, SW_SHOW);
    ShowWindow(mw_, SW_SHOW);
    UpdateWindow(mw_);
    UpdateWindow(mb_);
    SetForegroundWindow(mw_);
    SetFocus(mw_);
    pump_w(300);
    UINT delay = 0;
    SystemParametersInfoW(SPI_GETMENUSHOWDELAY, 0, &delay, 0);
    obs("menu-show-delay", "", delay);
    obs_s("menu-foreground", "", wtag(GetForegroundWindow()));
    tr_clear();
}

static void menu_windows_end(void) {
    release_all();
    pump_w(100);
    tr_clear();
    obs("buttons-at-end", "", buttons(1));
    DestroyMenu(mn_[3]);
    DestroyWindow(mw_);
    DestroyWindow(mb_);
    pump_w(50);
    tr_clear();
    tags_reset();
}

static void family_menubar(void) {
    menu_windows();
    MM("click-file", CLICK_BAR(0));
    MM("click-file-twice", CLICK_BAR(0), CLICK_BAR(0));
    MM("click-file-move-edit", CLICK_BAR(0), MOVE_BAR(1));
    MM("click-file-click-open", CLICK_BAR(0), CLICK_POP(0, 0));
    MM("press-file-drag-save-release", {A_DOWN, T_BAR, 0, 0, 0}, MOVE_POP(0, 1, 250), {A_UP, T_NONE, 0, 0, 0});
    MM("click-file-click-gray", CLICK_BAR(0), CLICK_POP(0, 4));
    MM("click-file-click-separator", CLICK_BAR(0), CLICK_POP(0, 2));
    MM("click-file-hover-recent-click-two", CLICK_BAR(0), MOVE_POP(0, 3, 900), CLICK_POP(2, 1));
    MM("click-file-click-recent", CLICK_BAR(0), CLICK_POP(0, 3), MOVE_POP(2, 0, 300));
    MM("click-file-move-open-move-client", CLICK_BAR(0), MOVE_POP(0, 0, 250), {A_MOVE, T_CLIENT, 0, 0, 300});
    MM("click-file-click-client", CLICK_BAR(0), CLICK_AT(T_CLIENT));
    MM("click-file-click-b", CLICK_BAR(0), CLICK_AT(T_B));
    MM("click-help", CLICK_BAR(2));
    MM("press-help-release-client", {A_DOWN, T_BAR, 0, 2, 0}, {A_MOVE, T_CLIENT, 0, 0, 200}, {A_UP, T_NONE, 0, 0, 0});
    MM("rclick-file", {A_RCLICK, T_BAR, 0, 0, 0});
    MM("click-file-rclick-open", CLICK_BAR(0), {A_RCLICK, T_POP, 0, 0, 0});
    menu_windows_end();
}

static void family_popupmenu(void) {
    menu_windows();
    PMM("click-two-returncmd", TPM_RETURNCMD, CLICK_POP(3, 1));
    PMM("click-two-command", 0, CLICK_POP(3, 1));
    PMM("click-gray", TPM_RETURNCMD, CLICK_POP(3, 2));
    PMM("click-separator", TPM_RETURNCMD, CLICK_POP(3, 3));
    PMM("hover-two", TPM_RETURNCMD, MOVE_POP(3, 1, 300));
    PMM("click-client", TPM_RETURNCMD, CLICK_AT(T_CLIENT));
    PMM("click-b", TPM_RETURNCMD, CLICK_AT(T_B));
    PMM("rclick-two", TPM_RETURNCMD, {A_RCLICK, T_POP, 3, 1, 0});
    PMM("rclick-two-rightbutton", TPM_RETURNCMD | TPM_RIGHTBUTTON, {A_RCLICK, T_POP, 3, 1, 0});
    PMM("hover-sub-click-s2", TPM_RETURNCMD, MOVE_POP(3, 4, 900), CLICK_POP(4, 1));
    PMM("click-sub", TPM_RETURNCMD, CLICK_POP(3, 4), MOVE_POP(4, 0, 300));
    PMM("press-two-drag-one-release", TPM_RETURNCMD, {A_DOWN, T_POP, 3, 1, 0}, MOVE_POP(3, 0, 250),
        {A_UP, T_NONE, 0, 0, 0});
    menu_windows_end();
}

// ------------------------------------------------------------ rawsi

static void reg_q(USHORT page, USHORT usage, DWORD flags, HWND h) {
    RAWINPUTDEVICE d = {page, usage, flags, h};
    RegisterRawInputDevices(&d, 1, sizeof d);
}

static void family_rawsi(void) {
    make_windows();
    move_to(A_, 250, 150);
    pump_w(200);
    tr_clear();
    // A mouse registered for A.
    reg_q(1, 2, 0, A_);
    send_mouse(MOUSEEVENTF_MOVE, 0, 7, 0, 0x55);
    obs_hex("raw-status-after-move", "", GetQueueStatus(QS_RAWINPUT));
    seq("raw-move-rel", 300);
    click(0);
    seq("raw-click", 300);
    click(1);
    click(2);
    click(3);
    click(4);
    seq("raw-buttons", 300);
    send_mouse(MOUSEEVENTF_WHEEL, 120, 0, 0, 0);
    send_mouse(MOUSEEVENTF_WHEEL, (DWORD)-60, 0, 0, 0);
    send_mouse(MOUSEEVENTF_HWHEEL, 120, 0, 0, 0);
    seq("raw-wheel", 300);
    send_abs(screen_of(A_, 240, 140));
    seq("raw-abs", 300);
    // hwndTarget 0: to the focus window.
    reg_q(1, 2, 0, 0);
    SetFocus(C_);
    pump_w(100);
    tr_clear();
    send_mouse(MOUSEEVENTF_MOVE, 0, 3, 0, 0);
    seq("raw-target0-focus-child", 300);
    SetFocus(A_);
    reg_q(1, 2, 0, A_);
    // The record's lifetime.
    {
        send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0, 0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 500, QS_RAWINPUT);
        Sleep(50);
        MSG m;
        if (PeekMessageW(&m, 0, WM_INPUT, WM_INPUT, PM_NOREMOVE)) {
            HRAWINPUT h = (HRAWINPUT)m.lParam;
            UINT sz = 0;
            SetLastError(0);
            UINT r = GetRawInputData(h, RID_INPUT, 0, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-size-query", "", (int)r, GetLastError());
            obs("life-size", "", sz);
            sz = sizeof rawbuf_;
            SetLastError(0);
            r = GetRawInputData(h, RID_HEADER, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-header", "", (int)r, GetLastError());
            sz = 8;
            SetLastError(0);
            r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-small-buffer", "", (int)r, GetLastError());
            obs("life-small-buffer-size", "", sz);
            sz = sizeof rawbuf_;
            SetLastError(0);
            r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, 16);
            obs2("life-bad-header-size", "", (int)r, GetLastError());
            SetLastError(0);
            r = GetRawInputData(h, 0x12345, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-bad-command", "", (int)r, GetLastError());
            sz = sizeof rawbuf_;
            SetLastError(0);
            r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-noremove-read", "", (int)r, GetLastError());
            sz = sizeof rawbuf_;
            SetLastError(0);
            r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-noremove-read-again", "", (int)r, GetLastError());
            MSG m2;
            if (PeekMessageW(&m2, 0, WM_INPUT, WM_INPUT, PM_REMOVE)) {
                obs_s("life-remove-same-handle", "", rel((ULONG_PTR)m2.lParam, (ULONG_PTR)h));
                sz = sizeof rawbuf_;
                SetLastError(0);
                r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
                obs2("life-after-remove", "", (int)r, GetLastError());
                raw_after_def_ = 1;
                raw_after_def_result_ = 0;
                tr_clear();
                DispatchMessageW(&m2);
                raw_after_def_ = 0;
                obs("life-after-defwindowproc", "", raw_after_def_result_);
                sz = sizeof rawbuf_;
                SetLastError(0);
                r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
                obs2("life-after-dispatch", "", (int)r, GetLastError());
            }
        } else {
            obs_s("life", "", "no-wm-input");
        }
        tr_clear();
        // Without DefWindowProc: does the record outlive the next retrieval?
        SetWindowLongPtrW(A_, GWLP_USERDATA, F_NODEF);
        send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0, 0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 500, QS_RAWINPUT);
        Sleep(50);
        if (PeekMessageW(&m, 0, WM_INPUT, WM_INPUT, PM_REMOVE)) {
            HRAWINPUT h = (HRAWINPUT)m.lParam;
            DispatchMessageW(&m);
            UINT sz = sizeof rawbuf_;
            SetLastError(0);
            UINT r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-nodef-after-dispatch", "", (int)r, GetLastError());
            PostMessageW(A_, 0x8002, 0, 0);
            MSG m3;
            PeekMessageW(&m3, 0, 0, 0, PM_REMOVE);
            DispatchMessageW(&m3);
            sz = sizeof rawbuf_;
            SetLastError(0);
            r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-nodef-after-next-message", "", (int)r, GetLastError());
            send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0, 0);
            pump_w(200);
            sz = sizeof rawbuf_;
            SetLastError(0);
            r = GetRawInputData(h, RID_INPUT, rawbuf_, &sz, sizeof(RAWINPUTHEADER));
            obs2("life-nodef-after-next-input", "", (int)r, GetLastError());
        }
        SetWindowLongPtrW(A_, GWLP_USERDATA, 0);
        tr_clear();
    }
    // GetRawInputBuffer: three moves left in the queue.
    {
        pump_w(100);
        tr_clear();
        send_mouse(MOUSEEVENTF_MOVE, 0, 1, 0, 0);
        send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0, 0);
        send_mouse(MOUSEEVENTF_MOVE, 0, 3, 0, 0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 500, QS_RAWINPUT);
        Sleep(100);
        obs_hex("rib-status-before", "", GetQueueStatus(QS_RAWINPUT));
        UINT sz = 0;
        SetLastError(0);
        UINT r = GetRawInputBuffer(0, &sz, sizeof(RAWINPUTHEADER));
        obs2("rib-query", "", (int)r, GetLastError());
        obs("rib-query-size", "", sz);
        UINT small = 8;
        SetLastError(0);
        r = GetRawInputBuffer((RAWINPUT *)rawbuf_, &small, sizeof(RAWINPUTHEADER));
        obs2("rib-small", "", (int)r, GetLastError());
        obs("rib-small-size", "", small);
        sz = sizeof rawbuf_;
        SetLastError(0);
        r = GetRawInputBuffer((RAWINPUT *)rawbuf_, &sz, sizeof(RAWINPUTHEADER));
        obs2("rib-read", "", (int)r, GetLastError());
        obs("rib-read-size", "", sz);
        RAWINPUT *p = (RAWINPUT *)rawbuf_;
        for (UINT i = 0; i < r && i < 8; i++) {
            RAWINPUT *nx = NEXTRAWINPUTBLOCK(p);
            head("rib-entry", num(i));
            out(num(p->header.dwType));
            out(" size ");
            out(num(p->header.dwSize));
            out(" step ");
            out(num((long long)((BYTE *)nx - (BYTE *)p)));
            out(" x ");
            out(num(p->data.mouse.lLastX));
            out(" wp ");
            out(num((long long)p->header.wParam));
            out("\n");
            p = nx;
        }
        obs_hex("rib-status-after", "", GetQueueStatus(QS_RAWINPUT));
        MSG m;
        int n = 0;
        while (PeekMessageW(&m, 0, WM_INPUT, WM_INPUT, PM_REMOVE)) {
            if (!n++) {
                UINT k = sizeof rawbuf_;
                SetLastError(0);
                UINT x = GetRawInputData((HRAWINPUT)m.lParam, RID_INPUT, rawbuf_, &k, sizeof(RAWINPUTHEADER));
                obs2("rib-left-wm-input-read", "", (int)x, GetLastError());
            }
        }
        obs("rib-left-wm-input", "", n);
        tr_clear();
    }
    // RIDEV_NOLEGACY: no legacy mouse messages?
    reg_q(1, 2, RIDEV_NOLEGACY, A_);
    move_to(A_, 250, 150);
    pump_w(100);
    tr_clear();
    trace_details = 1;
    click(0);
    send_mouse(MOUSEEVENTF_MOVE, 0, 4, 0, 0);
    seq("raw-nolegacy-click-move", 300);
    trace_details = 0;
    reg_q(1, 2, 0, A_);
    // A not foreground (B is): without and with RIDEV_INPUTSINK.
    SetForegroundWindow(B_);
    move_to(B_, 150, 120);
    pump_w(200);
    tr_clear();
    send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0, 0);
    seq("raw-target-a-foreground-b", 300);
    reg_q(1, 2, RIDEV_INPUTSINK, A_);
    send_mouse(MOUSEEVENTF_MOVE, 0, 2, 0, 0);
    seq("raw-inputsink-a-foreground-b", 300);
    reg_q(1, 2, RIDEV_REMOVE, 0);
    SetForegroundWindow(A_);
    SetFocus(A_);
    pump_w(200);
    tr_clear();
    // The keyboard.
    reg_q(1, 6, 0, A_);
    send_key('A', 0x1E, 0);
    send_key('A', 0x1E, KEYEVENTF_KEYUP);
    seq("raw-key-a", 300);
    send_key(VK_RCONTROL, 0x1D, KEYEVENTF_EXTENDEDKEY);
    send_key(VK_RCONTROL, 0x1D, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
    seq("raw-key-rctrl", 300);
    send_key(VK_PAUSE, 0x45, 0);
    send_key(VK_PAUSE, 0x45, KEYEVENTF_KEYUP);
    seq("raw-key-pause", 300);
    reg_q(1, 6, RIDEV_NOLEGACY, A_);
    send_key('B', 0x30, 0);
    send_key('B', 0x30, KEYEVENTF_KEYUP);
    seq("raw-key-nolegacy", 300);
    reg_q(1, 6, RIDEV_REMOVE, 0);
    // Device notifications on registration.
    reg_q(1, 2, RIDEV_DEVNOTIFY, A_);
    seq("raw-devnotify", 300);
    reg_q(1, 2, RIDEV_REMOVE, 0);
    pump_w(100);
    tr_clear();
    end_windows();
}

void entry(void) {
    tr_init();
    user32_ = LoadLibraryW(L"user32.dll");
    comctl32_ = LoadLibraryW(L"comctl32.dll");
    inst = GetModuleHandleW(0);
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    obs_s("comctl32", "", comctl32_ ? "loaded" : "absent");
    static const char *const names[] = {
        "GetCursorPos", "SetCursorPos", "GetPhysicalCursorPos", "SetPhysicalCursorPos", "ClipCursor",
        "GetClipCursor", "ShowCursor", "GetDoubleClickTime", "SetDoubleClickTime", "TrackMouseEvent",
        "RegisterRawInputDevices", "GetRegisteredRawInputDevices", "GetRawInputData", "GetRawInputBuffer",
        "GetRawInputDeviceList", "GetRawInputDeviceInfoA", "GetRawInputDeviceInfoW", "SendInput",
        "GetMessagePos", "GetMessageExtraInfo", "WindowFromPoint", "ChildWindowFromPointEx"};
    for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++)
        if (!has_export(user32_, names[i]))
            obs_s("missing", "user32", names[i]);
    if (fam("basics", family_basics) && fam("track", family_track) && fam("rawinfo", family_rawinfo) &&
        fam_si("si-check", family_si_check, 0) && fam_si("clicks", family_clicks, 1) &&
        fam_si("wheel", family_wheel, 1) && fam_si("capture", family_capture, 1) && fam_si("menubar", family_menubar, 1) &&
        fam_si("popupmenu", family_popupmenu, 1) && fam_si("rawsi", family_rawsi, 1))
        out("observe done\n");
    ExitProcess(0);
}
