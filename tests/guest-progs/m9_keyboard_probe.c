// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 27 (D405): an observation-only probe of keyboard layouts,
// translation, key state, accelerators, IMM without an input method,
// SendInput and the ANSI character messages under other code pages, on
// native Windows. No verdict and no golden: every line is
// "observe <name> <value...>" and the program exits 0.
//
// Windows print as tags ("A", "B", "N", "W", "ime", "0", "x"), never as
// values. Keyboard layout handles (HKLs) print as values: they are
// language and layout ids, not addresses. Message traces are
// "<window>.<message>[:wParam,lParam]" in order, from the probe's own
// procedures; only keyboard, character, IME, command, menu, focus and
// language messages are traced, plus private messages 0x8000 to 0xBFFF as
// "u". Every user32 and imm32 function is resolved at run time, so the
// probe also runs where one is missing (the "missing" lines at the start).
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// layouts, tables (per layout: MapVirtualKeyEx, ToUnicodeEx with
// key-state arrays and no state change, dead-key compositions,
// VkKeyScanEx, GetKeyNameText), translate (TranslateMessage on built
// messages), defproc (DefWindowProc's keyboard and IME messages), keystate,
// accel, imm, sendinput (whether SendInput reaches a window here, and if so
// the real messages), menubar and controls (run r3, D411: the menu bar's
// keyboard loop, popup mnemonics by character, and real keys in the Edit,
// ListBox, ComboBox and a dialog, driven by SendInput), then the code-page
// children: copies of this program
// with an external manifest's activeCodePage (none, UTF-8, ja-JP), run as
// "m9_keyboard_probe.exe cpchild <name>"; last, toggles (run r4: where a
// thread's and a new process's Caps Lock and Num Lock bits come from, run
// as "m9_keyboard_probe.exe tgchild" for the process).

#include "m9probe.h"
#include <imm.h>

#undef RE
#undef REX
#undef RK
#define RE(a, expr)                                                                                                    \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        obs2(a, "", r_, e_);                                                                                           \
    } while (0)
#define REX(a, expr)                                                                                                   \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        unsigned long long r_ = (unsigned long long)(expr);                                                            \
        DWORD e_ = GetLastError();                                                                                     \
        head(a, "");                                                                                                   \
        hex(r_);                                                                                                       \
        out(" ");                                                                                                      \
        dec(e_);                                                                                                       \
        out("\n");                                                                                                     \
    } while (0)
#define RK(a, expr)                                                                                                    \
    do {                                                                                                               \
        SetLastError(12345);                                                                                           \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        obs2(a, "", r_, e_);                                                                                           \
    } while (0)

static HMODULE user32_, imm32_, kernel32_;
static FARPROC res(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    return p ? p : (FARPROC)(void *)missing_fn;
}
#define UF(name) ((__typeof__(&name))(void *)res(user32_, #name))
#define IF(name) ((__typeof__(&name))(void *)res(imm32_, #name))

// imm32 functions the headers do not declare.
typedef void *(WINAPI *lockimc_fn)(HIMC);
typedef BOOL(WINAPI *unlockimc_fn)(HIMC);
typedef DWORD(WINAPI *imclockcount_fn)(HIMC);
#define ImmLockIMC(h) ((lockimc_fn)(void *)res(imm32_, "ImmLockIMC"))(h)
#define ImmUnlockIMC(h) ((unlockimc_fn)(void *)res(imm32_, "ImmUnlockIMC"))(h)
#define ImmGetIMCLockCount(h) ((imclockcount_fn)(void *)res(imm32_, "ImmGetIMCLockCount"))(h)

/// INPUTCONTEXT (immdev.h), as far as the probe reads it.
typedef struct {
    HWND hWnd;
    BOOL fOpen;
    POINT ptStatusWndPos;
    POINT ptSoftKbdPos;
    DWORD fdwConversion;
    DWORD fdwSentence;
    LOGFONTW lfFont;
    COMPOSITIONFORM cfCompForm;
    CANDIDATEFORM cfCandForm[4];
    void *hCompStr;
    void *hCandInfo;
    void *hGuideLine;
    void *hPrivate;
    DWORD dwNumMsgBuf;
    void *hMsgBuf;
    DWORD fdwInit;
    DWORD dwReserve[3];
} ictx_t;

// ------------------------------------------------------------ user32 by name

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define RegisterClassExA(...) UF(RegisterClassExA)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define CreateWindowExA(...) UF(CreateWindowExA)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define DefWindowProcA(...) UF(DefWindowProcA)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define PeekMessageA(...) UF(PeekMessageA)(__VA_ARGS__)
#define TranslateMessage(...) UF(TranslateMessage)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define DispatchMessageA(...) UF(DispatchMessageA)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define SendMessageA(...) UF(SendMessageA)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define PostMessageA(...) UF(PostMessageA)(__VA_ARGS__)
#define PostQuitMessage(...) UF(PostQuitMessage)(__VA_ARGS__)
#define PostThreadMessageW(...) UF(PostThreadMessageW)(__VA_ARGS__)
#define GetMessageW(...) UF(GetMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define GetQueueStatus(...) UF(GetQueueStatus)(__VA_ARGS__)
#define GetInputState(...) UF(GetInputState)(__VA_ARGS__)
#define GetMessageTime(...) UF(GetMessageTime)(__VA_ARGS__)
#define SetTimer(...) UF(SetTimer)(__VA_ARGS__)
#define KillTimer(...) UF(KillTimer)(__VA_ARGS__)
#define InvalidateRect(...) UF(InvalidateRect)(__VA_ARGS__)
#define ValidateRect(...) UF(ValidateRect)(__VA_ARGS__)
#define GetFocus(...) UF(GetFocus)(__VA_ARGS__)
#define SetFocus(...) UF(SetFocus)(__VA_ARGS__)
#define GetForegroundWindow(...) UF(GetForegroundWindow)(__VA_ARGS__)
#define SetForegroundWindow(...) UF(SetForegroundWindow)(__VA_ARGS__)
#define AttachThreadInput(...) UF(AttachThreadInput)(__VA_ARGS__)
#define GetClassNameW(...) UF(GetClassNameW)(__VA_ARGS__)
#define GetWindowTextW(...) UF(GetWindowTextW)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define GetParent(...) UF(GetParent)(__VA_ARGS__)
#define GetWindow(...) UF(GetWindow)(__VA_ARGS__)
#define IsWindowVisible(...) UF(IsWindowVisible)(__VA_ARGS__)
#define CreateMenu(...) UF(CreateMenu)(__VA_ARGS__)
#define CreatePopupMenu(...) UF(CreatePopupMenu)(__VA_ARGS__)
#define AppendMenuW(...) UF(AppendMenuW)(__VA_ARGS__)
#define SetMenu(...) UF(SetMenu)(__VA_ARGS__)
#define DestroyMenu(...) UF(DestroyMenu)(__VA_ARGS__)
// keyboard (Task 27's rows and the functions D405 adds)
#define GetKeyState(...) UF(GetKeyState)(__VA_ARGS__)
#define GetAsyncKeyState(...) UF(GetAsyncKeyState)(__VA_ARGS__)
#define GetKeyboardState(...) UF(GetKeyboardState)(__VA_ARGS__)
#define SetKeyboardState(...) UF(SetKeyboardState)(__VA_ARGS__)
#define GetKeyboardLayout(...) UF(GetKeyboardLayout)(__VA_ARGS__)
#define GetKeyboardLayoutList(...) UF(GetKeyboardLayoutList)(__VA_ARGS__)
#define GetKeyboardLayoutNameW(...) UF(GetKeyboardLayoutNameW)(__VA_ARGS__)
#define LoadKeyboardLayoutW(...) UF(LoadKeyboardLayoutW)(__VA_ARGS__)
#define LoadKeyboardLayoutA(...) UF(LoadKeyboardLayoutA)(__VA_ARGS__)
#define ActivateKeyboardLayout(...) UF(ActivateKeyboardLayout)(__VA_ARGS__)
#define UnloadKeyboardLayout(...) UF(UnloadKeyboardLayout)(__VA_ARGS__)
#define GetKeyboardType(...) UF(GetKeyboardType)(__VA_ARGS__)
#define GetKeyNameTextW(...) UF(GetKeyNameTextW)(__VA_ARGS__)
#define GetKeyNameTextA(...) UF(GetKeyNameTextA)(__VA_ARGS__)
#define MapVirtualKeyW(...) UF(MapVirtualKeyW)(__VA_ARGS__)
#define MapVirtualKeyA(...) UF(MapVirtualKeyA)(__VA_ARGS__)
#define MapVirtualKeyExW(...) UF(MapVirtualKeyExW)(__VA_ARGS__)
#define ToUnicode(...) UF(ToUnicode)(__VA_ARGS__)
#define ToUnicodeEx(...) UF(ToUnicodeEx)(__VA_ARGS__)
#define ToAscii(...) UF(ToAscii)(__VA_ARGS__)
#define VkKeyScanW(...) UF(VkKeyScanW)(__VA_ARGS__)
#define VkKeyScanA(...) UF(VkKeyScanA)(__VA_ARGS__)
#define VkKeyScanExW(...) UF(VkKeyScanExW)(__VA_ARGS__)
#define LoadAcceleratorsW(...) UF(LoadAcceleratorsW)(__VA_ARGS__)
#define LoadAcceleratorsA(...) UF(LoadAcceleratorsA)(__VA_ARGS__)
#define CreateAcceleratorTableW(...) UF(CreateAcceleratorTableW)(__VA_ARGS__)
#define CreateAcceleratorTableA(...) UF(CreateAcceleratorTableA)(__VA_ARGS__)
#define CopyAcceleratorTableW(...) UF(CopyAcceleratorTableW)(__VA_ARGS__)
#define CopyAcceleratorTableA(...) UF(CopyAcceleratorTableA)(__VA_ARGS__)
#define DestroyAcceleratorTable(...) UF(DestroyAcceleratorTable)(__VA_ARGS__)
#define TranslateAcceleratorW(...) UF(TranslateAcceleratorW)(__VA_ARGS__)
#define TranslateAcceleratorA(...) UF(TranslateAcceleratorA)(__VA_ARGS__)
#define SendInput(...) UF(SendInput)(__VA_ARGS__)
// imm32
#define ImmGetContext(...) IF(ImmGetContext)(__VA_ARGS__)
#define ImmReleaseContext(...) IF(ImmReleaseContext)(__VA_ARGS__)
#define ImmCreateContext(...) IF(ImmCreateContext)(__VA_ARGS__)
#define ImmDestroyContext(...) IF(ImmDestroyContext)(__VA_ARGS__)
#define ImmAssociateContext(...) IF(ImmAssociateContext)(__VA_ARGS__)
#define ImmAssociateContextEx(...) IF(ImmAssociateContextEx)(__VA_ARGS__)
#define ImmGetCompositionStringW(...) IF(ImmGetCompositionStringW)(__VA_ARGS__)
#define ImmGetCompositionStringA(...) IF(ImmGetCompositionStringA)(__VA_ARGS__)
#define ImmSetCompositionStringW(...) IF(ImmSetCompositionStringW)(__VA_ARGS__)
#define ImmGetCompositionWindow(...) IF(ImmGetCompositionWindow)(__VA_ARGS__)
#define ImmSetCompositionWindow(...) IF(ImmSetCompositionWindow)(__VA_ARGS__)
#define ImmGetCandidateWindow(...) IF(ImmGetCandidateWindow)(__VA_ARGS__)
#define ImmSetCandidateWindow(...) IF(ImmSetCandidateWindow)(__VA_ARGS__)
#define ImmGetCandidateListW(...) IF(ImmGetCandidateListW)(__VA_ARGS__)
#define ImmGetCandidateListCountW(...) IF(ImmGetCandidateListCountW)(__VA_ARGS__)
#define ImmGetCompositionFontW(...) IF(ImmGetCompositionFontW)(__VA_ARGS__)
#define ImmSetCompositionFontW(...) IF(ImmSetCompositionFontW)(__VA_ARGS__)
#define ImmGetConversionStatus(...) IF(ImmGetConversionStatus)(__VA_ARGS__)
#define ImmSetConversionStatus(...) IF(ImmSetConversionStatus)(__VA_ARGS__)
#define ImmGetOpenStatus(...) IF(ImmGetOpenStatus)(__VA_ARGS__)
#define ImmSetOpenStatus(...) IF(ImmSetOpenStatus)(__VA_ARGS__)
#define ImmGetStatusWindowPos(...) IF(ImmGetStatusWindowPos)(__VA_ARGS__)
#define ImmSetStatusWindowPos(...) IF(ImmSetStatusWindowPos)(__VA_ARGS__)
#define ImmGetConversionListW(...) IF(ImmGetConversionListW)(__VA_ARGS__)
#define ImmGetDefaultIMEWnd(...) IF(ImmGetDefaultIMEWnd)(__VA_ARGS__)
#define ImmGetProperty(...) IF(ImmGetProperty)(__VA_ARGS__)
#define ImmIsIME(...) IF(ImmIsIME)(__VA_ARGS__)
#define ImmNotifyIME(...) IF(ImmNotifyIME)(__VA_ARGS__)
#define ImmGetIMEFileNameA(...) IF(ImmGetIMEFileNameA)(__VA_ARGS__)
#define ImmEscapeW(...) IF(ImmEscapeW)(__VA_ARGS__)

static const char *const user32_names_[] = {
    "GetKeyState", "GetAsyncKeyState", "GetKeyboardState", "SetKeyboardState", "GetKeyboardLayout",
    "GetKeyboardLayoutList", "GetKeyboardLayoutNameW", "LoadKeyboardLayoutW", "LoadKeyboardLayoutA",
    "ActivateKeyboardLayout", "UnloadKeyboardLayout", "GetKeyboardType", "GetKeyNameTextW", "GetKeyNameTextA",
    "MapVirtualKeyW", "MapVirtualKeyA", "MapVirtualKeyExW", "ToUnicode", "ToUnicodeEx", "ToAscii", "VkKeyScanW",
    "VkKeyScanA", "VkKeyScanExW", "LoadAcceleratorsW", "LoadAcceleratorsA", "CreateAcceleratorTableW",
    "CreateAcceleratorTableA", "CopyAcceleratorTableW", "CopyAcceleratorTableA", "DestroyAcceleratorTable",
    "TranslateAcceleratorW", "TranslateAcceleratorA", "TranslateMessage", "SendInput", "RegisterClassExA",
    "CreateWindowExA", "DefWindowProcA", "PeekMessageA", "DispatchMessageA", "SendMessageA", "PostMessageA",
};
static const char *const imm32_names_[] = {
    "ImmGetContext", "ImmReleaseContext", "ImmCreateContext", "ImmDestroyContext", "ImmAssociateContext",
    "ImmAssociateContextEx", "ImmGetCompositionStringW", "ImmGetCompositionStringA", "ImmSetCompositionStringW",
    "ImmGetCompositionWindow", "ImmSetCompositionWindow", "ImmGetCandidateWindow", "ImmSetCandidateWindow",
    "ImmGetCandidateListW", "ImmGetCandidateListCountW", "ImmGetCompositionFontW", "ImmSetCompositionFontW",
    "ImmGetConversionStatus", "ImmSetConversionStatus", "ImmGetOpenStatus", "ImmSetOpenStatus",
    "ImmGetStatusWindowPos", "ImmSetStatusWindowPos", "ImmGetConversionListW", "ImmGetDefaultIMEWnd",
    "ImmGetProperty", "ImmIsIME", "ImmNotifyIME", "ImmGetIMEFileNameA", "ImmEscapeW", "ImmLockIMC",
    "ImmUnlockIMC", "ImmGetIMCLockCount",
};

/// "observe missing <dll> <name>" for each of `names` `m` does not export.
static void report_missing(const char *dll, HMODULE m, const char *const *names, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (!m || !GetProcAddress(m, names[i])) {
            out("observe missing ");
            out(dll);
            out(" ");
            out(names[i]);
            out("\n");
        }
}
#define REPORT(dll, m, list) report_missing(dll, m, list, sizeof list / sizeof list[0])

static HINSTANCE inst;

// ------------------------------------------------------------ window tags

static HWND tag_h[16];
static const char *tag_n[16];
static HWND ime_wnd;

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
    ime_wnd = 0;
}
static const char *wtag(HWND h) {
    if (!h)
        return "0";
    for (int i = 0; i < 16; i++)
        if (tag_h[i] == h)
            return tag_n[i];
    if (ime_wnd && h == ime_wnd)
        return "ime";
    return "x";
}

// ------------------------------------------------------------ menu tags

