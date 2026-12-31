// level: kernel32-only
// link: user32 imm32
// cflags: -ffreestanding -fno-builtin
// A window with a menu bar that has a menu in a menu, a context menu and an edit control that prints
// what a person at the desktop does to it, one line for each: a key, a click
// with its place and whether a finger or a pen made it, the wheel, a menu and
// its command, what an input method composes, the edit control's text, the
// clipboard's, and when the program
// is active. `cargo xtask scripted-desktop` is the person. It ends with File,
// Quit.

#include "k32.h"
#include <imm.h>

enum { NEW = 101, QUIT = 102, FIRST = 103, INNER = 104, SOMETHING = 201, EDIT = 301 };
static HWND edit;
static HMENU context;
static int in_use; // from "ready" to File, Quit

static void text(const char *label, const WCHAR *w) {
    // A character that is not ASCII is <its code>.
    char b[256];
    int n = 0;
    for (; *w && n < 249; w++) {
        if (*w < 128) {
            b[n++] = (char)*w;
            continue;
        }
        b[n++] = '<';
        for (int shift = 12; shift >= 0; shift -= 4)
            b[n++] = "0123456789ABCDEF"[*w >> shift & 15];
        b[n++] = '>';
    }
    b[n] = 0;
    str(label, b);
}

static void at(const char *label, LPARAM l) {
    out(label);
    out(" ");
    dec((short)LOWORD(l));
    out(",");
    dec((short)HIWORD(l));
    // The signature of a pen, and its touch bit.
    ULONG_PTR extra = GetMessageExtraInfo();
    if ((extra & 0xFFFFFF00) == 0xFF515700)
        out(extra & 0x80 ? " by touch" : " by pen");
    out("\n");
}

static void number(const char *label, long long v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

static void clipboard(HWND h) {
    if (!OpenClipboard(h)) {
        out("the clipboard did not open\n");
        return;
    }
    HANDLE d = GetClipboardData(CF_UNICODETEXT);
    const WCHAR *w = d ? GlobalLock(d) : 0;
    if (w) {
        text("clipboard", w);
        GlobalUnlock(d);
    } else {
        out("clipboard without text\n");
    }
    CloseClipboard();
}

static void composition(HWND h, LPARAM l) {
    WCHAR w[64];
    HIMC c = ImmGetContext(h);
    DWORD which = l & GCS_RESULTSTR ? GCS_RESULTSTR : l & GCS_COMPSTR ? GCS_COMPSTR : 0;
    LONG n = which ? ImmGetCompositionStringW(c, which, w, sizeof w - sizeof *w) : 0;
    if (n > 0) {
        w[n / sizeof *w] = 0;
        text(which == GCS_RESULTSTR ? "composed" : "composition", w);
        if (which == GCS_COMPSTR)
            number("cursor", ImmGetCompositionStringW(c, GCS_CURSORPOS, 0, 0));
    } else {
        out("composition gone\n");
    }
    ImmReleaseContext(h, c);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    static WCHAR now[128];
    switch (m) {
    case WM_ACTIVATEAPP:
        if (in_use)
            out(w ? "active\n" : "inactive\n");
        break;
    case WM_KEYDOWN: number("key down", (long long)w); break;
    case WM_KEYUP: number("key up", (long long)w); break;
    case WM_CHAR: number("character", (long long)w); break;
    case WM_LBUTTONDOWN:
        SetFocus(h);
        at("left button down", l);
        HIMC c = ImmGetContext(h);
        ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
        ImmReleaseContext(h, c);
        return 0;
    case WM_LBUTTONUP: at("left button up", l); return 0;
    case WM_LBUTTONDBLCLK: at("double click", l); return 0;
    case WM_MOUSEWHEEL: number("wheel", (short)HIWORD(w)); return 0;
    case WM_CONTEXTMENU:
        out("context menu\n");
        TrackPopupMenu(context, TPM_RIGHTBUTTON, (short)LOWORD(l), (short)HIWORD(l), 0, h, 0);
        return 0;
    case WM_INITMENUPOPUP: out("menu opens\n"); break;
    case WM_EXITMENULOOP: out("menus closed\n"); break;
    case WM_CLIPBOARDUPDATE: clipboard(h); return 0;
    case WM_IME_STARTCOMPOSITION: out("composition begins\n"); return 0;
    case WM_IME_COMPOSITION: composition(h, l); return 0;
    case WM_IME_ENDCOMPOSITION: out("composition ends\n"); return 0;
    case WM_COMMAND:
        if (LOWORD(w) == EDIT) {
            if (HIWORD(w) == EN_CHANGE) {
                GetWindowTextW(edit, now, 128);
                text("edit", now);
            }
            return 0;
        }
        number("command", LOWORD(w));
        if (LOWORD(w) == QUIT) {
            in_use = 0;
            DestroyWindow(h);
        }
        return 0;
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

void entry(void) {
    static WNDCLASSW wc;
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"MinwineScriptedDesktop";
    HMENU bar = CreateMenu(), file = CreatePopupMenu();
    AppendMenuW(file, MF_STRING, NEW, L"&New");
    AppendMenuW(file, MF_STRING, QUIT, L"&Quit");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)file, L"&File");
    HMENU more = CreatePopupMenu(), nested = CreatePopupMenu();
    AppendMenuW(nested, MF_STRING, INNER, L"&Inner");
    AppendMenuW(more, MF_STRING, FIRST, L"Fi&rst");
    AppendMenuW(more, MF_POPUP, (UINT_PTR)nested, L"&Nested");
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)more, L"&More");
    context = CreatePopupMenu();
    AppendMenuW(context, MF_STRING, SOMETHING, L"&Something");
    HWND h = 0;
    if (RegisterClassW(&wc))
        h = CreateWindowExW(0, wc.lpszClassName, L"minwine scripted desktop", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0,
                            640, 480, 0, bar, wc.hInstance, 0);
    edit = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"", WS_CHILD | WS_VISIBLE, 20, 200, 300, 28, h, (HMENU)EDIT,
                           wc.hInstance, 0);
    if (!h || !edit || !AddClipboardFormatListener(h)) {
        out("no window\n");
        ExitProcess(1);
    }
    SetFocus(h);
    out("ready\n");
    in_use = 1;
    MSG msg;
    while (GetMessageW(&msg, 0, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    out("ended\n");
    ExitProcess(0);
}