static HMENU mtag_h[8];
static const char *mtag_n[8];
static void mtag_set(HMENU m, const char *n) {
    for (int i = 0; i < 8; i++)
        if (!mtag_h[i] || mtag_h[i] == m) {
            mtag_h[i] = m;
            mtag_n[i] = n;
            return;
        }
}
static void mtags_reset(void) {
    for (int i = 0; i < 8; i++)
        mtag_h[i] = 0;
}
static const char *mtag(HMENU m) {
    if (!m)
        return "0";
    for (int i = 0; i < 8; i++)
        if (mtag_h[i] == m)
            return mtag_n[i];
    return "m";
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

/// Record the modifier state (GetKeyState) with each key message.
static int trace_mods;
static int mods(void) {
    return (GetKeyState(VK_SHIFT) < 0) | (GetKeyState(VK_CONTROL) < 0) << 1 | (GetKeyState(VK_MENU) < 0) << 2;
}

static void trace_msg(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    const char *n = 0;
    int args = 2, key = 0, lptag = 0;
    switch (m) {
    case WM_KEYDOWN: n = "kd"; key = 1; break;
    case WM_KEYUP: n = "ku"; key = 1; break;
    case WM_SYSKEYDOWN: n = "skd"; key = 1; break;
    case WM_SYSKEYUP: n = "sku"; key = 1; break;
    case WM_CHAR: n = "ch"; break;
    case WM_DEADCHAR: n = "dch"; break;
    case WM_SYSCHAR: n = "sch"; break;
    case WM_SYSDEADCHAR: n = "sdch"; break;
    case WM_UNICHAR: n = "uch"; break;
    case WM_IME_SETCONTEXT: n = "imesetctx"; break;
    case WM_IME_NOTIFY: n = "imenotify"; break;
    case WM_IME_STARTCOMPOSITION: n = "imestart"; break;
    case WM_IME_ENDCOMPOSITION: n = "imeend"; break;
    case WM_IME_COMPOSITION: n = "imecomp"; break;
    case WM_IME_CHAR: n = "imechar"; break;
    case WM_IME_KEYDOWN: n = "imekd"; break;
    case WM_IME_KEYUP: n = "imeku"; break;
    case WM_IME_REQUEST: n = "imereq"; lptag = 3; break;
    case WM_IME_SELECT: n = "imesel"; break;
    case WM_IME_CONTROL: n = "imectl"; break;
    case WM_IME_COMPOSITIONFULL: n = "imefull"; break;
    case WM_INPUTLANGCHANGE: n = "ilc"; break;
    case WM_INPUTLANGCHANGEREQUEST: n = "ilcreq"; break;
    case WM_SYSCOMMAND: n = "syscmd"; break;
    case WM_COMMAND: n = "cmd"; lptag = 1; break;
    case WM_INITMENU: n = "initmenu"; args = 5; break;
    case WM_INITMENUPOPUP: n = "initmenupopup"; args = 6; break;
    case WM_UNINITMENUPOPUP: n = "uninitpopup"; args = 5; break;
    case WM_MENUCHAR: n = "menuchar"; args = 7; break;
    case WM_MENUSELECT: n = "menuselect"; args = 8; break;
    case WM_ENTERMENULOOP: n = "entermenuloop"; break;
    case WM_EXITMENULOOP: n = "exitmenuloop"; break;
    case WM_CAPTURECHANGED: n = "capchg"; args = 9; break;
    case WM_CANCELMODE: n = "cancelmode"; args = 0; break;
    case WM_CONTEXTMENU: n = "ctxmenu"; lptag = 2; break;
    case WM_HELP: n = "help"; args = 0; break;
    case 0x4D: n = "keyf1"; break;
    case WM_CHANGEUISTATE: n = "changeui"; break;
    case WM_UPDATEUISTATE: n = "updateui"; break;
    case WM_HOTKEY: n = "hotkey"; break;
    case WM_APPCOMMAND: n = "appcmd"; lptag = 2; break;
    case WM_SETFOCUS: n = "setfocus"; args = 3; break;
    case WM_KILLFOCUS: n = "killfocus"; args = 3; break;
    case WM_ACTIVATE: n = "act"; args = 4; break;
    case WM_TIMER: n = "timer"; args = 0; break;
    case WM_PAINT: n = "paint"; args = 0; break;
    default:
        if (m >= 0x8000 && m < 0xC000) {
            tb_reset();
            tb_s(wtag(h));
            tb_s(".u");
            tb_x(m);
            tr(tb_);
        }
        return;
    }
    tb_reset();
    tb_s(wtag(h));
    tb_s(".");
    tb_s(n);
    if (args == 2) {
        tb_s(":");
        tb_x(wp);
        tb_s(",");
        if (lptag == 1)
            tb_s(wtag((HWND)lp));
        else if (lptag == 3)
            tb_s(lp ? "ptr" : "0");
        else if (lptag == 2)
            tb_x((unsigned long long)lp & 0xffffffff);
        else
            tb_x((unsigned long long)lp);
    } else if (args == 3) {
        tb_s(":");
        tb_s(wtag((HWND)wp));
    } else if (args == 4) {
        tb_s(":");
        tb_n(LOWORD(wp));
        tb_s(",");
        tb_s(wtag((HWND)lp));
    } else if (args == 5) {
        tb_s(":");
        tb_s(mtag((HMENU)wp));
    } else if (args == 6) {
        tb_s(":");
        tb_s(mtag((HMENU)wp));
        tb_s(",");
        tb_n(LOWORD(lp));
        tb_s(",");
        tb_n(HIWORD(lp));
    } else if (args == 7) {
        tb_s(":");
        tb_x(LOWORD(wp));
        tb_s(",");
        tb_x(HIWORD(wp));
        tb_s(",");
        tb_s(mtag((HMENU)lp));
    } else if (args == 8) {
        tb_s(":");
        tb_x(LOWORD(wp));
        tb_s(",");
        tb_x(HIWORD(wp));
        tb_s(",");
        tb_s(mtag((HMENU)lp));
    } else if (args == 9) {
        tb_s(":");
        tb_s(wtag((HWND)lp));
    }
    if (key && trace_mods) {
        tb_s(",m");
        tb_n(mods());
    }
    tr(tb_);
}

static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(h, m, wp, lp);
    switch (m) {
    case WM_SYSCOMMAND:
        // Traced, never passed on: a menu loop or a close must not start.
        return 0;
    case WM_PAINT:
        ValidateRect(h, 0);
        return 0;
    case WM_TIMER:
        KillTimer(h, wp);
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(h, m, wp, lp);
    if (m == WM_SYSCOMMAND)
        return 0;
    return DefWindowProcA(h, m, wp, lp);
}

static int registered_;
static void register_classes(void) {
    if (registered_)
        return;
    registered_ = 1;
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc_w;
    wc.hInstance = inst;
    wc.lpszClassName = L"M9KbW";
    RegisterClassExW(&wc);
    WNDCLASSEXA ac;
    zero(&ac, sizeof ac);
    ac.cbSize = sizeof ac;
    ac.lpfnWndProc = proc_a;
    ac.hInstance = inst;
    ac.lpszClassName = "M9KbA";
    RegisterClassExA(&ac);
}

static HWND make_w(const char *tag, DWORD style) {
    HWND h = CreateWindowExW(0, L"M9KbW", L"m9 keyboard probe", style, 40, 40, 300, 200, 0, 0, inst, 0);
    tag_set(h, tag);
    return h;
}
/// A message-only window; where HWND_MESSAGE is refused (minwine has no
/// message-only windows), a hidden top-level window, which receives the
/// same posted and sent messages. The fallback prints nothing, so a run
/// that needs it reads like one that does not.
static HWND make_msgonly_w(const char *tag) {
    HWND h = CreateWindowExW(0, L"M9KbW", L"m9 keyboard probe", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, inst, 0);
    if (!h)
        h = CreateWindowExW(0, L"M9KbW", L"m9 keyboard probe", 0, 0, 0, 0, 0, 0, 0, inst, 0);
    tag_set(h, tag);
    return h;
}
static HWND make_msgonly_a(const char *tag) {
    HWND h = CreateWindowExA(0, "M9KbA", "m9 keyboard probe", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, inst, 0);
    if (!h)
        h = CreateWindowExA(0, "M9KbA", "m9 keyboard probe", 0, 0, 0, 0, 0, 0, 0, inst, 0);
    tag_set(h, tag);
    return h;
}

/// Retrieve and dispatch (W) for `ms` milliseconds, translating key
/// messages; thread messages and WM_QUIT are traced too.
static void pump_w(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            if (m.message == WM_QUIT) {
                tr("quit");
                continue;
            }
            if (!m.hwnd) {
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

/// The same through the ANSI functions.
static void pump_a(DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) {
            if (m.message == WM_QUIT || !m.hwnd)
                continue;
            TranslateMessage(&m);
            DispatchMessageA(&m);
        }
        DWORD now = GetTickCount();
        if ((int)(end - now) <= 0)
            break;
        MsgWaitForMultipleObjects(0, 0, FALSE, end - now, QS_ALLINPUT);
    }
}

/// Take every queued message without dispatching it, tracing each.
static void drain(void) {
    MSG m;
    while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
        if (m.message == WM_QUIT) {
            tr("quit");
            continue;
        }
        trace_msg(m.hwnd, m.message, m.wParam, m.lParam);
    }
}

static MSG mkmsg(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    MSG m;
    zero(&m, sizeof m);
    m.hwnd = h;
    m.message = msg;
    m.wParam = wp;
    m.lParam = lp;
    m.time = GetTickCount();
    return m;
}

// ------------------------------------------------------------ key states

enum { S = 1, C = 2, A = 4, K = 8, N = 16, R = 32 };
static BYTE ks_[256];
/// A key-state array: Shift, Ctrl, Alt (left Alt, or right Alt with Ctrl:
/// AltGr), Caps Lock and Num Lock toggled.
static void ks_make(int st) {
    zero(ks_, sizeof ks_);
    if (st & S)
        ks_[VK_SHIFT] = ks_[VK_LSHIFT] = 0x80;
    if (st & C)
        ks_[VK_CONTROL] = ks_[VK_LCONTROL] = 0x80;
    if (st & A) {
        ks_[VK_MENU] = 0x80;
        ks_[(st & C) ? VK_RMENU : VK_LMENU] = 0x80;
    }
    if (st & K)
        ks_[VK_CAPITAL] = 0x01;
    if (st & N)
        ks_[VK_NUMLOCK] = 0x01;
}
static void ks_apply(int st) {
    ks_make(st);
    SetKeyboardState(ks_);
}

static const struct {
    const char *n;
    int st;
} states_[] = {
    {"n", 0}, {"s", S}, {"c", C}, {"sc", S | C}, {"a", A}, {"ca", C | A}, {"sca", S | C | A}, {"k", K}, {"ks", K | S}, {"kca", K | C | A},
};

/// "rc:u1.u2" for ToUnicodeEx's result.
static void put_tu(int rc, const WCHAR *b) {
    dec(rc);
    int n = rc < 0 ? 1 : rc;
    if (n > 4)
        n = 4;
    for (int i = 0; i < n; i++) {
        out(i ? "." : ":");
        out(numx(b[i]));
    }
}

// ------------------------------------------------------------ layouts

static const char *lay_n[3] = {"us", "usx", "it"};
static const WCHAR *lay_id[3] = {L"00000409", L"00020409", L"00000410"};
static HKL lay_h[3];

/// Load (again) the three layouts: a family may have unloaded one.
static void load_layouts(void) {
    for (int i = 0; i < 3; i++)
        lay_h[i] = LoadKeyboardLayoutW(lay_id[i], KLF_NOTELLSHELL);
}

static void obs_layout_list(const char *a) {
    HKL l[32];
    int n = GetKeyboardLayoutList(32, l);
    head(a, "");
    dec(n);
    for (int i = 0; i < n && i < 32; i++) {
        out(" ");
        hex((unsigned long long)l[i]);
    }
    out("\n");
}

static void obs_layout_name(const char *a) {
    WCHAR b[KL_NAMELENGTH + 2];
    zero(b, sizeof b);
    SetLastError(0);
    BOOL ok = GetKeyboardLayoutNameW(b);
    head(a, "");
    dec(ok);
    out(" ");
    dec(GetLastError());
    out(" ");
    put_name(b, ok ? wlen(b) : 0);
    out("\n");
}

static DWORD WINAPI layout_thread(void *p) {
    HKL *out_h = (HKL *)p;
    *out_h = GetKeyboardLayout(0);
    return 0;
}

static void family_layouts(void) {
    tags_reset();
    register_classes();
    REX("kl-initial", GetKeyboardLayout(0));
    obs_layout_name("kl-initial-name");
    obs_layout_list("kl-list-initial");
    RK("kl-list-count-only", GetKeyboardLayoutList(0, 0));
    RE("kbtype-0", GetKeyboardType(0));
    RE("kbtype-1", GetKeyboardType(1));
    RE("kbtype-2", GetKeyboardType(2));
    RE("kbtype-3", GetKeyboardType(3));
    for (int i = 0; i < 3; i++) {
        head("kl-load", lay_n[i]);
        SetLastError(0);
        HKL h = LoadKeyboardLayoutW(lay_id[i], KLF_NOTELLSHELL);
        lay_h[i] = h;
        hex((unsigned long long)h);
        out(" ");
        dec(GetLastError());
        out("\n");
    }
    REX("kl-load-again-us", LoadKeyboardLayoutW(L"00000409", KLF_NOTELLSHELL));
    REX("kl-load-a-it", LoadKeyboardLayoutA("00000410", KLF_NOTELLSHELL));
    REX("kl-load-bad", LoadKeyboardLayoutW(L"zzzzzzzz", KLF_NOTELLSHELL));
    REX("kl-load-empty", LoadKeyboardLayoutW(L"", KLF_NOTELLSHELL));
    REX("kl-load-short", LoadKeyboardLayoutW(L"409", KLF_NOTELLSHELL));
    REX("kl-load-zero", LoadKeyboardLayoutW(L"00000000", KLF_NOTELLSHELL));
    REX("kl-load-unknown", LoadKeyboardLayoutW(L"0000ffff", KLF_NOTELLSHELL));
    REX("kl-load-flags", LoadKeyboardLayoutW(L"00000409", 0xFFFF0000));
    REX("kl-after-load", GetKeyboardLayout(0));
    obs_layout_list("kl-list-after-load");
    // Activation, with a focused window to see WM_INPUTLANGCHANGE.
    HWND a = make_w("A", WS_OVERLAPPEDWINDOW);
    ShowWindow(a, SW_SHOW);
    SetFocus(a);
    pump_w(200);
    tr_clear();
    REX("kl-activate-it", ActivateKeyboardLayout(lay_h[2], 0));
    REX("kl-after-activate-it", GetKeyboardLayout(0));
    obs_layout_name("kl-after-activate-it-name");
    pump_w(200);
    obs_trace("kl-activate-it-trace", "");
    HKL other = 0;
    HANDLE th = CreateThread(0, 0, layout_thread, &other, 0, 0);
    WaitForSingleObject(th, 5000);
    CloseHandle(th);
    obs_hex("kl-other-thread", "", (unsigned long long)other);
    REX("kl-of-main-thread", GetKeyboardLayout(GetCurrentThreadId()));
    REX("kl-of-bad-thread", GetKeyboardLayout(0x7fffffff));
    REX("kl-activate-usx", ActivateKeyboardLayout(lay_h[1], 0));
    obs_layout_name("kl-after-activate-usx-name");
    pump_w(200);
    obs_trace("kl-activate-usx-trace", "");
    REX("kl-activate-next", ActivateKeyboardLayout((HKL)HKL_NEXT, 0));
    REX("kl-after-next", GetKeyboardLayout(0));
    REX("kl-activate-prev", ActivateKeyboardLayout((HKL)HKL_PREV, 0));
    REX("kl-after-prev", GetKeyboardLayout(0));
    REX("kl-activate-bad", ActivateKeyboardLayout((HKL)0x12345678, 0));
    REX("kl-activate-same", ActivateKeyboardLayout(GetKeyboardLayout(0), 0));
    pump_w(100);
    obs_trace("kl-activate-misc-trace", "");
    REX("kl-activate-us-process", ActivateKeyboardLayout(lay_h[0], KLF_SETFORPROCESS));
    REX("kl-after-us-process", GetKeyboardLayout(0));
    pump_w(100);
    obs_trace("kl-activate-us-process-trace", "");
    // Unloading: a layout loaded twice, the active one, a bad handle.
    HKL extra = LoadKeyboardLayoutW(L"00000407", KLF_NOTELLSHELL);
    obs_hex("kl-load-de", "", (unsigned long long)extra);
    obs_layout_list("kl-list-with-de");
    RK("kl-unload-de", UnloadKeyboardLayout(extra));
    obs_layout_list("kl-list-after-unload-de");
    RK("kl-unload-de-again", UnloadKeyboardLayout(extra));
    RK("kl-unload-bad", UnloadKeyboardLayout((HKL)0x12345678));
    pump_w(100);
    obs_trace("kl-unload-trace", "");
    // UnloadKeyboardLayout(NULL) unloads a layout (run r1: Italian's tables
    // were empty afterwards): which one, and the layouts loaded again.
    REX("kl-before-unload-null", GetKeyboardLayout(0));
    RK("kl-unload-null", UnloadKeyboardLayout(0));
    obs_layout_list("kl-list-after-unload-null");
    REX("kl-after-unload-null", GetKeyboardLayout(0));
    pump_w(100);
    obs_trace("kl-unload-null-trace", "");
    load_layouts();
    obs_layout_list("kl-list-reloaded");
    DestroyWindow(a);
    tr_clear();
}

// ------------------------------------------------------------ tables

static const unsigned short ext_sc[] = {
    0x1C, 0x1D, 0x35, 0x37, 0x38, 0x46, 0x47, 0x48, 0x49, 0x4B, 0x4D, 0x4F, 0x50, 0x51, 0x52, 0x53, 0x5B, 0x5C, 0x5D,
    0x5E, 0x5F, 0x63, 0x10, 0x19, 0x20, 0x22, 0x24, 0x2E, 0x30, 0x32, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x6D,
};
static const unsigned short more_sc[] = {0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x64, 0x70, 0x73, 0x76, 0x79, 0x7B, 0x7D, 0x7E};

static void tu_line(int li, unsigned sc, int ext) {
    HKL h = lay_h[li];
    UINT vk = MapVirtualKeyExW(ext ? 0xE000 | sc : sc, MAPVK_VSC_TO_VK_EX, h);
    head("tu", lay_n[li]);
    out(ext ? "e0" : "");
    out(numx(sc));
    out(" vk=");
    out(numx(vk));
    out(" v1=");
    out(numx(MapVirtualKeyExW(sc, MAPVK_VSC_TO_VK, h)));
    out(" back=");
    out(numx(MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC_EX, h)));
    out(" back0=");
    out(numx(MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, h)));
    out(" ch=");
    out(numx(MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, h)));
    if (vk) {
        WCHAR b[8];
        for (unsigned s = 0; s < sizeof states_ / sizeof states_[0]; s++) {
            ks_make(states_[s].st);
            zero(b, sizeof b);
            int rc = ToUnicodeEx(vk, sc, ks_, b, 8, 4, h);
            out(" ");
            out(states_[s].n);
            out("=");
            put_tu(rc, b);
        }
    }
    out("\n");
}

/// The keys of layout `li` that give letters, and the dead keys found.
static struct {
    unsigned short sc, vk;
    int st;
} dead_[24];
static unsigned ndead_;

static void find_dead(int li) {
    ndead_ = 0;
    HKL h = lay_h[li];
    WCHAR b[8];
    for (unsigned sc = 1; sc <= 0x58; sc++) {
        UINT vk = MapVirtualKeyExW(sc, MAPVK_VSC_TO_VK_EX, h);
        if (!vk)
            continue;
        for (unsigned s = 0; s < sizeof states_ / sizeof states_[0]; s++) {
            ks_make(states_[s].st);
            if (ToUnicodeEx(vk, sc, ks_, b, 8, 4, h) < 0 && ndead_ < 24) {
                dead_[ndead_].sc = (unsigned short)sc;
                dead_[ndead_].vk = (unsigned short)vk;
                dead_[ndead_].st = states_[s].st;
                ndead_++;
            }
        }
    }
}

static const char *st_name(int st) {
    for (unsigned s = 0; s < sizeof states_ / sizeof states_[0]; s++)
        if (states_[s].st == st)
            return states_[s].n;
    return "?";
}

/// A dead key then a second key, through ToUnicodeEx with its state.
static int dead_then(HKL h, unsigned i, UINT vk2, UINT sc2, int st2, WCHAR *b2) {
    WCHAR b[8];
    ks_make(dead_[i].st);
    ToUnicodeEx(dead_[i].vk, dead_[i].sc, ks_, b, 8, 0, h);
    ks_make(st2);
    zero(b2, 16);
    int rc = ToUnicodeEx(vk2, sc2, ks_, b2, 8, 0, h);
    if (rc < 0) {
        // A second dead key leaves its own state: the space ends it.
        WCHAR c[8];
        ks_make(0);
        ToUnicodeEx(VK_SPACE, 0x39, ks_, c, 8, 0, h);
    }
    return rc;
}

static void dead_lines(int li) {
    HKL h = lay_h[li];
    find_dead(li);
    obs("dead-count", lay_n[li], ndead_);
    WCHAR b[8];
    for (unsigned i = 0; i < ndead_; i++) {
        head("dead", lay_n[li]);
        out(numx(dead_[i].sc));
        out("-");
        out(st_name(dead_[i].st));
        // The letters, lower and upper case, the space, the digits.
        for (unsigned c = 'A'; c <= 'Z'; c++) {
            UINT sc2 = MapVirtualKeyExW(c, MAPVK_VK_TO_VSC, h);
            out(" ");
            out_n((const char *)&(char){(char)(c + 32)}, 1);
            out("=");
            put_tu(dead_then(h, i, c, sc2, 0, b), b);
            out(" ");
            out_n((const char *)&(char){(char)c}, 1);
            out("=");
            put_tu(dead_then(h, i, c, sc2, S, b), b);
        }
        out(" sp=");
        put_tu(dead_then(h, i, VK_SPACE, 0x39, 0, b), b);
        out(" ssp=");
        put_tu(dead_then(h, i, VK_SPACE, 0x39, S, b), b);
        out(" 1=");
        put_tu(dead_then(h, i, '1', 0x02, 0, b), b);
        out(" ent=");
        put_tu(dead_then(h, i, VK_RETURN, 0x1C, 0, b), b);
        out(" left=");
        put_tu(dead_then(h, i, VK_LEFT, 0x14B, 0, b), b);
        out(" cA=");
        put_tu(dead_then(h, i, 'A', 0x1E, C, b), b);
        // Each dead key of the layout after this one.
        for (unsigned j = 0; j < ndead_; j++) {
            out(" d");
            out(numx(dead_[j].sc));
            out("-");
            out(st_name(dead_[j].st));
            out("=");
            put_tu(dead_then(h, i, dead_[j].vk, dead_[j].sc, dead_[j].st, b), b);
        }
        out("\n");
    }
    // Stateful details on the first dead key: a key up between, the
    // menu-active flag, the same key twice then space.
    if (ndead_) {
        WCHAR c2[8];
        ks_make(dead_[0].st);
        int r1 = ToUnicodeEx(dead_[0].vk, dead_[0].sc, ks_, b, 8, 0, h);
        int r2 = ToUnicodeEx(dead_[0].vk, dead_[0].sc | 0x8000, ks_, c2, 8, 0, h);
        ks_make(0);
        int r3 = ToUnicodeEx('E', 0x12, ks_, c2, 8, 0, h);
        head("dead-keyup-between", lay_n[li]);
        dec(r1);
        out(" ");
        dec(r2);
        out(" ");
        put_tu(r3, c2);
        out("\n");
        ks_make(dead_[0].st);
        r1 = ToUnicodeEx(dead_[0].vk, dead_[0].sc, ks_, b, 8, 1, h);
        ks_make(0);
        r3 = ToUnicodeEx('E', 0x12, ks_, c2, 8, 0, h);
        head("dead-menu-flag", lay_n[li]);
        dec(r1);
        out(" ");
        put_tu(r3, c2);
        out("\n");
        ks_make(dead_[0].st);
        r1 = ToUnicodeEx(dead_[0].vk, dead_[0].sc, ks_, b, 8, 4, h);
        ks_make(0);
        r3 = ToUnicodeEx('E', 0x12, ks_, c2, 8, 0, h);
        head("dead-nochange-flag", lay_n[li]);
        dec(r1);
        out(" ");
        put_tu(r3, c2);
        out("\n");
        // A buffer too small for the result.
        ks_make(dead_[0].st);
        ToUnicodeEx(dead_[0].vk, dead_[0].sc, ks_, b, 8, 0, h);
        ks_make(0);
        zero(c2, sizeof c2);
        r3 = ToUnicodeEx('X', 0x2D, ks_, c2, 1, 0, h);
        head("dead-small-buffer", lay_n[li]);
        put_tu(r3, c2);
        out("\n");
        ks_make(0);
        r3 = ToUnicodeEx('X', 0x2D, ks_, c2, 8, 0, h);
        head("dead-after-small-buffer", lay_n[li]);
        put_tu(r3, c2);
        out("\n");
    }
}

static const unsigned short scan_chars_[] = {
    0x08, 0x09, 0x0A, 0x0D, 0x1B, 0x01, 0x1A, 0x1F, 0x7F, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9,
    0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF, 0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xBB, 0xBC,
    0xBD, 0xBE, 0xBF, 0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xCB, 0xCC, 0xCD, 0xCE, 0xCF,
    0xD0, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF, 0xE0, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xEB, 0xEC, 0xED, 0xEE, 0xEF, 0xF0, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5,
    0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xFF, 0x20AC, 0x3042, 0xD83D,
};

static void scan_line(int li) {
    HKL h = lay_h[li];
    head("vkscan", lay_n[li]);
    for (unsigned c = 0x20; c < 0x7F; c++) {
        out(numx(c));
        out("=");
        out(numx((unsigned short)VkKeyScanExW((WCHAR)c, h)));
        out(" ");
    }
    for (unsigned i = 0; i < sizeof scan_chars_ / sizeof scan_chars_[0]; i++) {
        out(numx(scan_chars_[i]));
        out("=");
        out(numx((unsigned short)VkKeyScanExW((WCHAR)scan_chars_[i], h)));
        out(" ");
    }
    out("\n");
}

static void mvk_lines(int li) {
    HKL h = lay_h[li];
    static const struct {
        const char *n;
        UINT mode;
    } modes[] = {{"vsc", MAPVK_VK_TO_VSC}, {"vscex", MAPVK_VK_TO_VSC_EX}, {"char", MAPVK_VK_TO_CHAR}};
    for (unsigned m = 0; m < 3; m++) {
        head("mvk", lay_n[li]);
        out(modes[m].n);
        for (UINT vk = 1; vk < 0xFF; vk++) {
            UINT v = MapVirtualKeyExW(vk, modes[m].mode, h);
            if (v) {
                out(" ");
                out(numx(vk));
                out(":");
                out(numx(v));
            }
        }
        out("\n");
    }
    // Scan codes with the e0 and e1 prefixes in VSC_TO_VK_EX, and VSC_TO_VK
    // of the extended ones.
    head("mvk", lay_n[li]);
    out("vsc2vkex-prefixed");
    for (unsigned i = 0; i < sizeof ext_sc / sizeof ext_sc[0]; i++) {
        out(" e0");
        out(numx(ext_sc[i]));
        out(":");
        out(numx(MapVirtualKeyExW(0xE000 | ext_sc[i], MAPVK_VSC_TO_VK_EX, h)));
    }
    out(" e11d:");
    out(numx(MapVirtualKeyExW(0xE11D, MAPVK_VSC_TO_VK_EX, h)));
    out(" e045:");
    out(numx(MapVirtualKeyExW(0xE045, MAPVK_VSC_TO_VK_EX, h)));
    out("\n");
}

static void name_lines(int li) {
    ActivateKeyboardLayout(lay_h[li], 0);
    WCHAR b[64];
    for (unsigned sc = 1; sc <= 0x58; sc++) {
        head("kn", lay_n[li]);
        out(numx(sc));
        out(" ");
        int n = GetKeyNameTextW((LONG)(sc << 16), b, 64);
        put_name(b, n > 0 ? (unsigned)n : 0);
        out(" | ");
        n = GetKeyNameTextW((LONG)(sc << 16 | 1 << 24), b, 64);
        put_name(b, n > 0 ? (unsigned)n : 0);
        out(" | ");
        n = GetKeyNameTextW((LONG)(sc << 16 | 1 << 25), b, 64);
        put_name(b, n > 0 ? (unsigned)n : 0);
        out("\n");
    }
    for (unsigned i = 0; i < sizeof more_sc / sizeof more_sc[0]; i++) {
        head("kn", lay_n[li]);
        out(numx(more_sc[i]));
        out(" ");
        int n = GetKeyNameTextW((LONG)(more_sc[i] << 16), b, 64);
        put_name(b, n > 0 ? (unsigned)n : 0);
        out(" | ");
        n = GetKeyNameTextW((LONG)(more_sc[i] << 16 | 1 << 24), b, 64);
        put_name(b, n > 0 ? (unsigned)n : 0);
        out("\n");
    }
}

static void family_tables(void) {
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    for (int li = 0; li < 3; li++) {
        obs_hex("table-hkl", lay_n[li], (unsigned long long)lay_h[li]);
        if (!lay_h[li])
            continue;
        for (unsigned sc = 1; sc <= 0x58; sc++)
            tu_line(li, sc, 0);
        for (unsigned i = 0; i < sizeof more_sc / sizeof more_sc[0]; i++)
            tu_line(li, more_sc[i], 0);
        for (unsigned i = 0; i < sizeof ext_sc / sizeof ext_sc[0]; i++)
            tu_line(li, ext_sc[i], 1);
        // Num Lock: the keypad's digits.
        head("tu-numlock", lay_n[li]);
        for (unsigned sc = 0x47; sc <= 0x53; sc++) {
            UINT vk = MapVirtualKeyExW(sc, MAPVK_VSC_TO_VK_EX, lay_h[li]);
            WCHAR b[8];
            ks_make(N);
            zero(b, sizeof b);
            int rc = ToUnicodeEx(vk, sc, ks_, b, 8, 4, lay_h[li]);
            out(" ");
            out(numx(sc));
            out(":");
            out(numx(vk));
            out("=");
            put_tu(rc, b);
        }
        out("\n");
        head("tu-numpad-vk", lay_n[li]);
        for (UINT vk = VK_NUMPAD0; vk <= VK_DIVIDE; vk++) {
            WCHAR b[8];
            ks_make(0);
            zero(b, sizeof b);
            int rc = ToUnicodeEx(vk, MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, lay_h[li]), ks_, b, 8, 4, lay_h[li]);
            out(" ");
            out(numx(vk));
            out("=");
            put_tu(rc, b);
        }
        out("\n");
        dead_lines(li);
        scan_line(li);
        mvk_lines(li);
        name_lines(li);
    }
    ActivateKeyboardLayout(was, 0);
    // The functions without Ex use the thread's layout; the A forms.
    ActivateKeyboardLayout(lay_h[2], 0);
    RE("mvk-noex-it-vsc-1a", MapVirtualKeyW(0x1A, MAPVK_VSC_TO_VK));
    REX("mvk-noex-it-char-oem1", MapVirtualKeyW(VK_OEM_1, MAPVK_VK_TO_CHAR));
    REX("mvk-a-it-char-oem1", MapVirtualKeyA(VK_OEM_1, MAPVK_VK_TO_CHAR));
    REX("vkscan-noex-it-e8", (unsigned short)VkKeyScanW(0xE8));
    REX("vkscan-a-it-e8", (unsigned short)VkKeyScanA((CHAR)0xE8));
    ActivateKeyboardLayout(was, 0);
    RE("mvk-bad-mode", MapVirtualKeyExW(0x41, 5, lay_h[0]));
    RE("mvk-bad-mode-99", MapVirtualKeyExW(0x41, 99, lay_h[0]));
    REX("mvk-bad-hkl", MapVirtualKeyExW(0x41, MAPVK_VK_TO_VSC, (HKL)0x12345678));
    REX("mvk-null-hkl", MapVirtualKeyExW(0x41, MAPVK_VK_TO_VSC, 0));
    REX("vkscan-bad-hkl", (unsigned short)VkKeyScanExW('a', (HKL)0x12345678));
    {
        WCHAR b[8];
        ks_make(0);
        zero(b, sizeof b);
        SetLastError(0);
        int rc = ToUnicodeEx('A', 0x1E, ks_, b, 8, 4, (HKL)0x12345678);
        head("tu-bad-hkl", "");
        put_tu(rc, b);
        out(" ");
        dec(GetLastError());
        out("\n");
        zero(b, sizeof b);
        rc = ToUnicodeEx('A', 0x1E, ks_, b, 0, 4, lay_h[0]);
        head("tu-zero-buffer", "");
        put_tu(rc, b);
        out("\n");
        rc = ToUnicodeEx('A', 0x1E | 0x8000, ks_, b, 8, 4, lay_h[0]);
        head("tu-keyup", "");
        put_tu(rc, b);
        out("\n");
        rc = ToUnicodeEx(0, 0x1E, ks_, b, 8, 4, lay_h[0]);
        head("tu-vk0", "");
        put_tu(rc, b);
        out("\n");
        rc = ToUnicodeEx(VK_PACKET, 0xE9, ks_, b, 8, 4, lay_h[0]);
        head("tu-vkpacket", "");
        put_tu(rc, b);
        out("\n");
        // ToUnicode (the thread's layout) and ToAscii.
        rc = ToUnicode('A', 0x1E, ks_, b, 8, 0);
        head("tounicode-a", "");
        put_tu(rc, b);
        out("\n");
        WORD w[2] = {0, 0};
        rc = ToAscii('A', 0x1E, ks_, w, 0);
        head("toascii-a", "");
        dec(rc);
        out(" ");
        out(numx(w[0]));
        out("\n");
        ActivateKeyboardLayout(lay_h[2], 0);
        w[0] = 0;
        rc = ToAscii(VK_OEM_1, 0x1A, ks_, w, 0);
        head("toascii-it-e8", "");
        dec(rc);
        out(" ");
        out(numx(w[0]));
        out("\n");
        ks_make(C | A);
        w[0] = 0;
        rc = ToAscii(VK_OEM_1, 0x1A, ks_, w, 0);
        head("toascii-it-altgr-oem1", "");
        dec(rc);
        out(" ");
        out(numx(w[0]));
        out("\n");
        ActivateKeyboardLayout(lay_h[1], 0);
        ks_make(0);
        rc = ToAscii(VK_OEM_7, 0x28, ks_, w, 0);
        int rc2 = ToAscii('E', 0x12, ks_, w, 0);
        head("toascii-usx-dead-e", "");
        dec(rc);
        out(" ");
        dec(rc2);
        out(" ");
        out(numx(w[0]));
        out("\n");
        ActivateKeyboardLayout(was, 0);
    }
    {
        // GetKeyNameText's buffer sizes and the A form.
        WCHAR b[16];
        char ab[16];
        ActivateKeyboardLayout(lay_h[0], 0);
        fill(b, sizeof b, 0x55);
        RK("kn-esc-size-4", GetKeyNameTextW(0x10000, b, 4));
        obs_name("kn-esc-size-4-text", "", b, 4);
        RK("kn-esc-size-1", GetKeyNameTextW(0x10000, b, 1));
        RK("kn-esc-size-0", GetKeyNameTextW(0x10000, b, 0));
        RK("kn-zero", GetKeyNameTextW(0, b, 16));
        RK("kn-ff", GetKeyNameTextW(0xFF0000, b, 16));
        ActivateKeyboardLayout(lay_h[2], 0);
        zero(ab, sizeof ab);
        RK("kn-a-it-1a", GetKeyNameTextA(0x1A0000, ab, 16));
        obs_bytes("kn-a-it-1a-bytes", "", ab, 4);
        ActivateKeyboardLayout(was, 0);
    }
}

// ------------------------------------------------------------ translate

static HWND tw_;

/// TranslateMessage on a built message, the queue drained after.
static void tm_case(const char *name, int st, UINT msg, WPARAM wp, LPARAM lp) {
    ks_apply(st);
    MSG m = mkmsg(tw_, msg, wp, lp);
    tr_clear();
    SetLastError(12345);
    BOOL r = TranslateMessage(&m);
    DWORD e = GetLastError();
    drain();
    head("tm", name);
    dec(r);
    out(" ");
    dec(e);
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void family_translate(void) {
    tags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    tw_ = make_msgonly_w("A");
    drain();
    tm_case("a", 0, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-shift", S, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-caps", K, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-caps-shift", K | S, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-ctrl", C, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-ctrl-shift", C | S, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-up", 0, WM_KEYUP, 'A', 0xC01E0001);
    tm_case("a-alt-sys", A, WM_SYSKEYDOWN, 'A', 0x201E0001);
    tm_case("a-alt-sys-nostate", 0, WM_SYSKEYDOWN, 'A', 0x201E0001);
    tm_case("a-alt-key", A, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("a-sysup", A, WM_SYSKEYUP, 'A', 0xE01E0001);
    tm_case("a-repeat", 0, WM_KEYDOWN, 'A', 0x401E0003);
    tm_case("a-lparam-garbage", 0, WM_KEYDOWN, 'A', 0x7FFFFFFF);
    tm_case("a-lparam-high", 0, WM_KEYDOWN, 'A', (LPARAM)0x12340000001E0001ULL);
    tm_case("a-wparam-high", 0, WM_KEYDOWN, 0x10041, 0x001E0001);
    tm_case("a-noscan", 0, WM_KEYDOWN, 'A', 1);
    tm_case("a-wrongscan", 0, WM_KEYDOWN, 'A', 0x00300001);
    tm_case("return", 0, WM_KEYDOWN, VK_RETURN, 0x001C0001);
    tm_case("return-ctrl", C, WM_KEYDOWN, VK_RETURN, 0x001C0001);
    tm_case("back", 0, WM_KEYDOWN, VK_BACK, 0x000E0001);
    tm_case("back-ctrl", C, WM_KEYDOWN, VK_BACK, 0x000E0001);
    tm_case("escape", 0, WM_KEYDOWN, VK_ESCAPE, 0x00010001);
    tm_case("tab", 0, WM_KEYDOWN, VK_TAB, 0x000F0001);
    tm_case("tab-shift", S, WM_KEYDOWN, VK_TAB, 0x000F0001);
    tm_case("space", 0, WM_KEYDOWN, VK_SPACE, 0x00390001);
    tm_case("space-ctrl", C, WM_KEYDOWN, VK_SPACE, 0x00390001);
    tm_case("f1", 0, WM_KEYDOWN, VK_F1, 0x003B0001);
    tm_case("left-ext", 0, WM_KEYDOWN, VK_LEFT, 0x014B0001);
    tm_case("delete-ext", 0, WM_KEYDOWN, VK_DELETE, 0x01530001);
    tm_case("numpad5-numlock", N, WM_KEYDOWN, VK_NUMPAD5, 0x004C0001);
    tm_case("clear-nonumlock", 0, WM_KEYDOWN, VK_CLEAR, 0x004C0001);
    tm_case("decimal", N, WM_KEYDOWN, VK_DECIMAL, 0x00530001);
    tm_case("divide-ext", 0, WM_KEYDOWN, VK_DIVIDE, 0x01350001);
    tm_case("multiply", 0, WM_KEYDOWN, VK_MULTIPLY, 0x00370001);
    tm_case("numenter-ext", 0, WM_KEYDOWN, VK_RETURN, 0x011C0001);
    tm_case("ctrl-2-shift", C | S, WM_KEYDOWN, '2', 0x00030001);
    tm_case("ctrl-6-shift", C | S, WM_KEYDOWN, '6', 0x00070001);
    tm_case("ctrl-oem4", C, WM_KEYDOWN, VK_OEM_4, 0x001A0001);
    tm_case("ctrl-oem5", C, WM_KEYDOWN, VK_OEM_5, 0x002B0001);
    tm_case("ctrl-minus-shift", C | S, WM_KEYDOWN, VK_OEM_MINUS, 0x000C0001);
    tm_case("shift-key", S, WM_KEYDOWN, VK_SHIFT, 0x002A0001);
    tm_case("alt-key", A, WM_SYSKEYDOWN, VK_MENU, 0x20380001);
    tm_case("vkpacket-wphigh", 0, WM_KEYDOWN, VK_PACKET | (0xE9 << 16), 0x00000001);
    tm_case("vkpacket-lphigh", 0, WM_KEYDOWN, VK_PACKET, 0x00E90001);
    tm_case("vkpacket-surrogate", 0, WM_KEYDOWN, VK_PACKET | (0xD83D << 16), 0x00000001);
    tm_case("vkpacket-up", 0, WM_KEYUP, VK_PACKET | (0xE9 << 16), 0xC0000001);
    tm_case("vk-ff", 0, WM_KEYDOWN, 0xFF, 0x00000001);
    tm_case("vk-0", 0, WM_KEYDOWN, 0, 0x001E0001);
    tm_case("non-key-user", 0, WM_USER, 'A', 0x001E0001);
    tm_case("non-key-char", 0, WM_CHAR, 'a', 0x001E0001);
    tm_case("non-key-0x108", 0, 0x108, 'A', 0x001E0001);
    tm_case("non-key-ime-keydown", 0, WM_IME_KEYDOWN, 'A', 0x001E0001);
    {
        // A message for no window: posted as a thread message?
        ks_apply(0);
        MSG m = mkmsg(0, WM_KEYDOWN, 'A', 0x001E0001);
        tr_clear();
        RK("tm-nowindow", TranslateMessage(&m));
        drain();
        obs_trace("tm-nowindow-trace", "");
        // A window of another thread is not checked against the caller.
        m = mkmsg((HWND)0x12345678, WM_KEYDOWN, 'A', 0x001E0001);
        RK("tm-badwindow", TranslateMessage(&m));
        drain();
        obs_trace("tm-badwindow-trace", "");
        __try {
            SetLastError(12345);
            BOOL r = TranslateMessage(0);
            obs2("tm-null", "", r, GetLastError());
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("tm-null-exception", "", GetExceptionCode());
        }
    }
    // Dead keys through TranslateMessage (US-International).
    ActivateKeyboardLayout(lay_h[1], 0);
    tm_case("usx-dead-quote", 0, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-then-e", 0, WM_KEYDOWN, 'E', 0x00120001);
    tm_case("usx-dead-quote-2", 0, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-then-space", 0, WM_KEYDOWN, VK_SPACE, 0x00390001);
    tm_case("usx-dead-quote-3", 0, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-then-x", 0, WM_KEYDOWN, 'X', 0x002D0001);
    tm_case("usx-dead-quote-4", 0, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-then-quote", 0, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-dead-dquote", S, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-then-shift-u", S, WM_KEYDOWN, 'U', 0x00160001);
    tm_case("usx-dead-grave", 0, WM_KEYDOWN, VK_OEM_3, 0x00290001);
    tm_case("usx-then-keyup", 0, WM_KEYUP, VK_OEM_3, 0xC0290001);
    tm_case("usx-then-shift", S, WM_KEYDOWN, VK_SHIFT, 0x002A0001);
    tm_case("usx-then-a", 0, WM_KEYDOWN, 'A', 0x001E0001);
    tm_case("usx-dead-tilde", S, WM_KEYDOWN, VK_OEM_3, 0x00290001);
    tm_case("usx-then-left", 0, WM_KEYDOWN, VK_LEFT, 0x014B0001);
    tm_case("usx-then-n", 0, WM_KEYDOWN, 'N', 0x00310001);
    tm_case("usx-dead-caret", S, WM_KEYDOWN, '6', 0x00070001);
    tm_case("usx-then-return", 0, WM_KEYDOWN, VK_RETURN, 0x001C0001);
    tm_case("usx-dead-alt-sys", A, WM_SYSKEYDOWN, VK_OEM_7, 0x20280001);
    tm_case("usx-then-alt-e-sys", A, WM_SYSKEYDOWN, 'E', 0x20120001);
    tm_case("usx-altgr-e", C | A, WM_KEYDOWN, 'E', 0x00120001);
    tm_case("usx-altgr-1", C | A, WM_KEYDOWN, '1', 0x00020001);
    tm_case("usx-altgr-dead", C | A, WM_KEYDOWN, VK_OEM_7, 0x00280001);
    tm_case("usx-then-e-2", 0, WM_KEYDOWN, 'E', 0x00120001);
    // Italian: AltGr.
    ActivateKeyboardLayout(lay_h[2], 0);
    tm_case("it-oem1", 0, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    tm_case("it-oem1-shift", S, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    tm_case("it-oem1-altgr", C | A, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    tm_case("it-oem1-altgr-shift", S | C | A, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    tm_case("it-oem1-altgr-sys", C | A, WM_SYSKEYDOWN, VK_OEM_1, 0x201A0001);
    tm_case("it-e-altgr", C | A, WM_KEYDOWN, 'E', 0x00120001);
    tm_case("it-oem1-ctrl", C, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    tm_case("it-oem102", 0, WM_KEYDOWN, VK_OEM_102, 0x00560001);
    ActivateKeyboardLayout(was, 0);
    ks_apply(0);
    DestroyWindow(tw_);
    tr_clear();
}

// ------------------------------------------------------------ defproc

static void dp_case(const char *name, HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    tr_clear();
    SetLastError(12345);
    LRESULT r = DefWindowProcW(h, msg, wp, lp);
    DWORD e = GetLastError();
    pump_w(50);
    head("dp", name);
    out(numx((unsigned long long)r));
    out(" ");
    dec(e);
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void family_defproc(void) {
    tags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    HWND a = make_w("A", WS_OVERLAPPEDWINDOW);
    ShowWindow(a, SW_SHOW);
    SetFocus(a);
    pump_w(200);
    tr_clear();
    ks_apply(0);
    dp_case("sysdown-f4-alt", a, WM_SYSKEYDOWN, VK_F4, 0x203E0001);
    dp_case("sysdown-f4-noalt", a, WM_SYSKEYDOWN, VK_F4, 0x003E0001);
    dp_case("keydown-f4", a, WM_KEYDOWN, VK_F4, 0x003E0001);
    dp_case("sysup-f10", a, WM_SYSKEYUP, VK_F10, 0xC0440001);
    dp_case("sysdown-f10", a, WM_SYSKEYDOWN, VK_F10, 0x00440001);
    dp_case("keyup-f10", a, WM_KEYUP, VK_F10, 0xC0440001);
    dp_case("alt-tap-down", a, WM_SYSKEYDOWN, VK_MENU, 0x20380001);
    dp_case("alt-tap-up", a, WM_SYSKEYUP, VK_MENU, 0xC0380001);
    dp_case("alt-f-down", a, WM_SYSKEYDOWN, VK_MENU, 0x20380001);
    dp_case("alt-f-f", a, WM_SYSKEYDOWN, 'F', 0x20210001);
    dp_case("alt-f-up", a, WM_SYSKEYUP, VK_MENU, 0xC0380001);
    dp_case("syschar-f", a, WM_SYSCHAR, 'f', 0x20210001);
    dp_case("syschar-space", a, WM_SYSCHAR, ' ', 0x20390001);
    dp_case("syschar-noalt", a, WM_SYSCHAR, 'f', 0x00210001);
    dp_case("sysdown-space", a, WM_SYSKEYDOWN, VK_SPACE, 0x20390001);
    dp_case("sysdown-escape", a, WM_SYSKEYDOWN, VK_ESCAPE, 0x20010001);
    dp_case("sysdown-tab", a, WM_SYSKEYDOWN, VK_TAB, 0x200F0001);
    dp_case("keydown-escape", a, WM_KEYDOWN, VK_ESCAPE, 0x00010001);
    dp_case("keydown-f1", a, WM_KEYDOWN, VK_F1, 0x003B0001);
    dp_case("keyup-apps", a, WM_KEYUP, VK_APPS, 0xC15D0001);
    ks_apply(S);
    dp_case("sysup-f10-shift", a, WM_SYSKEYUP, VK_F10, 0xC0440001);
    dp_case("keyup-f10-shift", a, WM_KEYUP, VK_F10, 0xC0440001);
    ks_apply(0);
    dp_case("char-a", a, WM_CHAR, 'a', 0x001E0001);
    dp_case("deadchar", a, WM_DEADCHAR, '\'', 0x00280001);
    dp_case("sysdeadchar", a, WM_SYSDEADCHAR, '\'', 0x20280001);
    dp_case("unichar-nochar", a, WM_UNICHAR, UNICODE_NOCHAR, 0);
    dp_case("unichar-e9", a, WM_UNICHAR, 0xE9, 0);
    dp_case("unichar-1f600", a, WM_UNICHAR, 0x1F600, 0);
    dp_case("imechar-3042", a, WM_IME_CHAR, 0x3042, 1);
    dp_case("imechar-surrogate", a, WM_IME_CHAR, 0xD83D, 1);
    dp_case("imekeydown-a", a, WM_IME_KEYDOWN, 'A', 0x001E0001);
    dp_case("imekeyup-a", a, WM_IME_KEYUP, 'A', 0xC01E0001);
    dp_case("imecomp-result", a, WM_IME_COMPOSITION, 0, GCS_RESULTSTR);
    dp_case("imecomp-comp", a, WM_IME_COMPOSITION, 0x3042, GCS_COMPSTR);
    dp_case("imestart", a, WM_IME_STARTCOMPOSITION, 0, 0);
    dp_case("imeend", a, WM_IME_ENDCOMPOSITION, 0, 0);
    dp_case("imesetctx-1", a, WM_IME_SETCONTEXT, 1, ISC_SHOWUIALL);
    dp_case("imesetctx-0", a, WM_IME_SETCONTEXT, 0, ISC_SHOWUIALL);
    dp_case("imenotify-open", a, WM_IME_NOTIFY, IMN_OPENSTATUSWINDOW, 0);
    dp_case("imenotify-setcompwin", a, WM_IME_NOTIFY, IMN_SETCOMPOSITIONWINDOW, 0);
    dp_case("imerequest-compwin", a, WM_IME_REQUEST, IMR_COMPOSITIONWINDOW, 0);
    dp_case("imerequest-querycharpos", a, WM_IME_REQUEST, IMR_QUERYCHARPOSITION, 0);
    dp_case("imeselect", a, WM_IME_SELECT, 1, (LPARAM)GetKeyboardLayout(0));
    dp_case("imecontrol", a, WM_IME_CONTROL, 0x0005 /* IMC_GETOPENSTATUS */, 0);
    dp_case("ilcreq", a, WM_INPUTLANGCHANGEREQUEST, 0, (LPARAM)lay_h[2]);
    pump_w(100);
    obs_hex("dp-ilcreq-layout-after", "", (unsigned long long)GetKeyboardLayout(0));
    ActivateKeyboardLayout(lay_h[0], 0);
    pump_w(100);
    dp_case("ilc", a, WM_INPUTLANGCHANGE, 0, (LPARAM)lay_h[2]);
    // A window with a menu bar: Alt and the mnemonics.
    HMENU bar = CreateMenu();
    HMENU file = CreatePopupMenu();
    AppendMenuW(file, MF_STRING, 100, L"&Open");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)file, L"&File");
    AppendMenuW(bar, MF_STRING, 101, L"&Edit");
    SetMenu(a, bar);
    pump_w(50);
    dp_case("menu-alt-tap-down", a, WM_SYSKEYDOWN, VK_MENU, 0x20380001);
    dp_case("menu-alt-tap-up", a, WM_SYSKEYUP, VK_MENU, 0xC0380001);
    dp_case("menu-syschar-f", a, WM_SYSCHAR, 'f', 0x20210001);
    dp_case("menu-syschar-x", a, WM_SYSCHAR, 'x', 0x202D0001);
    dp_case("menu-sysup-f10", a, WM_SYSKEYUP, VK_F10, 0xC0440001);
    dp_case("menu-menuchar", a, WM_MENUCHAR, 'q' | MF_POPUP << 16, (LPARAM)bar);
    SetMenu(a, 0);
    DestroyMenu(bar);
    DestroyWindow(a);
    ActivateKeyboardLayout(was, 0);
    pump_w(50);
    tr_clear();
}

// ------------------------------------------------------------ keystate

static volatile LONG ks_step_;
static SHORT ks_other_[8];
static DWORD WINAPI keystate_thread(void *p) {
    (void)p;
    MSG m;
    PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    ks_other_[0] = GetKeyState(VK_SHIFT);
    InterlockedExchange(&ks_step_, 1);
    while (InterlockedCompareExchange(&ks_step_, 0, 0) != 2)
        Sleep(5);
    ks_other_[1] = GetKeyState(VK_SHIFT);
    // Its own SetKeyboardState while attached.
    BYTE k[256];
    zero(k, sizeof k);
    k[VK_CONTROL] = 0x80;
    SetKeyboardState(k);
    ks_other_[2] = GetKeyState(VK_CONTROL);
    InterlockedExchange(&ks_step_, 3);
    while (InterlockedCompareExchange(&ks_step_, 0, 0) != 4)
        Sleep(5);
    ks_other_[3] = GetKeyState(VK_SHIFT);
    ks_other_[4] = GetKeyState(VK_CONTROL);
    InterlockedExchange(&ks_step_, 5);
    return 0;
}

static void obs_keys_nonzero(const char *a) {
    BYTE k[256];
    zero(k, sizeof k);
    SetLastError(0);
    BOOL ok = GetKeyboardState(k);
    head(a, "");
    dec(ok);
    out(" ");
    dec(GetLastError());
    for (int i = 0; i < 256; i++)
        if (k[i]) {
            out(" ");
            out(numx(i));
            out(":");
            out(numx(k[i]));
        }
    out("\n");
}

static void family_keystate(void) {
    tags_reset();
    register_classes();
    obs_keys_nonzero("ks-initial");
    obs("ks-shift-initial", "", GetKeyState(VK_SHIFT));
    obs("ks-async-shift-initial", "", GetAsyncKeyState(VK_SHIFT));
    obs("ks-numlock-initial", "", GetKeyState(VK_NUMLOCK));
    obs("ks-lbutton-initial", "", GetKeyState(VK_LBUTTON));
    obs("ks-async-lbutton-initial", "", GetAsyncKeyState(VK_LBUTTON));
    BYTE k[256];
    zero(k, sizeof k);
    k[VK_SHIFT] = 0x80;
    k[VK_CAPITAL] = 0x01;
    k['Q'] = 0x81;
    k[VK_LBUTTON] = 0x80;
    k[0] = 0x80;
    k[0xFF] = 0x80;
    RK("ks-set", SetKeyboardState(k));
    obs("ks-shift", "", GetKeyState(VK_SHIFT));
    obs("ks-lshift", "", GetKeyState(VK_LSHIFT));
    obs("ks-capital", "", GetKeyState(VK_CAPITAL));
    obs("ks-q", "", GetKeyState('Q'));
    obs("ks-lbutton", "", GetKeyState(VK_LBUTTON));
    obs("ks-0", "", GetKeyState(0));
    obs("ks-ff", "", GetKeyState(0xFF));
    obs("ks-100", "", GetKeyState(0x100));
    obs("ks-110", "", GetKeyState(0x110));
    obs("ks-minus1", "", GetKeyState(-1));
    obs("ks-async-shift", "", GetAsyncKeyState(VK_SHIFT));
    obs("ks-async-q", "", GetAsyncKeyState('Q'));
    obs("ks-async-0", "", GetAsyncKeyState(0));
    obs("ks-async-100", "", GetAsyncKeyState(0x100));
    obs("ks-async-minus1", "", GetAsyncKeyState(-1));
    obs_keys_nonzero("ks-after-set");
    // Another thread, then attached.
    InterlockedExchange(&ks_step_, 0);
    DWORD tid = 0;
    HANDLE th = CreateThread(0, 0, keystate_thread, 0, 0, &tid);
    while (InterlockedCompareExchange(&ks_step_, 0, 0) != 1)
        Sleep(5);
    RK("ks-attach", AttachThreadInput(tid, GetCurrentThreadId(), TRUE));
    InterlockedExchange(&ks_step_, 2);
    while (InterlockedCompareExchange(&ks_step_, 0, 0) != 3)
        Sleep(5);
    obs("ks-own-ctrl-after-other-set", "", GetKeyState(VK_CONTROL));
    obs("ks-own-shift-after-other-set", "", GetKeyState(VK_SHIFT));
    RK("ks-detach", AttachThreadInput(tid, GetCurrentThreadId(), FALSE));
    InterlockedExchange(&ks_step_, 4);
    while (InterlockedCompareExchange(&ks_step_, 0, 0) != 5)
        Sleep(5);
    WaitForSingleObject(th, 5000);
    CloseHandle(th);
    obs("ks-other-before-attach", "", ks_other_[0]);
    obs("ks-other-attached", "", ks_other_[1]);
    obs("ks-other-own-set-ctrl", "", ks_other_[2]);
    obs("ks-other-after-detach-shift", "", ks_other_[3]);
    obs("ks-other-after-detach-ctrl", "", ks_other_[4]);
    obs("ks-own-ctrl-after-detach", "", GetKeyState(VK_CONTROL));
    // Posted and sent key messages do not move the key state?
    zero(k, sizeof k);
    SetKeyboardState(k);
    HWND a = make_msgonly_w("A");
    PostMessageW(a, WM_KEYDOWN, VK_SHIFT, 0x002A0001);
    PostMessageW(a, WM_KEYDOWN, 'R', 0x00130001);
    MSG m;
    obs("ks-posted-before-get", "", GetKeyState('R'));
    int got = 0;
    while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
        got++;
        DispatchMessageW(&m);
    }
    obs("ks-posted-got", "", got);
    obs("ks-posted-shift-after", "", GetKeyState(VK_SHIFT));
    obs("ks-posted-r-after", "", GetKeyState('R'));
    SendMessageW(a, WM_KEYDOWN, 'R', 0x00130001);
    obs("ks-sent-r-after", "", GetKeyState('R'));
    __try {
        SetLastError(12345);
        BOOL r = GetKeyboardState(0);
        obs2("ks-get-null", "", r, GetLastError());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("ks-get-null-exception", "", GetExceptionCode());
    }
    __try {
        SetLastError(12345);
        BOOL r = SetKeyboardState(0);
        obs2("ks-set-null", "", r, GetLastError());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("ks-set-null-exception", "", GetExceptionCode());
    }
    __try {
        SetLastError(12345);
        BOOL r = GetKeyboardState((BYTE *)1);
        obs2("ks-get-bad", "", r, GetLastError());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("ks-get-bad-exception", "", GetExceptionCode());
    }
    zero(k, sizeof k);
    SetKeyboardState(k);
    DestroyWindow(a);
    tr_clear();
}

// ------------------------------------------------------------ accel

static void ta_case(const char *name, HWND h, HACCEL t, int st, HWND target, UINT msg, WPARAM wp, LPARAM lp, int ansi) {
    ks_apply(st);
    MSG m = mkmsg(target, msg, wp, lp);
    tr_clear();
    SetLastError(12345);
    int r = ansi ? TranslateAcceleratorA(h, t, &m) : TranslateAcceleratorW(h, t, &m);
    DWORD e = GetLastError();
    pump_w(30);
    head("ta", name);
    dec(r);
    out(" ");
    dec(e);
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void obs_accels(const char *a, HACCEL t, int ansi) {
    ACCEL e[16];
    zero(e, sizeof e);
    SetLastError(0);
    int n = ansi ? CopyAcceleratorTableA(t, e, 16) : CopyAcceleratorTableW(t, e, 16);
    head(a, "");
    dec(n);
    out(" ");
    dec(GetLastError());
    for (int i = 0; i < n && i < 16; i++) {
        out(" ");
        out(numx(e[i].fVirt));
        out(",");
        out(numx(e[i].key));
        out(",");
        out(numx(e[i].cmd));
    }
    out("\n");
}

static void family_accel(void) {
    tags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    HWND a = make_w("A", WS_OVERLAPPEDWINDOW);
    HWND b = make_w("B", WS_OVERLAPPEDWINDOW);
    HMENU bar = CreateMenu();
    HMENU file = CreatePopupMenu();
    AppendMenuW(file, MF_STRING, 100, L"&Save\tCtrl+S");
    AppendMenuW(file, MF_STRING | MF_GRAYED, 104, L"&Disabled\tCtrl+D");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)file, L"&File");
    AppendMenuW(bar, MF_STRING, 109, L"&Top");
    SetMenu(a, bar);
    ShowWindow(a, SW_SHOW);
    SetFocus(a);
    pump_w(200);
    tr_clear();
    ACCEL t[12];
    zero(t, sizeof t);
    t[0].fVirt = FVIRTKEY | FCONTROL, t[0].key = 'S', t[0].cmd = 100;
    t[1].fVirt = FVIRTKEY, t[1].key = VK_F5, t[1].cmd = 101;
    t[2].fVirt = 0, t[2].key = 'a', t[2].cmd = 102;
    t[3].fVirt = FVIRTKEY | FALT, t[3].key = 'X', t[3].cmd = 103;
    t[4].fVirt = FVIRTKEY | FCONTROL, t[4].key = 'D', t[4].cmd = 104;
    t[5].fVirt = FVIRTKEY | FSHIFT, t[5].key = VK_INSERT, t[5].cmd = 105;
    t[6].fVirt = FVIRTKEY | FCONTROL | FNOINVERT, t[6].key = 'N', t[6].cmd = 106;
    t[7].fVirt = FVIRTKEY | FALT, t[7].key = VK_F4, t[7].cmd = SC_CLOSE;
    t[8].fVirt = FVIRTKEY, t[8].key = VK_F5, t[8].cmd = 108;
    t[9].fVirt = FVIRTKEY | FCONTROL, t[9].key = 'T', t[9].cmd = 109;
    t[10].fVirt = 0x40 | FVIRTKEY, t[10].key = VK_F6, t[10].cmd = 110;
    t[11].fVirt = FCONTROL, t[11].key = 'b', t[11].cmd = 111;
    SetLastError(0);
    HACCEL h = CreateAcceleratorTableW(t, 12);
    obs2("acc-create", "", h != 0, GetLastError());
    RK("acc-count", CopyAcceleratorTableW(h, 0, 0));
    obs_accels("acc-copy", h, 0);
    obs_accels("acc-copy-a", h, 1);
    {
        ACCEL e[3];
        zero(e, sizeof e);
        RK("acc-copy-3", CopyAcceleratorTableW(h, e, 3));
        RK("acc-copy-0-buffer", CopyAcceleratorTableW(h, e, 0));
    }
    ta_case("ctrl-s", a, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("s", a, h, 0, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("ctrl-shift-s", a, h, C | S, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("ctrl-s-up", a, h, C, a, WM_KEYUP, 'S', 0xC01F0001, 0);
    ta_case("ctrl-s-sys", a, h, C | A, a, WM_SYSKEYDOWN, 'S', 0x201F0001, 0);
    ta_case("f5", a, h, 0, a, WM_KEYDOWN, VK_F5, 0x003F0001, 0);
    ta_case("f5-repeat", a, h, 0, a, WM_KEYDOWN, VK_F5, 0x403F0001, 0);
    ta_case("char-a", a, h, 0, a, WM_CHAR, 'a', 0x001E0001, 0);
    ta_case("char-A", a, h, 0, a, WM_CHAR, 'A', 0x001E0001, 0);
    ta_case("key-a-for-ascii", a, h, 0, a, WM_KEYDOWN, 'A', 0x001E0001, 0);
    ta_case("syschar-a", a, h, A, a, WM_SYSCHAR, 'a', 0x201E0001, 0);
    ta_case("alt-x-sys", a, h, A, a, WM_SYSKEYDOWN, 'X', 0x202D0001, 0);
    ta_case("alt-x-key", a, h, A, a, WM_KEYDOWN, 'X', 0x002D0001, 0);
    ta_case("alt-x-sys-nostate", a, h, 0, a, WM_SYSKEYDOWN, 'X', 0x202D0001, 0);
    ta_case("ctrl-d-disabled", a, h, C, a, WM_KEYDOWN, 'D', 0x00200001, 0);
    ta_case("shift-insert", a, h, S, a, WM_KEYDOWN, VK_INSERT, 0x01520001, 0);
    ta_case("ctrl-n-noinvert", a, h, C, a, WM_KEYDOWN, 'N', 0x00310001, 0);
    ta_case("alt-f4-sc-close", a, h, A, a, WM_SYSKEYDOWN, VK_F4, 0x203E0001, 0);
    ta_case("ctrl-t-top-item", a, h, C, a, WM_KEYDOWN, 'T', 0x00140001, 0);
    ta_case("f6-flag40", a, h, 0, a, WM_KEYDOWN, VK_F6, 0x00400001, 0);
    ta_case("ctrl-char-b", a, h, C, a, WM_CHAR, 2, 0x00300001, 0);
    ta_case("ctrl-char-b-lower", a, h, C, a, WM_CHAR, 'b', 0x00300001, 0);
    ta_case("msg-for-b", a, h, C, b, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("window-b-no-menu", b, h, C, b, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("a-char-a", a, h, 0, a, WM_CHAR, 'a', 0x001E0001, 1);
    ta_case("a-ctrl-s", a, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 1);
    ta_case("null-window", 0, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("bad-window", (HWND)0x12345678, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("null-table", a, 0, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ta_case("bad-table", a, (HACCEL)0x12345678, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    {
        __try {
            SetLastError(12345);
            int r = TranslateAcceleratorW(a, h, 0);
            obs2("ta-null-msg", "", r, GetLastError());
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("ta-null-msg-exception", "", GetExceptionCode());
        }
    }
    // The window minimized, then disabled.
    ShowWindow(a, SW_MINIMIZE);
    pump_w(100);
    tr_clear();
    ta_case("minimized-ctrl-s", a, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    ShowWindow(a, SW_RESTORE);
    pump_w(100);
    tr_clear();
    UF(EnableWindow)(a, FALSE);
    ta_case("disabled-ctrl-s", a, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    UF(EnableWindow)(a, TRUE);
    // A captured window.
    UF(SetCapture)(a);
    ta_case("captured-ctrl-s", a, h, C, a, WM_KEYDOWN, 'S', 0x001F0001, 0);
    UF(ReleaseCapture)();
    pump_w(30);
    tr_clear();
    RK("acc-destroy", DestroyAcceleratorTable(h));
    RK("acc-destroy-again", DestroyAcceleratorTable(h));
    RK("acc-destroy-null", DestroyAcceleratorTable(0));
    RK("acc-copy-destroyed", CopyAcceleratorTableW(h, 0, 0));
    REX("acc-create-0", (unsigned long long)(CreateAcceleratorTableW(t, 0) != 0));
    RK("acc-create-negative", CreateAcceleratorTableW(t, -1) != 0);
    __try {
        SetLastError(12345);
        HACCEL z = CreateAcceleratorTableW(0, 1);
        obs2("acc-create-null", "", z != 0, GetLastError());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("acc-create-null-exception", "", GetExceptionCode());
    }
    // The ANSI table: a non-ASCII key goes through the code page.
    {
        ACCEL ta[2];
        zero(ta, sizeof ta);
        ta[0].fVirt = 0, ta[0].key = 0xE9, ta[0].cmd = 120;
        ta[1].fVirt = FVIRTKEY, ta[1].key = 0xE9, ta[1].cmd = 121;
        HACCEL ha = CreateAcceleratorTableA(ta, 2);
        obs("acc-create-a", "", ha != 0);
        obs_accels("acc-a-copy-w", ha, 0);
        obs_accels("acc-a-copy-a", ha, 1);
        ta_case("a-table-char-e9-w", a, ha, 0, a, WM_CHAR, 0xE9, 0x00010001, 0);
        ta_case("a-table-char-e9-a", a, ha, 0, a, WM_CHAR, 0xE9, 0x00010001, 1);
        DestroyAcceleratorTable(ha);
        HACCEL hw = CreateAcceleratorTableW(ta, 2);
        obs_accels("acc-w-copy-a", hw, 1);
        ta_case("w-table-char-e9-w", a, hw, 0, a, WM_CHAR, 0xE9, 0x00010001, 0);
        DestroyAcceleratorTable(hw);
    }
    // Resources the probe does not have.
    REX("acc-load-missing", (unsigned long long)(LoadAcceleratorsW(inst, MAKEINTRESOURCEW(1)) != 0));
    REX("acc-load-missing-name", (unsigned long long)(LoadAcceleratorsW(inst, L"NOPE") != 0));
    REX("acc-load-a-missing", (unsigned long long)(LoadAcceleratorsA(inst, MAKEINTRESOURCEA(1)) != 0));
    REX("acc-load-null-module", (unsigned long long)(LoadAcceleratorsW(0, MAKEINTRESOURCEW(1)) != 0));
    ks_apply(0);
    SetMenu(a, 0);
    DestroyMenu(bar);
    DestroyWindow(a);
    DestroyWindow(b);
    ActivateKeyboardLayout(was, 0);
    pump_w(50);
    tr_clear();
}

// ------------------------------------------------------------ imm

static void obs_ictx(const char *a, HIMC c) {
    ictx_t *p = (ictx_t *)ImmLockIMC(c);
    head(a, "");
    if (!p) {
        out("null ");
        dec(GetLastError());
        out("\n");
        return;
    }
    out("hwnd=");
    out(wtag(p->hWnd));
    out(" open=");
    dec(p->fOpen);
    out(" status=");
    dec(p->ptStatusWndPos.x);
    out(",");
    dec(p->ptStatusWndPos.y);
    out(" conv=");
    out(numx(p->fdwConversion));
    out(" sent=");
    out(numx(p->fdwSentence));
    out(" font-h=");
    dec(p->lfFont.lfHeight);
    out(" font=");
    put_name(p->lfFont.lfFaceName, wlen(p->lfFont.lfFaceName) < 32 ? wlen(p->lfFont.lfFaceName) : 0);
    out(" comp=");
    out(numx(p->cfCompForm.dwStyle));
    out(",");
    dec(p->cfCompForm.ptCurrentPos.x);
    out(",");
    dec(p->cfCompForm.ptCurrentPos.y);
    out(" cand0=");
    out(numx(p->cfCandForm[0].dwIndex));
    out(",");
    out(numx(p->cfCandForm[0].dwStyle));
    out(" compstr=");
    dec(p->hCompStr != 0);
    out(" candinfo=");
    dec(p->hCandInfo != 0);
    out(" guide=");
    dec(p->hGuideLine != 0);
    out(" private=");
    dec(p->hPrivate != 0);
    out(" msgs=");
    dec(p->dwNumMsgBuf);
    out(" init=");
    out(numx(p->fdwInit));
    out(" locks=");
    dec(ImmGetIMCLockCount(c));
    out("\n");
    ImmUnlockIMC(c);
}

static void imm_trace(const char *name) {
    pump_w(30);
    obs_trace(name, "");
}

static HIMC other_ctx_;
static HWND other_wnd_;
static DWORD WINAPI imm_thread(void *p) {
    other_wnd_ = make_msgonly_w("O");
    other_ctx_ = ImmGetContext(other_wnd_);
    SetEvent((HANDLE)p);
    MSG m;
    while (GetMessageW(&m, 0, 0, 0) > 0)
        DispatchMessageW(&m);
    return 0;
}

static void family_imm(void) {
    tags_reset();
    register_classes();
    HKL kl = GetKeyboardLayout(0);
    HWND a = make_w("A", WS_OVERLAPPEDWINDOW);
    HWND b = make_w("B", WS_OVERLAPPEDWINDOW);
    ShowWindow(a, SW_SHOW);
    SetFocus(a);
    pump_w(200);
    tr_clear();
    HWND d = ImmGetDefaultIMEWnd(a);
    ime_wnd = d;
    obs_s("imm-default-wnd", "", d ? "nonzero" : "zero");
    if (d) {
        WCHAR n[64];
        int k = GetClassNameW(d, n, 64);
        obs_name("imm-default-wnd-class", "", n, k > 0 ? (unsigned)k : 0);
        k = GetWindowTextW(d, n, 64);
        obs_name("imm-default-wnd-text", "", n, k > 0 ? (unsigned)k : 0);
        obs("imm-default-wnd-same-thread", "", GetWindowThreadProcessId(d, 0) == GetCurrentThreadId());
        obs_s("imm-default-wnd-owner", "", wtag(GetWindow(d, GW_OWNER)));
        obs_s("imm-default-wnd-parent", "", wtag(GetParent(d)));
        obs("imm-default-wnd-visible", "", IsWindowVisible(d));
        obs_s("imm-default-wnd-of-b", "", ImmGetDefaultIMEWnd(b) == d ? "same" : "other");
    }
    REX("imm-default-wnd-null", (unsigned long long)(ImmGetDefaultIMEWnd(0) != 0));
    RK("imm-isime", ImmIsIME(kl));
    RK("imm-isime-bad", ImmIsIME((HKL)0x12345678));
    static const DWORD props[] = {IGP_GETIMEVERSION, IGP_PROPERTY, IGP_CONVERSION, IGP_SENTENCE, IGP_UI, IGP_SETCOMPSTR, IGP_SELECT, 0x1C, 99};
    head("imm-property", "");
    for (unsigned i = 0; i < sizeof props / sizeof props[0]; i++) {
        SetLastError(0);
        DWORD v = ImmGetProperty(kl, props[i]);
        out(" ");
        out(numx(props[i]));
        out(":");
        out(numx(v));
        out("/");
        dec(GetLastError());
    }
    out("\n");
    {
        char fn[MAX_PATH];
        zero(fn, 16);
        RK("imm-imefilename", ImmGetIMEFileNameA(kl, fn, MAX_PATH));
        RK("imm-escape-query", ImmEscapeW(kl, 0, IME_ESC_QUERY_SUPPORT, &(UINT){IME_ESC_IME_NAME}));
    }
    SetLastError(0);
    HIMC c = ImmGetContext(a);
    obs2("imm-getcontext", "", c != 0, GetLastError());
    imm_trace("imm-getcontext-trace");
    HIMC c2 = ImmGetContext(a);
    obs_s("imm-getcontext-again", "", c2 == c ? "same" : "other");
    HIMC cb = ImmGetContext(b);
    obs_s("imm-getcontext-b", "", cb == c ? "same" : cb ? "other" : "zero");
    REX("imm-getcontext-null", (unsigned long long)(ImmGetContext(0) != 0));
    REX("imm-getcontext-bad", (unsigned long long)(ImmGetContext((HWND)0x12345678) != 0));
    REX("imm-getcontext-desktop", (unsigned long long)(ImmGetContext(UF(GetDesktopWindow)()) != 0));
    if (d)
        REX("imm-getcontext-imewnd", (unsigned long long)(ImmGetContext(d) != 0));
    {
        HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
        DWORD tid = 0;
        HANDLE th = CreateThread(0, 0, imm_thread, ev, 0, &tid);
        WaitForSingleObject(ev, 5000);
        obs_s("imm-other-thread-own", "", other_ctx_ ? "nonzero" : "zero");
        HIMC oc = ImmGetContext(other_wnd_);
        obs_s("imm-other-thread-from-here", "", oc == 0 ? "zero" : oc == other_ctx_ ? "same" : "other");
        PostThreadMessageW(tid, WM_QUIT, 0, 0);
        WaitForSingleObject(th, 5000);
        CloseHandle(th);
        CloseHandle(ev);
    }
    obs_ictx("imm-ictx", c);
    RK("imm-release", ImmReleaseContext(a, c));
    RK("imm-release-again", ImmReleaseContext(a, c));
    RK("imm-release-wrong-window", ImmReleaseContext(b, c));
    RK("imm-release-null", ImmReleaseContext(a, 0));
    // The composition and result strings with no composition.
    {
        WCHAR w[32];
        char s[32];
        fill(w, sizeof w, 0x55);
        RK("imm-compstr-comp-size", ImmGetCompositionStringW(c, GCS_COMPSTR, 0, 0));
        RK("imm-compstr-comp", ImmGetCompositionStringW(c, GCS_COMPSTR, w, sizeof w));
        RK("imm-compstr-result", ImmGetCompositionStringW(c, GCS_RESULTSTR, w, sizeof w));
        RK("imm-compstr-cursor", ImmGetCompositionStringW(c, GCS_CURSORPOS, 0, 0));
        RK("imm-compstr-deltastart", ImmGetCompositionStringW(c, GCS_DELTASTART, 0, 0));
        RK("imm-compstr-attr", ImmGetCompositionStringW(c, GCS_COMPATTR, w, sizeof w));
        RK("imm-compstr-clause", ImmGetCompositionStringW(c, GCS_COMPCLAUSE, w, sizeof w));
        RK("imm-compstr-readstr", ImmGetCompositionStringW(c, GCS_COMPREADSTR, w, sizeof w));
        RK("imm-compstr-bad-index", ImmGetCompositionStringW(c, 0x12345, w, sizeof w));
        RK("imm-compstr-a-result", ImmGetCompositionStringA(c, GCS_RESULTSTR, s, sizeof s));
        RK("imm-compstr-null-ctx", ImmGetCompositionStringW(0, GCS_COMPSTR, w, sizeof w));
        RK("imm-setcompstr", ImmSetCompositionStringW(c, SCS_SETSTR, (void *)L"abc", 6, 0, 0));
        RK("imm-setcompstr-null-ctx", ImmSetCompositionStringW(0, SCS_SETSTR, (void *)L"abc", 6, 0, 0));
        imm_trace("imm-compstr-trace");
    }
    // The composition window.
    {
        COMPOSITIONFORM f;
        zero(&f, sizeof f);
        RK("imm-compwin-get-initial", ImmGetCompositionWindow(c, &f));
        head("imm-compwin-initial", "");
        out(numx(f.dwStyle));
        out(" ");
        dec(f.ptCurrentPos.x);
        out(",");
        dec(f.ptCurrentPos.y);
        out("\n");
        f.dwStyle = CFS_POINT;
        f.ptCurrentPos.x = 10;
        f.ptCurrentPos.y = 20;
        RK("imm-compwin-set-point", ImmSetCompositionWindow(c, &f));
        imm_trace("imm-compwin-set-point-trace");
        zero(&f, sizeof f);
        RK("imm-compwin-get", ImmGetCompositionWindow(c, &f));
        head("imm-compwin-after-point", "");
        out(numx(f.dwStyle));
        out(" ");
        dec(f.ptCurrentPos.x);
        out(",");
        dec(f.ptCurrentPos.y);
        out("\n");
        f.dwStyle = CFS_RECT;
        f.ptCurrentPos.x = 5;
        f.ptCurrentPos.y = 6;
        f.rcArea.left = 1, f.rcArea.top = 2, f.rcArea.right = 100, f.rcArea.bottom = 50;
        RK("imm-compwin-set-rect", ImmSetCompositionWindow(c, &f));
        zero(&f, sizeof f);
        ImmGetCompositionWindow(c, &f);
        head("imm-compwin-after-rect", "");
        out(numx(f.dwStyle));
        out(" ");
        dec(f.ptCurrentPos.x);
        out(",");
        dec(f.ptCurrentPos.y);
        out(" ");
        dec(f.rcArea.left);
        out(",");
        dec(f.rcArea.top);
        out(",");
        dec(f.rcArea.right);
        out(",");
        dec(f.rcArea.bottom);
        out("\n");
        f.dwStyle = CFS_FORCE_POSITION;
        RK("imm-compwin-set-force", ImmSetCompositionWindow(c, &f));
        f.dwStyle = 0x1234;
        RK("imm-compwin-set-bad-style", ImmSetCompositionWindow(c, &f));
        zero(&f, sizeof f);
        ImmGetCompositionWindow(c, &f);
        obs_hex("imm-compwin-after-bad-style", "", f.dwStyle);
        f.dwStyle = CFS_DEFAULT;
        RK("imm-compwin-set-default", ImmSetCompositionWindow(c, &f));
        RK("imm-compwin-null-ctx", ImmSetCompositionWindow(0, &f));
        imm_trace("imm-compwin-trace");
    }
    // The candidate windows.
    {
        CANDIDATEFORM f;
        zero(&f, sizeof f);
        RK("imm-candwin-get-initial", ImmGetCandidateWindow(c, 0, &f));
        head("imm-candwin-initial", "");
        out(numx(f.dwIndex));
        out(" ");
        out(numx(f.dwStyle));
        out("\n");
        f.dwIndex = 0;
        f.dwStyle = CFS_CANDIDATEPOS;
        f.ptCurrentPos.x = 30;
        f.ptCurrentPos.y = 40;
        RK("imm-candwin-set-0", ImmSetCandidateWindow(c, &f));
        imm_trace("imm-candwin-set-0-trace");
        zero(&f, sizeof f);
        RK("imm-candwin-get-0", ImmGetCandidateWindow(c, 0, &f));
        head("imm-candwin-after-0", "");
        out(numx(f.dwIndex));
        out(" ");
        out(numx(f.dwStyle));
        out(" ");
        dec(f.ptCurrentPos.x);
        out(",");
        dec(f.ptCurrentPos.y);
        out("\n");
        f.dwIndex = 3;
        f.dwStyle = CFS_EXCLUDE;
        f.rcArea.left = 1, f.rcArea.top = 2, f.rcArea.right = 3, f.rcArea.bottom = 4;
        RK("imm-candwin-set-3", ImmSetCandidateWindow(c, &f));
        f.dwIndex = 4;
        RK("imm-candwin-set-4", ImmSetCandidateWindow(c, &f));
        RK("imm-candwin-get-4", ImmGetCandidateWindow(c, 4, &f));
        RK("imm-candwin-get-1-unset", ImmGetCandidateWindow(c, 1, &f));
        RK("imm-candwin-null-ctx", ImmSetCandidateWindow(0, &f));
        imm_trace("imm-candwin-trace");
        RK("imm-candlist-size", ImmGetCandidateListW(c, 0, 0, 0));
        DWORD n = 0;
        RK("imm-candlistcount", ImmGetCandidateListCountW(c, &n));
        obs("imm-candlistcount-n", "", n);
        RK("imm-convlist", ImmGetConversionListW(kl, c, L"a", 0, 0, GCL_CONVERSION));
    }
    // Fonts, status, conversion.
    {
        LOGFONTW lf;
        zero(&lf, sizeof lf);
        RK("imm-font-get-initial", ImmGetCompositionFontW(c, &lf));
        head("imm-font-initial", "");
        dec(lf.lfHeight);
        out(" ");
        put_name(lf.lfFaceName, wlen(lf.lfFaceName) < 32 ? wlen(lf.lfFaceName) : 0);
        out("\n");
        zero(&lf, sizeof lf);
        lf.lfHeight = -17;
        lf.lfCharSet = DEFAULT_CHARSET;
        lf.lfFaceName[0] = 'A', lf.lfFaceName[1] = 'r', lf.lfFaceName[2] = 'i', lf.lfFaceName[3] = 'a', lf.lfFaceName[4] = 'l';
        RK("imm-font-set", ImmSetCompositionFontW(c, &lf));
        imm_trace("imm-font-set-trace");
        zero(&lf, sizeof lf);
        RK("imm-font-get", ImmGetCompositionFontW(c, &lf));
        head("imm-font-after", "");
        dec(lf.lfHeight);
        out(" ");
        put_name(lf.lfFaceName, wlen(lf.lfFaceName) < 32 ? wlen(lf.lfFaceName) : 0);
        out("\n");
        RK("imm-open-get", ImmGetOpenStatus(c));
        RK("imm-open-set-1", ImmSetOpenStatus(c, TRUE));
        imm_trace("imm-open-set-1-trace");
        RK("imm-open-get-after", ImmGetOpenStatus(c));
        RK("imm-open-set-0", ImmSetOpenStatus(c, FALSE));
        imm_trace("imm-open-set-0-trace");
        DWORD conv = 0x55, sent = 0x55;
        RK("imm-conv-get", ImmGetConversionStatus(c, &conv, &sent));
        head("imm-conv-values", "");
        out(numx(conv));
        out(" ");
        out(numx(sent));
        out("\n");
        RK("imm-conv-set", ImmSetConversionStatus(c, IME_CMODE_NATIVE | IME_CMODE_FULLSHAPE, IME_SMODE_PHRASEPREDICT));
        imm_trace("imm-conv-set-trace");
        conv = sent = 0;
        ImmGetConversionStatus(c, &conv, &sent);
        head("imm-conv-after", "");
        out(numx(conv));
        out(" ");
        out(numx(sent));
        out("\n");
        POINT p = {0, 0};
        RK("imm-status-get", ImmGetStatusWindowPos(c, &p));
        p.x = 7, p.y = 8;
        RK("imm-status-set", ImmSetStatusWindowPos(c, &p));
        imm_trace("imm-status-set-trace");
        p.x = p.y = 0;
        RK("imm-status-get-after", ImmGetStatusWindowPos(c, &p));
        head("imm-status-after", "");
        dec(p.x);
        out(",");
        dec(p.y);
        out("\n");
        RK("imm-notify-cancel", ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_CANCEL, 0));
        RK("imm-notify-complete", ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_COMPLETE, 0));
        RK("imm-notify-open-cand", ImmNotifyIME(c, NI_OPENCANDIDATE, 0, 0));
        RK("imm-notify-bad", ImmNotifyIME(c, 0x99, 0, 0));
        RK("imm-notify-null-ctx", ImmNotifyIME(0, NI_COMPOSITIONSTR, CPS_CANCEL, 0));
        imm_trace("imm-notify-trace");
    }
    obs_ictx("imm-ictx-after", c);
    // Contexts made and associated.
    {
        SetLastError(0);
        HIMC n = ImmCreateContext();
        obs2("imm-create", "", n != 0, GetLastError());
        obs_ictx("imm-ictx-new", n);
        HIMC old = ImmAssociateContext(a, n);
        obs_s("imm-associate-old", "", old == c ? "default" : old ? "other" : "zero");
        imm_trace("imm-associate-trace");
        HIMC now = ImmGetContext(a);
        obs_s("imm-associate-get", "", now == n ? "new" : now == c ? "default" : now ? "other" : "zero");
        ImmReleaseContext(a, now);
        old = ImmAssociateContext(a, 0);
        obs_s("imm-associate-null-old", "", old == n ? "new" : old == c ? "default" : old ? "other" : "zero");
        imm_trace("imm-associate-null-trace");
        now = ImmGetContext(a);
        obs_s("imm-associate-null-get", "", now == n ? "new" : now == c ? "default" : now ? "other" : "zero");
        old = ImmAssociateContext(a, c);
        obs_s("imm-associate-default-old", "", old == n ? "new" : old == c ? "default" : old ? "other" : "zero");
        RK("imm-associate-bad-window", ImmAssociateContext((HWND)0x12345678, n) != 0);
        RK("imm-associate-bad-ctx", ImmAssociateContext(a, (HIMC)0x12345678) != 0);
        RK("imm-associateex-null", ImmAssociateContextEx(a, 0, 0));
        now = ImmGetContext(a);
        obs_s("imm-associateex-null-get", "", now == n ? "new" : now == c ? "default" : now ? "other" : "zero");
        RK("imm-associateex-default", ImmAssociateContextEx(a, 0, IACE_DEFAULT));
        now = ImmGetContext(a);
        obs_s("imm-associateex-default-get", "", now == n ? "new" : now == c ? "default" : now ? "other" : "zero");
        RK("imm-associateex-children", ImmAssociateContextEx(a, n, IACE_CHILDREN));
        RK("imm-associateex-ignorenocontext", ImmAssociateContextEx(a, 0, IACE_IGNORENOCONTEXT));
        RK("imm-associateex-bad-flags", ImmAssociateContextEx(a, n, 0x80));
        imm_trace("imm-associateex-trace");
        ImmAssociateContextEx(a, 0, IACE_DEFAULT);
        // Focus changes with the IME messages.
        SetFocus(b);
        pump_w(50);
        obs_trace("imm-focus-b-trace", "");
        SetFocus(a);
        pump_w(50);
        obs_trace("imm-focus-a-trace", "");
        RK("imm-destroy-associated", ImmDestroyContext(n));
        RK("imm-destroy-again", ImmDestroyContext(n));
        RK("imm-destroy-default", ImmDestroyContext(c));
        RK("imm-destroy-null", ImmDestroyContext(0));
        RK("imm-lock-null", ImmLockIMC(0) != 0);
        RK("imm-lockcount-null", ImmGetIMCLockCount(0));
        RK("imm-unlock-null", ImmUnlockIMC(0));
        imm_trace("imm-destroy-trace");
    }
    DestroyWindow(a);
    DestroyWindow(b);
    pump_w(50);
    tr_clear();
}

// ------------------------------------------------------------ sendinput

/// Keys go out only while one of this process's windows is the
/// foreground window: where Windows refuses the probe the foreground (its
/// lock after another process's injected input), Alt+F4 and Enter would
/// reach the desktop and shut the runner down. The first refusal is
/// printed; the family's lines then differ and the fixture says so.
static int si_refused_;
static UINT send_key(WORD vk, WORD sc, DWORD flags) {
    DWORD pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &pid);
    if (pid != GetCurrentProcessId()) {
        if (!si_refused_++)
            obs_s("sendinput-refused", "", "not-foreground");
        return 0;
    }
    INPUT in;
    zero(&in, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.wScan = sc;
    in.ki.dwFlags = flags;
    return SendInput(1, &in, sizeof in);
}
static void tap(WORD vk, WORD sc, DWORD flags) {
    send_key(vk, sc, flags);
    send_key(vk, sc, flags | KEYEVENTF_KEYUP);
}

static void si_trace(const char *name, DWORD ms) {
    pump_w(ms);
    obs_trace("si", name);
}

static void family_sendinput(void) {
    tags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    ks_apply(0);
    HWND a = make_w("A", WS_OVERLAPPEDWINDOW);
    HWND b = make_w("B", WS_OVERLAPPEDWINDOW);
    ShowWindow(b, SW_SHOW);
    ShowWindow(a, SW_SHOW);
    RK("si-setforeground", SetForegroundWindow(a));
    SetFocus(a);
    pump_w(300);
    obs_s("si-foreground", "", wtag(GetForegroundWindow()));
    obs_s("si-focus", "", wtag(GetFocus()));
    tr_clear();
    trace_mods = 1;
    // Does it arrive at all?
    SetLastError(0);
    UINT r = send_key('A', 0x1E, 0);
    obs2("si-send", "", r, GetLastError());
    obs_hex("si-status-at-once", "", GetQueueStatus(QS_KEY));
    DWORD w = MsgWaitForMultipleObjects(0, 0, FALSE, 1000, QS_KEY);
    obs("si-wait-qs-key", "", w);
    obs_hex("si-status-after-wait", "", GetQueueStatus(QS_ALLINPUT));
    obs("si-inputstate", "", GetInputState());
    obs("si-async-a-before-get", "", GetAsyncKeyState('A') < 0);
    obs("si-keystate-a-before-get", "", GetKeyState('A'));
    {
        MSG m;
        if (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            obs_s("si-first-hwnd", "", wtag(m.hwnd));
            obs_hex("si-first-msg", "", m.message);
            obs_hex("si-first-wp", "", m.wParam);
            obs_hex("si-first-lp", "", m.lParam);
            DWORD now = GetTickCount();
            obs("si-first-time-close", "", now - m.time < 2000);
            obs("si-keystate-a-after-get", "", GetKeyState('A'));
            TranslateMessage(&m);
            DispatchMessageW(&m);
        } else {
            obs_s("si-first", "", "none");
        }
    }
    send_key('A', 0x1E, KEYEVENTF_KEYUP);
    si_trace("a-rest", 300);
    obs("si-keystate-a-after-up", "", GetKeyState('A'));
    // Extended and right-hand keys.
    tap(VK_RIGHT, 0x4D, KEYEVENTF_EXTENDEDKEY);
    si_trace("right-ext", 300);
    tap(VK_RIGHT, 0x4D, 0);
    si_trace("right-noext", 300);
    tap(VK_RIGHT, 0, 0);
    si_trace("right-noscan", 300);
    tap(VK_RCONTROL, 0x1D, KEYEVENTF_EXTENDEDKEY);
    si_trace("rcontrol", 300);
    tap(VK_LSHIFT, 0x2A, 0);
    si_trace("lshift", 300);
    tap(VK_RSHIFT, 0x36, 0);
    si_trace("rshift", 300);
    tap(0, 0x1E, KEYEVENTF_SCANCODE);
    si_trace("scancode-1e", 300);
    tap(0, 0x4D, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY);
    si_trace("scancode-e04d", 300);
    tap(VK_NUMPAD5, 0x4C, 0);
    si_trace("numpad5", 300);
    // Repeat: three downs, one up.
    send_key('B', 0x30, 0);
    send_key('B', 0x30, 0);
    send_key('B', 0x30, 0);
    send_key('B', 0x30, KEYEVENTF_KEYUP);
    si_trace("repeat-b", 300);
    // Shift held.
    send_key(VK_SHIFT, 0x2A, 0);
    tap('A', 0x1E, 0);
    send_key(VK_SHIFT, 0x2A, KEYEVENTF_KEYUP);
    si_trace("shift-a", 300);
    send_key(VK_CONTROL, 0x1D, 0);
    tap('A', 0x1E, 0);
    send_key(VK_CONTROL, 0x1D, KEYEVENTF_KEYUP);
    si_trace("ctrl-a", 300);
    // Alt: a letter, a tap, F10, Alt+F4, Alt+Space.
    send_key(VK_MENU, 0x38, 0);
    tap('F', 0x21, 0);
    send_key(VK_MENU, 0x38, KEYEVENTF_KEYUP);
    si_trace("alt-f", 300);
    tap(VK_MENU, 0x38, 0);
    si_trace("alt-tap", 300);
    tap(VK_F10, 0x44, 0);
    si_trace("f10", 300);
    send_key(VK_MENU, 0x38, 0);
    tap(VK_F4, 0x3E, 0);
    send_key(VK_MENU, 0x38, KEYEVENTF_KEYUP);
    si_trace("alt-f4", 300);
    send_key(VK_MENU, 0x38, 0);
    tap(VK_SPACE, 0x39, 0);
    send_key(VK_MENU, 0x38, KEYEVENTF_KEYUP);
    si_trace("alt-space", 300);
    tap(VK_RMENU, 0x38, KEYEVENTF_EXTENDEDKEY);
    si_trace("ralt-us", 300);
    // Unicode input.
    tap(0, 0xE9, KEYEVENTF_UNICODE);
    si_trace("unicode-e9", 300);
    send_key(0, 0xD83D, KEYEVENTF_UNICODE);
    send_key(0, 0xDE00, KEYEVENTF_UNICODE);
    send_key(0, 0xD83D, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
    send_key(0, 0xDE00, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
    si_trace("unicode-surrogates", 300);
    // US-International: a dead key.
    ActivateKeyboardLayout(lay_h[1], 0);
    pump_w(100);
    tr_clear();
    tap(VK_OEM_7, 0x28, 0);
    tap('E', 0x12, 0);
    si_trace("usx-dead-e", 300);
    tap(VK_OEM_7, 0x28, 0);
    tap(VK_SPACE, 0x39, 0);
    si_trace("usx-dead-space", 300);
    tap(0, 0x28, KEYEVENTF_SCANCODE);
    tap(0, 0x12, KEYEVENTF_SCANCODE);
    si_trace("usx-scancode-dead-e", 300);
    // Italian: AltGr.
    ActivateKeyboardLayout(lay_h[2], 0);
    pump_w(100);
    tr_clear();
    tap(VK_OEM_1, 0x1A, 0);
    si_trace("it-oem1", 300);
    send_key(VK_RMENU, 0x38, KEYEVENTF_EXTENDEDKEY);
    tap(VK_OEM_1, 0x1A, 0);
    send_key(VK_RMENU, 0x38, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
    si_trace("it-altgr-oem1", 300);
    send_key(0, 0x38, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY);
    tap(0, 0x1A, KEYEVENTF_SCANCODE);
    send_key(0, 0x38, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
    si_trace("it-scancode-altgr-oem1", 300);
    ActivateKeyboardLayout(lay_h[0], 0);
    pump_w(100);
    tr_clear();
    // A key held while the focus moves.
    send_key('C', 0x2E, 0);
    si_trace("held-c-down", 300);
    SetFocus(b);
    pump_w(100);
    send_key('C', 0x2E, KEYEVENTF_KEYUP);
    si_trace("held-c-up-after-focus-b", 300);
    obs("si-keystate-c-after", "", GetKeyState('C'));
    SetFocus(a);
    pump_w(100);
    tr_clear();
    // No focus window: the active window gets the keys.
    SetFocus(0);
    pump_w(50);
    tr_clear();
    tap('D', 0x20, 0);
    si_trace("nofocus-d", 300);
    SetFocus(a);
    pump_w(100);
    tr_clear();
    // Retrieval order: posted messages, input, WM_QUIT, paint, timers.
    {
        PostMessageW(a, 0x8001, 0, 0);
        send_key('E', 0x12, 0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 1000, QS_KEY);
        PostMessageW(a, 0x8002, 0, 0);
        InvalidateRect(a, 0, FALSE);
        SetTimer(a, 7, 1, 0);
        Sleep(50);
        send_key('E', 0x12, KEYEVENTF_KEYUP);
        MsgWaitForMultipleObjects(0, 0, FALSE, 1000, QS_KEY);
        PostQuitMessage(0);
        si_trace("order", 300);
        PostQuitMessage(0);
        send_key('F', 0x21, 0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 1000, QS_KEY);
        send_key('F', 0x21, KEYEVENTF_KEYUP);
        Sleep(50);
        si_trace("order-quit-first", 300);
        // A filter on another window, then PM_NOREMOVE.
        send_key('G', 0x22, 0);
        MsgWaitForMultipleObjects(0, 0, FALSE, 1000, QS_KEY);
        MSG m;
        obs("si-peek-filter-b", "", PeekMessageW(&m, b, 0, 0, PM_REMOVE));
        obs("si-peek-noremove", "", PeekMessageW(&m, 0, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE));
        obs("si-keystate-g-after-noremove", "", GetKeyState('G'));
        obs_hex("si-status-after-noremove", "", GetQueueStatus(QS_KEY));
        send_key('G', 0x22, KEYEVENTF_KEYUP);
        si_trace("filter-g", 300);
    }
    // Leave nothing pressed.
    static const WORD keys[] = {VK_SHIFT, VK_CONTROL, VK_MENU, VK_RMENU, 'A', 'B', 'C', 'D', 'E', 'F', 'G'};
    for (unsigned i = 0; i < sizeof keys / sizeof keys[0]; i++)
        send_key(keys[i], 0, KEYEVENTF_KEYUP);
    pump_w(100);
    trace_mods = 0;
    tr_clear();
    obs_keys_nonzero("si-keys-at-end");
    DestroyWindow(a);
    DestroyWindow(b);
    ActivateKeyboardLayout(was, 0);
    pump_w(50);
    tr_clear();
}

// ------------------------------------------------------------ menubar (r3, D411)

static LRESULT CALLBACK proc_m(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(h, m, wp, lp);
    if (m == WM_SYSCOMMAND) {
        UINT sc = (UINT)(wp & 0xFFF0);
        // Close, Move and Size would end or hold the run: traced only.
        if (sc == SC_CLOSE || sc == SC_MOVE || sc == SC_SIZE)
            return 0;
    }
    if (m == WM_ENTERIDLE)
        return 0;
    return DefWindowProcW(h, m, wp, lp);
}

typedef struct {
    WORD vk, sc;
    DWORD flags;
} keyev_t;
#define KDN(vk, sc) {vk, sc, 0}
#define KUP(vk, sc) {vk, sc, KEYEVENTF_KEYUP}
#define XDN(vk, sc) {vk, sc, KEYEVENTF_EXTENDEDKEY}
#define XUP(vk, sc) {vk, sc, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP}
#define TAPK(vk, sc) KDN(vk, sc), KUP(vk, sc)
#define TAPX(vk, sc) XDN(vk, sc), XUP(vk, sc)

static const keyev_t *seq_;
static unsigned nseq_;
static DWORD seq_tid_;
static volatile LONG seq_menu_left_;

static int in_menu(DWORD tid) {
    GUITHREADINFO g;
    zero(&g, sizeof g);
    g.cbSize = sizeof g;
    if (!UF(GetGUIThreadInfo)(tid, &g))
        return 0;
    return (g.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)) != 0;
}

/// Send the sequence from another thread (a menu loop holds the window's
/// thread), then end a menu left open with Escape and say so.
static DWORD WINAPI seq_sender(void *p) {
    (void)p;
    Sleep(200);
    for (unsigned i = 0; i < nseq_; i++) {
        send_key(seq_[i].vk, seq_[i].sc, seq_[i].flags);
        Sleep(90);
    }
    Sleep(250);
    LONG left = 0;
    for (int i = 0; i < 4 && in_menu(seq_tid_); i++) {
        left = 1;
        tap(VK_ESCAPE, 0x01, 0);
        Sleep(150);
    }
    InterlockedExchange(&seq_menu_left_, left);
    return 0;
}

static void run_seq(const keyev_t *seq, unsigned n) {
    seq_ = seq;
    nseq_ = n;
    seq_tid_ = GetCurrentThreadId();
    InterlockedExchange(&seq_menu_left_, 0);
    HANDLE th = CreateThread(0, 0, seq_sender, 0, 0, 0);
    while (WaitForSingleObject(th, 0) != WAIT_OBJECT_0)
        pump_w(50);
    pump_w(200);
    CloseHandle(th);
}

static void mb_case(const char *name, const keyev_t *seq, unsigned n) {
    tr_clear();
    run_seq(seq, n);
    head("mb", name);
    out("left-open=");
    dec(InterlockedCompareExchange(&seq_menu_left_, 0, 0));
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}
#define MB(name, ...)                                                                                                  \
    do {                                                                                                               \
        static const keyev_t s_[] = {__VA_ARGS__};                                                                     \
        mb_case(name, s_, sizeof s_ / sizeof s_[0]);                                                                   \
    } while (0)

static UINT_PTR pm_result_;
static HMENU pm_menu_;
static HWND pm_owner_;
static void pm_case(const char *name, const keyev_t *seq, unsigned n) {
    tr_clear();
    seq_ = seq;
    nseq_ = n;
    seq_tid_ = GetCurrentThreadId();
    InterlockedExchange(&seq_menu_left_, 0);
    HANDLE th = CreateThread(0, 0, seq_sender, 0, 0, 0);
    SetLastError(0);
    pm_result_ = (UINT_PTR)UF(TrackPopupMenu)(pm_menu_, TPM_RETURNCMD | TPM_NONOTIFY, 100, 100, 0, pm_owner_, 0);
    DWORD e = GetLastError();
    WaitForSingleObject(th, 10000);
    CloseHandle(th);
    pump_w(100);
    head("pm", name);
    dec((long long)pm_result_);
    out(" ");
    dec(e);
    out(" left-open=");
    dec(InterlockedCompareExchange(&seq_menu_left_, 0, 0));
    out("\n");
    tr_clear();
}
#define PM(name, ...)                                                                                                  \
    do {                                                                                                               \
        static const keyev_t s_[] = {__VA_ARGS__};                                                                     \
        pm_case(name, s_, sizeof s_ / sizeof s_[0]);                                                                   \
    } while (0)

static int mb_registered_;
static HWND make_m(const char *tag) {
    if (!mb_registered_) {
        mb_registered_ = 1;
        WNDCLASSEXW wc;
        zero(&wc, sizeof wc);
        wc.cbSize = sizeof wc;
        wc.lpfnWndProc = proc_m;
        wc.hInstance = inst;
        wc.lpszClassName = L"M9KbM";
        RegisterClassExW(&wc);
    }
    HWND h = CreateWindowExW(0, L"M9KbM", L"m9 keyboard probe", WS_OVERLAPPEDWINDOW, 60, 60, 400, 260, 0, 0, inst, 0);
    tag_set(h, tag);
    return h;
}

static void family_menubar(void) {
    tags_reset();
    mtags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    ks_apply(0);
    HWND a = make_m("A");
    HMENU bar = CreateMenu();
    HMENU file = CreatePopupMenu();
    HMENU edit = CreatePopupMenu();
    AppendMenuW(file, MF_STRING, 100, L"&Open");
    AppendMenuW(file, MF_STRING, 101, L"&Save");
    AppendMenuW(file, MF_SEPARATOR, 0, 0);
    AppendMenuW(file, MF_STRING, 102, L"E&xit");
    AppendMenuW(edit, MF_STRING, 110, L"&Copy");
    AppendMenuW(edit, MF_STRING | MF_GRAYED, 111, L"&Paste");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)file, L"&File");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)edit, L"&Edit");
    AppendMenuW(bar, MF_STRING, 120, L"&Help");
    SetMenu(a, bar);
    mtag_set(bar, "bar");
    mtag_set(file, "file");
    mtag_set(edit, "edit");
    mtag_set(UF(GetSystemMenu)(a, FALSE), "sys");
    ShowWindow(a, SW_SHOW);
    obs("mb-setforeground", "", SetForegroundWindow(a));
    SetFocus(a);
    pump_w(300);
    obs_s("mb-foreground", "", wtag(GetForegroundWindow()));
    tr_clear();
    MB("f10-esc", TAPK(VK_F10, 0x44), TAPK(VK_ESCAPE, 0x01));
    MB("f10-esc-esc", TAPK(VK_F10, 0x44), TAPK(VK_ESCAPE, 0x01), TAPK(VK_ESCAPE, 0x01));
    MB("f10-right-right-esc", TAPK(VK_F10, 0x44), TAPX(VK_RIGHT, 0x4D), TAPX(VK_RIGHT, 0x4D), TAPK(VK_ESCAPE, 0x01));
    MB("f10-left-esc", TAPK(VK_F10, 0x44), TAPX(VK_LEFT, 0x4B), TAPK(VK_ESCAPE, 0x01), TAPK(VK_ESCAPE, 0x01));
    MB("f10-down-down-enter", TAPK(VK_F10, 0x44), TAPX(VK_DOWN, 0x50), TAPX(VK_DOWN, 0x50), TAPK(VK_RETURN, 0x1C));
    MB("f10-enter-enter", TAPK(VK_F10, 0x44), TAPK(VK_RETURN, 0x1C), TAPK(VK_RETURN, 0x1C));
    MB("f10-right-down-enter-disabled", TAPK(VK_F10, 0x44), TAPX(VK_RIGHT, 0x4D), TAPX(VK_DOWN, 0x50),
       TAPX(VK_DOWN, 0x50), TAPK(VK_RETURN, 0x1C));
    MB("f10-e-c", TAPK(VK_F10, 0x44), TAPK('E', 0x12), TAPK('C', 0x2E));
    MB("f10-h", TAPK(VK_F10, 0x44), TAPK('H', 0x23));
    MB("f10-q", TAPK(VK_F10, 0x44), TAPK('Q', 0x10), TAPK(VK_ESCAPE, 0x01));
    MB("f10-alt", TAPK(VK_F10, 0x44), TAPK(VK_MENU, 0x38));
    MB("f10-f10", TAPK(VK_F10, 0x44), TAPK(VK_F10, 0x44));
    MB("alt-esc", TAPK(VK_MENU, 0x38), TAPK(VK_ESCAPE, 0x01));
    MB("alt-down-esc-esc", TAPK(VK_MENU, 0x38), TAPX(VK_DOWN, 0x50), TAPK(VK_ESCAPE, 0x01), TAPK(VK_ESCAPE, 0x01));
    MB("alt-f-esc-esc", KDN(VK_MENU, 0x38), TAPK('F', 0x21), KUP(VK_MENU, 0x38), TAPK(VK_ESCAPE, 0x01),
       TAPK(VK_ESCAPE, 0x01));
    MB("alt-f-s", KDN(VK_MENU, 0x38), TAPK('F', 0x21), KUP(VK_MENU, 0x38), TAPK('S', 0x1F));
    MB("alt-f-x", KDN(VK_MENU, 0x38), TAPK('F', 0x21), KUP(VK_MENU, 0x38), TAPK('X', 0x2D));
    MB("alt-f-right-esc", KDN(VK_MENU, 0x38), TAPK('F', 0x21), KUP(VK_MENU, 0x38), TAPX(VK_RIGHT, 0x4D),
       TAPK(VK_ESCAPE, 0x01), TAPK(VK_ESCAPE, 0x01));
    MB("alt-h", KDN(VK_MENU, 0x38), TAPK('H', 0x23), KUP(VK_MENU, 0x38));
    MB("alt-q", KDN(VK_MENU, 0x38), TAPK('Q', 0x10), KUP(VK_MENU, 0x38));
    MB("alt-space-esc", KDN(VK_MENU, 0x38), TAPK(VK_SPACE, 0x39), KUP(VK_MENU, 0x38), TAPK(VK_ESCAPE, 0x01));
    MB("alt-f-alt", KDN(VK_MENU, 0x38), TAPK('F', 0x21), KUP(VK_MENU, 0x38), TAPK(VK_MENU, 0x38));
    MB("shift-f10", KDN(VK_SHIFT, 0x2A), TAPK(VK_F10, 0x44), KUP(VK_SHIFT, 0x2A));
    // A window without a menu bar.
    SetMenu(a, 0);
    pump_w(100);
    tr_clear();
    MB("nobar-alt-esc", TAPK(VK_MENU, 0x38), TAPK(VK_ESCAPE, 0x01));
    MB("nobar-f10-esc", TAPK(VK_F10, 0x44), TAPK(VK_ESCAPE, 0x01));
    MB("nobar-alt-space-esc", KDN(VK_MENU, 0x38), TAPK(VK_SPACE, 0x39), KUP(VK_MENU, 0x38), TAPK(VK_ESCAPE, 0x01));
    MB("nobar-alt-f", KDN(VK_MENU, 0x38), TAPK('F', 0x21), KUP(VK_MENU, 0x38));
    // TrackPopupMenu: mnemonics by character under the thread's layout.
    pm_owner_ = a;
    pm_menu_ = CreatePopupMenu();
    AppendMenuW(pm_menu_, MF_STRING, 201, L"&Alpha");
    AppendMenuW(pm_menu_, MF_STRING, 202, L"&;Semi");
    AppendMenuW(pm_menu_, MF_STRING, 203, L"&\x00e8grave");
    AppendMenuW(pm_menu_, MF_STRING, 204, L"&1One");
    AppendMenuW(pm_menu_, MF_STRING, 205, L"&[Bracket");
    mtag_set(pm_menu_, "pop");
    PM("us-a", TAPK('A', 0x1E));
    PM("us-oem1", TAPK(VK_OEM_1, 0x27));
    PM("us-1", TAPK('1', 0x02));
    PM("us-shift-a", KDN(VK_SHIFT, 0x2A), TAPK('A', 0x1E), KUP(VK_SHIFT, 0x2A));
    ActivateKeyboardLayout(lay_h[2], 0);
    pump_w(100);
    tr_clear();
    PM("it-oem1-e8", TAPK(VK_OEM_1, 0x1A));
    PM("it-altgr-oem1-bracket", XDN(VK_RMENU, 0x38), TAPK(VK_OEM_1, 0x1A), XUP(VK_RMENU, 0x38));
    PM("it-comma-oem-period-shift", KDN(VK_SHIFT, 0x2A), TAPK(VK_OEM_COMMA, 0x33), KUP(VK_SHIFT, 0x2A));
    ActivateKeyboardLayout(lay_h[0], 0);
    pump_w(100);
    DestroyMenu(pm_menu_);
    DestroyMenu(bar);
    DestroyWindow(a);
    ActivateKeyboardLayout(was, 0);
    pump_w(100);
    tr_clear();
}

// ------------------------------------------------------------ controls (r3, D411)


static void cc_state_edit(const char *name, HWND e) {
    DWORD s = 0, t = 0;
    SendMessageW(e, EM_GETSEL, (WPARAM)&s, (LPARAM)&t);
    WCHAR b[96];
    int n = GetWindowTextW(e, b, 96);
    head("cc", name);
    out("sel=");
    dec(s);
    out(",");
    dec(t);
    out(" text=");
    put_name(b, n > 0 ? (unsigned)n : 0);
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void cc_state_list(const char *name, HWND l) {
    int items[16];
    int n = (int)SendMessageW(l, LB_GETSELITEMS, 16, (LPARAM)items);
    head("cc", name);
    out("sel=");
    for (int i = 0; i < n && i < 16; i++) {
        out(i ? "," : "");
        dec(items[i]);
    }
    if (n <= 0)
        out("-");
    out(" caret=");
    dec(SendMessageW(l, LB_GETCARETINDEX, 0, 0));
    out(" anchor=");
    dec(SendMessageW(l, LB_GETANCHORINDEX, 0, 0));
    out(" cur=");
    dec(SendMessageW(l, LB_GETCURSEL, 0, 0));
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void cc_state_combo(const char *name, HWND c) {
    head("cc", name);
    out("cur=");
    dec(SendMessageW(c, CB_GETCURSEL, 0, 0));
    out(" dropped=");
    dec(SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0));
    out(" focus=");
    out(wtag(GetFocus()));
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void cc_keys(HWND focus, const keyev_t *seq, unsigned n) {
    if (focus)
        SetFocus(focus);
    pump_w(50);
    tr_clear();
    for (unsigned i = 0; i < n; i++)
        send_key(seq[i].vk, seq[i].sc, seq[i].flags);
    pump_w(250);
}
#define CK(focus, ...)                                                                                                 \
    do {                                                                                                               \
        static const keyev_t s_[] = {__VA_ARGS__};                                                                     \
        cc_keys(focus, s_, sizeof s_ / sizeof s_[0]);                                                                  \
    } while (0)

static void edit_reset(HWND e, const WCHAR *text, int caret) {
    UF(SetWindowTextW)(e, text);
    SendMessageW(e, EM_SETSEL, caret, caret);
}

static void list_fill(HWND l) {
    static const WCHAR *const items[] = {L"apple", L"banana", L"cherry", L"date", L"elder", L"fig"};
    for (unsigned i = 0; i < 6; i++)
        SendMessageW(l, LB_ADDSTRING, 0, (LPARAM)items[i]);
}

static WORD tpl_[400];
static unsigned tk2_;
static void tpl_w(WORD v) {
    tpl_[tk2_++] = v;
}
static void tpl_d(DWORD v) {
    tpl_w((WORD)v);
    tpl_w((WORD)(v >> 16));
}
static void tpl_s(const WCHAR *s) {
    while (*s)
        tpl_w(*s++);
    tpl_w(0);
}
static void tpl_align(void) {
    if (tk2_ & 1)
        tpl_w(0);
}
static void tpl_item(DWORD style, short x, short y, short cx, short cy, WORD id, WORD cls, const WCHAR *text) {
    tpl_align();
    tpl_d(style | WS_CHILD | WS_VISIBLE);
    tpl_d(0);
    tpl_w((WORD)x);
    tpl_w((WORD)y);
    tpl_w((WORD)cx);
    tpl_w((WORD)cy);
    tpl_w(id);
    tpl_w(0xFFFF);
    tpl_w(cls);
    tpl_s(text);
    tpl_w(0);
}

static INT_PTR CALLBACK dlg_proc_k(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(h, m, wp, lp);
    if (m == WM_INITDIALOG)
        return TRUE;
    if (m == WM_COMMAND)
        return TRUE;
    return FALSE;
}

static void dlg_state(const char *name, HWND d) {
    head("cc", name);
    out("focus=");
    out(wtag(GetFocus()));
    out(" gamma=");
    dec(UF(IsDlgButtonChecked)(d, 403));
    WCHAR b[32];
    int n = GetWindowTextW(UF(GetDlgItem)(d, 406), b, 32);
    out(" edit=");
    put_name(b, n > 0 ? (unsigned)n : 0);
    out(" ui=");
    out(numx(SendMessageW(d, WM_QUERYUISTATE, 0, 0)));
    out(" ");
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static HWND dlg_k_;
/// Keys through a dialog's own loop: IsDialogMessage first.
static void dlg_keys(const keyev_t *seq, unsigned n) {
    pump_w(30);
    tr_clear();
    for (unsigned i = 0; i < n; i++)
        send_key(seq[i].vk, seq[i].sc, seq[i].flags);
    DWORD end = GetTickCount() + 300;
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            if (UF(IsDialogMessageW)(dlg_k_, &m))
                continue;
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        DWORD now = GetTickCount();
        if ((int)(end - now) <= 0)
            break;
        MsgWaitForMultipleObjects(0, 0, FALSE, end - now, QS_ALLINPUT);
    }
}
#define DK(...)                                                                                                        \
    do {                                                                                                               \
        static const keyev_t s_[] = {__VA_ARGS__};                                                                     \
        dlg_keys(s_, sizeof s_ / sizeof s_[0]);                                                                        \
    } while (0)

static void family_controls(void) {
    tags_reset();
    mtags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    ks_apply(0);
    HWND p = make_w("P", WS_OVERLAPPEDWINDOW);
    HWND e = CreateWindowExW(0, L"Edit", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL, 10, 10, 300, 24, p,
                             (HMENU)301, inst, 0);
    HWND me = CreateWindowExW(0, L"Edit", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | ES_MULTILINE | ES_AUTOVSCROLL, 10,
                              40, 300, 70, p, (HMENU)302, inst, 0);
    HWND l = CreateWindowExW(0, L"ListBox", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | LBS_EXTENDEDSEL | LBS_NOTIFY,
                             320, 10, 120, 110, p, (HMENU)303, inst, 0);
    HWND lm = CreateWindowExW(0, L"ListBox", L"", WS_CHILD | WS_VISIBLE | WS_BORDER | LBS_MULTIPLESEL | LBS_NOTIFY,
                              450, 10, 120, 110, p, (HMENU)304, inst, 0);
    HWND cb = CreateWindowExW(0, L"ComboBox", L"", WS_CHILD | WS_VISIBLE | CBS_DROPDOWNLIST | WS_VSCROLL, 10, 120, 150,
                              150, p, (HMENU)305, inst, 0);
    tag_set(e, "E");
    tag_set(me, "M");
    tag_set(l, "L");
    tag_set(lm, "LM");
    tag_set(cb, "CB");
    list_fill(l);
    list_fill(lm);
    static const WCHAR *const citems[] = {L"apple", L"banana", L"cherry", L"date", L"elder", L"fig"};
    for (unsigned i = 0; i < 6; i++)
        SendMessageW(cb, CB_ADDSTRING, 0, (LPARAM)citems[i]);
    SendMessageW(cb, CB_SETCURSEL, 0, 0);
    ShowWindow(p, SW_SHOW);
    obs("cc-setforeground", "", SetForegroundWindow(p));
    pump_w(300);
    obs_s("cc-foreground", "", wtag(GetForegroundWindow()));
    // Single-line Edit, "hello world foo" (15 characters).
    const WCHAR *t1 = L"hello world foo";
    edit_reset(e, t1, 15);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_LEFT, 0x4B), TAPX(VK_LEFT, 0x4B), TAPX(VK_LEFT, 0x4B), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("edit-shift-left-3", e);
    edit_reset(e, t1, 15);
    CK(e, KDN(VK_CONTROL, 0x1D), TAPX(VK_LEFT, 0x4B), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-left", e);
    edit_reset(e, t1, 15);
    CK(e, KDN(VK_CONTROL, 0x1D), KDN(VK_SHIFT, 0x2A), TAPX(VK_LEFT, 0x4B), TAPX(VK_LEFT, 0x4B), KUP(VK_SHIFT, 0x2A),
       KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-shift-left-2", e);
    edit_reset(e, t1, 0);
    CK(e, KDN(VK_CONTROL, 0x1D), TAPX(VK_RIGHT, 0x4D), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-right", e);
    edit_reset(e, t1, 0);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_END, 0x4F), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("edit-shift-end", e);
    edit_reset(e, t1, 15);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_HOME, 0x47), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("edit-shift-home", e);
    edit_reset(e, t1, 6);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_RIGHT, 0x4D), TAPX(VK_RIGHT, 0x4D), KUP(VK_SHIFT, 0x2A), TAPX(VK_LEFT, 0x4B));
    cc_state_edit("edit-shift-right-2-then-left", e);
    edit_reset(e, t1, 6);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_RIGHT, 0x4D), TAPX(VK_RIGHT, 0x4D), KUP(VK_SHIFT, 0x2A), TAPX(VK_RIGHT, 0x4D));
    cc_state_edit("edit-shift-right-2-then-right", e);
    edit_reset(e, t1, 15);
    CK(e, KDN(VK_CONTROL, 0x1D), TAPK('A', 0x1E), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-a", e);
    edit_reset(e, t1, 15);
    CK(e, KDN(VK_CONTROL, 0x1D), TAPK(VK_BACK, 0x0E), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-backspace", e);
    edit_reset(e, t1, 0);
    CK(e, KDN(VK_CONTROL, 0x1D), TAPX(VK_DELETE, 0x53), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-delete", e);
    edit_reset(e, t1, 0);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_END, 0x4F), KUP(VK_SHIFT, 0x2A), KDN(VK_SHIFT, 0x2A), TAPX(VK_DELETE, 0x53),
       KUP(VK_SHIFT, 0x2A));
    cc_state_edit("edit-shift-delete-cut", e);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_INSERT, 0x52), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("edit-shift-insert-paste", e);
    edit_reset(e, t1, 0);
    CK(e, KDN(VK_SHIFT, 0x2A), TAPX(VK_RIGHT, 0x4D), TAPX(VK_RIGHT, 0x4D), KUP(VK_SHIFT, 0x2A), KDN(VK_CONTROL, 0x1D),
       TAPX(VK_INSERT, 0x52), KUP(VK_CONTROL, 0x1D), TAPX(VK_END, 0x4F), KDN(VK_CONTROL, 0x1D), TAPK('V', 0x2F),
       KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-ctrl-insert-copy-ctrl-v", e);
    edit_reset(e, t1, 15);
    CK(e, TAPK('X', 0x2D), KDN(VK_CONTROL, 0x1D), TAPK('Z', 0x2C), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("edit-type-x-ctrl-z", e);
    // Multi-line Edit.
    const WCHAR *t2 = L"line one\r\nline two\r\nline three";
    edit_reset(me, t2, 0);
    CK(me, KDN(VK_CONTROL, 0x1D), TAPX(VK_END, 0x4F), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("medit-ctrl-end", me);
    CK(me, KDN(VK_SHIFT, 0x2A), TAPX(VK_UP, 0x48), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("medit-then-shift-up", me);
    CK(me, KDN(VK_CONTROL, 0x1D), KDN(VK_SHIFT, 0x2A), TAPX(VK_HOME, 0x47), KUP(VK_SHIFT, 0x2A), KUP(VK_CONTROL, 0x1D));
    cc_state_edit("medit-then-ctrl-shift-home", me);
    edit_reset(me, t2, 0);
    CK(me, KDN(VK_SHIFT, 0x2A), TAPX(VK_DOWN, 0x50), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("medit-shift-down", me);
    edit_reset(me, t2, 0);
    CK(me, KDN(VK_SHIFT, 0x2A), TAPX(VK_NEXT, 0x51), KUP(VK_SHIFT, 0x2A));
    cc_state_edit("medit-shift-pgdn", me);
    edit_reset(me, t2, 4);
    CK(me, TAPK(VK_RETURN, 0x1C), TAPK(VK_TAB, 0x0F));
    cc_state_edit("medit-enter-tab", me);
    // Extended-selection ListBox.
    CK(l, TAPX(VK_HOME, 0x47));
    cc_state_list("list-home", l);
    CK(l, TAPX(VK_DOWN, 0x50));
    cc_state_list("list-down", l);
    CK(l, KDN(VK_SHIFT, 0x2A), TAPX(VK_DOWN, 0x50), TAPX(VK_DOWN, 0x50), KUP(VK_SHIFT, 0x2A));
    cc_state_list("list-shift-down-2", l);
    CK(l, KDN(VK_CONTROL, 0x1D), TAPX(VK_DOWN, 0x50), KUP(VK_CONTROL, 0x1D));
    cc_state_list("list-ctrl-down", l);
    CK(l, KDN(VK_CONTROL, 0x1D), TAPK(VK_SPACE, 0x39), KUP(VK_CONTROL, 0x1D));
    cc_state_list("list-ctrl-space", l);
    CK(l, KDN(VK_CONTROL, 0x1D), KDN(VK_SHIFT, 0x2A), TAPX(VK_DOWN, 0x50), KUP(VK_SHIFT, 0x2A), KUP(VK_CONTROL, 0x1D));
    cc_state_list("list-ctrl-shift-down", l);
    CK(l, KDN(VK_SHIFT, 0x2A), TAPX(VK_END, 0x4F), KUP(VK_SHIFT, 0x2A));
    cc_state_list("list-shift-end", l);
    CK(l, KDN(VK_SHIFT, 0x2A), TAPX(VK_HOME, 0x47), KUP(VK_SHIFT, 0x2A));
    cc_state_list("list-shift-home", l);
    CK(l, TAPK('C', 0x2E));
    cc_state_list("list-type-c", l);
    CK(l, KDN(VK_SHIFT, 0x2A), TAPK(VK_SPACE, 0x39), KUP(VK_SHIFT, 0x2A));
    cc_state_list("list-shift-space", l);
    CK(l, TAPK(VK_SPACE, 0x39));
    cc_state_list("list-space", l);
    // Multiple-selection ListBox.
    CK(lm, TAPX(VK_HOME, 0x47));
    cc_state_list("mlist-home", lm);
    CK(lm, TAPK(VK_SPACE, 0x39));
    cc_state_list("mlist-space", lm);
    CK(lm, TAPX(VK_DOWN, 0x50), TAPK(VK_SPACE, 0x39));
    cc_state_list("mlist-down-space", lm);
    CK(lm, KDN(VK_SHIFT, 0x2A), TAPX(VK_DOWN, 0x50), KUP(VK_SHIFT, 0x2A));
    cc_state_list("mlist-shift-down", lm);
    CK(lm, KDN(VK_CONTROL, 0x1D), TAPX(VK_DOWN, 0x50), KUP(VK_CONTROL, 0x1D));
    cc_state_list("mlist-ctrl-down", lm);
    CK(lm, TAPK('A', 0x1E));
    cc_state_list("mlist-type-a", lm);
    // Drop-down-list ComboBox.
    CK(cb, KDN(VK_MENU, 0x38), TAPX(VK_DOWN, 0x50), KUP(VK_MENU, 0x38));
    cc_state_combo("combo-alt-down", cb);
    CK(cb, KDN(VK_MENU, 0x38), TAPX(VK_UP, 0x48), KUP(VK_MENU, 0x38));
    cc_state_combo("combo-alt-up", cb);
    CK(cb, TAPK(VK_F4, 0x3E));
    cc_state_combo("combo-f4", cb);
    CK(cb, TAPK(VK_F4, 0x3E));
    cc_state_combo("combo-f4-again", cb);
    CK(cb, TAPX(VK_DOWN, 0x50));
    cc_state_combo("combo-down-closed", cb);
    CK(cb, TAPK('D', 0x20));
    cc_state_combo("combo-type-d", cb);
    CK(cb, KDN(VK_MENU, 0x38), TAPX(VK_DOWN, 0x50), KUP(VK_MENU, 0x38), TAPX(VK_DOWN, 0x50), TAPK(VK_RETURN, 0x1C));
    cc_state_combo("combo-alt-down-down-enter", cb);
    CK(cb, KDN(VK_MENU, 0x38), TAPX(VK_DOWN, 0x50), KUP(VK_MENU, 0x38), TAPX(VK_UP, 0x48), TAPK(VK_ESCAPE, 0x01));
    cc_state_combo("combo-alt-down-up-escape", cb);
    CK(cb, KDN(VK_MENU, 0x38), TAPX(VK_DOWN, 0x50), KUP(VK_MENU, 0x38), TAPK(VK_TAB, 0x0F));
    cc_state_combo("combo-alt-down-tab", cb);
    // A modeless dialog through IsDialogMessage.
    tk2_ = 0;
    tpl_d(WS_POPUP | WS_CAPTION | WS_VISIBLE);
    tpl_d(0);
    tpl_w(6);
    tpl_w(20);
    tpl_w(20);
    tpl_w(200);
    tpl_w(100);
    tpl_w(0);
    tpl_w(0);
    tpl_s(L"keys");
    tpl_item(SS_LEFT, 5, 5, 40, 10, 405, 0x82, L"&Name:");
    tpl_item(WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL, 50, 5, 100, 12, 406, 0x81, L"");
    tpl_item(BS_DEFPUSHBUTTON | WS_TABSTOP, 5, 30, 50, 14, 401, 0x80, L"&Alpha");
    tpl_item(BS_PUSHBUTTON | WS_TABSTOP, 60, 30, 50, 14, 402, 0x80, L"&Beta");
    tpl_item(BS_AUTOCHECKBOX | WS_TABSTOP, 115, 30, 60, 14, 403, 0x80, L"&Gamma");
    tpl_item(BS_PUSHBUTTON | WS_TABSTOP, 5, 60, 50, 14, IDCANCEL, 0x80, L"Cancel");
    HWND d = UF(CreateDialogIndirectParamW)(inst, (LPCDLGTEMPLATEW)tpl_, p, dlg_proc_k, 0);
    dlg_k_ = d;
    tag_set(d, "D");
    tag_set(UF(GetDlgItem)(d, 406), "Dedit");
    tag_set(UF(GetDlgItem)(d, 401), "Dalpha");
    tag_set(UF(GetDlgItem)(d, 402), "Dbeta");
    tag_set(UF(GetDlgItem)(d, 403), "Dgamma");
    tag_set(UF(GetDlgItem)(d, IDCANCEL), "Dcancel");
    obs("cc-dlg-created", "", d != 0);
    SetForegroundWindow(d);
    pump_w(300);
    tr_clear();
    dlg_state("dlg-initial", d);
    DK(KDN(VK_MENU, 0x38), TAPK('B', 0x30), KUP(VK_MENU, 0x38));
    dlg_state("dlg-alt-b", d);
    DK(TAPK(VK_TAB, 0x0F));
    dlg_state("dlg-tab", d);
    DK(KDN(VK_SHIFT, 0x2A), TAPK(VK_TAB, 0x0F), KUP(VK_SHIFT, 0x2A));
    dlg_state("dlg-shift-tab", d);
    DK(TAPK('G', 0x22));
    dlg_state("dlg-g-on-button", d);
    DK(KDN(VK_MENU, 0x38), TAPK('N', 0x31), KUP(VK_MENU, 0x38));
    dlg_state("dlg-alt-n", d);
    DK(TAPK('G', 0x22), TAPK('X', 0x2D));
    dlg_state("dlg-g-x-in-edit", d);
    DK(KDN(VK_MENU, 0x38), TAPK('G', 0x22), KUP(VK_MENU, 0x38));
    dlg_state("dlg-alt-g-from-edit", d);
    DK(TAPK(VK_MENU, 0x38));
    dlg_state("dlg-alt-tap", d);
    DK(TAPK(VK_RETURN, 0x1C));
    dlg_state("dlg-enter", d);
    DK(TAPK(VK_ESCAPE, 0x01));
    dlg_state("dlg-escape", d);
    // Leave nothing pressed, while a window of this process still has the
    // foreground (after, the keys would reach another program's window).
    static const WORD keys[] = {VK_SHIFT, VK_CONTROL, VK_MENU};
    for (unsigned i = 0; i < 3; i++)
        send_key(keys[i], 0, KEYEVENTF_KEYUP);
    pump_w(50);
    DestroyWindow(d);
    DestroyWindow(p);
    ActivateKeyboardLayout(was, 0);
    pump_w(100);
    tr_clear();
}

// ------------------------------------------------------------ code-page children

static const char *child_name_ = "cp";

static void cp_trace(const char *b) {
    head(child_name_, b);
    EnterCriticalSection(&tlock_);
    if (!tlen_)
        out("-");
    out_n(tbuf_, tlen_);
    tlen_ = 0;
    LeaveCriticalSection(&tlock_);
    out("\n");
}

static void child_main(void) {
    int at = arg_at("cpchild");
    static char name[40];
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    unsigned k = 0;
    while (cl[at] && cl[at] != ' ' && k < 38)
        name[k++] = (char)cl[at++];
    name[k] = 0;
    child_name_ = name;
    tr_init();
    user32_ = LoadLibraryW(L"user32.dll");
    imm32_ = LoadLibraryW(L"imm32.dll");
    inst = GetModuleHandleW(0);
    obs(child_name_, "acp", GetACP());
    {
        CPINFO ci;
        zero(&ci, sizeof ci);
        GetCPInfo(CP_ACP, &ci);
        obs(child_name_, "acp-maxchar", ci.MaxCharSize);
    }
    register_classes();
    HWND w = make_msgonly_w("W");
    HWND n = make_msgonly_a("N");
    HKL it = LoadKeyboardLayoutW(L"00000410", KLF_NOTELLSHELL | KLF_ACTIVATE);
    obs(child_name_, "it-loaded", it != 0);
    tr_clear();
    // Unicode to an ANSI window.
    PostMessageW(n, WM_CHAR, 0xE8, 1);
    pump_a(50);
    cp_trace("postw-to-a-e8");
    PostMessageW(n, WM_CHAR, 0x3042, 1);
    pump_a(50);
    cp_trace("postw-to-a-3042");
    PostMessageW(n, WM_CHAR, 0xD83D, 1);
    PostMessageW(n, WM_CHAR, 0xDE00, 1);
    pump_a(50);
    cp_trace("postw-to-a-surrogates");
    PostMessageW(n, WM_CHAR, 0x20AC, 1);
    pump_a(50);
    cp_trace("postw-to-a-20ac");
    PostMessageW(n, WM_CHAR, 0x0101, 1);
    pump_a(50);
    cp_trace("postw-to-a-0101");
    // The same retrieved with the Unicode functions: dispatched to the
    // ANSI procedure.
    PostMessageW(n, WM_CHAR, 0x3042, 1);
    pump_w(50);
    cp_trace("postw-to-a-3042-getw");
    SendMessageW(n, WM_CHAR, 0xE8, 1);
    cp_trace("sendw-to-a-e8");
    SendMessageW(n, WM_CHAR, 0x3042, 1);
    cp_trace("sendw-to-a-3042");
    SendMessageW(n, WM_CHAR, 0xD83D, 1);
    SendMessageW(n, WM_CHAR, 0xDE00, 1);
    cp_trace("sendw-to-a-surrogates");
    SendMessageW(n, WM_CHAR, 0x20AC, 1);
    cp_trace("sendw-to-a-20ac");
    // PeekMessageA's PM_NOREMOVE on a character that is two bytes.
    {
        PostMessageW(n, WM_CHAR, 0x3042, 1);
        MSG m;
        head(child_name_, "peeka-noremove-3042");
        for (int i = 0; i < 4; i++) {
            BOOL got = PeekMessageA(&m, 0, 0, 0, i < 2 ? PM_NOREMOVE : PM_REMOVE);
            out(i < 2 ? " p:" : " r:");
            if (got)
                out(numx(m.wParam));
            else
                out("none");
        }
        out("\n");
        pump_a(30);
        tr_clear();
    }
    // ANSI to a Unicode window: one byte, the two bytes of a DBCS
    // character, the three bytes of a UTF-8 one.
    PostMessageA(w, WM_CHAR, 0xE8, 1);
    pump_w(50);
    cp_trace("posta-to-w-e8");
    PostMessageA(w, WM_CHAR, 0x82, 1);
    PostMessageA(w, WM_CHAR, 0xA0, 1);
    pump_w(50);
    cp_trace("posta-to-w-82-a0");
    PostMessageA(w, WM_CHAR, 0xE3, 1);
    PostMessageA(w, WM_CHAR, 0x81, 1);
    PostMessageA(w, WM_CHAR, 0x82, 1);
    pump_w(50);
    cp_trace("posta-to-w-e3-81-82");
    PostMessageA(w, WM_CHAR, 0xC3, 1);
    PostMessageA(w, WM_CHAR, 0xA8, 1);
    pump_w(50);
    cp_trace("posta-to-w-c3-a8");
    SendMessageA(w, WM_CHAR, 0x82, 1);
    SendMessageA(w, WM_CHAR, 0xA0, 1);
    cp_trace("senda-to-w-82-a0");
    SendMessageA(w, WM_CHAR, 0xA082, 1);
    cp_trace("senda-to-w-a082");
    SendMessageA(w, WM_CHAR, 0x82A0, 1);
    cp_trace("senda-to-w-82a0");
    SendMessageA(w, WM_CHAR, 0xC3, 1);
    SendMessageA(w, WM_CHAR, 0xA8, 1);
    cp_trace("senda-to-w-c3-a8");
    // TranslateMessage for an ANSI window (Italian è).
    PostMessageW(n, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    pump_a(50);
    cp_trace("translate-it-oem1-to-a");
    PostMessageW(w, WM_KEYDOWN, VK_OEM_1, 0x001A0001);
    pump_w(50);
    cp_trace("translate-it-oem1-to-w");
    // The IME's characters.
    SendMessageW(n, WM_IME_CHAR, 0x3042, 1);
    cp_trace("sendw-imechar-to-a-3042");
    SendMessageW(n, WM_IME_CHAR, 0xE8, 1);
    cp_trace("sendw-imechar-to-a-e8");
    DefWindowProcA(n, WM_IME_CHAR, 0x82A0, 1);
    pump_a(30);
    cp_trace("defa-imechar-82a0");
    DefWindowProcA(n, WM_IME_CHAR, 0xA082, 1);
    pump_a(30);
    cp_trace("defa-imechar-a082");
    DefWindowProcA(n, WM_IME_CHAR, 0xE8, 1);
    pump_a(30);
    cp_trace("defa-imechar-e8");
    DefWindowProcW(w, WM_IME_CHAR, 0x3042, 1);
    pump_w(30);
    cp_trace("defw-imechar-3042");
    DefWindowProcA(n, WM_UNICHAR, 0x3042, 1);
    pump_a(30);
    cp_trace("defa-unichar-3042");
    DestroyWindow(w);
    DestroyWindow(n);
    obs(child_name_, "done", 1);
    ExitProcess(0);
}

static const struct {
    const char *name;
    const char *acp; // 0: no manifest
} children_[] = {{"cp-none", 0}, {"cp-utf8", "UTF-8"}, {"cp-ja", "ja-JP"}, {"cp-zh", "zh-CN"}};

static void wcat(WCHAR *d, const WCHAR *s) {
    while (*d)
        d++;
    while (*s)
        *d++ = *s++;
    *d = 0;
}
static void wcat_a(WCHAR *d, const char *s) {
    while (*d)
        d++;
    while (*s)
        *d++ = (WCHAR)(unsigned char)*s++;
    *d = 0;
}

static void family_codepages(void) {
    static WCHAR self[MAX_PATH], dir[MAX_PATH], exe[MAX_PATH], man[MAX_PATH], cmd[MAX_PATH * 2];
    GetModuleFileNameW(0, self, MAX_PATH);
    GetTempPathW(MAX_PATH, dir);
    wcat(dir, L"m9kbprobe");
    CreateDirectoryW(dir, 0);
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    SetHandleInformation(so, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    for (unsigned i = 0; i < sizeof children_ / sizeof children_[0]; i++) {
        exe[0] = 0;
        wcat(exe, dir);
        wcat(exe, L"\\");
        wcat_a(exe, children_[i].name);
        wcat(exe, L".exe");
        man[0] = 0;
        wcat(man, exe);
        wcat(man, L".manifest");
        DeleteFileW(man);
        int ok = CopyFileW(self, exe, FALSE);
        if (!ok) {
            obs("child-copy-error", children_[i].name, GetLastError());
            continue;
        }
        if (children_[i].acp) {
            static char text[1024];
            unsigned n = 0;
            const char *parts[] = {
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
                "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
                "<assemblyIdentity type=\"win32\" name=\"minwine.probe.keyboard\" version=\"1.0.0.0\" "
                "processorArchitecture=\"amd64\"/>\r\n"
                "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>\r\n"
                "<activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">",
                children_[i].acp, "</activeCodePage>\r\n</windowsSettings></application>\r\n</assembly>\r\n"};
            for (unsigned p = 0; p < 3; p++)
                for (const char *s = parts[p]; *s && n < sizeof text; s++)
                    text[n++] = *s;
            HANDLE f = CreateFileW(man, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
            DWORD wr = 0;
            if (f != INVALID_HANDLE_VALUE) {
                WriteFile(f, text, n, &wr, 0);
                CloseHandle(f);
            }
            if (wr != n) {
                obs("child-manifest-error", children_[i].name, GetLastError());
                continue;
            }
        }
        cmd[0] = 0;
        wcat(cmd, L"\"");
        wcat(cmd, exe);
        wcat(cmd, L"\" cpchild ");
        wcat_a(cmd, children_[i].name);
        STARTUPINFOW si;
        zero(&si, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdOutput = so;
        si.hStdError = so;
        si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        PROCESS_INFORMATION pi;
        zero(&pi, sizeof pi);
        if (!CreateProcessW(exe, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
            obs("child-create-error", children_[i].name, GetLastError());
            continue;
        }
        DWORD wr = WaitForSingleObject(pi.hProcess, 20000);
        DWORD code = 0;
        GetExitCodeProcess(pi.hProcess, &code);
        if (wr != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 1);
        head("child-exit", children_[i].name);
        dec(wr);
        out(" ");
        out(numx(code));
        out("\n");
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        DeleteFileW(exe);
        DeleteFileW(man);
    }
    RemoveDirectoryW(dir);
}

// ------------------------------------------------------------ toggles (run r4)

// Where a thread's Caps Lock and Num Lock toggle bits come from: a thread
// that existed before the lock keys were pressed elsewhere, a thread and a
// process started after, and that older thread once it is foreground and
// once it removes a key message. Both locks are turned off again at the end.

static volatile LONG tg_step_;
static HWND tg_b_;

static void tg_wait(LONG step) {
    DWORD end = GetTickCount() + 5000;
    while (InterlockedCompareExchange(&tg_step_, 0, 0) != step && (int)(end - GetTickCount()) > 0)
        Sleep(5);
}

static void tg_locks(const char *a) {
    head(a, "");
    dec(GetKeyState(VK_CAPITAL));
    out(" ");
    dec(GetKeyState(VK_NUMLOCK));
    out(" ");
    dec(GetKeyState(VK_SCROLL));
    out("\n");
}

static DWORD WINAPI toggles_b(void *p) {
    (void)p;
    tg_b_ = make_w("B", WS_OVERLAPPEDWINDOW);
    ShowWindow(tg_b_, SW_SHOWNA);
    pump_w(100);
    tg_locks("tg-b-initial");
    InterlockedExchange(&tg_step_, 1);
    tg_wait(2);
    tg_locks("tg-b-stale");
    obs_keys_nonzero("tg-b-stale-state");
    InterlockedExchange(&tg_step_, 3);
    tg_wait(4);
    pump_w(300);
    obs_s("tg-b-foreground", "", wtag(GetForegroundWindow()));
    obs_s("tg-b-focus", "", wtag(GetFocus()));
    tg_locks("tg-b-after-foreground");
    obs_trace("tg-b-foreground-trace", "");
    InterlockedExchange(&tg_step_, 5);
    tg_wait(6);
    pump_w(300);
    obs_trace("tg-b-q-trace", "");
    tg_locks("tg-b-after-q");
    InterlockedExchange(&tg_step_, 7);
    tg_wait(8);
    pump_w(300);
    obs_trace("tg-b-off-trace", "");
    tg_locks("tg-b-after-off");
    DestroyWindow(tg_b_);
    pump_w(50);
    InterlockedExchange(&tg_step_, 9);
    return 0;
}

static DWORD WINAPI toggles_new(void *p) {
    (void)p;
    tg_locks("tg-new-thread");
    obs_keys_nonzero("tg-new-thread-state");
    return 0;
}

/// "m9_keyboard_probe.exe tgchild": a process started with the locks on.
static void toggles_child(void) {
    user32_ = LoadLibraryW(L"user32.dll");
    tg_locks("tg-child");
    obs_keys_nonzero("tg-child-state");
    obs_hex("tg-child-async-capital", "", (WORD)GetAsyncKeyState(VK_CAPITAL));
    ExitProcess(0);
}

static void tg_child(void) {
    static WCHAR self[MAX_PATH], cmd[MAX_PATH * 2];
    GetModuleFileNameW(0, self, MAX_PATH);
    cmd[0] = 0;
    wcat(cmd, L"\"");
    wcat(cmd, self);
    wcat(cmd, L"\" tgchild");
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    SetHandleInformation(so, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = so;
    si.hStdError = so;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    if (!CreateProcessW(self, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        obs("tg-child-create-error", "", GetLastError());
        return;
    }
    DWORD wr = WaitForSingleObject(pi.hProcess, 20000);
    if (wr != WAIT_OBJECT_0)
        TerminateProcess(pi.hProcess, 1);
    obs("tg-child-wait", "", wr);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

static void family_toggles(void) {
    tags_reset();
    register_classes();
    load_layouts();
    HKL was = GetKeyboardLayout(0);
    ActivateKeyboardLayout(lay_h[0], 0);
    tg_locks("tg-initial");
    obs_hex("tg-async-capital-initial", "", (WORD)GetAsyncKeyState(VK_CAPITAL));
    InterlockedExchange(&tg_step_, 0);
    HANDLE tb = CreateThread(0, 0, toggles_b, 0, 0, 0);
    tg_wait(1);
    HWND a = make_w("A", WS_OVERLAPPEDWINDOW);
    ShowWindow(a, SW_SHOW);
    RK("tg-setforeground-a", SetForegroundWindow(a));
    SetFocus(a);
    pump_w(300);
    obs_s("tg-foreground", "", wtag(GetForegroundWindow()));
    tr_clear();
    trace_mods = 1;
    // Caps Lock and Num Lock on, through A.
    tap(VK_CAPITAL, 0x3A, 0);
    tap(VK_NUMLOCK, 0x45, KEYEVENTF_EXTENDEDKEY);
    tg_locks("tg-a-before-get");
    obs_hex("tg-async-capital", "", (WORD)GetAsyncKeyState(VK_CAPITAL));
    obs_hex("tg-async-numlock", "", (WORD)GetAsyncKeyState(VK_NUMLOCK));
    pump_w(300);
    obs_trace("tg-a-on-trace", "");
    tg_locks("tg-a-after-get");
    obs_keys_nonzero("tg-a-state");
    // A thread and a process started now.
    HANDLE tn = CreateThread(0, 0, toggles_new, 0, 0, 0);
    WaitForSingleObject(tn, 5000);
    CloseHandle(tn);
    tg_child();
    // The older thread: stale, then foreground, then a key removed.
    InterlockedExchange(&tg_step_, 2);
    tg_wait(3);
    RK("tg-setforeground-b", SetForegroundWindow(tg_b_));
    InterlockedExchange(&tg_step_, 4);
    tg_wait(5);
    tap('Q', 0x10, 0);
    InterlockedExchange(&tg_step_, 6);
    tg_wait(7);
    // Both off again, with B foreground; A is left as it was.
    tap(VK_CAPITAL, 0x3A, 0);
    tap(VK_NUMLOCK, 0x45, KEYEVENTF_EXTENDEDKEY);
    InterlockedExchange(&tg_step_, 8);
    tg_wait(9);
    WaitForSingleObject(tb, 5000);
    CloseHandle(tb);
    pump_w(100);
    tg_locks("tg-a-end");
    obs_hex("tg-async-capital-end", "", (WORD)GetAsyncKeyState(VK_CAPITAL));
    trace_mods = 0;
    DestroyWindow(a);
    ActivateKeyboardLayout(was, 0);
    pump_w(100);
    tr_clear();
}

/// A family that drives real keys through SendInput: where user32 has no
/// SendInput (minwine: post-M9), it is not run, and says so.
static int fam_si(const char *name, void (*f)(void)) {
    if (user32_ && GetProcAddress(user32_, "SendInput"))
        return fam(name, f);
    obs_s("family-absent", name, "sendinput");
    return 1;
}

void entry(void) {
    kernel32_ = GetModuleHandleW(L"kernel32.dll");
    if (arg_at("cpchild"))
        child_main();
    if (arg_at("tgchild"))
        toggles_child();
    tr_init();
    user32_ = LoadLibraryW(L"user32.dll");
    imm32_ = LoadLibraryW(L"imm32.dll");
    inst = GetModuleHandleW(0);
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    obs_s("imm32", "", imm32_ ? "loaded" : "absent");
    REPORT("user32", user32_, user32_names_);
    REPORT("imm32", imm32_, imm32_names_);
    obs("acp", "", GetACP());
    obs("oemcp", "", GetOEMCP());
    obs_hex("thread-locale", "", ((__typeof__(&GetThreadLocale))(void *)res(kernel32_, "GetThreadLocale"))());
    obs("keyboard-present", "", GetKeyboardType(0) != 0);
    if (fam("layouts", family_layouts) && fam("tables", family_tables) && fam("translate", family_translate) &&
        fam("defproc", family_defproc) && fam("keystate", family_keystate) && fam("accel", family_accel) &&
        fam("imm", family_imm) && fam_si("sendinput", family_sendinput) && fam_si("menubar", family_menubar) &&
        fam_si("controls", family_controls) && fam("codepages", family_codepages) &&
        fam_si("toggles", family_toggles))
        out("observe done\n");
    ExitProcess(0);
}
