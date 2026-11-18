// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 26 (D365): an observation-only probe of focus, activation, window
// relations, properties, capture, the clipboard, cursors and icons, the
// caret, menus, dialogs and the built-in controls, comctl32, drag and drop
// and the desktop helpers, on native Windows. No verdict and no golden:
// every line is "observe <name> <value...>" and the program exits 0.
//
// Windows print as tags ("A", "B", "C1", "D", "0", "desk", "menu", "x" for
// a window the probe did not name), never as values. Message traces are
// "<window>.<message>[:args]" in order, from the probe's own procedures
// and from subclassed controls; WM_GETOBJECT, WM_NCHITTEST, WM_SETCURSOR,
// mouse moves and timer messages are left out (they depend on the pointer
// and the system, not on the call). Every user32, gdi32, ole32 and
// comctl32 function is resolved at run time, so the probe also runs where
// one is missing ("observe missing <name>").
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// activate, threads, owner, props, capture, clipboard, cursor, caret, menu,
// controls, dialog, comctl, desktop, helpers, msgbox, dragdrop (last: a
// DoDragDrop that never returns stops only itself). Run as
// "m9_focus_probe.exe cbchild" it is the clipboard family's child process:
// it sets the clipboard and exits without destroying its window.

#include "m9probe.h"
#include <ole2.h>
#include <commctrl.h>

#ifndef OCR_NORMAL
#define OCR_NORMAL 32512
#endif
#ifndef OIC_SAMPLE
#define OIC_SAMPLE 32512
#endif
#ifndef OBM_CHECK
#define OBM_CHECK 32760
#endif

/// shlwapi's DLLVERSIONINFO, for comctl32's DllGetVersion.
typedef struct {
    DWORD cbSize, dwMajorVersion, dwMinorVersion, dwBuildNumber, dwPlatformID;
} DLLVERSIONINFO;

// m9probe.h's result macros take a name and a suffix; this probe's names
// are whole, so its forms take the name only.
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
/// The result and the error, the last error set to 12345 before the call.
#define RK(a, expr)                                                                                                    \
    do {                                                                                                               \
        SetLastError(12345);                                                                                           \
        long long r_ = (long long)(expr);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        obs2(a, "", r_, e_);                                                                                           \
    } while (0)

static HMODULE user32_, gdi32_, ole32_, cc5_, cc6_;
/// `n` from `m`, or a function returning 0. Missing names are printed once
/// per module at the start (`report_missing`), never in the middle of a line.
static FARPROC res(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    return p ? p : (FARPROC)(void *)missing_fn;
}
#define UF(name) ((__typeof__(&name))(void *)res(user32_, #name))
#define GF(name) ((__typeof__(&name))(void *)res(gdi32_, #name))
#define OF(name) ((__typeof__(&name))(void *)res(ole32_, #name))
// kernel32 functions minwine may lack, resolved at run time too.
static HMODULE kernel32_;
#define KF(name) ((__typeof__(&name))(void *)res(kernel32_, #name))
#define GetThreadLocale(...) KF(GetThreadLocale)(__VA_ARGS__)
#define GlobalAddAtomW(...) KF(GlobalAddAtomW)(__VA_ARGS__)
#define GlobalDeleteAtom(...) KF(GlobalDeleteAtom)(__VA_ARGS__)

// ------------------------------------------------------------ user32 by name

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define UnregisterClassW(...) UF(UnregisterClassW)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define CallWindowProcW(...) UF(CallWindowProcW)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define TranslateMessage(...) UF(TranslateMessage)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define GetWindowLongW(...) UF(GetWindowLongW)(__VA_ARGS__)
#define SetWindowLongW(...) UF(SetWindowLongW)(__VA_ARGS__)
#define GetWindowLongPtrW(...) UF(GetWindowLongPtrW)(__VA_ARGS__)
#define SetWindowLongPtrW(...) UF(SetWindowLongPtrW)(__VA_ARGS__)
#define GetClassLongPtrW(...) UF(GetClassLongPtrW)(__VA_ARGS__)
#define SetClassLongPtrW(...) UF(SetClassLongPtrW)(__VA_ARGS__)
#define GetDesktopWindow(...) UF(GetDesktopWindow)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)
#define IsWindowVisible(...) UF(IsWindowVisible)(__VA_ARGS__)
#define IsWindowEnabled(...) UF(IsWindowEnabled)(__VA_ARGS__)
#define EnableWindow(...) UF(EnableWindow)(__VA_ARGS__)
#define GetWindowTextW(...) UF(GetWindowTextW)(__VA_ARGS__)
#define SetWindowTextW(...) UF(SetWindowTextW)(__VA_ARGS__)
#define GetParent(...) UF(GetParent)(__VA_ARGS__)
#define SetParent(...) UF(SetParent)(__VA_ARGS__)
#define SetWindowPos(...) UF(SetWindowPos)(__VA_ARGS__)
#define GetWindowRect(...) UF(GetWindowRect)(__VA_ARGS__)
#define GetClientRect(...) UF(GetClientRect)(__VA_ARGS__)
#define ClientToScreen(...) UF(ClientToScreen)(__VA_ARGS__)
#define MapWindowPoints(...) UF(MapWindowPoints)(__VA_ARGS__)
#define SetTimer(...) UF(SetTimer)(__VA_ARGS__)
#define KillTimer(...) UF(KillTimer)(__VA_ARGS__)
#define GetDC(...) UF(GetDC)(__VA_ARGS__)
#define ReleaseDC(...) UF(ReleaseDC)(__VA_ARGS__)
#define GetSystemMetrics(...) UF(GetSystemMetrics)(__VA_ARGS__)
// focus and activation
#define GetActiveWindow(...) UF(GetActiveWindow)(__VA_ARGS__)
#define SetActiveWindow(...) UF(SetActiveWindow)(__VA_ARGS__)
#define GetFocus(...) UF(GetFocus)(__VA_ARGS__)
#define SetFocus(...) UF(SetFocus)(__VA_ARGS__)
#define GetForegroundWindow(...) UF(GetForegroundWindow)(__VA_ARGS__)
#define SetForegroundWindow(...) UF(SetForegroundWindow)(__VA_ARGS__)
#define BringWindowToTop(...) UF(BringWindowToTop)(__VA_ARGS__)
#define AttachThreadInput(...) UF(AttachThreadInput)(__VA_ARGS__)
#define AllowSetForegroundWindow(...) UF(AllowSetForegroundWindow)(__VA_ARGS__)
#define FlashWindowEx(...) UF(FlashWindowEx)(__VA_ARGS__)
#define LockWindowUpdate(...) UF(LockWindowUpdate)(__VA_ARGS__)
#define GetCapture(...) UF(GetCapture)(__VA_ARGS__)
#define SetCapture(...) UF(SetCapture)(__VA_ARGS__)
#define ReleaseCapture(...) UF(ReleaseCapture)(__VA_ARGS__)
#define GetWindowInfo(...) UF(GetWindowInfo)(__VA_ARGS__)
// relations
#define GetWindow(...) UF(GetWindow)(__VA_ARGS__)
#define GetAncestor(...) UF(GetAncestor)(__VA_ARGS__)
#define IsChild(...) UF(IsChild)(__VA_ARGS__)
#define EnumChildWindows(...) UF(EnumChildWindows)(__VA_ARGS__)
#define EnumThreadWindows(...) UF(EnumThreadWindows)(__VA_ARGS__)
#define FindWindowW(...) UF(FindWindowW)(__VA_ARGS__)
#define FindWindowExW(...) UF(FindWindowExW)(__VA_ARGS__)
#define GetLastActivePopup(...) UF(GetLastActivePopup)(__VA_ARGS__)
#define WindowFromPoint(...) UF(WindowFromPoint)(__VA_ARGS__)
#define ChildWindowFromPointEx(...) UF(ChildWindowFromPointEx)(__VA_ARGS__)
#define WindowFromDC(...) UF(WindowFromDC)(__VA_ARGS__)
#define GetClassNameW(...) UF(GetClassNameW)(__VA_ARGS__)
#define GetClassNameA(...) UF(GetClassNameA)(__VA_ARGS__)
#define GetClassInfoExW(...) UF(GetClassInfoExW)(__VA_ARGS__)
#define GetDlgCtrlID(...) UF(GetDlgCtrlID)(__VA_ARGS__)
#define GetDlgItem(...) UF(GetDlgItem)(__VA_ARGS__)
// properties
#define GetPropW(...) UF(GetPropW)(__VA_ARGS__)
#define SetPropW(...) UF(SetPropW)(__VA_ARGS__)
#define RemovePropW(...) UF(RemovePropW)(__VA_ARGS__)
// clipboard
#define OpenClipboard(...) UF(OpenClipboard)(__VA_ARGS__)
#define CloseClipboard(...) UF(CloseClipboard)(__VA_ARGS__)
#define EmptyClipboard(...) UF(EmptyClipboard)(__VA_ARGS__)
#define CountClipboardFormats(...) UF(CountClipboardFormats)(__VA_ARGS__)
#define EnumClipboardFormats(...) UF(EnumClipboardFormats)(__VA_ARGS__)
#define GetClipboardData(...) UF(GetClipboardData)(__VA_ARGS__)
#define SetClipboardData(...) UF(SetClipboardData)(__VA_ARGS__)
#define GetClipboardOwner(...) UF(GetClipboardOwner)(__VA_ARGS__)
#define GetOpenClipboardWindow(...) UF(GetOpenClipboardWindow)(__VA_ARGS__)
#define IsClipboardFormatAvailable(...) UF(IsClipboardFormatAvailable)(__VA_ARGS__)
#define RegisterClipboardFormatW(...) UF(RegisterClipboardFormatW)(__VA_ARGS__)
#define RegisterClipboardFormatA(...) UF(RegisterClipboardFormatA)(__VA_ARGS__)
#define GetClipboardFormatNameW(...) UF(GetClipboardFormatNameW)(__VA_ARGS__)
#define GetClipboardFormatNameA(...) UF(GetClipboardFormatNameA)(__VA_ARGS__)
#define GetClipboardSequenceNumber(...) UF(GetClipboardSequenceNumber)(__VA_ARGS__)
#define AddClipboardFormatListener(...) UF(AddClipboardFormatListener)(__VA_ARGS__)
#define RemoveClipboardFormatListener(...) UF(RemoveClipboardFormatListener)(__VA_ARGS__)
#define SetClipboardViewer(...) UF(SetClipboardViewer)(__VA_ARGS__)
#define ChangeClipboardChain(...) UF(ChangeClipboardChain)(__VA_ARGS__)
#define RegisterWindowMessageW(...) UF(RegisterWindowMessageW)(__VA_ARGS__)
#define RegisterWindowMessageA(...) UF(RegisterWindowMessageA)(__VA_ARGS__)
// cursors and icons
#define LoadCursorW(...) UF(LoadCursorW)(__VA_ARGS__)
#define LoadCursorA(...) UF(LoadCursorA)(__VA_ARGS__)
#define LoadIconW(...) UF(LoadIconW)(__VA_ARGS__)
#define LoadIconA(...) UF(LoadIconA)(__VA_ARGS__)
#define GetCursor(...) UF(GetCursor)(__VA_ARGS__)
#define SetCursor(...) UF(SetCursor)(__VA_ARGS__)
#define ShowCursor(...) UF(ShowCursor)(__VA_ARGS__)
#define DestroyCursor(...) UF(DestroyCursor)(__VA_ARGS__)
#define DestroyIcon(...) UF(DestroyIcon)(__VA_ARGS__)
#define CreateCursor(...) UF(CreateCursor)(__VA_ARGS__)
#define CreateIconIndirect(...) UF(CreateIconIndirect)(__VA_ARGS__)
#define CreateIconFromResource(...) UF(CreateIconFromResource)(__VA_ARGS__)
#define GetIconInfo(...) UF(GetIconInfo)(__VA_ARGS__)
#define CopyImage(...) UF(CopyImage)(__VA_ARGS__)
#define LoadImageW(...) UF(LoadImageW)(__VA_ARGS__)
#define DrawIconEx(...) UF(DrawIconEx)(__VA_ARGS__)
#define LoadBitmapW(...) UF(LoadBitmapW)(__VA_ARGS__)
// caret
#define CreateCaret(...) UF(CreateCaret)(__VA_ARGS__)
#define DestroyCaret(...) UF(DestroyCaret)(__VA_ARGS__)
#define ShowCaret(...) UF(ShowCaret)(__VA_ARGS__)
#define HideCaret(...) UF(HideCaret)(__VA_ARGS__)
#define SetCaretPos(...) UF(SetCaretPos)(__VA_ARGS__)
#define GetCaretPos(...) UF(GetCaretPos)(__VA_ARGS__)
#define GetCaretBlinkTime(...) UF(GetCaretBlinkTime)(__VA_ARGS__)
// menus
#define CreateMenu(...) UF(CreateMenu)(__VA_ARGS__)
#define CreatePopupMenu(...) UF(CreatePopupMenu)(__VA_ARGS__)
#define DestroyMenu(...) UF(DestroyMenu)(__VA_ARGS__)
#define IsMenu(...) UF(IsMenu)(__VA_ARGS__)
#define AppendMenuW(...) UF(AppendMenuW)(__VA_ARGS__)
#define AppendMenuA(...) UF(AppendMenuA)(__VA_ARGS__)
#define InsertMenuW(...) UF(InsertMenuW)(__VA_ARGS__)
#define InsertMenuItemW(...) UF(InsertMenuItemW)(__VA_ARGS__)
#define ModifyMenuW(...) UF(ModifyMenuW)(__VA_ARGS__)
#define DeleteMenu(...) UF(DeleteMenu)(__VA_ARGS__)
#define RemoveMenu(...) UF(RemoveMenu)(__VA_ARGS__)
#define CheckMenuItem(...) UF(CheckMenuItem)(__VA_ARGS__)
#define CheckMenuRadioItem(...) UF(CheckMenuRadioItem)(__VA_ARGS__)
#define EnableMenuItem(...) UF(EnableMenuItem)(__VA_ARGS__)
#define GetMenuItemCount(...) UF(GetMenuItemCount)(__VA_ARGS__)
#define GetMenuItemID(...) UF(GetMenuItemID)(__VA_ARGS__)
#define GetMenuItemInfoW(...) UF(GetMenuItemInfoW)(__VA_ARGS__)
#define SetMenuItemInfoW(...) UF(SetMenuItemInfoW)(__VA_ARGS__)
#define GetMenuState(...) UF(GetMenuState)(__VA_ARGS__)
#define GetMenuStringW(...) UF(GetMenuStringW)(__VA_ARGS__)
#define GetMenuInfo(...) UF(GetMenuInfo)(__VA_ARGS__)
#define SetMenuInfo(...) UF(SetMenuInfo)(__VA_ARGS__)
#define GetMenuBarInfo(...) UF(GetMenuBarInfo)(__VA_ARGS__)
#define SetMenuDefaultItem(...) UF(SetMenuDefaultItem)(__VA_ARGS__)
#define GetMenuDefaultItem(...) UF(GetMenuDefaultItem)(__VA_ARGS__)
#define SetMenuItemBitmaps(...) UF(SetMenuItemBitmaps)(__VA_ARGS__)
#define GetSubMenu(...) UF(GetSubMenu)(__VA_ARGS__)
#define GetMenu(...) UF(GetMenu)(__VA_ARGS__)
#define SetMenu(...) UF(SetMenu)(__VA_ARGS__)
#define DrawMenuBar(...) UF(DrawMenuBar)(__VA_ARGS__)
#define GetSystemMenu(...) UF(GetSystemMenu)(__VA_ARGS__)
#define LoadMenuW(...) UF(LoadMenuW)(__VA_ARGS__)
#define TrackPopupMenu(...) UF(TrackPopupMenu)(__VA_ARGS__)
#define TrackPopupMenuEx(...) UF(TrackPopupMenuEx)(__VA_ARGS__)
#define EndMenu(...) UF(EndMenu)(__VA_ARGS__)
// dialogs and controls
#define DialogBoxIndirectParamW(...) UF(DialogBoxIndirectParamW)(__VA_ARGS__)
#define CreateDialogIndirectParamW(...) UF(CreateDialogIndirectParamW)(__VA_ARGS__)
#define DialogBoxParamW(...) UF(DialogBoxParamW)(__VA_ARGS__)
#define CreateDialogParamW(...) UF(CreateDialogParamW)(__VA_ARGS__)
#define EndDialog(...) UF(EndDialog)(__VA_ARGS__)
#define IsDialogMessageW(...) UF(IsDialogMessageW)(__VA_ARGS__)
#define GetDlgItemTextW(...) UF(GetDlgItemTextW)(__VA_ARGS__)
#define GetDlgItemTextA(...) UF(GetDlgItemTextA)(__VA_ARGS__)
#define SetDlgItemTextW(...) UF(SetDlgItemTextW)(__VA_ARGS__)
#define SetDlgItemTextA(...) UF(SetDlgItemTextA)(__VA_ARGS__)
#define GetDlgItemInt(...) UF(GetDlgItemInt)(__VA_ARGS__)
#define SetDlgItemInt(...) UF(SetDlgItemInt)(__VA_ARGS__)
#define SendDlgItemMessageW(...) UF(SendDlgItemMessageW)(__VA_ARGS__)
#define CheckDlgButton(...) UF(CheckDlgButton)(__VA_ARGS__)
#define CheckRadioButton(...) UF(CheckRadioButton)(__VA_ARGS__)
#define IsDlgButtonChecked(...) UF(IsDlgButtonChecked)(__VA_ARGS__)
#define GetNextDlgTabItem(...) UF(GetNextDlgTabItem)(__VA_ARGS__)
#define GetNextDlgGroupItem(...) UF(GetNextDlgGroupItem)(__VA_ARGS__)
#define GetDialogBaseUnits(...) UF(GetDialogBaseUnits)(__VA_ARGS__)
#define MapDialogRect(...) UF(MapDialogRect)(__VA_ARGS__)
#define MessageBoxW(...) UF(MessageBoxW)(__VA_ARGS__)
#define GetComboBoxInfo(...) UF(GetComboBoxInfo)(__VA_ARGS__)
#define GetScrollInfo(...) UF(GetScrollInfo)(__VA_ARGS__)
#define SetScrollInfo(...) UF(SetScrollInfo)(__VA_ARGS__)
#define GetScrollPos(...) UF(GetScrollPos)(__VA_ARGS__)
#define SetScrollPos(...) UF(SetScrollPos)(__VA_ARGS__)
#define GetScrollRange(...) UF(GetScrollRange)(__VA_ARGS__)
#define SetScrollRange(...) UF(SetScrollRange)(__VA_ARGS__)
#define ShowScrollBar(...) UF(ShowScrollBar)(__VA_ARGS__)
#define GetScrollBarInfo(...) UF(GetScrollBarInfo)(__VA_ARGS__)
#define ScrollWindow(...) UF(ScrollWindow)(__VA_ARGS__)
// drawing and strings
#define GetSysColor(...) UF(GetSysColor)(__VA_ARGS__)
#define GetSysColorBrush(...) UF(GetSysColorBrush)(__VA_ARGS__)
#define DrawTextW(...) UF(DrawTextW)(__VA_ARGS__)
#define DrawTextExW(...) UF(DrawTextExW)(__VA_ARGS__)
#define DrawEdge(...) UF(DrawEdge)(__VA_ARGS__)
#define DrawFocusRect(...) UF(DrawFocusRect)(__VA_ARGS__)
#define DrawFrameControl(...) UF(DrawFrameControl)(__VA_ARGS__)
#define FrameRect(...) UF(FrameRect)(__VA_ARGS__)
#define LoadStringW(...) UF(LoadStringW)(__VA_ARGS__)
#define LoadStringA(...) UF(LoadStringA)(__VA_ARGS__)
// helpers
#define SetRect(...) UF(SetRect)(__VA_ARGS__)
#define SetRectEmpty(...) UF(SetRectEmpty)(__VA_ARGS__)
#define EqualRect(...) UF(EqualRect)(__VA_ARGS__)
#define InflateRect(...) UF(InflateRect)(__VA_ARGS__)
#define IntersectRect(...) UF(IntersectRect)(__VA_ARGS__)
#define OffsetRect(...) UF(OffsetRect)(__VA_ARGS__)
#define PtInRect(...) UF(PtInRect)(__VA_ARGS__)
#define CharUpperW(...) UF(CharUpperW)(__VA_ARGS__)
#define CharLowerW(...) UF(CharLowerW)(__VA_ARGS__)
#define CharLowerBuffW(...) UF(CharLowerBuffW)(__VA_ARGS__)
#define IsCharAlphaW(...) UF(IsCharAlphaW)(__VA_ARGS__)
#define IsCharAlphaNumericW(...) UF(IsCharAlphaNumericW)(__VA_ARGS__)
#define IsCharUpperW(...) UF(IsCharUpperW)(__VA_ARGS__)
#define IsCharLowerW(...) UF(IsCharLowerW)(__VA_ARGS__)
#define CharToOemA(...) UF(CharToOemA)(__VA_ARGS__)
#define CharToOemBuffW(...) UF(CharToOemBuffW)(__VA_ARGS__)
#define OemToCharA(...) UF(OemToCharA)(__VA_ARGS__)
#define OemToCharBuffA(...) UF(OemToCharBuffA)(__VA_ARGS__)
#define MessageBeep(...) UF(MessageBeep)(__VA_ARGS__)

// gdi32
#define CreateBitmap(...) GF(CreateBitmap)(__VA_ARGS__)
#define CreateCompatibleDC(...) GF(CreateCompatibleDC)(__VA_ARGS__)
#define CreateCompatibleBitmap(...) GF(CreateCompatibleBitmap)(__VA_ARGS__)
#define DeleteDC(...) GF(DeleteDC)(__VA_ARGS__)
#define DeleteObject(...) GF(DeleteObject)(__VA_ARGS__)
#define SelectObject(...) GF(SelectObject)(__VA_ARGS__)
#define GetObjectW(...) GF(GetObjectW)(__VA_ARGS__)
#define GetObjectType(...) GF(GetObjectType)(__VA_ARGS__)

static const char *const user32_names_[] = {
    "RegisterClassExW",
    "UnregisterClassW",
    "CreateWindowExW",
    "DestroyWindow",
    "ShowWindow",
    "DefWindowProcW",
    "CallWindowProcW",
    "PeekMessageW",
    "TranslateMessage",
    "DispatchMessageW",
    "SendMessageW",
    "PostMessageW",
    "MsgWaitForMultipleObjects",
    "GetWindowLongW",
    "SetWindowLongW",
    "GetWindowLongPtrW",
    "SetWindowLongPtrW",
    "GetClassLongPtrW",
    "SetClassLongPtrW",
    "GetDesktopWindow",
    "IsWindow",
    "IsWindowVisible",
    "IsWindowEnabled",
    "EnableWindow",
    "GetWindowTextW",
    "SetWindowTextW",
    "GetParent",
    "SetParent",
    "SetWindowPos",
    "GetWindowRect",
    "GetClientRect",
    "ClientToScreen",
    "MapWindowPoints",
    "SetTimer",
    "KillTimer",
    "GetDC",
    "ReleaseDC",
    "GetSystemMetrics",
    "GetActiveWindow",
    "SetActiveWindow",
    "GetFocus",
    "SetFocus",
    "GetForegroundWindow",
    "SetForegroundWindow",
    "BringWindowToTop",
    "AttachThreadInput",
    "AllowSetForegroundWindow",
    "FlashWindowEx",
    "LockWindowUpdate",
    "GetCapture",
    "SetCapture",
    "ReleaseCapture",
    "GetWindowInfo",
    "GetWindow",
    "GetAncestor",
    "IsChild",
    "EnumChildWindows",
    "EnumThreadWindows",
    "FindWindowW",
    "FindWindowExW",
    "GetLastActivePopup",
    "WindowFromPoint",
    "ChildWindowFromPointEx",
    "WindowFromDC",
    "GetClassNameW",
    "GetClassNameA",
    "GetClassInfoExW",
    "GetDlgCtrlID",
    "GetDlgItem",
    "GetPropW",
    "SetPropW",
    "RemovePropW",
    "OpenClipboard",
    "CloseClipboard",
    "EmptyClipboard",
    "CountClipboardFormats",
    "EnumClipboardFormats",
    "GetClipboardData",
    "SetClipboardData",
    "GetClipboardOwner",
    "GetOpenClipboardWindow",
    "IsClipboardFormatAvailable",
    "RegisterClipboardFormatW",
    "RegisterClipboardFormatA",
    "GetClipboardFormatNameW",
    "GetClipboardFormatNameA",
    "GetClipboardSequenceNumber",
    "AddClipboardFormatListener",
    "RemoveClipboardFormatListener",
    "SetClipboardViewer",
    "ChangeClipboardChain",
    "RegisterWindowMessageW",
    "RegisterWindowMessageA",
    "LoadCursorW",
    "LoadCursorA",
    "LoadIconW",
    "LoadIconA",
    "GetCursor",
    "SetCursor",
    "ShowCursor",
    "DestroyCursor",
    "DestroyIcon",
    "CreateCursor",
    "CreateIconIndirect",
    "CreateIconFromResource",
    "GetIconInfo",
    "CopyImage",
    "LoadImageW",
    "DrawIconEx",
    "LoadBitmapW",
    "CreateCaret",
    "DestroyCaret",
    "ShowCaret",
    "HideCaret",
    "SetCaretPos",
    "GetCaretPos",
    "GetCaretBlinkTime",
    "CreateMenu",
    "CreatePopupMenu",
    "DestroyMenu",
    "IsMenu",
    "AppendMenuW",
    "AppendMenuA",
    "InsertMenuW",
    "InsertMenuItemW",
    "ModifyMenuW",
    "DeleteMenu",
    "RemoveMenu",
    "CheckMenuItem",
    "CheckMenuRadioItem",
    "EnableMenuItem",
    "GetMenuItemCount",
    "GetMenuItemID",
    "GetMenuItemInfoW",
    "SetMenuItemInfoW",
    "GetMenuState",
    "GetMenuStringW",
    "GetMenuInfo",
    "SetMenuInfo",
    "GetMenuBarInfo",
    "SetMenuDefaultItem",
    "GetMenuDefaultItem",
    "SetMenuItemBitmaps",
    "GetSubMenu",
    "GetMenu",
    "SetMenu",
    "DrawMenuBar",
    "GetSystemMenu",
    "LoadMenuW",
    "TrackPopupMenu",
    "TrackPopupMenuEx",
    "EndMenu",
    "DialogBoxIndirectParamW",
    "CreateDialogIndirectParamW",
    "DialogBoxParamW",
    "CreateDialogParamW",
    "EndDialog",
    "IsDialogMessageW",
    "GetDlgItemTextW",
    "GetDlgItemTextA",
    "SetDlgItemTextW",
    "SetDlgItemTextA",
    "GetDlgItemInt",
    "SetDlgItemInt",
    "SendDlgItemMessageW",
    "CheckDlgButton",
    "CheckRadioButton",
    "IsDlgButtonChecked",
    "GetNextDlgTabItem",
    "GetNextDlgGroupItem",
    "GetDialogBaseUnits",
    "MapDialogRect",
    "MessageBoxW",
    "GetComboBoxInfo",
    "GetScrollInfo",
    "SetScrollInfo",
    "GetScrollPos",
    "SetScrollPos",
    "GetScrollRange",
    "SetScrollRange",
    "ShowScrollBar",
    "GetScrollBarInfo",
    "ScrollWindow",
    "GetSysColor",
    "GetSysColorBrush",
    "DrawTextW",
    "DrawTextExW",
    "DrawEdge",
    "DrawFocusRect",
    "DrawFrameControl",
    "FrameRect",
    "LoadStringW",
    "LoadStringA",
    "SetRect",
    "SetRectEmpty",
    "EqualRect",
    "InflateRect",
    "IntersectRect",
    "OffsetRect",
    "PtInRect",
    "CharUpperW",
    "CharLowerW",
    "CharLowerBuffW",
    "IsCharAlphaW",
    "IsCharAlphaNumericW",
    "IsCharUpperW",
    "IsCharLowerW",
    "CharToOemA",
    "CharToOemBuffW",
    "OemToCharA",
    "OemToCharBuffA",
    "MessageBeep",
    "GetWindowThreadProcessId",
    "EnumPropsExW",
    "wsprintfW",
};
static const char *const gdi32_names_[] = {
    "CreateBitmap",
    "CreateCompatibleDC",
    "CreateCompatibleBitmap",
    "DeleteDC",
    "DeleteObject",
    "SelectObject",
    "GetObjectW",
    "GetObjectType",
};
static const char *const ole32_names_[] = {
    "DoDragDrop",
    "CoInitializeEx",
    "RegisterDragDrop",
    "RevokeDragDrop",
    "OleInitialize",
    "OleUninitialize",
};
static const char *const kernel32_names_[] = {
    "GetThreadLocale",
    "GlobalAddAtomW",
    "GlobalDeleteAtom",
};
static const char *const comctl32_names_[] = {
    "InitCommonControlsEx",
    "ImageList_Create",
    "ImageList_GetImageCount",
    "ImageList_Add",
    "ImageList_AddMasked",
    "ImageList_GetIconSize",
    "ImageList_GetImageInfo",
    "ImageList_ReplaceIcon",
    "ImageList_GetIcon",
    "ImageList_Draw",
    "ImageList_SetIconSize",
    "ImageList_Remove",
    "ImageList_BeginDrag",
    "ImageList_DragEnter",
    "ImageList_DragMove",
    "ImageList_DragShowNolock",
    "ImageList_EndDrag",
    "ImageList_Destroy",
    "CreatePropertySheetPageW",
    "DestroyPropertySheetPage",
    "_TrackMouseEvent",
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
static HWND desk;

// ------------------------------------------------------------ window tags

static HWND tag_h[24];
static const char *tag_n[24];
static WNDPROC tag_old[24];

static void tags_reset(void) {
    for (int i = 0; i < 24; i++) {
        tag_h[i] = 0;
        tag_n[i] = 0;
        tag_old[i] = 0;
    }
}

static int tag_slot(HWND h) {
    for (int i = 0; i < 24; i++)
        if (tag_h[i] == h && h)
            return i;
    return -1;
}

static void tag_set(HWND h, const char *n) {
    if (!h)
        return;
    int i = tag_slot(h);
    if (i < 0)
        for (i = 0; i < 24 && tag_h[i]; i++)
            ;
    if (i < 24) {
        tag_h[i] = h;
        tag_n[i] = n;
    }
}

static int class_is(HWND h, const WCHAR *name) {
    WCHAR c[64];
    int n = GetClassNameW(h, c, 64);
    return n > 0 && weq(c, name);
}

/// The window's tag: its name, "0", "desk", "menu" (a menu window), or "x".
static const char *wtag(HWND h) {
    if (!h)
        return "0";
    if (h == desk)
        return "desk";
    int i = tag_slot(h);
    if (i >= 0)
        return tag_n[i];
    if (class_is(h, L"#32768"))
        return "menu";
    return "x";
}

static const char *after_tag(HWND h) {
    switch ((LONG_PTR)h) {
    case 0:
        return "top";
    case 1:
        return "bottom";
    case -1:
        return "topmost";
    case -2:
        return "notopmost";
    }
    return wtag(h);
}

// ------------------------------------------------------------ trace

static int tracing;
static char tb_[200];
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

/// The trace's line; tracing stops.
static void otr(const char *a) {
    tracing = 0;
    obs_trace(a, "trace");
}

#define TRACE(name, stmt)                                                                                              \
    do {                                                                                                               \
        pump();                                                                                                        \
        tr_clear();                                                                                                    \
        tracing = 1;                                                                                                   \
        stmt;                                                                                                          \
        pump();                                                                                                        \
        otr(name);                                                                                                     \
    } while (0)

static void pump(void);

static void trace_msg(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (!tracing)
        return;
    switch (m) {
    case WM_GETOBJECT:
    case WM_NCHITTEST:
    case WM_SETCURSOR:
    case WM_MOUSEMOVE:
    case WM_NCMOUSEMOVE:
    case WM_NCMOUSELEAVE:
    case WM_MOUSELEAVE:
    case WM_TIMER:
    case 0x118: // WM_SYSTIMER (caret blink)
        return;
    }
    // The tag is computed before the lock: GetClassNameW may send nothing,
    // but keep the trace buffer's lock short.
    char t[200];
    unsigned k = 0;
    tb_reset();
    tb_s(wtag(h));
    tb_s(".");
    switch (m) {
    case WM_CREATE: tb_s("create"); break;
    case WM_NCCREATE: tb_s("nccreate"); break;
    case WM_DESTROY: tb_s("destroy"); break;
    case WM_NCDESTROY: tb_s("ncdestroy"); break;
    case WM_MOVE: tb_s("move"); break;
    case WM_SIZE: tb_s("size:"); tb_n((long long)wp); break;
    case WM_ACTIVATE:
        tb_s("act:");
        tb_n(LOWORD(wp));
        tb_s(",");
        tb_n(HIWORD(wp));
        tb_s(",");
        tb_s(wtag((HWND)lp));
        break;
    case WM_SETFOCUS: tb_s("setfocus:"); tb_s(wtag((HWND)wp)); break;
    case WM_KILLFOCUS: tb_s("killfocus:"); tb_s(wtag((HWND)wp)); break;
    case WM_ENABLE: tb_s("enable:"); tb_n((long long)wp); break;
    case WM_SETTEXT: tb_s("settext"); break;
    case WM_GETTEXT: tb_s("gettext"); break;
    case WM_GETTEXTLENGTH: tb_s("gettextlen"); break;
    case WM_PAINT: tb_s("paint"); break;
    case WM_CLOSE: tb_s("close"); break;
    case WM_ERASEBKGND: tb_s("erase"); break;
    case WM_SHOWWINDOW: tb_s("show:"); tb_n((long long)wp); tb_s(","); tb_n(lp); break;
    case WM_ACTIVATEAPP:
        tb_s("actapp:");
        tb_n((long long)wp);
        tb_s(",");
        tb_s((DWORD)lp == GetCurrentThreadId() ? "self" : lp == 0 ? "0" : "thread");
        break;
    case WM_CANCELMODE: tb_s("cancelmode"); break;
    case WM_CHILDACTIVATE: tb_s("childact"); break;
    case WM_MOUSEACTIVATE: tb_s("mouseact"); break;
    case WM_GETMINMAXINFO: tb_s("minmax"); break;
    case WM_WINDOWPOSCHANGING:
    case WM_WINDOWPOSCHANGED: {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        tb_s(m == WM_WINDOWPOSCHANGING ? "posing:" : "posed:");
        tb_x(p->flags);
        if (!(p->flags & SWP_NOZORDER)) {
            tb_s(",");
            tb_s(after_tag(p->hwndInsertAfter));
        }
        break;
    }
    case WM_GETICON: tb_s("geticon:"); tb_n((long long)wp); break;
    case WM_SETICON: tb_s("seticon:"); tb_n((long long)wp); break;
    case WM_NCCALCSIZE: tb_s("nccalc:"); tb_n((long long)wp); break;
    case WM_NCPAINT: tb_s("ncpaint"); break;
    case WM_NCACTIVATE:
        tb_s("ncact:");
        tb_n((long long)wp);
        if (lp) {
            tb_s(",");
            tb_s(lp == -1 ? "-1" : wtag((HWND)lp));
        }
        break;
    case WM_GETDLGCODE: tb_s("getdlgcode"); break;
    case WM_SETFONT: tb_s("setfont"); break;
    case WM_GETFONT: tb_s("getfont"); break;
    case WM_NOTIFYFORMAT: tb_s("notifyformat"); break;
    case WM_STYLECHANGING: tb_s("stylechanging:"); tb_n((long long)(int)wp); break;
    case WM_STYLECHANGED: tb_s("stylechanged:"); tb_n((long long)(int)wp); break;
    case WM_INITDIALOG: tb_s("initdialog:"); tb_s(wtag((HWND)wp)); break;
    case WM_NEXTDLGCTL: tb_s("nextdlgctl:"); tb_n((long long)wp); tb_s(","); tb_n(lp); break;
    case WM_COMMAND:
        tb_s("cmd:");
        tb_n(LOWORD(wp));
        tb_s(",");
        tb_n(HIWORD(wp));
        tb_s(",");
        tb_s(wtag((HWND)lp));
        break;
    case WM_SYSCOMMAND: tb_s("syscmd:"); tb_x(wp & 0xFFF0); break;
    case WM_INITMENU: tb_s("initmenu"); break;
    case WM_INITMENUPOPUP: tb_s("initpopup:"); tb_n(LOWORD(lp)); tb_s(","); tb_n(HIWORD(lp)); break;
    case WM_MENUSELECT: tb_s("menusel:"); tb_n(LOWORD(wp)); tb_s(","); tb_x(HIWORD(wp)); break;
    case WM_MENUCHAR: tb_s("menuchar"); break;
    case WM_ENTERIDLE: tb_s("idle:"); tb_n((long long)wp); break;
    case WM_UNINITMENUPOPUP: tb_s("uninitpopup"); break;
    case WM_MENUCOMMAND: tb_s("menucmd:"); tb_n((long long)wp); break;
    case WM_ENTERMENULOOP: tb_s("entermenu:"); tb_n((long long)wp); break;
    case WM_EXITMENULOOP: tb_s("exitmenu:"); tb_n((long long)wp); break;
    case WM_CONTEXTMENU: tb_s("contextmenu"); break;
    case WM_PARENTNOTIFY: tb_s("pnotify:"); tb_x(LOWORD(wp)); tb_s(","); tb_n(HIWORD(wp)); break;
    case WM_CAPTURECHANGED: tb_s("capchg:"); tb_s(wtag((HWND)lp)); break;
    case WM_IME_SETCONTEXT: tb_s("imectx:"); tb_n((long long)wp); break;
    case WM_IME_NOTIFY: tb_s("imenotify:"); tb_n((long long)wp); break;
    case WM_RENDERFORMAT: tb_s("render:"); tb_x(wp); break;
    case WM_RENDERALLFORMATS: tb_s("renderall"); break;
    case WM_DESTROYCLIPBOARD: tb_s("destroycb"); break;
    case WM_DRAWCLIPBOARD: tb_s("drawcb"); break;
    case WM_CHANGECBCHAIN: tb_s("changecb"); break;
    case WM_CLIPBOARDUPDATE: tb_s("cbupdate"); break;
    case WM_QUERYNEWPALETTE: tb_s("qnewpal"); break;
    case 0x31F: tb_s("dwmnc:"); tb_n((long long)wp); break;
    case WM_CHANGEUISTATE: tb_s("chguistate:"); tb_x(wp); break;
    case WM_UPDATEUISTATE: tb_s("upduistate:"); tb_x(wp); break;
    case WM_QUERYUISTATE: tb_s("queryuistate"); break;
    case WM_KEYDOWN: tb_s("keydown:"); tb_x(wp); break;
    case WM_KEYUP: tb_s("keyup:"); tb_x(wp); break;
    case WM_CHAR: tb_s("char:"); tb_x(wp); break;
    case WM_SYSKEYDOWN: tb_s("syskeydown:"); tb_x(wp); break;
    case WM_NOTIFY: tb_s("notify"); break;
    case WM_DRAWITEM: tb_s("drawitem:"); tb_n((long long)wp); break;
    case WM_MEASUREITEM: tb_s("measureitem:"); tb_n((long long)wp); break;
    case WM_DELETEITEM: tb_s("deleteitem:"); tb_n((long long)wp); break;
    case WM_COMPAREITEM: tb_s("compareitem:"); tb_n((long long)wp); break;
    case WM_HSCROLL: tb_s("hscroll:"); tb_n(LOWORD(wp)); break;
    case WM_VSCROLL: tb_s("vscroll:"); tb_n(LOWORD(wp)); break;
    case WM_CTLCOLORMSGBOX:
    case WM_CTLCOLOREDIT:
    case WM_CTLCOLORLISTBOX:
    case WM_CTLCOLORBTN:
    case WM_CTLCOLORDLG:
    case WM_CTLCOLORSCROLLBAR:
    case WM_CTLCOLORSTATIC:
        tb_s("ctlcolor:");
        tb_n(m - WM_CTLCOLORMSGBOX);
        tb_s(",");
        tb_s(wtag((HWND)lp));
        break;
    case DM_GETDEFID: tb_s("dm-getdefid"); break;
    default:
        tb_x(m);
    }
    while (tb_[k] && k < sizeof t - 1) {
        t[k] = tb_[k];
        k++;
    }
    t[k] = 0;
    tr(t);
}

// ------------------------------------------------------------ helpers

static void pump(void) {
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Wait for `h` up to `ms`, serving sent and posted messages meanwhile.
static DWORD wait_pumping(HANDLE h, DWORD ms) {
    DWORD start = GetTickCount();
    for (;;) {
        DWORD spent = GetTickCount() - start;
        if (spent >= ms)
            return WAIT_TIMEOUT;
        DWORD w = MsgWaitForMultipleObjects(1, &h, FALSE, ms - spent, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0)
            return w;
        if (w == WAIT_OBJECT_0 + 1)
            pump();
        else if (w == WAIT_FAILED)
            return w;
    }
}

static void obs_w(const char *a, HWND h) {
    DWORD e = GetLastError();
    head(a, "");
    out(wtag(h));
    out(" ");
    dec(e);
    out("\n");
}

/// A window result as a tag, then the error (12345 before the call).
#define RT(a, expr)                                                                                                    \
    do {                                                                                                               \
        SetLastError(12345);                                                                                           \
        HWND h_ = (HWND)(expr);                                                                                        \
        obs_w(a, h_);                                                                                                  \
    } while (0)

static void st(const char *name) {
    // The values first: a missing function's line must not split this one.
    const char *a = wtag(GetActiveWindow()), *f = wtag(GetFocus()), *g = wtag(GetForegroundWindow());
    const char *c = wtag(GetCapture());
    head("state", name);
    out("active=");
    out(a);
    out(" focus=");
    out(f);
    out(" fg=");
    out(g);
    out(" capture=");
    out(c);
    out("\n");
}

static void obs_text(const char *a, HWND h) {
    WCHAR b[128];
    fill(b, sizeof b, 0);
    int n = GetWindowTextW(h, b, 128);
    obs_name(a, "", b, n > 0 && n < 128 ? (unsigned)n : 0);
}

static void obs_rect(const char *a, const RECT *r) {
    head(a, "");
    dec(r->left);
    out(",");
    dec(r->top);
    out(",");
    dec(r->right);
    out(",");
    dec(r->bottom);
    out("\n");
}

/// A window's rectangle relative to the client origin of `rel` (or the screen).
static void obs_wrect(const char *a, HWND h, HWND rel) {
    RECT r;
    zero(&r, sizeof r);
    GetWindowRect(h, &r);
    if (rel)
        MapWindowPoints(0, rel, (POINT *)&r, 2);
    obs_rect(a, &r);
}

static void obs_class(const char *a, HWND h) {
    WCHAR c[64];
    fill(c, sizeof c, 0);
    int n = GetClassNameW(h, c, 64);
    obs_name(a, "", c, n > 0 && n < 64 ? (unsigned)n : 0);
}

// ------------------------------------------------------------ the test class

static int skip_activate_def;  // WM_ACTIVATE answered without DefWindowProc
static int render_mode;        // WM_RENDERFORMAT: 1 renders, 0 does not
static int render_all;         // WM_RENDERALLFORMATS renders
static UINT probe_fmt;         // the registered clipboard format
static HWND next_viewer;
static int menu_info_wanted;   // WM_ENTERIDLE prints the menu window once
static const WCHAR rendered_text[] = L"rendered";

static HGLOBAL gtext(const WCHAR *s) {
    unsigned n = wlen(s) + 1;
    HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, n * 2);
    if (g) {
        WCHAR *p = (WCHAR *)GlobalLock(g);
        cp_(p, s, n * 2);
        GlobalUnlock(g);
    }
    return g;
}

static HGLOBAL gbytes(const char *s, unsigned n) {
    HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, n);
    if (g) {
        char *p = (char *)GlobalLock(g);
        cp_(p, s, n);
        GlobalUnlock(g);
    }
    return g;
}

static void menu_window_info(HWND m) {
    obs_s("menu-window", "", wtag(m));
    if (!m)
        return;
    obs_class("menu-window-class", m);
    obs_hex("menu-window-style", "", (unsigned)GetWindowLongW(m, GWL_STYLE));
    obs_hex("menu-window-exstyle", "", (unsigned)GetWindowLongW(m, GWL_EXSTYLE));
    obs_s("menu-window-parent", "", wtag(GetParent(m)));
    obs_s("menu-window-owner", "", wtag(GetWindow(m, GW_OWNER)));
    obs_s("menu-window-capture", "", wtag(GetCapture()));
    obs_s("menu-window-active", "", wtag(GetActiveWindow()));
    obs_s("menu-window-focus", "", wtag(GetFocus()));
    obs("menu-window-visible", "", IsWindowVisible(m));
    obs_s("menu-window-thread", "", rel(UF(GetWindowThreadProcessId)(m, 0), GetCurrentThreadId()));
    obs_wrect("menu-window-rect", m, 0);
}

static LRESULT CALLBACK proc_t(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(h, m, wp, lp);
    switch (m) {
    case WM_ACTIVATE:
        if (skip_activate_def)
            return 0;
        break;
    case WM_RENDERFORMAT:
        if (render_mode) {
            HGLOBAL g = wp == CF_UNICODETEXT ? gtext(rendered_text) : gbytes("fmtdata", 8);
            HANDLE r = SetClipboardData((UINT)wp, g);
            tr(r == g ? "render-set:same" : r == 0 ? "render-set:0" : "render-set:other");
        }
        return 0;
    case WM_RENDERALLFORMATS:
        if (render_all) {
            BOOL o = OpenClipboard(h);
            tr(o ? "renderall-open:1" : "renderall-open:0");
            tr(GetClipboardOwner() == h ? "renderall-owner:self" : "renderall-owner:other");
            HGLOBAL g = gtext(rendered_text);
            tr(SetClipboardData(CF_UNICODETEXT, g) == g ? "renderall-set:same" : "renderall-set:other");
            if (o)
                CloseClipboard();
        }
        return 0;
    case WM_DRAWCLIPBOARD:
        if (next_viewer)
            SendMessageW(next_viewer, m, wp, lp);
        return 0;
    case WM_CHANGECBCHAIN:
        if ((HWND)wp == next_viewer)
            next_viewer = (HWND)lp;
        else if (next_viewer)
            SendMessageW(next_viewer, m, wp, lp);
        return 0;
    case WM_ENTERIDLE:
        if (menu_info_wanted && wp == MSGF_MENU) {
            menu_info_wanted = 0;
            menu_window_info((HWND)lp);
        }
        break;
    }
    return DefWindowProcW(h, m, wp, lp);
}

/// Subclass procedure for a tagged control: trace, then its own procedure.
static LRESULT CALLBACK proc_sub(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(h, m, wp, lp);
    int i = tag_slot(h);
    WNDPROC old = i >= 0 ? tag_old[i] : 0;
    return old ? CallWindowProcW(old, h, m, wp, lp) : DefWindowProcW(h, m, wp, lp);
}

static void subclass(HWND h, const char *n) {
    tag_set(h, n);
    int i = tag_slot(h);
    if (i >= 0)
        tag_old[i] = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)proc_sub);
}

static ATOM reg(const WCHAR *name, WNDPROC p, HCURSOR cur, HICON icon) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = p;
    wc.hInstance = inst;
    wc.lpszClassName = name;
    wc.hCursor = cur;
    wc.hIcon = icon;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    return RegisterClassExW(&wc);
}

/// A top-level window of the test class, hidden, tagged `n`.
static HWND top(const char *n, int x, int y) {
    HWND h = CreateWindowExW(0, L"M9Fo", L"Probe", WS_OVERLAPPEDWINDOW, x, y, 300, 240, 0, 0, inst, 0);
    tag_set(h, n);
    return h;
}

static HWND child(HWND parent, const char *n, int id, DWORD style, int x, int y) {
    HWND h = CreateWindowExW(0, L"M9Fo", L"Child", WS_CHILD | style, x, y, 60, 40, parent, (HMENU)(LONG_PTR)id, inst, 0);
    tag_set(h, n);
    return h;
}

// ------------------------------------------------------------ the other thread

static HANDLE oth_cmd, oth_done, oth_thread;
static void (*oth_fn)(void);
static DWORD oth_tid;
static HWND oth_w;

static DWORD WINAPI oth_main(void *p) {
    (void)p;
    oth_tid = GetCurrentThreadId();
    SetEvent(oth_done);
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &oth_cmd, FALSE, INFINITE, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0) {
            if (!oth_fn)
                break;
            oth_fn();
            SetEvent(oth_done);
        }
        pump();
    }
    if (oth_w)
        DestroyWindow(oth_w);
    oth_w = 0;
    return 0;
}

static void oth_start(void) {
    oth_cmd = CreateEventW(0, FALSE, FALSE, 0);
    oth_done = CreateEventW(0, FALSE, FALSE, 0);
    oth_thread = CreateThread(0, 0, oth_main, 0, 0, 0);
    WaitForSingleObject(oth_done, 10000);
}

/// Run `f` on the other thread; this thread serves messages meanwhile.
static void on_other(void (*f)(void)) {
    oth_fn = f;
    SetEvent(oth_cmd);
    if (wait_pumping(oth_done, 15000) != WAIT_OBJECT_0)
        obs_s("other-thread", "", "timeout");
}

static void oth_stop(void) {
    oth_fn = 0;
    SetEvent(oth_cmd);
    wait_pumping(oth_thread, 10000);
    CloseHandle(oth_thread);
    CloseHandle(oth_cmd);
    CloseHandle(oth_done);
    oth_tid = 0;
}

static void oth_make_window(void) {
    oth_w = CreateWindowExW(0, L"M9Fo", L"Other", WS_OVERLAPPEDWINDOW, 400, 120, 300, 240, 0, 0, inst, 0);
    tag_set(oth_w, "O");
}
static void oth_show_window(void) {
    ShowWindow(oth_w, SW_SHOW);
    pump();
}
static int oth_state_n;
static void oth_state(void) {
    static const char *const n[] = {"other-thread-1", "other-thread-2", "other-thread-3", "other-thread-4",
                                    "other-thread-5", "other-thread-6", "other-thread-7", "other-thread-8"};
    st(n[oth_state_n++ & 7]);
}

// ------------------------------------------------------------ activate

static void family_activate(void) {
    tags_reset();
    st("start");
    HWND a, b;
    TRACE("act-create-hidden", a = top("A", 60, 60));
    st("after-create-hidden");
    TRACE("act-show-a", RK("act-show-a", ShowWindow(a, SW_SHOW)));
    st("after-show-a");
    {
        WINDOWINFO wi;
        zero(&wi, sizeof wi);
        wi.cbSize = sizeof wi;
        RK("act-windowinfo-a", GetWindowInfo(a, &wi));
        obs_hex("act-windowinfo-a-status", "", wi.dwWindowStatus);
        obs_hex("act-windowinfo-a-style", "", wi.dwStyle);
        obs2("act-windowinfo-a-borders", "", wi.cxWindowBorders, wi.cyWindowBorders);
        obs_s("act-windowinfo-a-atom", "", wi.atomWindowType ? "atom" : "zero");
    }
    b = top("B", 120, 120);
    TRACE("act-show-b-noactivate", RK("act-show-b-noactivate", ShowWindow(b, SW_SHOWNOACTIVATE)));
    st("after-show-b-noactivate");
    TRACE("act-show-b", RK("act-show-b", ShowWindow(b, SW_SHOW)));
    st("after-show-b");
    TRACE("act-showna-on-hidden", {
        HWND c = top("C", 180, 180);
        RK("act-showna", ShowWindow(c, SW_SHOWNA));
        st("after-showna");
        DestroyWindow(c);
    });
    st("after-c-destroyed");
    TRACE("act-setactive-a", RT("act-setactive-a", SetActiveWindow(a)));
    st("after-setactive-a");
    TRACE("act-setactive-a-again", RT("act-setactive-a-again", SetActiveWindow(a)));
    TRACE("act-setfocus-b", RT("act-setfocus-b", SetFocus(b)));
    st("after-setfocus-b");
    TRACE("act-setfocus-null", RT("act-setfocus-null", SetFocus(0)));
    st("after-setfocus-null");
    TRACE("act-setfocus-b-again", RT("act-setfocus-b-again", SetFocus(b)));
    st("after-setfocus-b-again");
    TRACE("act-setforeground-a", RK("act-setforeground-a", SetForegroundWindow(a)));
    st("after-setforeground-a");
    TRACE("act-bringtotop-b", RK("act-bringtotop-b", BringWindowToTop(b)));
    st("after-bringtotop-b");
    TRACE("act-swp-top-a", RK("act-swp-top-a", SetWindowPos(a, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)));
    st("after-swp-top-a");
    TRACE("act-swp-top-b-noactivate",
          RK("act-swp-top-b-noactivate",
             SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)));
    st("after-swp-top-b-noactivate");
    HWND act = GetActiveWindow();
    obs_s("act-minimize-target", "", wtag(act));
    TRACE("act-minimize-active", RK("act-minimize-active", ShowWindow(act, SW_MINIMIZE)));
    st("after-minimize-active");
    TRACE("act-restore", RK("act-restore", ShowWindow(act, SW_RESTORE)));
    st("after-restore");
    act = GetActiveWindow();
    obs_s("act-hide-target", "", wtag(act));
    TRACE("act-hide-active", RK("act-hide-active", ShowWindow(act, SW_HIDE)));
    st("after-hide-active");
    TRACE("act-show-hidden-again", RK("act-show-hidden-again", ShowWindow(act, SW_SHOW)));
    st("after-show-hidden-again");
    // DefWindowProc's WM_ACTIVATE gives the focus.
    skip_activate_def = 1;
    TRACE("act-setactive-skipdef", RT("act-setactive-skipdef", SetActiveWindow(GetActiveWindow() == a ? b : a)));
    st("after-setactive-skipdef");
    skip_activate_def = 0;
    // Disabling the focus window.
    SetActiveWindow(a);
    SetFocus(a);
    pump();
    TRACE("act-disable-focus", RK("act-disable-focus", EnableWindow(a, FALSE)));
    st("after-disable-focus");
    RT("act-setfocus-disabled", SetFocus(a));
    RT("act-setactive-disabled", SetActiveWindow(a));
    st("after-setactive-disabled");
    TRACE("act-enable-again", RK("act-enable-again", EnableWindow(a, TRUE)));
    st("after-enable-again");
    // A child with the focus.
    SetActiveWindow(b);
    pump();
    HWND c1;
    TRACE("act-create-child", c1 = child(b, "C1", 11, WS_VISIBLE, 10, 10));
    TRACE("act-setfocus-child", RT("act-setfocus-child", SetFocus(c1)));
    st("after-setfocus-child");
    TRACE("act-setactive-child", RT("act-setactive-child", SetActiveWindow(c1)));
    st("after-setactive-child");
    TRACE("act-hide-focus-child", RK("act-hide-focus-child", ShowWindow(c1, SW_HIDE)));
    st("after-hide-focus-child");
    ShowWindow(c1, SW_SHOW);
    SetFocus(c1);
    pump();
    TRACE("act-setfocus-from-child-to-a", RT("act-setfocus-from-child-to-a", SetFocus(a)));
    st("after-setfocus-from-child-to-a");
    SetFocus(c1);
    pump();
    st("before-destroy-focus-child");
    TRACE("act-destroy-focus-child", RK("act-destroy-focus-child", DestroyWindow(c1)));
    st("after-destroy-focus-child");
    // WS_EX_NOACTIVATE and a disabled window shown.
    HWND n = CreateWindowExW(WS_EX_NOACTIVATE, L"M9Fo", L"N", WS_OVERLAPPEDWINDOW, 200, 200, 200, 150, 0, 0, inst, 0);
    tag_set(n, "N");
    TRACE("act-show-noactivate-style", ShowWindow(n, SW_SHOW));
    st("after-show-noactivate-style");
    TRACE("act-setactive-noactivate-style", RT("act-setactive-noactivate-style", SetActiveWindow(n)));
    st("after-setactive-noactivate-style");
    DestroyWindow(n);
    HWND d = CreateWindowExW(0, L"M9Fo", L"D", WS_OVERLAPPEDWINDOW | WS_DISABLED, 200, 200, 200, 150, 0, 0, inst, 0);
    tag_set(d, "Dis");
    TRACE("act-show-disabled", ShowWindow(d, SW_SHOW));
    st("after-show-disabled");
    DestroyWindow(d);
    // Bad arguments.
    RT("act-setactive-garbage", SetActiveWindow((HWND)0x12345678));
    RT("act-setactive-null", SetActiveWindow(0));
    st("after-setactive-null");
    SetActiveWindow(a);
    RT("act-setactive-desktop", SetActiveWindow(desk));
    RT("act-setfocus-garbage", SetFocus((HWND)0x12345678));
    RT("act-setfocus-desktop", SetFocus(desk));
    RK("act-setforeground-null", SetForegroundWindow(0));
    RK("act-setforeground-garbage", SetForegroundWindow((HWND)0x12345678));
    RK("act-bringtotop-garbage", BringWindowToTop((HWND)0x12345678));
    // Destroying the active window.
    SetActiveWindow(a);
    SetFocus(a);
    pump();
    st("before-destroy-active");
    TRACE("act-destroy-active", RK("act-destroy-active", DestroyWindow(a)));
    st("after-destroy-active");
    TRACE("act-destroy-last", RK("act-destroy-last", DestroyWindow(b)));
    st("after-destroy-last");
}

// ------------------------------------------------------------ threads

static HWND thr_a;
static void oth_setfocus_a(void) {
    RT("thr-other-setfocus-a", SetFocus(thr_a));
}
static void oth_setactive_a(void) {
    RT("thr-other-setactive-a", SetActiveWindow(thr_a));
}

static void family_threads(void) {
    tags_reset();
    HWND a = top("A", 60, 60);
    thr_a = a;
    ShowWindow(a, SW_SHOW);
    SetFocus(a);
    pump();
    st("thr-start");
    oth_start();
    on_other(oth_make_window);
    TRACE("thr-other-show", on_other(oth_show_window));
    st("thr-after-other-show");
    on_other(oth_state);
    RT("thr-setactive-other", SetActiveWindow(oth_w));
    RT("thr-setfocus-other", SetFocus(oth_w));
    st("thr-after-set-other");
    TRACE("thr-setforeground-other", RK("thr-setforeground-other", SetForegroundWindow(oth_w)));
    st("thr-after-setforeground-other");
    on_other(oth_state);
    TRACE("thr-setforeground-a", RK("thr-setforeground-a", SetForegroundWindow(a)));
    st("thr-after-setforeground-a");
    on_other(oth_state);
    // Attached input: one active window and focus for both threads.
    DWORD me = GetCurrentThreadId();
    TRACE("thr-attach", RK("thr-attach", AttachThreadInput(me, oth_tid, TRUE)));
    st("thr-after-attach");
    on_other(oth_state);
    TRACE("thr-attached-setfocus-other", RT("thr-attached-setfocus-other", SetFocus(oth_w)));
    st("thr-after-attached-setfocus-other");
    on_other(oth_state);
    TRACE("thr-attached-other-setfocus-a", on_other(oth_setfocus_a));
    st("thr-after-attached-other-setfocus-a");
    TRACE("thr-attached-other-setactive-a", on_other(oth_setactive_a));
    TRACE("thr-attached-setactive-other", RT("thr-attached-setactive-other", SetActiveWindow(oth_w)));
    st("thr-after-attached-setactive-other");
    TRACE("thr-detach", RK("thr-detach", AttachThreadInput(me, oth_tid, FALSE)));
    st("thr-after-detach");
    on_other(oth_state);
    RK("thr-detach-again", AttachThreadInput(me, oth_tid, FALSE));
    RK("thr-attach-self", AttachThreadInput(me, me, TRUE));
    RK("thr-attach-zero", AttachThreadInput(me, 0, TRUE));
    RK("thr-attach-garbage", AttachThreadInput(me, 0x7FFFFFF0, TRUE));
    RK("thr-attach-reverse", AttachThreadInput(oth_tid, me, TRUE));
    RK("thr-attach-twice", AttachThreadInput(oth_tid, me, TRUE));
    RK("thr-detach-reverse", AttachThreadInput(oth_tid, me, FALSE));
    // Destroying the other thread's active window.
    oth_stop();
    pump();
    st("thr-after-other-gone");
    DestroyWindow(a);
}

// ------------------------------------------------------------ owner

static char enum_buf[400];
static unsigned enum_len;
static BOOL CALLBACK enum_cb(HWND h, LPARAM lp) {
    (void)lp;
    const char *t = wtag(h);
    if (lp && t[0] == 'x' && t[1] == 0)
        return TRUE; // EnumThreadWindows: only the probe's windows
    while (*t && enum_len < sizeof enum_buf - 2)
        enum_buf[enum_len++] = *t++;
    enum_buf[enum_len++] = ' ';
    return TRUE;
}
static void obs_enum(const char *a) {
    head(a, "");
    if (enum_len)
        out_n(enum_buf, enum_len - 1);
    else
        out("-");
    out("\n");
    enum_len = 0;
}

static void obs_zorder(const char *a, HWND first) {
    head(a, "");
    int k = 0;
    for (HWND h = first; h && k < 20; h = GetWindow(h, GW_HWNDNEXT), k++) {
        const char *t = wtag(h);
        if (t[0] == 'x' && t[1] == 0)
            continue;
        out(t);
        out(" ");
    }
    out("\n");
}

static void family_owner(void) {
    tags_reset();
    HWND a = top("A", 60, 60);
    ShowWindow(a, SW_SHOW);
    pump();
    HWND p, c1, c2, g, p2;
    TRACE("own-create-popup",
          p = CreateWindowExW(0, L"M9Fo", L"P", WS_POPUP | WS_CAPTION | WS_SYSMENU, 100, 100, 150, 100, a, 0, inst, 0));
    tag_set(p, "P");
    obs_w("own-popup", p);
    TRACE("own-create-child-visible", c1 = child(a, "C1", 101, WS_VISIBLE, 10, 10));
    TRACE("own-create-child-hidden", c2 = child(a, "C2", 102, 0, 80, 10));
    TRACE("own-create-grandchild", g = child(c1, "G", 201, WS_VISIBLE, 5, 5));
    p2 = CreateWindowExW(0, L"M9Fo", L"P2", WS_OVERLAPPEDWINDOW, 140, 140, 150, 100, a, 0, inst, 0);
    tag_set(p2, "P2");
    // Children of a window of another thread and orphans.
    RT("own-child-no-parent", CreateWindowExW(0, L"M9Fo", L"X", WS_CHILD, 0, 0, 10, 10, 0, 0, inst, 0));
    RT("own-child-garbage-parent",
       CreateWindowExW(0, L"M9Fo", L"X", WS_CHILD, 0, 0, 10, 10, (HWND)0x12345678, 0, inst, 0));
    RT("own-popup-garbage-owner",
       CreateWindowExW(0, L"M9Fo", L"X", WS_POPUP, 0, 0, 10, 10, (HWND)0x12345678, 0, inst, 0));
    HWND cp = CreateWindowExW(0, L"M9Fo", L"X", WS_POPUP, 0, 0, 10, 10, c1, 0, inst, 0);
    tag_set(cp, "PC");
    obs_s("own-popup-owned-by-child-owner", "", wtag(GetWindow(cp, GW_OWNER)));
    DestroyWindow(cp);
    // Relations.
    const HWND ws[6] = {a, p, c1, c2, g, p2};
    const char *wn[6] = {"a", "p", "c1", "c2", "g", "p2"};
    for (int i = 0; i < 6; i++) {
        head("own-parent-error", wn[i]);
        SetLastError(12345);
        HWND gp = GetParent(ws[i]);
        dec(GetLastError());
        out("\n");
        const char *t1 = wtag(gp), *t2 = wtag(GetWindow(ws[i], GW_OWNER)), *t3 = wtag(GetAncestor(ws[i], GA_PARENT));
        const char *t4 = wtag(GetAncestor(ws[i], GA_ROOT)), *t5 = wtag(GetAncestor(ws[i], GA_ROOTOWNER));
        const char *t6 = wtag((HWND)GetWindowLongPtrW(ws[i], GWLP_HWNDPARENT));
        int id = GetDlgCtrlID(ws[i]), vis = IsWindowVisible(ws[i]);
        head("own-rel", wn[i]);
        out("parent=");
        out(t1);
        out(" owner=");
        out(t2);
        out(" ga-parent=");
        out(t3);
        out(" ga-root=");
        out(t4);
        out(" ga-rootowner=");
        out(t5);
        out(" hwndparent=");
        out(t6);
        out(" id=");
        dec(id);
        out(" visible=");
        dec(vis);
        out("\n");
    }
    RT("own-ancestor-bad-flag", GetAncestor(c1, 7));
    RT("own-ancestor-desktop", GetAncestor(desk, GA_PARENT));
    RT("own-window-bad-cmd", GetWindow(a, 99));
    RT("own-child-of-a", GetWindow(a, GW_CHILD));
    RT("own-child-of-c2", GetWindow(c2, GW_CHILD));
    obs_zorder("own-children-zorder", GetWindow(a, GW_CHILD));
    RT("own-child-first", GetWindow(c1, GW_HWNDFIRST));
    RT("own-child-last", GetWindow(c1, GW_HWNDLAST));
    RT("own-child-prev-first", GetWindow(GetWindow(a, GW_CHILD), GW_HWNDPREV));
    RT("own-a-prev", GetWindow(a, GW_HWNDPREV));
    RT("own-enabledpopup", GetWindow(a, GW_ENABLEDPOPUP));
    RK("own-ischild-a-g", IsChild(a, g));
    RK("own-ischild-a-c1", IsChild(a, c1));
    RK("own-ischild-c1-c2", IsChild(c1, c2));
    RK("own-ischild-a-p", IsChild(a, p));
    RK("own-ischild-a-a", IsChild(a, a));
    RK("own-ischild-garbage", IsChild((HWND)0x12345678, c1));
    RK("own-ischild-desktop-a", IsChild(desk, a));
    RT("own-dlgitem-102", GetDlgItem(a, 102));
    RT("own-dlgitem-201", GetDlgItem(a, 201));
    RT("own-dlgitem-999", GetDlgItem(a, 999));
    RT("own-dlgitem-garbage", GetDlgItem((HWND)0x12345678, 1));
    RK("own-dlgctrlid-top", GetDlgCtrlID(a));
    RK("own-dlgctrlid-garbage", GetDlgCtrlID((HWND)0x12345678));
    // Enumeration.
    RK("own-enumchild-a", EnumChildWindows(a, enum_cb, 0));
    obs_enum("own-enumchild-a-order");
    RK("own-enumchild-c2", EnumChildWindows(c2, enum_cb, 0));
    obs_enum("own-enumchild-c2-order");
    RK("own-enumthread", EnumThreadWindows(GetCurrentThreadId(), enum_cb, 1));
    obs_enum("own-enumthread-order");
    RK("own-enumthread-garbage", EnumThreadWindows(0x7FFFFFF0, enum_cb, 1));
    obs_enum("own-enumthread-garbage-order");
    // Find.
    RT("own-find-class-title", FindWindowW(L"M9Fo", L"P"));
    RT("own-find-title-child", FindWindowW(0, L"Child"));
    RT("own-find-missing", FindWindowW(L"M9FoMissing", 0));
    RT("own-findex-child-first", FindWindowExW(a, 0, L"M9Fo", 0));
    RT("own-findex-child-next", FindWindowExW(a, FindWindowExW(a, 0, L"M9Fo", 0), L"M9Fo", 0));
    RT("own-findex-grandchild-from-a", FindWindowExW(a, 0, 0, L"Child"));
    RT("own-findex-garbage", FindWindowExW((HWND)0x12345678, 0, 0, 0));
    // Class names and class information.
    {
        WCHAR cn[64];
        char ca[64];
        fill(cn, sizeof cn, 0x55);
        RK("own-classname", GetClassNameW(c1, cn, 64));
        obs_name("own-classname-text", "", cn, 4);
        fill(cn, sizeof cn, 0x55);
        RK("own-classname-short", GetClassNameW(c1, cn, 3));
        obs_hex("own-classname-short-unit2", "", cn[2]);
        RK("own-classname-zero", GetClassNameW(c1, cn, 0));
        RK("own-classname-garbage", GetClassNameW((HWND)0x12345678, cn, 64));
        fill(ca, sizeof ca, 0x55);
        RK("own-classname-a", GetClassNameA(c1, ca, 64));
        obs_bytes("own-classname-a-bytes", "", ca, 4);
        WNDCLASSEXW wc;
        zero(&wc, sizeof wc);
        wc.cbSize = sizeof wc;
        RK("own-classinfo", GetClassInfoExW(inst, L"M9Fo", &wc));
        obs_hex("own-classinfo-style", "", wc.style);
        obs_s("own-classinfo-name", "", wc.lpszClassName == 0 ? "zero" : weq(wc.lpszClassName, L"M9Fo") ? "same" : "other");
        zero(&wc, sizeof wc);
        wc.cbSize = sizeof wc;
        RK("own-classinfo-missing", GetClassInfoExW(inst, L"M9FoMissing", &wc));
        zero(&wc, sizeof wc);
        wc.cbSize = 0;
        RK("own-classinfo-cbsize0", GetClassInfoExW(inst, L"M9Fo", &wc));
        RK("own-classinfo-other-instance", GetClassInfoExW((HINSTANCE)0x10000, L"M9Fo", &wc));
    }
    // Points.
    {
        POINT pt = {20, 20};
        ClientToScreen(c1, &pt);
        RT("own-wfp-child", WindowFromPoint(pt));
        POINT pg = {7, 7};
        ClientToScreen(g, &pg);
        RT("own-wfp-grandchild", WindowFromPoint(pg));
        POINT pa = {200, 150};
        ClientToScreen(a, &pa);
        RT("own-wfp-client", WindowFromPoint(pa));
        POINT pc = {40, 5};
        RECT wr;
        GetWindowRect(a, &wr);
        pc.x = wr.left + 60;
        pc.y = wr.top + 5;
        RT("own-wfp-caption", WindowFromPoint(pc));
        POINT ph = {90, 20};
        ClientToScreen(a, &ph);
        RT("own-wfp-hidden-child-area", WindowFromPoint(ph));
        EnableWindow(c1, FALSE);
        RT("own-wfp-disabled-child", WindowFromPoint(pt));
        EnableWindow(c1, TRUE);
        HWND s = CreateWindowExW(0, L"Static", L"st", WS_CHILD | WS_VISIBLE, 150, 10, 60, 40, a, (HMENU)103, inst, 0);
        tag_set(s, "S");
        POINT ps = {170, 20};
        ClientToScreen(a, &ps);
        RT("own-wfp-static", WindowFromPoint(ps));
        POINT q = {20, 20};
        RT("own-cwfp-all", ChildWindowFromPointEx(a, q, CWP_ALL));
        POINT q2 = {90, 20};
        RT("own-cwfp-hidden-all", ChildWindowFromPointEx(a, q2, CWP_ALL));
        RT("own-cwfp-hidden-skip", ChildWindowFromPointEx(a, q2, CWP_SKIPINVISIBLE));
        POINT q3 = {12, 12};
        RT("own-cwfp-grandchild-area", ChildWindowFromPointEx(a, q3, CWP_ALL));
        POINT q4 = {-5, -5};
        RT("own-cwfp-outside", ChildWindowFromPointEx(a, q4, CWP_ALL));
        POINT q5 = {170, 20};
        RT("own-cwfp-static", ChildWindowFromPointEx(a, q5, CWP_SKIPTRANSPARENT));
        DestroyWindow(s);
    }
    // Owned windows follow the owner.
    ShowWindow(p, SW_SHOWNOACTIVATE);
    ShowWindow(p2, SW_SHOWNOACTIVATE);
    pump();
    obs_zorder("own-top-zorder", GetWindow(a, GW_HWNDFIRST));
    TRACE("own-owner-to-top", SetWindowPos(a, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE));
    obs_zorder("own-top-zorder-after", GetWindow(a, GW_HWNDFIRST));
    TRACE("own-activate-popup", SetActiveWindow(p));
    st("own-after-activate-popup");
    RT("own-lastactivepopup", GetLastActivePopup(a));
    SetActiveWindow(a);
    RT("own-lastactivepopup-after", GetLastActivePopup(a));
    TRACE("own-minimize-owner", ShowWindow(a, SW_MINIMIZE));
    obs("own-popup-visible-after-minimize", "", IsWindowVisible(p));
    TRACE("own-restore-owner", ShowWindow(a, SW_RESTORE));
    obs("own-popup-visible-after-restore", "", IsWindowVisible(p));
    TRACE("own-hide-owner", ShowWindow(a, SW_HIDE));
    obs("own-popup-visible-after-hide", "", IsWindowVisible(p));
    obs("own-child-visible-after-hide", "", IsWindowVisible(c1));
    ShowWindow(a, SW_SHOW);
    // Re-parenting a child.
    TRACE("own-setparent-child", RT("own-setparent-child", SetParent(c2, c1)));
    RT("own-parent-after-setparent", GetParent(c2));
    RT("own-setparent-to-desktop", SetParent(c2, 0));
    obs_hex("own-setparent-to-desktop-style", "", (unsigned)GetWindowLongW(c2, GWL_STYLE));
    RT("own-parent-after-desktop", GetParent(c2));
    // Destruction order.
    TRACE("own-destroy-owner", RK("own-destroy-owner", DestroyWindow(a)));
    for (int i = 1; i < 6; i++) {
        head("own-alive-after-destroy", wn[i]);
        dec(IsWindow(ws[i]));
        out("\n");
    }
    DestroyWindow(c2);
    DestroyWindow(p2);
}

// ------------------------------------------------------------ props

static int prop_count;
static BOOL CALLBACK prop_cb(HWND h, LPWSTR s, HANDLE d, ULONG_PTR p) {
    (void)h;
    (void)s;
    (void)d;
    (void)p;
    prop_count++;
    return TRUE;
}

static void oth_prop(void) {
    RK("prop-other-thread-get", (LONG_PTR)GetPropW(thr_a, L"Name"));
    RK("prop-other-thread-set", SetPropW(thr_a, L"FromOther", (HANDLE)7));
}

static void family_props(void) {
    tags_reset();
    HWND a = top("A", 60, 60);
    thr_a = a;
    RK("prop-get-missing", (LONG_PTR)GetPropW(a, L"Name"));
    RK("prop-set", SetPropW(a, L"Name", (HANDLE)0x1234));
    RK("prop-get", (LONG_PTR)GetPropW(a, L"Name"));
    RK("prop-get-case", (LONG_PTR)GetPropW(a, L"nAME"));
    RK("prop-set-replace", SetPropW(a, L"NAME", (HANDLE)0x5678));
    RK("prop-get-replaced", (LONG_PTR)GetPropW(a, L"Name"));
    ATOM at = GlobalAddAtomW(L"Name");
    RK("prop-get-by-atom", (LONG_PTR)GetPropW(a, (LPCWSTR)(ULONG_PTR)at));
    GlobalDeleteAtom(at);
    ATOM at2 = GlobalAddAtomW(L"M9FoAtomProp");
    RK("prop-set-atom", SetPropW(a, (LPCWSTR)(ULONG_PTR)at2, (HANDLE)9));
    RK("prop-get-atom-by-name", (LONG_PTR)GetPropW(a, L"M9FoAtomProp"));
    RK("prop-set-zero", SetPropW(a, L"Zero", 0));
    RK("prop-get-zero", (LONG_PTR)GetPropW(a, L"Zero"));
    RK("prop-get-empty-name", (LONG_PTR)GetPropW(a, L""));
    RK("prop-set-empty-name", SetPropW(a, L"", (HANDLE)3));
    RK("prop-get-null-name", (LONG_PTR)GetPropW(a, 0));
    RK("prop-set-null-name", SetPropW(a, 0, (HANDLE)3));
    prop_count = 0;
    RK("prop-enum", UF(EnumPropsExW)(a, prop_cb, 0));
    obs("prop-enum-count", "", prop_count);
    RK("prop-remove", (LONG_PTR)RemovePropW(a, L"name"));
    RK("prop-remove-again", (LONG_PTR)RemovePropW(a, L"Name"));
    RK("prop-get-after-remove", (LONG_PTR)GetPropW(a, L"Name"));
    RK("prop-remove-atom", (LONG_PTR)RemovePropW(a, (LPCWSTR)(ULONG_PTR)at2));
    GlobalDeleteAtom(at2);
    RK("prop-set-garbage", SetPropW((HWND)0x12345678, L"Name", (HANDLE)1));
    RK("prop-get-garbage", (LONG_PTR)GetPropW((HWND)0x12345678, L"Name"));
    RK("prop-remove-garbage", (LONG_PTR)RemovePropW((HWND)0x12345678, L"Name"));
    RK("prop-set-desktop", SetPropW(desk, L"M9FoDesk", (HANDLE)1));
    RemovePropW(desk, L"M9FoDesk");
    SetPropW(a, L"Name", (HANDLE)0x42);
    oth_start();
    on_other(oth_prop);
    oth_stop();
    RK("prop-get-set-by-other", (LONG_PTR)GetPropW(a, L"FromOther"));
    // Properties left at destruction.
    DestroyWindow(a);
    RK("prop-get-destroyed", (LONG_PTR)GetPropW(a, L"Name"));
}

// ------------------------------------------------------------ capture

static void oth_capture(void) {
    RT("cap-other-getcapture", GetCapture());
    RT("cap-other-setcapture-a", SetCapture(thr_a));
    RT("cap-other-getcapture-after", GetCapture());
    RK("cap-other-release", ReleaseCapture());
}

static void family_capture(void) {
    tags_reset();
    HWND a = top("A", 60, 60), b = top("B", 120, 120);
    thr_a = a;
    ShowWindow(a, SW_SHOW);
    ShowWindow(b, SW_SHOWNOACTIVATE);
    pump();
    RT("cap-start", GetCapture());
    TRACE("cap-set-a", RT("cap-set-a", SetCapture(a)));
    RT("cap-get-a", GetCapture());
    TRACE("cap-set-a-again", RT("cap-set-a-again", SetCapture(a)));
    TRACE("cap-set-b", RT("cap-set-b", SetCapture(b)));
    TRACE("cap-release", RK("cap-release", ReleaseCapture()));
    RT("cap-after-release", GetCapture());
    TRACE("cap-release-none", RK("cap-release-none", ReleaseCapture()));
    TRACE("cap-set-null", RT("cap-set-null", SetCapture(0)));
    SetCapture(a);
    TRACE("cap-set-null-held", RT("cap-set-null-held", SetCapture(0)));
    RT("cap-after-set-null-held", GetCapture());
    RT("cap-set-garbage", SetCapture((HWND)0x12345678));
    RT("cap-set-desktop", SetCapture(desk));
    ReleaseCapture();
    HWND h = top("H", 200, 200);
    RT("cap-set-hidden", SetCapture(h));
    RT("cap-get-hidden", GetCapture());
    TRACE("cap-hide-capture", ShowWindow(h, SW_HIDE));
    RT("cap-after-hide", GetCapture());
    TRACE("cap-destroy-capture", RK("cap-destroy-capture", DestroyWindow(h)));
    RT("cap-after-destroy", GetCapture());
    SetCapture(a);
    TRACE("cap-disable-capture", EnableWindow(a, FALSE));
    RT("cap-after-disable", GetCapture());
    EnableWindow(a, TRUE);
    SetCapture(a);
    TRACE("cap-activate-other", SetActiveWindow(b));
    RT("cap-after-activate-other", GetCapture());
    ReleaseCapture();
    oth_start();
    SetCapture(a);
    on_other(oth_capture);
    oth_stop();
    RT("cap-after-other", GetCapture());
    ReleaseCapture();
    DestroyWindow(b);
    DestroyWindow(a);
}

// ------------------------------------------------------------ clipboard

static void obs_formats(const char *a) {
    head(a, "");
    UINT f = 0;
    int k = 0;
    while ((f = EnumClipboardFormats(f)) != 0 && k < 32) {
        out(f == probe_fmt ? "probe" : f >= 0xC000 ? "registered" : num(f));
        out(" ");
        k++;
    }
    out("end ");
    dec(GetLastError());
    out("\n");
}

static void obs_seq(const char *a, DWORD *last) {
    DWORD s = GetClipboardSequenceNumber();
    obs(a, "", (long long)s - (long long)*last);
    *last = s;
}

/// Read clipboard data of format `f` (open): "<present> <size> <bytes>".
static void obs_data(const char *a, UINT f, HANDLE expect) {
    SetLastError(12345);
    HANDLE h = GetClipboardData(f);
    DWORD e = GetLastError();
    head(a, "");
    out(h == 0 ? "zero" : h == expect ? "same" : "other");
    out(" ");
    dec(e);
    if (h) {
        SIZE_T n = GlobalSize(h);
        out(" size=");
        dec((long long)n);
        const unsigned char *p = (const unsigned char *)GlobalLock(h);
        if (p) {
            out(" ");
            put_hexbytes(p, n < 32 ? (unsigned)n : 32);
            GlobalUnlock(h);
        }
    }
    out("\n");
}

static HANDLE cb_h1;

static void oth_cb_open(void) {
    RK("cb-other-open-while-open", OpenClipboard(0));
    RT("cb-other-openwindow", GetOpenClipboardWindow());
    RK("cb-other-empty-while-open", EmptyClipboard());
}

static void oth_cb_render(void) {
    RK("cb-other-open", OpenClipboard(0));
    TRACE("cb-other-get-delayed", obs_data("cb-other-get-delayed", CF_UNICODETEXT, 0));
    TRACE("cb-other-get-delayed-text", obs_data("cb-other-get-delayed-text", CF_TEXT, 0));
    TRACE("cb-other-get-delayed-probe", obs_data("cb-other-get-delayed-probe", probe_fmt, 0));
    RK("cb-other-close", CloseClipboard());
}

static void oth_cb_take(void) {
    oth_w = CreateWindowExW(0, L"M9Fo", L"Other", WS_OVERLAPPEDWINDOW, 400, 120, 300, 240, 0, 0, inst, 0);
    tag_set(oth_w, "O");
    RK("cb-other-take-open", OpenClipboard(oth_w));
    RK("cb-other-take-empty", EmptyClipboard());
    RK("cb-other-take-close", CloseClipboard());
}

static const WCHAR cb_text[] = {'c', 'a', 'f', 0xE9, ' ', 0x20AC, ' ', 0x4E2D, 0};

static void cb_child_main(void) {
    user32_ = LoadLibraryW(L"user32.dll");
    inst = GetModuleHandleW(0);
    reg(L"M9Fo", proc_t, 0, 0);
    probe_fmt = RegisterClipboardFormatW(L"M9FocusProbe Format");
    HWND w = CreateWindowExW(0, L"M9Fo", L"Owner", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, 0, 0, inst, 0);
    if (OpenClipboard(w)) {
        EmptyClipboard();
        SetClipboardData(CF_UNICODETEXT, gtext(L"from child"));
        SetClipboardData(probe_fmt, 0);
        CloseClipboard();
    }
    ExitProcess(0);
}

static void family_clipboard(void) {
    tags_reset();
    DWORD seq = GetClipboardSequenceNumber();
    obs_s("cb-seq-start", "", seq ? "nonzero" : "zero");
    probe_fmt = RegisterClipboardFormatW(L"M9FocusProbe Format");
    // Registered formats.
    obs_s("cb-register", "", probe_fmt >= 0xC000 ? "c000+" : probe_fmt ? "low" : "zero");
    RK("cb-register-same", RegisterClipboardFormatW(L"M9FocusProbe Format") == probe_fmt);
    RK("cb-register-case", RegisterClipboardFormatW(L"m9focusprobe FORMAT") == probe_fmt);
    RK("cb-register-a", RegisterClipboardFormatA("M9FocusProbe Format") == probe_fmt);
    RK("cb-register-windowmessage-same", RegisterWindowMessageW(L"M9FocusProbe Format") == probe_fmt);
    RK("cb-register-empty", RegisterClipboardFormatW(L""));
    RK("cb-register-null", RegisterClipboardFormatW(0));
    RK("cb-register-predefined-name", RegisterClipboardFormatW(L"CF_TEXT") >= 0xC000);
    {
        WCHAR n[64];
        char an[64];
        fill(n, sizeof n, 0x55);
        RK("cb-formatname", GetClipboardFormatNameW(probe_fmt, n, 64));
        obs_name("cb-formatname-text", "", n, wlen(n) < 64 ? wlen(n) : 0);
        fill(n, sizeof n, 0x55);
        RK("cb-formatname-short", GetClipboardFormatNameW(probe_fmt, n, 4));
        obs_name("cb-formatname-short-text", "", n, wlen(n) < 64 ? wlen(n) : 0);
        fill(an, sizeof an, 0x55);
        RK("cb-formatname-a", GetClipboardFormatNameA(probe_fmt, an, 64));
        obs_bytes("cb-formatname-a-bytes", "", an, slen_(an) < 64 ? slen_(an) : 0);
        RK("cb-formatname-predefined", GetClipboardFormatNameW(CF_TEXT, n, 64));
        RK("cb-formatname-zero-buffer", GetClipboardFormatNameW(probe_fmt, n, 0));
        RK("cb-formatname-unregistered", GetClipboardFormatNameW(0xFFFE, n, 64));
    }
    HWND w = top("W", 60, 60);
    // Closed clipboard.
    RK("cb-empty-closed", EmptyClipboard());
    HGLOBAL g0 = gtext(L"x");
    RK("cb-set-closed", SetClipboardData(CF_UNICODETEXT, g0) != 0);
    GlobalFree(g0);
    RK("cb-get-closed", GetClipboardData(CF_UNICODETEXT) != 0);
    RK("cb-close-closed", CloseClipboard());
    RK("cb-enum-closed", EnumClipboardFormats(0));
    RT("cb-openwindow-closed", GetOpenClipboardWindow());
    // Open and own.
    TRACE("cb-open-w", RK("cb-open-w", OpenClipboard(w)));
    RT("cb-openwindow", GetOpenClipboardWindow());
    RK("cb-open-again", OpenClipboard(w));
    RK("cb-open-again-null", OpenClipboard(0));
    RT("cb-openwindow-after-reopen-null", GetOpenClipboardWindow());
    oth_start();
    on_other(oth_cb_open);
    TRACE("cb-empty", RK("cb-empty", EmptyClipboard()));
    obs_seq("cb-seq-after-empty", &seq);
    RT("cb-owner-after-empty", GetClipboardOwner());
    RK("cb-count-after-empty", CountClipboardFormats());
    cb_h1 = gtext(cb_text);
    SetLastError(12345);
    HANDLE r = SetClipboardData(CF_UNICODETEXT, cb_h1);
    obs2("cb-set-unicode", "", r == cb_h1 ? 1 : r == 0 ? 0 : 2, GetLastError());
    obs_seq("cb-seq-after-set", &seq);
    RK("cb-available-unicode-open", IsClipboardFormatAvailable(CF_UNICODETEXT));
    RK("cb-available-text-open", IsClipboardFormatAvailable(CF_TEXT));
    RK("cb-count-open", CountClipboardFormats());
    obs_formats("cb-formats-open");
    obs_data("cb-get-unicode-open", CF_UNICODETEXT, cb_h1);
    obs_data("cb-get-text-open", CF_TEXT, 0);
    TRACE("cb-close", RK("cb-close", CloseClipboard()));
    obs_seq("cb-seq-after-close", &seq);
    RK("cb-close-again", CloseClipboard());
    RT("cb-owner-after-close", GetClipboardOwner());
    RK("cb-count", CountClipboardFormats());
    RK("cb-available-unicode", IsClipboardFormatAvailable(CF_UNICODETEXT));
    RK("cb-available-text", IsClipboardFormatAvailable(CF_TEXT));
    RK("cb-available-oemtext", IsClipboardFormatAvailable(CF_OEMTEXT));
    RK("cb-available-locale", IsClipboardFormatAvailable(CF_LOCALE));
    RK("cb-available-bitmap", IsClipboardFormatAvailable(CF_BITMAP));
    RK("cb-available-probe", IsClipboardFormatAvailable(probe_fmt));
    RK("cb-available-zero", IsClipboardFormatAvailable(0));
    // Read it back, synthesized formats included.
    RK("cb-open-null", OpenClipboard(0));
    obs_formats("cb-formats");
    obs_data("cb-get-unicode", CF_UNICODETEXT, cb_h1);
    obs_data("cb-get-text", CF_TEXT, 0);
    obs_data("cb-get-oemtext", CF_OEMTEXT, 0);
    obs_data("cb-get-locale", CF_LOCALE, 0);
    obs_data("cb-get-bitmap", CF_BITMAP, 0);
    obs_data("cb-get-unicode-again", CF_UNICODETEXT, cb_h1);
    RK("cb-close-null", CloseClipboard());
    obs_seq("cb-seq-after-read", &seq);
    // CF_TEXT only: the other text formats are synthesized from it.
    OpenClipboard(w);
    EmptyClipboard();
    obs_s("cb-h1-after-empty", "", GlobalSize(cb_h1) ? "alive" : "freed");
    HGLOBAL ta = gbytes("caf\xe9 \x80", 7);
    r = SetClipboardData(CF_TEXT, ta);
    obs_s("cb-set-text", "", r == ta ? "same" : r ? "other" : "zero");
    obs_formats("cb-formats-text-open");
    CloseClipboard();
    OpenClipboard(0);
    obs_formats("cb-formats-text");
    obs_data("cb-get-text-only-unicode", CF_UNICODETEXT, 0);
    obs_data("cb-get-text-only-oemtext", CF_OEMTEXT, 0);
    obs_data("cb-get-text-only-locale", CF_LOCALE, 0);
    obs_data("cb-get-text-only-text", CF_TEXT, ta);
    CloseClipboard();
    // Memory kinds and bad handles.
    OpenClipboard(w);
    EmptyClipboard();
    HGLOBAL fixed = GlobalAlloc(GMEM_FIXED, 8);
    cp_(fixed, "fixed\0\0", 8);
    r = SetClipboardData(probe_fmt, fixed);
    obs2("cb-set-fixed", "", r == fixed ? 1 : r == 0 ? 0 : 2, GetLastError());
    SetLastError(12345);
    r = SetClipboardData(CF_UNICODETEXT, (HANDLE)0x12345678);
    obs2("cb-set-garbage-handle", "", r == (HANDLE)0x12345678 ? 1 : r == 0 ? 0 : 2, GetLastError());
    RK("cb-set-zero-format", SetClipboardData(0, gtext(L"zero")) != 0);
    obs_formats("cb-formats-kinds");
    obs_data("cb-get-fixed", probe_fmt, fixed);
    CloseClipboard();
    OpenClipboard(0);
    obs_data("cb-get-fixed-closed-reopen", probe_fmt, fixed);
    CloseClipboard();
    // Delayed rendering.
    TRACE("cb-delayed-setup", {
        OpenClipboard(w);
        EmptyClipboard();
        SetLastError(12345);
        HANDLE d = SetClipboardData(CF_UNICODETEXT, 0);
        obs2("cb-set-delayed", "", d == 0 ? 0 : 1, GetLastError());
        SetClipboardData(probe_fmt, 0);
        obs_formats("cb-formats-delayed-open");
        CloseClipboard();
    });
    RK("cb-available-delayed", IsClipboardFormatAvailable(CF_UNICODETEXT));
    RK("cb-available-delayed-text", IsClipboardFormatAvailable(CF_TEXT));
    RK("cb-count-delayed", CountClipboardFormats());
    render_mode = 1;
    on_other(oth_cb_render);
    OpenClipboard(0);
    TRACE("cb-self-get-rendered", obs_data("cb-self-get-rendered", CF_UNICODETEXT, 0));
    CloseClipboard();
    // Delayed, not rendered.
    OpenClipboard(w);
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, 0);
    CloseClipboard();
    render_mode = 0;
    OpenClipboard(0);
    TRACE("cb-self-get-unrendered", obs_data("cb-self-get-unrendered", CF_UNICODETEXT, 0));
    TRACE("cb-self-get-unrendered-again", obs_data("cb-self-get-unrendered-again", CF_UNICODETEXT, 0));
    CloseClipboard();
    // Delayed without an owner window.
    OpenClipboard(0);
    EmptyClipboard();
    SetLastError(12345);
    HANDLE dn = SetClipboardData(CF_UNICODETEXT, 0);
    obs2("cb-set-delayed-no-owner", "", dn == 0 ? 0 : 1, GetLastError());
    RT("cb-owner-open-null", GetClipboardOwner());
    CloseClipboard();
    // Another owner empties: WM_DESTROYCLIPBOARD to the old one.
    OpenClipboard(w);
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, gtext(L"w"));
    CloseClipboard();
    TRACE("cb-other-takes", on_other(oth_cb_take));
    RT("cb-owner-after-other-takes", GetClipboardOwner());
    // Listener and viewer.
    RK("cb-listener-add", AddClipboardFormatListener(w));
    RK("cb-listener-add-twice", AddClipboardFormatListener(w));
    RK("cb-listener-add-garbage", AddClipboardFormatListener((HWND)0x12345678));
    TRACE("cb-listener-change", {
        OpenClipboard(w);
        EmptyClipboard();
        SetClipboardData(CF_UNICODETEXT, gtext(L"l"));
        CloseClipboard();
        Sleep(50);
        pump();
    });
    TRACE("cb-listener-open-close-only", {
        OpenClipboard(w);
        CloseClipboard();
        Sleep(50);
        pump();
    });
    RK("cb-listener-remove", RemoveClipboardFormatListener(w));
    RK("cb-listener-remove-again", RemoveClipboardFormatListener(w));
    TRACE("cb-viewer-set", RT("cb-viewer-set", next_viewer = SetClipboardViewer(w)));
    TRACE("cb-viewer-change", {
        OpenClipboard(w);
        EmptyClipboard();
        SetClipboardData(CF_UNICODETEXT, gtext(L"v"));
        CloseClipboard();
        Sleep(50);
        pump();
    });
    TRACE("cb-viewer-remove", RK("cb-viewer-remove", ChangeClipboardChain(w, next_viewer)));
    next_viewer = 0;
    // The owner window is destroyed with delayed formats.
    OpenClipboard(w);
    EmptyClipboard();
    SetClipboardData(CF_UNICODETEXT, 0);
    SetClipboardData(probe_fmt, 0);
    CloseClipboard();
    render_all = 1;
    TRACE("cb-destroy-owner", DestroyWindow(w));
    render_all = 0;
    RT("cb-owner-after-destroy", GetClipboardOwner());
    RK("cb-available-after-destroy", IsClipboardFormatAvailable(CF_UNICODETEXT));
    RK("cb-available-probe-after-destroy", IsClipboardFormatAvailable(probe_fmt));
    OpenClipboard(0);
    obs_data("cb-get-after-destroy", CF_UNICODETEXT, 0);
    obs_data("cb-get-probe-after-destroy", probe_fmt, 0);
    CloseClipboard();
    oth_stop();
    // The owner process exits with immediate and delayed formats.
    {
        WCHAR exe[MAX_PATH];
        static WCHAR cmd[MAX_PATH + 16];
        GetModuleFileNameW(0, exe, MAX_PATH);
        WCHAR *e = wput(cmd, L"\"");
        e = wput(e, exe);
        e = wput(e, L"\" cbchild");
        STARTUPINFOW si;
        PROCESS_INFORMATION pi;
        zero(&si, sizeof si);
        si.cb = sizeof si;
        BOOL ok = CreateProcessW(exe, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi);
        obs("cb-child-started", "", ok);
        if (ok) {
            obs_s("cb-child-wait", "", WaitForSingleObject(pi.hProcess, 20000) == 0 ? "exited" : "timeout");
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
            RT("cb-child-owner-after-exit", GetClipboardOwner());
            RK("cb-child-available-unicode", IsClipboardFormatAvailable(CF_UNICODETEXT));
            RK("cb-child-available-probe", IsClipboardFormatAvailable(probe_fmt));
            OpenClipboard(0);
            obs_formats("cb-child-formats");
            obs_data("cb-child-get-unicode", CF_UNICODETEXT, 0);
            obs_data("cb-child-get-probe", probe_fmt, 0);
            CloseClipboard();
        }
    }
    // Leave the clipboard empty.
    OpenClipboard(0);
    EmptyClipboard();
    CloseClipboard();
}

// ------------------------------------------------------------ cursors and icons

static unsigned char and_bits[128], xor_bits[128];
static unsigned char icon_res[40 + 1024 + 64 + 4];

static void obs_iconinfo(const char *a, HICON h) {
    ICONINFO ii;
    zero(&ii, sizeof ii);
    SetLastError(12345);
    BOOL ok = GetIconInfo(h, &ii);
    DWORD e = GetLastError();
    head(a, "");
    dec(ok);
    out(" ");
    dec(e);
    if (ok) {
        out(" icon=");
        dec(ii.fIcon);
        out(" hot=");
        dec(ii.xHotspot);
        out(",");
        dec(ii.yHotspot);
        out(" mask=");
        out(ii.hbmMask ? "yes" : "no");
        out(" color=");
        out(ii.hbmColor ? "yes" : "no");
        BITMAP bm;
        zero(&bm, sizeof bm);
        if (ii.hbmMask && GetObjectW(ii.hbmMask, sizeof bm, &bm)) {
            out(" mask-size=");
            dec(bm.bmWidth);
            out("x");
            dec(bm.bmHeight);
            out("x");
            dec(bm.bmBitsPixel);
        }
        zero(&bm, sizeof bm);
        if (ii.hbmColor && GetObjectW(ii.hbmColor, sizeof bm, &bm)) {
            out(" color-size=");
            dec(bm.bmWidth);
            out("x");
            dec(bm.bmHeight);
            out("x");
            dec(bm.bmBitsPixel);
        }
        if (ii.hbmMask)
            DeleteObject(ii.hbmMask);
        if (ii.hbmColor)
            DeleteObject(ii.hbmColor);
    }
    out("\n");
}

static const char *hrel(HANDLE a, HANDLE b) {
    return a == 0 ? "zero" : a == b ? "same" : "other";
}

static void family_cursor(void) {
    tags_reset();
    HCURSOR arrow = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    obs_s("cur-arrow", "", arrow ? "nonzero" : "zero");
    obs_s("cur-arrow-again", "", hrel(LoadCursorW(0, (LPCWSTR)IDC_ARROW), arrow));
    obs_s("cur-arrow-a", "", hrel(LoadCursorA(0, (LPCSTR)IDC_ARROW), arrow));
    static const LPCWSTR ids[] = {(LPCWSTR)IDC_IBEAM, (LPCWSTR)IDC_WAIT,  (LPCWSTR)IDC_CROSS, (LPCWSTR)IDC_UPARROW,    (LPCWSTR)IDC_SIZENWSE, (LPCWSTR)IDC_SIZENESW,
                                  (LPCWSTR)IDC_SIZEWE, (LPCWSTR)IDC_SIZENS, (LPCWSTR)IDC_SIZEALL, (LPCWSTR)IDC_NO,     (LPCWSTR)IDC_HAND,     (LPCWSTR)IDC_APPSTARTING,
                                  (LPCWSTR)IDC_HELP};
    HCURSOR seen[16];
    int distinct = 0;
    for (int i = 0; i < 13; i++) {
        HCURSOR c = LoadCursorW(0, ids[i]);
        int dup = c == arrow || c == 0;
        for (int j = 0; j < i; j++)
            if (seen[j] == c)
                dup = 1;
        seen[i] = c;
        distinct += !dup;
        head("cur-system", num((ULONG_PTR)ids[i]));
        out(c ? "nonzero" : "zero");
        out("\n");
    }
    obs("cur-system-distinct", "", distinct);
    RK("cur-load-bad-id", LoadCursorW(0, (LPCWSTR)12345) != 0);
    RK("cur-load-bad-name", LoadCursorW(0, L"NoSuchCursor") != 0);
    RK("cur-load-own-module", LoadCursorW(inst, (LPCWSTR)IDC_ARROW) != 0);
    HICON app = LoadIconW(0, (LPCWSTR)IDI_APPLICATION);
    obs_s("icon-application", "", app ? "nonzero" : "zero");
    obs_s("icon-application-again", "", hrel(LoadIconW(0, (LPCWSTR)IDI_APPLICATION), app));
    obs_s("icon-application-a", "", hrel(LoadIconA(0, (LPCSTR)IDI_APPLICATION), app));
    static const LPCWSTR iids[] = {(LPCWSTR)IDI_HAND, (LPCWSTR)IDI_QUESTION, (LPCWSTR)IDI_EXCLAMATION, (LPCWSTR)IDI_ASTERISK, (LPCWSTR)IDI_WINLOGO, (LPCWSTR)IDI_SHIELD};
    for (int i = 0; i < 6; i++) {
        HICON c = LoadIconW(0, iids[i]);
        head("icon-system", num((ULONG_PTR)iids[i]));
        out(c ? (c == app ? "same-as-app" : "nonzero") : "zero");
        out("\n");
    }
    RK("icon-load-bad-id", LoadIconW(0, (LPCWSTR)12345) != 0);
    obs_iconinfo("cur-info-arrow", arrow);
    obs_iconinfo("cur-info-ibeam", LoadCursorW(0, (LPCWSTR)IDC_IBEAM));
    obs_iconinfo("icon-info-application", app);
    obs_iconinfo("icon-info-garbage", (HICON)0x12345678);
    // LoadImage.
    HANDLE li = LoadImageW(0, (LPCWSTR)OCR_NORMAL, IMAGE_CURSOR, 0, 0, LR_SHARED | LR_DEFAULTSIZE);
    obs_s("cur-loadimage-shared", "", hrel(li, arrow));
    HANDLE ln = LoadImageW(0, (LPCWSTR)OCR_NORMAL, IMAGE_CURSOR, 0, 0, LR_DEFAULTSIZE);
    obs_s("cur-loadimage-unshared", "", hrel(ln, arrow));
    RK("cur-destroy-unshared", DestroyCursor(ln));
    HANDLE ai = LoadImageW(0, (LPCWSTR)OIC_SAMPLE, IMAGE_ICON, 0, 0, LR_SHARED | LR_DEFAULTSIZE);
    obs_s("icon-loadimage-shared", "", hrel(ai, app));
    HANDLE a16 = LoadImageW(0, (LPCWSTR)OIC_SAMPLE, IMAGE_ICON, 16, 16, 0);
    obs_iconinfo("icon-loadimage-16", a16);
    RK("icon-loadimage-bad", LoadImageW(0, (LPCWSTR)12345, IMAGE_ICON, 0, 0, LR_SHARED) != 0);
    RK("icon-loadimage-bad-type", LoadImageW(0, (LPCWSTR)OIC_SAMPLE, 7, 0, 0, LR_SHARED) != 0);
    HANDLE cpy = CopyImage(app, IMAGE_ICON, 0, 0, 0);
    obs_s("icon-copyimage", "", hrel(cpy, app));
    obs_iconinfo("icon-info-copy", cpy);
    HANDLE cpy16 = CopyImage(app, IMAGE_ICON, 16, 16, 0);
    obs_iconinfo("icon-info-copy16", cpy16);
    RK("icon-destroy-copy", DestroyIcon(cpy));
    RK("icon-destroy-copy-again", DestroyIcon(cpy));
    DestroyIcon(cpy16);
    DestroyIcon(a16);
    // Destroying shared objects.
    RK("cur-destroy-shared", DestroyCursor(arrow));
    obs_iconinfo("cur-info-arrow-after-destroy", arrow);
    RK("icon-destroy-shared", DestroyIcon(app));
    obs_iconinfo("icon-info-app-after-destroy", app);
    RK("cur-destroy-garbage", DestroyCursor((HCURSOR)0x12345678));
    RK("icon-destroy-garbage", DestroyIcon((HICON)0x12345678));
    RK("cur-destroy-null", DestroyCursor(0));
    RK("icon-destroy-cursor", DestroyIcon(LoadCursorW(0, (LPCWSTR)IDC_CROSS)));
    // Created cursors and icons.
    for (int i = 0; i < 128; i++) {
        and_bits[i] = (unsigned char)(i < 64 ? 0xFF : 0x00);
        xor_bits[i] = (unsigned char)(i & 1 ? 0xF0 : 0x0F);
    }
    HCURSOR mine = CreateCursor(inst, 3, 5, 32, 32, and_bits, xor_bits);
    obs_s("cur-create", "", mine ? "nonzero" : "zero");
    obs_iconinfo("cur-info-created", mine);
    RK("cur-create-bad-size", CreateCursor(inst, 0, 0, 0, 32, and_bits, xor_bits) != 0);
    HBITMAP mask = CreateBitmap(16, 16, 1, 1, 0);
    HBITMAP color = CreateBitmap(16, 16, 1, 32, 0);
    ICONINFO ii;
    zero(&ii, sizeof ii);
    ii.fIcon = TRUE;
    ii.hbmMask = mask;
    ii.hbmColor = color;
    HICON ic = CreateIconIndirect(&ii);
    obs_s("icon-indirect", "", ic ? "nonzero" : "zero");
    obs_iconinfo("icon-info-indirect", ic);
    ii.fIcon = FALSE;
    ii.xHotspot = 4;
    ii.yHotspot = 6;
    HICON icc = CreateIconIndirect(&ii);
    obs_iconinfo("cur-info-indirect", icc);
    ii.hbmMask = 0;
    RK("icon-indirect-no-mask", CreateIconIndirect(&ii) != 0);
    DeleteObject(mask);
    DeleteObject(color);
    obs_iconinfo("icon-info-indirect-after-delete-bitmaps", ic);
    // CreateIconFromResource: a 16x16 32bpp icon image.
    zero(icon_res, sizeof icon_res);
    {
        BITMAPINFOHEADER *bh = (BITMAPINFOHEADER *)icon_res;
        bh->biSize = 40;
        bh->biWidth = 16;
        bh->biHeight = 32;
        bh->biPlanes = 1;
        bh->biBitCount = 32;
        for (int i = 0; i < 1024; i++)
            icon_res[40 + i] = (unsigned char)(i % 4 == 3 ? 0xFF : 0x80);
    }
    HICON fr = CreateIconFromResource(icon_res, 40 + 1024 + 64, TRUE, 0x00030000);
    obs_iconinfo("icon-info-from-resource", fr);
    RK("icon-from-resource-bad-version", CreateIconFromResource(icon_res, 40 + 1024 + 64, TRUE, 0x00020000) != 0);
    RK("icon-from-resource-short", CreateIconFromResource(icon_res, 20, TRUE, 0x00030000) != 0);
    // DrawIconEx into a memory DC.
    HDC dc = CreateCompatibleDC(0);
    HBITMAP bm = CreateBitmap(32, 32, 1, 32, 0);
    HGDIOBJ old = SelectObject(dc, bm);
    RK("icon-draw", DrawIconEx(dc, 0, 0, fr, 16, 16, 0, 0, DI_NORMAL));
    RK("icon-draw-garbage", DrawIconEx(dc, 0, 0, (HICON)0x12345678, 16, 16, 0, 0, DI_NORMAL));
    RK("icon-draw-cursor", DrawIconEx(dc, 0, 0, arrow, 0, 0, 0, 0, DI_NORMAL | DI_DEFAULTSIZE));
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    // The current cursor.
    HCURSOR cur0 = GetCursor();
    obs_s("cur-get-start", "", cur0 == arrow ? "arrow" : cur0 ? "other" : "zero");
    RK("cur-set-mine-prev-is-start", SetCursor(mine) == cur0);
    obs_s("cur-get-mine", "", hrel(GetCursor(), mine));
    RK("cur-set-garbage", SetCursor((HCURSOR)0x12345678) == mine);
    obs_s("cur-get-after-garbage", "", hrel(GetCursor(), mine));
    RK("cur-destroy-current", DestroyCursor(mine));
    obs_s("cur-get-after-destroy-current", "", hrel(GetCursor(), mine));
    RK("cur-set-null", SetCursor(0) != 0);
    obs_s("cur-get-null", "", hrel(GetCursor(), 0));
    SetCursor(arrow);
    // ShowCursor counts.
    RE("cur-show-false-1", ShowCursor(FALSE));
    RE("cur-show-false-2", ShowCursor(FALSE));
    RE("cur-show-true-1", ShowCursor(TRUE));
    RE("cur-show-true-2", ShowCursor(TRUE));
    RE("cur-show-true-3", ShowCursor(TRUE));
    RE("cur-show-false-3", ShowCursor(FALSE));
    // Class cursors and icons, WM_SETCURSOR and WM_GETICON.
    HCURSOR ibeam = LoadCursorW(0, (LPCWSTR)IDC_IBEAM);
    HCURSOR mine2 = CreateCursor(inst, 1, 1, 32, 32, and_bits, xor_bits);
    obs("cur-class-register", "", reg(L"M9FoCur", proc_t, mine2, fr) != 0);
    HWND w = CreateWindowExW(0, L"M9FoCur", L"Cur", WS_OVERLAPPEDWINDOW, 50, 50, 200, 150, 0, 0, inst, 0);
    tag_set(w, "W");
    obs_s("cur-class-cursor", "", hrel((HANDLE)GetClassLongPtrW(w, GCLP_HCURSOR), mine2));
    obs_s("icon-class-icon", "", hrel((HANDLE)GetClassLongPtrW(w, GCLP_HICON), fr));
    HANDLE sm = (HANDLE)GetClassLongPtrW(w, GCLP_HICONSM);
    obs_s("icon-class-iconsm", "", sm == 0 ? "zero" : sm == fr ? "same-as-icon" : "other");
    REX("cur-class-set-ibeam", SetClassLongPtrW(w, GCLP_HCURSOR, (LONG_PTR)ibeam) == (ULONG_PTR)mine2);
    REX("cur-class-set-garbage", SetClassLongPtrW(w, GCLP_HCURSOR, 0x12345678));
    REX("icon-class-set-garbage", SetClassLongPtrW(w, GCLP_HICON, 0x12345678));
    REX("icon-class-set-cursor-as-icon", SetClassLongPtrW(w, GCLP_HICON, (LONG_PTR)ibeam) == (ULONG_PTR)fr);
    SetClassLongPtrW(w, GCLP_HICON, (LONG_PTR)fr);
    SetClassLongPtrW(w, GCLP_HCURSOR, (LONG_PTR)mine2);
    SetCursor(arrow);
    RK("cur-wm-setcursor-client", DefWindowProcW(w, WM_SETCURSOR, (WPARAM)w, MAKELPARAM(HTCLIENT, WM_MOUSEMOVE)));
    obs_s("cur-after-wm-setcursor-client", "", GetCursor() == mine2 ? "class" : GetCursor() == arrow ? "arrow" : "other");
    SetCursor(arrow);
    RK("cur-wm-setcursor-caption", DefWindowProcW(w, WM_SETCURSOR, (WPARAM)w, MAKELPARAM(HTCAPTION, WM_MOUSEMOVE)));
    obs_s("cur-after-wm-setcursor-caption", "", GetCursor() == mine2 ? "class" : GetCursor() == arrow ? "arrow" : "other");
    SetCursor(arrow);
    RK("cur-wm-setcursor-left", DefWindowProcW(w, WM_SETCURSOR, (WPARAM)w, MAKELPARAM(HTLEFT, WM_MOUSEMOVE)));
    obs_s("cur-after-wm-setcursor-left", "", GetCursor() == mine2 ? "class" : GetCursor() == arrow ? "arrow" : "other");
    SetCursor(arrow);
    RK("cur-wm-setcursor-error", DefWindowProcW(w, WM_SETCURSOR, (WPARAM)w, MAKELPARAM((WORD)HTERROR, WM_LBUTTONDOWN)));
    obs_s("cur-after-wm-setcursor-error", "", GetCursor() == mine2 ? "class" : GetCursor() == arrow ? "arrow" : "other");
    REX("icon-wm-geticon-big", DefWindowProcW(w, WM_GETICON, ICON_BIG, 0) == (LRESULT)fr);
    REX("icon-wm-geticon-small", DefWindowProcW(w, WM_GETICON, ICON_SMALL, 0));
    REX("icon-wm-geticon-small2", DefWindowProcW(w, WM_GETICON, ICON_SMALL2, 0) != 0);
    REX("icon-wm-seticon-big", SendMessageW(w, WM_SETICON, ICON_BIG, (LPARAM)app));
    REX("icon-wm-geticon-big-after", SendMessageW(w, WM_GETICON, ICON_BIG, 0) == (LRESULT)app);
    REX("icon-wm-seticon-big-again", SendMessageW(w, WM_SETICON, ICON_BIG, (LPARAM)fr) == (LRESULT)app);
    REX("icon-wm-geticon-small2-after", SendMessageW(w, WM_GETICON, ICON_SMALL2, 0) != 0);
    // Cursor and icon lifetime across window destruction and class unregistration.
    SetCursor(mine2);
    TRACE("cur-destroy-window", DestroyWindow(w));
    obs_s("cur-get-after-window-destroy", "", hrel(GetCursor(), mine2));
    obs_iconinfo("cur-info-class-after-window", mine2);
    RK("cur-unregister", UnregisterClassW(L"M9FoCur", inst));
    obs_iconinfo("cur-info-class-after-unregister", mine2);
    obs_iconinfo("icon-info-class-after-unregister", fr);
    RK("cur-destroy-class-cursor", DestroyCursor(mine2));
    obs_s("cur-get-after-destroy-class-cursor", "", hrel(GetCursor(), mine2));
    SetCursor(arrow);
    RK("icon-destroy-from-resource", DestroyIcon(fr));
    RK("icon-destroy-indirect", DestroyIcon(ic));
    RK("cur-destroy-indirect", DestroyCursor(icc));
    // Another thread's current cursor.
    obs_s("cur-get-end", "", hrel(GetCursor(), arrow));
    RK("bitmap-load-system", LoadBitmapW(0, (LPCWSTR)OBM_CHECK) != 0);
    RK("bitmap-load-missing", LoadBitmapW(inst, (LPCWSTR)1) != 0);
}

// ------------------------------------------------------------ caret

static HWND caret_w;
static void oth_caret(void) {
    RK("caret-other-create", CreateCaret(caret_w, 0, 2, 10));
    RK("caret-other-destroy", DestroyCaret());
}

static void family_caret(void) {
    tags_reset();
    HWND a = top("A", 60, 60), b = top("B", 120, 120);
    caret_w = a;
    ShowWindow(a, SW_SHOW);
    pump();
    POINT p = {-7, -7};
    RK("caret-show-none", ShowCaret(a));
    RK("caret-hide-none", HideCaret(a));
    RK("caret-setpos-none", SetCaretPos(5, 5));
    RK("caret-getpos-none", GetCaretPos(&p));
    obs2("caret-getpos-none-pt", "", p.x, p.y);
    RK("caret-destroy-none", DestroyCaret());
    RK("caret-blink-time", GetCaretBlinkTime());
    TRACE("caret-create", RK("caret-create", CreateCaret(a, 0, 2, 16)));
    RK("caret-getpos-new", GetCaretPos(&p));
    obs2("caret-getpos-new-pt", "", p.x, p.y);
    RK("caret-setpos", SetCaretPos(10, 20));
    GetCaretPos(&p);
    obs2("caret-getpos-after-set", "", p.x, p.y);
    RK("caret-show-1", ShowCaret(a));
    RK("caret-show-2", ShowCaret(a));
    RK("caret-hide-1", HideCaret(a));
    RK("caret-hide-2", HideCaret(a));
    RK("caret-hide-3", HideCaret(a));
    RK("caret-show-after-hides-1", ShowCaret(a));
    RK("caret-show-after-hides-2", ShowCaret(a));
    RK("caret-show-after-hides-3", ShowCaret(a));
    RK("caret-show-null", ShowCaret(0));
    RK("caret-hide-null", HideCaret(0));
    RK("caret-show-wrong-window", ShowCaret(b));
    RK("caret-create-garbage", CreateCaret((HWND)0x12345678, 0, 2, 16));
    TRACE("caret-create-replace", RK("caret-create-replace", CreateCaret(b, (HBITMAP)1, 3, 12)));
    RK("caret-show-old-window", ShowCaret(a));
    RK("caret-show-new-window", ShowCaret(b));
    oth_start();
    on_other(oth_caret);
    oth_stop();
    RK("caret-show-after-other", ShowCaret(b));
    TRACE("caret-destroy-owner-window", DestroyWindow(b));
    RK("caret-getpos-after-owner-destroyed", GetCaretPos(&p));
    RK("caret-destroy-after-owner-destroyed", DestroyCaret());
    RK("caret-create-zero-size", CreateCaret(a, 0, 0, 0));
    RK("caret-destroy", DestroyCaret());
    RK("caret-destroy-again", DestroyCaret());
    DestroyWindow(a);
}

// ------------------------------------------------------------ menus

static int menu_timer_fired;
static void CALLBACK menu_end_timer(HWND h, UINT m, UINT_PTR id, DWORD t) {
    (void)h;
    (void)m;
    (void)id;
    (void)t;
    menu_timer_fired = 1;
    EndMenu();
}

static void obs_menustate(const char *a, HMENU m, UINT id, UINT by) {
    SetLastError(12345);
    UINT s = GetMenuState(m, id, by);
    DWORD e = GetLastError();
    head(a, "");
    hex(s);
    out(" ");
    dec(e);
    out("\n");
}

static void obs_menustring(const char *a, HMENU m, UINT id, UINT by, int n) {
    WCHAR b[64];
    fill(b, sizeof b, 0x55);
    SetLastError(12345);
    int r = GetMenuStringW(m, id, b, n, by);
    DWORD e = GetLastError();
    head(a, "");
    dec(r);
    out(" ");
    dec(e);
    out(" ");
    unsigned k = wlen(b);
    put_name(b, k < 64 ? k : 0);
    out("\n");
}

static void obs_menu_items(const char *a, HMENU m) {
    head(a, "");
    int n = GetMenuItemCount(m);
    dec(n);
    for (int i = 0; i < n && i < 20; i++) {
        out(" ");
        dec((int)GetMenuItemID(m, i));
        out("/");
        hex(GetMenuState(m, i, MF_BYPOSITION));
    }
    out("\n");
}

/// TrackPopupMenu with the keys `keys` posted first; a timer ends the menu
/// after 3 s if nothing else does.
static void track(const char *name, HWND w, HMENU m, UINT flags, const WPARAM *keys, int nkeys, int cancelmode) {
    pump();
    for (int i = 0; i < nkeys; i++)
        PostMessageW(w, WM_KEYDOWN, keys[i], 1);
    if (cancelmode)
        PostMessageW(w, WM_CANCELMODE, 0, 0);
    menu_timer_fired = 0;
    UINT_PTR t = SetTimer(w, 77, 3000, menu_end_timer);
    tr_clear();
    tracing = 1;
    SetLastError(12345);
    BOOL r = TrackPopupMenu(m, flags, 120, 130, 0, w, 0);
    DWORD e = GetLastError();
    pump();
    tracing = 0;
    KillTimer(w, t);
    head("menu-track", name);
    dec(r);
    out(" ");
    dec(e);
    out(" timer=");
    dec(menu_timer_fired);
    out("\n");
    obs_trace("menu-track-trace", name);
    st(name);
}

static void family_menu(void) {
    tags_reset();
    HMENU bar = CreateMenu(), p = CreatePopupMenu();
    obs_s("menu-create", "", bar ? "nonzero" : "zero");
    obs_s("menu-create-popup", "", p ? "nonzero" : "zero");
    RK("menu-ismenu", IsMenu(bar));
    RK("menu-ismenu-garbage", IsMenu((HMENU)0x12345678));
    RK("menu-count-empty", GetMenuItemCount(p));
    RK("menu-append", AppendMenuW(p, MF_STRING, 101, L"&One"));
    RK("menu-append-sep", AppendMenuW(p, MF_SEPARATOR, 0, 0));
    RK("menu-append-grayed", AppendMenuW(p, MF_STRING | MF_GRAYED, 102, L"Two"));
    RK("menu-append-checked", AppendMenuW(p, MF_STRING | MF_CHECKED, 103, L"Three\tCtrl+T"));
    RK("menu-append-a", AppendMenuA(p, MF_STRING, 104, "Four"));
    RK("menu-append-popup", AppendMenuW(bar, MF_POPUP, (UINT_PTR)p, L"&File"));
    RK("menu-append-garbage", AppendMenuW((HMENU)0x12345678, MF_STRING, 1, L"x"));
    RK("menu-append-null-string", AppendMenuW(p, MF_STRING, 105, 0));
    obs_menu_items("menu-items-popup", p);
    obs_menu_items("menu-items-bar", bar);
    RK("menu-count-garbage", GetMenuItemCount((HMENU)0x12345678));
    RK("menu-id-out-of-range", (int)GetMenuItemID(p, 50));
    obs_menustate("menu-state-101", p, 101, MF_BYCOMMAND);
    obs_menustate("menu-state-103", p, 103, MF_BYCOMMAND);
    obs_menustate("menu-state-missing", p, 999, MF_BYCOMMAND);
    obs_menustate("menu-state-bar-popup", bar, 0, MF_BYPOSITION);
    obs_menustring("menu-string-101", p, 101, MF_BYCOMMAND, 64);
    obs_menustring("menu-string-103", p, 103, MF_BYCOMMAND, 64);
    obs_menustring("menu-string-short", p, 101, MF_BYCOMMAND, 3);
    obs_menustring("menu-string-sep", p, 1, MF_BYPOSITION, 64);
    obs_menustring("menu-string-missing", p, 999, MF_BYCOMMAND, 64);
    RK("menu-string-length", GetMenuStringW(p, 103, 0, 0, MF_BYCOMMAND));
    obs_s("menu-submenu", "", hrel(GetSubMenu(bar, 0), p));
    obs_s("menu-submenu-not-popup", "", hrel(GetSubMenu(p, 0), 0));
    {
        MENUITEMINFOW mi;
        WCHAR tb2[64];
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_STRING | MIIM_SUBMENU | MIIM_DATA;
        mi.dwTypeData = tb2;
        mi.cch = 64;
        RK("menu-iteminfo-103", GetMenuItemInfoW(p, 103, FALSE, &mi));
        head("menu-iteminfo-103-fields", "");
        hex(mi.fType);
        out(" ");
        hex(mi.fState);
        out(" ");
        dec(mi.wID);
        out(" cch=");
        dec(mi.cch);
        out("\n");
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIIM_STRING;
        RK("menu-iteminfo-length-only", GetMenuItemInfoW(p, 101, FALSE, &mi));
        obs("menu-iteminfo-length-only-cch", "", mi.cch);
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIIM_SUBMENU | MIIM_FTYPE;
        RK("menu-iteminfo-bar-0", GetMenuItemInfoW(bar, 0, TRUE, &mi));
        obs_s("menu-iteminfo-bar-0-submenu", "", hrel(mi.hSubMenu, p));
        zero(&mi, sizeof mi);
        mi.cbSize = 4;
        mi.fMask = MIIM_ID;
        RK("menu-iteminfo-bad-cbsize", GetMenuItemInfoW(p, 101, FALSE, &mi));
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIIM_STRING | MIIM_ID;
        mi.wID = 106;
        mi.dwTypeData = (LPWSTR)L"Inserted";
        RK("menu-insertitem", InsertMenuItemW(p, 0, TRUE, &mi));
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIIM_STATE;
        mi.fState = MFS_DEFAULT;
        RK("menu-setiteminfo-default", SetMenuItemInfoW(p, 106, FALSE, &mi));
    }
    RK("menu-insert", InsertMenuW(p, 2, MF_BYPOSITION | MF_STRING, 107, L"Ins"));
    RK("menu-insert-bycommand", InsertMenuW(p, 101, MF_BYCOMMAND | MF_STRING, 108, L"Before101"));
    RK("menu-insert-end", InsertMenuW(p, (UINT)-1, MF_BYPOSITION | MF_STRING, 109, L"End"));
    obs_menu_items("menu-items-after-insert", p);
    RK("menu-modify", ModifyMenuW(p, 107, MF_BYCOMMAND | MF_STRING, 110, L"Mod"));
    RK("menu-modify-missing", ModifyMenuW(p, 999, MF_BYCOMMAND | MF_STRING, 111, L"x"));
    RE("menu-check-101", (int)CheckMenuItem(p, 101, MF_BYCOMMAND | MF_CHECKED));
    RE("menu-check-101-again", (int)CheckMenuItem(p, 101, MF_BYCOMMAND | MF_UNCHECKED));
    RE("menu-check-missing", (int)CheckMenuItem(p, 999, MF_BYCOMMAND | MF_CHECKED));
    RK("menu-radio", CheckMenuRadioItem(p, 101, 104, 103, MF_BYCOMMAND));
    obs_menu_items("menu-items-after-radio", p);
    RK("menu-radio-bad-range", CheckMenuRadioItem(p, 900, 901, 900, MF_BYCOMMAND));
    RE("menu-enable-102", (int)EnableMenuItem(p, 102, MF_BYCOMMAND | MF_ENABLED));
    RE("menu-enable-102-gray", (int)EnableMenuItem(p, 102, MF_BYCOMMAND | MF_GRAYED));
    RE("menu-enable-missing", (int)EnableMenuItem(p, 999, MF_BYCOMMAND | MF_GRAYED));
    RK("menu-default-get", (int)GetMenuDefaultItem(p, FALSE, 0));
    RK("menu-default-set", SetMenuDefaultItem(p, 101, FALSE));
    RK("menu-default-get-after", (int)GetMenuDefaultItem(p, FALSE, 0));
    RK("menu-default-set-missing", SetMenuDefaultItem(p, 999, FALSE));
    RK("menu-bitmaps", SetMenuItemBitmaps(p, 101, MF_BYCOMMAND, 0, 0));
    {
        MENUINFO mi;
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIM_STYLE | MIM_MAXHEIGHT | MIM_MENUDATA;
        RK("menu-info-get", GetMenuInfo(p, &mi));
        obs_hex("menu-info-style", "", mi.dwStyle);
        obs("menu-info-maxheight", "", mi.cyMax);
        mi.fMask = MIM_MENUDATA | MIM_STYLE;
        mi.dwMenuData = 0x55;
        mi.dwStyle = MNS_NOTIFYBYPOS;
        RK("menu-info-set", SetMenuInfo(p, &mi));
        zero(&mi, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIM_MENUDATA | MIM_STYLE;
        GetMenuInfo(p, &mi);
        obs_hex("menu-info-data-after", "", mi.dwMenuData);
        obs_hex("menu-info-style-after", "", mi.dwStyle);
        mi.dwStyle = 0;
        SetMenuInfo(p, &mi);
        mi.cbSize = 0;
        RK("menu-info-bad-cbsize", GetMenuInfo(p, &mi));
    }
    RK("menu-delete-110", DeleteMenu(p, 110, MF_BYCOMMAND));
    RK("menu-delete-missing", DeleteMenu(p, 999, MF_BYCOMMAND));
    RK("menu-remove-109", RemoveMenu(p, 109, MF_BYCOMMAND));
    obs_menu_items("menu-items-after-delete", p);
    // A popup removed or deleted from its parent.
    HMENU sub = CreatePopupMenu();
    AppendMenuW(sub, MF_STRING, 301, L"Sub");
    AppendMenuW(p, MF_POPUP, (UINT_PTR)sub, L"Sub");
    RK("menu-remove-popup", RemoveMenu(p, GetMenuItemCount(p) - 1, MF_BYPOSITION));
    RK("menu-ismenu-removed-popup", IsMenu(sub));
    AppendMenuW(p, MF_POPUP, (UINT_PTR)sub, L"Sub");
    RK("menu-delete-popup", DeleteMenu(p, GetMenuItemCount(p) - 1, MF_BYPOSITION));
    RK("menu-ismenu-deleted-popup", IsMenu(sub));
    // Window menus.
    HWND w = top("A", 60, 60);
    ShowWindow(w, SW_SHOW);
    pump();
    RECT rc0, rc1;
    GetClientRect(w, &rc0);
    TRACE("menu-setmenu", RK("menu-setmenu", SetMenu(w, bar)));
    GetClientRect(w, &rc1);
    obs("menu-setmenu-client-height-change", "", rc1.bottom - rc0.bottom);
    obs_s("menu-getmenu", "", hrel(GetMenu(w), bar));
    {
        MENUBARINFO mb;
        zero(&mb, sizeof mb);
        mb.cbSize = sizeof mb;
        RK("menu-barinfo", GetMenuBarInfo(w, OBJID_MENU, 0, &mb));
        obs_s("menu-barinfo-menu", "", hrel(mb.hMenu, bar));
        obs("menu-barinfo-height", "", mb.rcBar.bottom - mb.rcBar.top);
        RK("menu-barinfo-item1", GetMenuBarInfo(w, OBJID_MENU, 1, &mb));
        RK("menu-barinfo-item9", GetMenuBarInfo(w, OBJID_MENU, 9, &mb));
        RK("menu-barinfo-client", GetMenuBarInfo(w, OBJID_CLIENT, 0, &mb));
    }
    TRACE("menu-drawmenubar", RK("menu-drawmenubar", DrawMenuBar(w)));
    RK("menu-drawmenubar-garbage", DrawMenuBar((HWND)0x12345678));
    HWND c = child(w, "C", 5, WS_VISIBLE, 0, 0);
    RK("menu-setmenu-child", SetMenu(c, bar));
    RK("menu-setmenu-garbage", SetMenu((HWND)0x12345678, bar));
    RK("menu-setmenu-garbage-menu", SetMenu(w, (HMENU)0x12345678));
    HMENU sys = GetSystemMenu(w, FALSE);
    obs_s("menu-system", "", sys ? "nonzero" : "zero");
    obs_menu_items("menu-system-items", sys);
    obs_s("menu-system-again", "", hrel(GetSystemMenu(w, FALSE), sys));
    obs_s("menu-system-revert", "", hrel(GetSystemMenu(w, TRUE), 0));
    obs_s("menu-system-child", "", hrel(GetSystemMenu(c, FALSE), 0));
    RK("menu-load-missing", LoadMenuW(inst, (LPCWSTR)1) != 0);
    // TrackPopupMenu.
    HMENU q = CreatePopupMenu();
    AppendMenuW(q, MF_STRING, 201, L"Alpha");
    AppendMenuW(q, MF_STRING | MF_GRAYED, 202, L"Beta");
    AppendMenuW(q, MF_STRING, 203, L"Gamma");
    SetActiveWindow(w);
    SetFocus(w);
    pump();
    menu_info_wanted = 1;
    static const WPARAM down_enter[] = {VK_DOWN, VK_RETURN};
    static const WPARAM down2_enter[] = {VK_DOWN, VK_DOWN, VK_RETURN};
    static const WPARAM esc[] = {VK_ESCAPE};
    static const WPARAM letter[] = {'G'};
    track("returncmd-down-enter", w, q, TPM_RETURNCMD, down_enter, 2, 0);
    track("returncmd-down2-enter", w, q, TPM_RETURNCMD, down2_enter, 3, 0);
    track("returncmd-escape", w, q, TPM_RETURNCMD, esc, 1, 0);
    track("returncmd-letter", w, q, TPM_RETURNCMD, letter, 1, 0);
    track("command-down-enter", w, q, 0, down_enter, 2, 0);
    track("nonotify-down-enter", w, q, TPM_RETURNCMD | TPM_NONOTIFY, down_enter, 2, 0);
    track("cancelmode-posted", w, q, TPM_RETURNCMD, 0, 0, 1);
    track("timer-only", w, q, TPM_RETURNCMD, 0, 0, 0);
    // Errors.
    RK("menu-track-garbage-menu", TrackPopupMenu((HMENU)0x12345678, TPM_RETURNCMD, 0, 0, 0, w, 0));
    RK("menu-track-null-window", TrackPopupMenu(q, TPM_RETURNCMD, 0, 0, 0, 0, 0));
    RK("menu-track-garbage-window", TrackPopupMenu(q, TPM_RETURNCMD, 0, 0, 0, (HWND)0x12345678, 0));
    {
        TPMPARAMS tp;
        zero(&tp, sizeof tp);
        tp.cbSize = sizeof tp;
        tp.rcExclude.left = 100;
        tp.rcExclude.top = 100;
        tp.rcExclude.right = 200;
        tp.rcExclude.bottom = 200;
        PostMessageW(w, WM_KEYDOWN, VK_DOWN, 1);
        PostMessageW(w, WM_KEYDOWN, VK_RETURN, 1);
        menu_timer_fired = 0;
        UINT_PTR t = SetTimer(w, 77, 3000, menu_end_timer);
        RK("menu-track-ex", TrackPopupMenuEx(q, TPM_RETURNCMD | TPM_VERTICAL, 120, 130, w, &tp));
        KillTimer(w, t);
        tp.cbSize = 4;
        RK("menu-track-ex-bad-cbsize", TrackPopupMenuEx(q, TPM_RETURNCMD, 120, 130, w, &tp));
    }
    RK("menu-endmenu-outside", EndMenu());
    // Destruction.
    RK("menu-destroy-q", DestroyMenu(q));
    RK("menu-destroy-q-again", DestroyMenu(q));
    RK("menu-destroy-garbage", DestroyMenu((HMENU)0x12345678));
    DestroyWindow(c);
    TRACE("menu-destroy-window", DestroyWindow(w));
    RK("menu-ismenu-bar-after-window", IsMenu(bar));
    RK("menu-ismenu-popup-after-window", IsMenu(p));
    HMENU bar2 = CreateMenu(), p2 = CreatePopupMenu();
    AppendMenuW(bar2, MF_POPUP, (UINT_PTR)p2, L"P");
    RK("menu-destroy-bar2", DestroyMenu(bar2));
    RK("menu-ismenu-p2-after-bar2", IsMenu(p2));
}

// ------------------------------------------------------------ controls

static void obs_dlgcode(const char *a, HWND h) {
    obs_hex(a, "", (unsigned)SendMessageW(h, WM_GETDLGCODE, 0, 0));
}

static void obs_classinfo(const char *name, const WCHAR *cls) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    SetLastError(12345);
    BOOL ok = GetClassInfoExW(0, cls, &wc);
    DWORD e = GetLastError();
    head("ctl-classinfo", name);
    dec(ok);
    out(" ");
    dec(e);
    if (ok) {
        out(" style=");
        hex(wc.style);
        out(" clsextra=");
        dec(wc.cbClsExtra);
        out(" wndextra=");
        dec(wc.cbWndExtra);
        out(" cursor=");
        HCURSOR c = wc.hCursor;
        out(c == 0 ? "zero" : c == LoadCursorW(0, (LPCWSTR)IDC_ARROW) ? "arrow" : c == LoadCursorW(0, (LPCWSTR)IDC_IBEAM) ? "ibeam" : "other");
        out(" brush=");
        hex((ULONG_PTR)wc.hbrBackground);
        out(" instance=");
        out(wc.hInstance == 0 ? "zero" : wc.hInstance == GetModuleHandleW(L"user32.dll") ? "user32" : "other");
    }
    out("\n");
}

static void obs_scroll(const char *a, HWND h, int bar) {
    SCROLLINFO si;
    zero(&si, sizeof si);
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL;
    SetLastError(12345);
    BOOL ok = GetScrollInfo(h, bar, &si);
    DWORD e = GetLastError();
    head(a, "");
    dec(ok);
    out(" ");
    dec(e);
    out(" min=");
    dec(si.nMin);
    out(" max=");
    dec(si.nMax);
    out(" page=");
    dec(si.nPage);
    out(" pos=");
    dec(si.nPos);
    out(" track=");
    dec(si.nTrackPos);
    out("\n");
}

static HWND ctl(const WCHAR *cls, const char *n, DWORD style, int id, HWND parent, int x, int y, int w, int h) {
    HWND c = CreateWindowExW(0, cls, L"", WS_CHILD | WS_VISIBLE | style, x, y, w, h, parent, (HMENU)(LONG_PTR)id, inst, 0);
    subclass(c, n);
    return c;
}

static void family_controls(void) {
    tags_reset();
    obs_classinfo("button", L"Button");
    obs_classinfo("edit", L"Edit");
    obs_classinfo("static", L"Static");
    obs_classinfo("listbox", L"ListBox");
    obs_classinfo("combobox", L"ComboBox");
    obs_classinfo("combolbox", L"ComboLBox");
    obs_classinfo("scrollbar", L"ScrollBar");
    obs_classinfo("dialog", L"#32770");
    obs_classinfo("menu", L"#32768");
    obs_classinfo("mdiclient", L"MDIClient");
    obs_classinfo("missing", L"NoSuchClass");
    HWND a = CreateWindowExW(0, L"M9Fo", L"Controls", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 520, 420, 0, 0, inst, 0);
    tag_set(a, "A");
    pump();
    // Buttons.
    HWND b1, b2, b3, b4, b5;
    TRACE("ctl-create-push", b1 = ctl(L"Button", "Push", BS_PUSHBUTTON, 1, a, 10, 10, 80, 24));
    b2 = ctl(L"Button", "Def", BS_DEFPUSHBUTTON, 2, a, 100, 10, 80, 24);
    b3 = ctl(L"Button", "Chk", BS_AUTOCHECKBOX, 3, a, 190, 10, 80, 24);
    b4 = ctl(L"Button", "R1", BS_AUTORADIOBUTTON | WS_GROUP, 4, a, 280, 10, 60, 24);
    b5 = ctl(L"Button", "R2", BS_AUTORADIOBUTTON, 5, a, 350, 10, 60, 24);
    HWND b6 = ctl(L"Button", "Grp", BS_GROUPBOX, 6, a, 420, 10, 80, 40);
    HWND b7 = ctl(L"Button", "Tri", BS_AUTO3STATE, 7, a, 10, 40, 80, 24);
    obs_hex("ctl-push-style", "", (unsigned)GetWindowLongW(b1, GWL_STYLE));
    obs_dlgcode("ctl-dlgcode-push", b1);
    obs_dlgcode("ctl-dlgcode-def", b2);
    obs_dlgcode("ctl-dlgcode-check", b3);
    obs_dlgcode("ctl-dlgcode-radio", b4);
    obs_dlgcode("ctl-dlgcode-group", b6);
    TRACE("ctl-push-click", SendMessageW(b1, BM_CLICK, 0, 0));
    TRACE("ctl-check-click", SendMessageW(b3, BM_CLICK, 0, 0));
    RK("ctl-check-state", SendMessageW(b3, BM_GETCHECK, 0, 0));
    RK("ctl-check-getstate", SendMessageW(b3, BM_GETSTATE, 0, 0));
    TRACE("ctl-check-setcheck", SendMessageW(b3, BM_SETCHECK, BST_UNCHECKED, 0));
    RK("ctl-check-state-after-set", SendMessageW(b3, BM_GETCHECK, 0, 0));
    TRACE("ctl-radio2-click", SendMessageW(b5, BM_CLICK, 0, 0));
    RK("ctl-radio1-state", SendMessageW(b4, BM_GETCHECK, 0, 0));
    RK("ctl-radio2-state", SendMessageW(b5, BM_GETCHECK, 0, 0));
    TRACE("ctl-radio1-click", SendMessageW(b4, BM_CLICK, 0, 0));
    RK("ctl-radio2-state-after", SendMessageW(b5, BM_GETCHECK, 0, 0));
    SendMessageW(b7, BM_CLICK, 0, 0);
    RK("ctl-3state-1", SendMessageW(b7, BM_GETCHECK, 0, 0));
    SendMessageW(b7, BM_CLICK, 0, 0);
    RK("ctl-3state-2", SendMessageW(b7, BM_GETCHECK, 0, 0));
    SendMessageW(b7, BM_CLICK, 0, 0);
    RK("ctl-3state-3", SendMessageW(b7, BM_GETCHECK, 0, 0));
    TRACE("ctl-push-setstyle-def", SendMessageW(b1, BM_SETSTYLE, BS_DEFPUSHBUTTON, TRUE));
    obs_hex("ctl-push-style-after", "", (unsigned)GetWindowLongW(b1, GWL_STYLE));
    obs_dlgcode("ctl-dlgcode-push-after", b1);
    TRACE("ctl-push-settext", SetWindowTextW(b1, L"&Go"));
    obs_text("ctl-push-text", b1);
    TRACE("ctl-push-setfocus", SetFocus(b1));
    TRACE("ctl-push-disable", EnableWindow(b1, FALSE));
    EnableWindow(b1, TRUE);
    TRACE("ctl-push-click-disabled-check", {
        EnableWindow(b3, FALSE);
        SendMessageW(b3, BM_CLICK, 0, 0);
        EnableWindow(b3, TRUE);
    });
    // Edits.
    HWND e1, e2, e3, e4;
    TRACE("ctl-create-edit", e1 = ctl(L"Edit", "E1", ES_AUTOHSCROLL | WS_BORDER, 11, a, 10, 80, 150, 24));
    e2 = ctl(L"Edit", "E2", ES_MULTILINE | ES_AUTOVSCROLL | WS_VSCROLL | WS_BORDER, 12, a, 170, 80, 150, 60);
    e3 = ctl(L"Edit", "E3", ES_NUMBER | WS_BORDER, 13, a, 330, 80, 80, 24);
    e4 = ctl(L"Edit", "E4", ES_PASSWORD | ES_UPPERCASE | WS_BORDER, 14, a, 420, 80, 80, 24);
    obs_dlgcode("ctl-dlgcode-edit", e1);
    obs_dlgcode("ctl-dlgcode-edit-multi", e2);
    TRACE("ctl-edit-settext", SetWindowTextW(e1, L"hello"));
    obs_text("ctl-edit-text", e1);
    {
        DWORD s0 = 0, s1 = 0;
        RK("ctl-edit-getsel", SendMessageW(e1, EM_GETSEL, (WPARAM)&s0, (LPARAM)&s1));
        obs2("ctl-edit-getsel-pair", "", s0, s1);
    }
    TRACE("ctl-edit-setsel", SendMessageW(e1, EM_SETSEL, 1, 3));
    TRACE("ctl-edit-replacesel", SendMessageW(e1, EM_REPLACESEL, TRUE, (LPARAM)L"XY"));
    obs_text("ctl-edit-text-after-replace", e1);
    RK("ctl-edit-canundo", SendMessageW(e1, EM_CANUNDO, 0, 0));
    RK("ctl-edit-getmodify", SendMessageW(e1, EM_GETMODIFY, 0, 0));
    TRACE("ctl-edit-undo", RK("ctl-edit-undo", SendMessageW(e1, EM_UNDO, 0, 0)));
    obs_text("ctl-edit-text-after-undo", e1);
    SendMessageW(e1, EM_SETSEL, 0, -1);
    TRACE("ctl-edit-char", SendMessageW(e1, WM_CHAR, 'z', 1));
    obs_text("ctl-edit-text-after-char", e1);
    TRACE("ctl-edit-char-backspace", SendMessageW(e1, WM_CHAR, 8, 1));
    obs_text("ctl-edit-text-after-backspace", e1);
    RK("ctl-edit-limit-get-default", SendMessageW(e1, EM_GETLIMITTEXT, 0, 0));
    SendMessageW(e1, EM_LIMITTEXT, 3, 0);
    SetWindowTextW(e1, L"abcdef");
    obs_text("ctl-edit-text-over-limit-settext", e1);
    SendMessageW(e1, EM_SETSEL, 6, 6);
    TRACE("ctl-edit-char-over-limit", SendMessageW(e1, WM_CHAR, 'g', 1));
    obs_text("ctl-edit-text-after-char-over-limit", e1);
    TRACE("ctl-edit-multi-settext", SetWindowTextW(e2, L"one\r\ntwo\r\nthree"));
    RK("ctl-edit-multi-linecount", SendMessageW(e2, EM_GETLINECOUNT, 0, 0));
    RK("ctl-edit-multi-lineindex-1", SendMessageW(e2, EM_LINEINDEX, 1, 0));
    RK("ctl-edit-multi-linelength-5", SendMessageW(e2, EM_LINELENGTH, 5, 0));
    RK("ctl-edit-multi-linefromchar-6", SendMessageW(e2, EM_LINEFROMCHAR, 6, 0));
    {
        WCHAR lb[16];
        fill(lb, sizeof lb, 0);
        lb[0] = 16;
        RK("ctl-edit-multi-getline-2", SendMessageW(e2, EM_GETLINE, 2, (LPARAM)lb));
        obs_name("ctl-edit-multi-getline-2-text", "", lb, 5);
    }
    RK("ctl-edit-single-linecount", SendMessageW(e1, EM_GETLINECOUNT, 0, 0));
    TRACE("ctl-edit-number-char-letter", RK("ctl-edit-number-char-letter", SendMessageW(e3, WM_CHAR, 'a', 1)));
    obs_text("ctl-edit-number-text", e3);
    SendMessageW(e3, WM_CHAR, '7', 1);
    obs_text("ctl-edit-number-text-digit", e3);
    RK("ctl-edit-password-char", SendMessageW(e4, EM_GETPASSWORDCHAR, 0, 0));
    SendMessageW(e4, WM_CHAR, 'q', 1);
    obs_text("ctl-edit-uppercase-text", e4);
    TRACE("ctl-edit-setfocus", SetFocus(e1));
    {
        DWORD s0 = 0, s1 = 0;
        SendMessageW(e1, EM_GETSEL, (WPARAM)&s0, (LPARAM)&s1);
        obs2("ctl-edit-getsel-after-focus", "", s0, s1);
    }
    TRACE("ctl-edit-killfocus", SetFocus(b1));
    TRACE("ctl-edit-wm-settext-direct", SendMessageW(e1, WM_SETTEXT, 0, (LPARAM)L"direct"));
    TRACE("ctl-edit-readonly", SendMessageW(e1, EM_SETREADONLY, TRUE, 0));
    obs_hex("ctl-edit-style-readonly", "", (unsigned)GetWindowLongW(e1, GWL_STYLE) & ES_READONLY);
    // List boxes.
    HWND l1, l2;
    TRACE("ctl-create-listbox", l1 = ctl(L"ListBox", "L1", LBS_NOTIFY | LBS_SORT | WS_VSCROLL | WS_BORDER, 21, a, 10, 150, 120, 80));
    l2 = ctl(L"ListBox", "L2", LBS_NOTIFY | LBS_EXTENDEDSEL | WS_BORDER, 22, a, 140, 150, 120, 80);
    obs_dlgcode("ctl-dlgcode-listbox", l1);
    RK("ctl-lb-add-pear", SendMessageW(l1, LB_ADDSTRING, 0, (LPARAM)L"pear"));
    RK("ctl-lb-add-apple", SendMessageW(l1, LB_ADDSTRING, 0, (LPARAM)L"apple"));
    RK("ctl-lb-add-fig", SendMessageW(l1, LB_ADDSTRING, 0, (LPARAM)L"Fig"));
    RK("ctl-lb-insert", SendMessageW(l1, LB_INSERTSTRING, 1, (LPARAM)L"zzz"));
    RK("ctl-lb-count", SendMessageW(l1, LB_GETCOUNT, 0, 0));
    {
        WCHAR t[16];
        for (int i = 0; i < 4; i++) {
            fill(t, sizeof t, 0);
            LRESULT n = SendMessageW(l1, LB_GETTEXT, i, (LPARAM)t);
            head("ctl-lb-item", num(i));
            dec(n);
            out(" ");
            put_name(t, n > 0 && n < 16 ? (unsigned)n : 0);
            out("\n");
        }
    }
    RK("ctl-lb-gettextlen-bad", SendMessageW(l1, LB_GETTEXTLEN, 9, 0));
    RK("ctl-lb-curse-none", SendMessageW(l1, LB_GETCURSEL, 0, 0));
    TRACE("ctl-lb-setcursel", RK("ctl-lb-setcursel", SendMessageW(l1, LB_SETCURSEL, 2, 0)));
    RK("ctl-lb-getcursel", SendMessageW(l1, LB_GETCURSEL, 0, 0));
    RK("ctl-lb-setcursel-bad", SendMessageW(l1, LB_SETCURSEL, 9, 0));
    RK("ctl-lb-getcursel-after-bad", SendMessageW(l1, LB_GETCURSEL, 0, 0));
    RK("ctl-lb-find", SendMessageW(l1, LB_FINDSTRING, (WPARAM)-1, (LPARAM)L"fi"));
    RK("ctl-lb-find-exact", SendMessageW(l1, LB_FINDSTRINGEXACT, (WPARAM)-1, (LPARAM)L"fig"));
    RK("ctl-lb-select", SendMessageW(l1, LB_SELECTSTRING, (WPARAM)-1, (LPARAM)L"pe"));
    RK("ctl-lb-setitemdata", SendMessageW(l1, LB_SETITEMDATA, 0, 0x77));
    RK("ctl-lb-getitemdata", SendMessageW(l1, LB_GETITEMDATA, 0, 0));
    RK("ctl-lb-itemheight", SendMessageW(l1, LB_GETITEMHEIGHT, 0, 0) > 0);
    RK("ctl-lb-delete", SendMessageW(l1, LB_DELETESTRING, 0, 0));
    RK("ctl-lb-delete-bad", SendMessageW(l1, LB_DELETESTRING, 9, 0));
    RK("ctl-lb-topindex", SendMessageW(l1, LB_GETTOPINDEX, 0, 0));
    SendMessageW(l2, LB_ADDSTRING, 0, (LPARAM)L"a");
    SendMessageW(l2, LB_ADDSTRING, 0, (LPARAM)L"b");
    SendMessageW(l2, LB_ADDSTRING, 0, (LPARAM)L"c");
    RK("ctl-lb-multi-setsel", SendMessageW(l2, LB_SETSEL, TRUE, 0));
    RK("ctl-lb-multi-setsel-2", SendMessageW(l2, LB_SETSEL, TRUE, 2));
    RK("ctl-lb-multi-selcount", SendMessageW(l2, LB_GETSELCOUNT, 0, 0));
    RK("ctl-lb-single-selcount", SendMessageW(l1, LB_GETSELCOUNT, 0, 0));
    RK("ctl-lb-multi-getcursel", SendMessageW(l2, LB_GETCURSEL, 0, 0));
    TRACE("ctl-lb-reset", RK("ctl-lb-reset", SendMessageW(l1, LB_RESETCONTENT, 0, 0)));
    RK("ctl-lb-count-after-reset", SendMessageW(l1, LB_GETCOUNT, 0, 0));
    // Combo boxes.
    HWND c1, c2;
    TRACE("ctl-create-combo-list", c1 = ctl(L"ComboBox", "CL", CBS_DROPDOWNLIST | WS_VSCROLL, 31, a, 280, 150, 120, 120));
    TRACE("ctl-create-combo-drop", c2 = ctl(L"ComboBox", "CD", CBS_DROPDOWN | CBS_AUTOHSCROLL | WS_VSCROLL, 32, a, 280, 280, 120, 120));
    obs_dlgcode("ctl-dlgcode-combo-list", c1);
    obs_dlgcode("ctl-dlgcode-combo-drop", c2);
    {
        COMBOBOXINFO ci;
        zero(&ci, sizeof ci);
        ci.cbSize = sizeof ci;
        RK("ctl-combo-info-list", GetComboBoxInfo(c1, &ci));
        obs_s("ctl-combo-info-list-item", "", ci.hwndItem == 0 ? "zero" : ci.hwndItem == c1 ? "self" : "other");
        obs_s("ctl-combo-info-list-list", "", ci.hwndList ? "nonzero" : "zero");
        if (ci.hwndList) {
            tag_set(ci.hwndList, "CLList");
            obs_class("ctl-combo-list-class", ci.hwndList);
            obs_hex("ctl-combo-list-style", "", (unsigned)GetWindowLongW(ci.hwndList, GWL_STYLE));
            obs_hex("ctl-combo-list-exstyle", "", (unsigned)GetWindowLongW(ci.hwndList, GWL_EXSTYLE));
            obs_s("ctl-combo-list-parent", "", wtag(GetParent(ci.hwndList)));
            obs_s("ctl-combo-list-owner", "", wtag(GetWindow(ci.hwndList, GW_OWNER)));
            obs_s("ctl-combo-list-ancestor", "", wtag(GetAncestor(ci.hwndList, GA_PARENT)));
            obs("ctl-combo-list-visible", "", IsWindowVisible(ci.hwndList));
        }
        zero(&ci, sizeof ci);
        ci.cbSize = sizeof ci;
        RK("ctl-combo-info-drop", GetComboBoxInfo(c2, &ci));
        if (ci.hwndItem) {
            tag_set(ci.hwndItem, "CDEdit");
            obs_class("ctl-combo-drop-item-class", ci.hwndItem);
            obs_s("ctl-combo-drop-item-parent", "", wtag(GetParent(ci.hwndItem)));
            RK("ctl-combo-drop-item-id", GetDlgCtrlID(ci.hwndItem));
        }
        ci.cbSize = 4;
        RK("ctl-combo-info-bad-cbsize", GetComboBoxInfo(c1, &ci));
        RK("ctl-combo-info-not-combo", GetComboBoxInfo(a, &ci));
    }
    RK("ctl-cb-add-b", SendMessageW(c1, CB_ADDSTRING, 0, (LPARAM)L"b"));
    RK("ctl-cb-add-a", SendMessageW(c1, CB_ADDSTRING, 0, (LPARAM)L"a"));
    RK("ctl-cb-add-c", SendMessageW(c1, CB_ADDSTRING, 0, (LPARAM)L"c"));
    RK("ctl-cb-count", SendMessageW(c1, CB_GETCOUNT, 0, 0));
    RK("ctl-cb-getcursel-none", SendMessageW(c1, CB_GETCURSEL, 0, 0));
    TRACE("ctl-cb-setcursel", RK("ctl-cb-setcursel", SendMessageW(c1, CB_SETCURSEL, 2, 0)));
    obs_text("ctl-cb-text-after-setcursel", c1);
    {
        WCHAR t[16];
        fill(t, sizeof t, 0);
        RK("ctl-cb-getlbtext", SendMessageW(c1, CB_GETLBTEXT, 2, (LPARAM)t));
        obs_name("ctl-cb-getlbtext-text", "", t, wlen(t) < 16 ? wlen(t) : 0);
        RK("ctl-cb-getlbtext-bad", SendMessageW(c1, CB_GETLBTEXT, 9, (LPARAM)t));
    }
    RK("ctl-cb-setcursel-bad", SendMessageW(c1, CB_SETCURSEL, 9, 0));
    RK("ctl-cb-getcursel-after-bad", SendMessageW(c1, CB_GETCURSEL, 0, 0));
    RK("ctl-cb-find", SendMessageW(c1, CB_FINDSTRINGEXACT, (WPARAM)-1, (LPARAM)L"B"));
    TRACE("ctl-cb-showdropdown", RK("ctl-cb-showdropdown", SendMessageW(c1, CB_SHOWDROPDOWN, TRUE, 0)));
    RK("ctl-cb-droppedstate", SendMessageW(c1, CB_GETDROPPEDSTATE, 0, 0));
    st("ctl-cb-dropped");
    TRACE("ctl-cb-hidedropdown", RK("ctl-cb-hidedropdown", SendMessageW(c1, CB_SHOWDROPDOWN, FALSE, 0)));
    RK("ctl-cb-droppedstate-after", SendMessageW(c1, CB_GETDROPPEDSTATE, 0, 0));
    TRACE("ctl-cb-drop-settext", SetWindowTextW(c2, L"typed"));
    obs_text("ctl-cb-drop-text", c2);
    SendMessageW(c2, CB_ADDSTRING, 0, (LPARAM)L"typed2");
    RK("ctl-cb-drop-select", SendMessageW(c2, CB_SELECTSTRING, (WPARAM)-1, (LPARAM)L"typ"));
    obs_text("ctl-cb-drop-text-after-select", c2);
    RK("ctl-cb-drop-limittext", SendMessageW(c2, CB_LIMITTEXT, 3, 0));
    RK("ctl-cb-list-limittext", SendMessageW(c1, CB_LIMITTEXT, 3, 0));
    RK("ctl-cb-itemheight", SendMessageW(c1, CB_GETITEMHEIGHT, 0, 0) > 0);
    RK("ctl-cb-reset", SendMessageW(c1, CB_RESETCONTENT, 0, 0));
    // Statics.
    HWND s1 = ctl(L"Static", "S1", SS_LEFT | SS_NOTIFY, 41, a, 10, 240, 100, 20);
    HWND s2 = ctl(L"Static", "S2", SS_ICON, 42, a, 120, 240, 32, 32);
    obs_dlgcode("ctl-dlgcode-static", s1);
    TRACE("ctl-static-settext", SetWindowTextW(s1, L"Label"));
    obs_text("ctl-static-text", s1);
    RK("ctl-static-seticon", SendMessageW(s2, STM_SETICON, (WPARAM)LoadIconW(0, (LPCWSTR)IDI_APPLICATION), 0));
    obs_s("ctl-static-geticon", "", hrel((HANDLE)SendMessageW(s2, STM_GETICON, 0, 0), LoadIconW(0, (LPCWSTR)IDI_APPLICATION)));
    // Scroll bars: a control and a window's own.
    HWND sb = ctl(L"ScrollBar", "SB", SBS_HORZ, 51, a, 10, 280, 200, 16);
    obs_dlgcode("ctl-dlgcode-scrollbar", sb);
    obs_scroll("ctl-sb-default", sb, SB_CTL);
    {
        SCROLLINFO si;
        zero(&si, sizeof si);
        si.cbSize = sizeof si;
        si.fMask = SIF_ALL;
        si.nMin = 0;
        si.nMax = 100;
        si.nPage = 10;
        si.nPos = 95;
        TRACE("ctl-sb-setinfo", RK("ctl-sb-setinfo", SetScrollInfo(sb, SB_CTL, &si, TRUE)));
        obs_scroll("ctl-sb-after-set", sb, SB_CTL);
        RK("ctl-sb-setpos", SetScrollPos(sb, SB_CTL, 50, TRUE));
        RK("ctl-sb-getpos", GetScrollPos(sb, SB_CTL));
        RK("ctl-sb-setpos-over", SetScrollPos(sb, SB_CTL, 500, TRUE));
        RK("ctl-sb-getpos-after-over", GetScrollPos(sb, SB_CTL));
        int mn = -1, mx = -1;
        RK("ctl-sb-getrange", GetScrollRange(sb, SB_CTL, &mn, &mx));
        obs2("ctl-sb-range", "", mn, mx);
        RK("ctl-sb-setrange", SetScrollRange(sb, SB_CTL, 5, 7, TRUE));
        obs_scroll("ctl-sb-after-setrange", sb, SB_CTL);
        RK("ctl-sb-wrong-bar", GetScrollPos(sb, SB_VERT));
        si.cbSize = 4;
        RK("ctl-sb-setinfo-bad-cbsize", SetScrollInfo(sb, SB_CTL, &si, TRUE));
        SCROLLBARINFO sbi;
        zero(&sbi, sizeof sbi);
        sbi.cbSize = sizeof sbi;
        RK("ctl-sb-barinfo", GetScrollBarInfo(sb, OBJID_CLIENT, &sbi));
        obs_hex("ctl-sb-barinfo-state0", "", sbi.rgstate[0]);
    }
    HWND v = CreateWindowExW(0, L"M9Fo", L"V", WS_OVERLAPPEDWINDOW | WS_VSCROLL, 60, 60, 200, 200, 0, 0, inst, 0);
    tag_set(v, "V");
    HWND nv = top("NV", 70, 70);
    obs_scroll("ctl-win-vscroll-default", v, SB_VERT);
    obs_scroll("ctl-win-hscroll-absent", v, SB_HORZ);
    RK("ctl-win-getpos-no-scrollbars", GetScrollPos(nv, SB_VERT));
    obs_scroll("ctl-win-no-scrollbars", nv, SB_VERT);
    {
        SCROLLINFO si;
        zero(&si, sizeof si);
        si.cbSize = sizeof si;
        si.fMask = SIF_RANGE | SIF_PAGE | SIF_POS;
        si.nMax = 200;
        si.nPage = 50;
        si.nPos = 30;
        TRACE("ctl-win-setinfo", RK("ctl-win-setinfo", SetScrollInfo(v, SB_VERT, &si, TRUE)));
        obs_scroll("ctl-win-after-set", v, SB_VERT);
        TRACE("ctl-win-setinfo-hidden-bar", RK("ctl-win-setinfo-nv", SetScrollInfo(nv, SB_VERT, &si, TRUE)));
        obs_hex("ctl-win-nv-style-after-set", "", (unsigned)GetWindowLongW(nv, GWL_STYLE) & (WS_VSCROLL | WS_HSCROLL));
        si.nPage = 300;
        TRACE("ctl-win-setinfo-page-covers", SetScrollInfo(v, SB_VERT, &si, TRUE));
        obs_hex("ctl-win-style-page-covers", "", (unsigned)GetWindowLongW(v, GWL_STYLE) & WS_VSCROLL);
        si.fMask |= SIF_DISABLENOSCROLL;
        SetScrollInfo(v, SB_VERT, &si, TRUE);
        obs_hex("ctl-win-style-disablenoscroll", "", (unsigned)GetWindowLongW(v, GWL_STYLE) & WS_VSCROLL);
    }
    TRACE("ctl-win-showscrollbar-false", RK("ctl-win-showscrollbar-false", ShowScrollBar(v, SB_VERT, FALSE)));
    obs_hex("ctl-win-style-after-hide-bar", "", (unsigned)GetWindowLongW(v, GWL_STYLE) & (WS_VSCROLL | WS_HSCROLL));
    TRACE("ctl-win-showscrollbar-both", RK("ctl-win-showscrollbar-both", ShowScrollBar(v, SB_BOTH, TRUE)));
    obs_hex("ctl-win-style-after-show-both", "", (unsigned)GetWindowLongW(v, GWL_STYLE) & (WS_VSCROLL | WS_HSCROLL));
    ShowWindow(v, SW_SHOWNOACTIVATE);
    pump();
    TRACE("ctl-win-scrollwindow", RK("ctl-win-scrollwindow", ScrollWindow(v, 0, 10, 0, 0)));
    RK("ctl-win-scrollwindow-garbage", ScrollWindow((HWND)0x12345678, 0, 10, 0, 0));
    DestroyWindow(nv);
    DestroyWindow(v);
    // Keyboard traversal outside a dialog: nothing moves.
    SetFocus(b1);
    TRACE("ctl-tab-outside-dialog", {
        PostMessageW(b1, WM_KEYDOWN, VK_TAB, 1);
        pump();
    });
    st("ctl-after-tab-outside-dialog");
    TRACE("ctl-destroy-parent", DestroyWindow(a));
    (void)b2;
    (void)c2;
}

// ------------------------------------------------------------ dialogs

static WORD dlg_tpl[1024] __attribute__((aligned(4)));
static unsigned dlg_k;

static void tw(WORD v) {
    dlg_tpl[dlg_k++] = v;
}
static void tdw(DWORD v) {
    tw(LOWORD(v));
    tw(HIWORD(v));
}
static void tstr(const WCHAR *s) {
    while (*s)
        tw(*s++);
    tw(0);
}
static void talign(void) {
    if (dlg_k & 1)
        tw(0);
}
static void titem(DWORD style, short x, short y, short cx, short cy, WORD id, WORD atom, const WCHAR *text) {
    talign();
    tdw(style | WS_CHILD | WS_VISIBLE);
    tdw(0);
    tw((WORD)x);
    tw((WORD)y);
    tw((WORD)cx);
    tw((WORD)cy);
    tw(id);
    tw(0xFFFF);
    tw(atom);
    tstr(text);
    tw(0);
}

/// The probe's dialog template: DS_SETFONT, 8 pt MS Shell Dlg, eleven items.
static void build_template(DWORD style) {
    dlg_k = 0;
    tdw(style | DS_SETFONT | DS_MODALFRAME | WS_POPUP | WS_CAPTION | WS_SYSMENU);
    tdw(0);
    tw(11);
    tw(10);
    tw(10);
    tw(220);
    tw(130);
    tw(0);
    tw(0);
    tstr(L"Probe Dialog");
    tw(8);
    tstr(L"MS Shell Dlg");
    titem(SS_LEFT, 7, 7, 40, 8, 200, 0x82, L"&Name:");
    titem(ES_AUTOHSCROLL | WS_BORDER | WS_TABSTOP, 50, 5, 100, 12, 201, 0x81, L"abc");
    titem(ES_AUTOHSCROLL | WS_BORDER | WS_TABSTOP, 50, 20, 40, 12, 202, 0x81, L"17");
    titem(BS_AUTOCHECKBOX | WS_TABSTOP, 7, 36, 60, 10, 203, 0x80, L"Check");
    titem(BS_AUTORADIOBUTTON | WS_GROUP | WS_TABSTOP, 7, 50, 40, 10, 204, 0x80, L"R1");
    titem(BS_AUTORADIOBUTTON, 50, 50, 40, 10, 205, 0x80, L"R2");
    titem(LBS_NOTIFY | LBS_SORT | WS_VSCROLL | WS_BORDER | WS_TABSTOP | WS_GROUP, 110, 36, 60, 40, 206, 0x83, L"");
    titem(CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, 7, 80, 80, 60, 207, 0x85, L"");
    titem(SBS_HORZ, 100, 82, 60, 10, 208, 0x84, L"");
    titem(BS_DEFPUSHBUTTON | WS_TABSTOP | WS_GROUP, 40, 108, 50, 14, IDOK, 0x80, L"OK");
    titem(BS_PUSHBUTTON | WS_TABSTOP, 110, 108, 50, 14, IDCANCEL, 0x80, L"Cancel");
}

static HWND dlg_owner;
static int dlg_step;
static int dlg_report;
static const WORD dlg_ids[11] = {200, 201, 202, 203, 204, 205, 206, 207, 208, IDOK, IDCANCEL};
static const char *dlg_names[11] = {"Lbl", "Ed", "Num", "Chk", "R1", "R2", "LB", "CB", "SB", "OK", "Cancel"};

static void dlg_tag_items(HWND d) {
    for (int i = 0; i < 11; i++)
        tag_set(GetDlgItem(d, dlg_ids[i]), dlg_names[i]);
}

static void dlg_report_items(HWND d) {
    obs_class("dlg-class", d);
    obs_hex("dlg-style", "", (unsigned)GetWindowLongW(d, GWL_STYLE));
    obs_hex("dlg-exstyle", "", (unsigned)GetWindowLongW(d, GWL_EXSTYLE));
    obs_s("dlg-owner", "", wtag(GetWindow(d, GW_OWNER)));
    obs_s("dlg-parent", "", wtag(GetParent(d)));
    obs("dlg-owner-enabled", "", IsWindowEnabled(dlg_owner));
    obs("dlg-visible-in-init", "", IsWindowVisible(d));
    obs_text("dlg-title", d);
    RECT r;
    GetClientRect(d, &r);
    obs_rect("dlg-client", &r);
    obs_hex("dlg-base-units", "", (unsigned)GetDialogBaseUnits());
    RECT m = {4, 8, 4, 8};
    RK("dlg-mapdialogrect", MapDialogRect(d, &m));
    obs_rect("dlg-mapdialogrect-4-8", &m);
    RK("dlg-mapdialogrect-not-dialog", MapDialogRect(dlg_owner, &m));
    HFONT f = (HFONT)SendMessageW(d, WM_GETFONT, 0, 0);
    obs_s("dlg-font", "", f ? "nonzero" : "zero");
    if (f) {
        LOGFONTW lf;
        zero(&lf, sizeof lf);
        GetObjectW(f, sizeof lf, &lf);
        obs("dlg-font-height", "", lf.lfHeight);
        obs("dlg-font-weight", "", lf.lfWeight);
        obs_name("dlg-font-face", "", lf.lfFaceName, wlen(lf.lfFaceName) < 32 ? wlen(lf.lfFaceName) : 0);
    }
    obs_s("dlg-dlgproc", "", GetWindowLongPtrW(d, DWLP_DLGPROC) ? "nonzero" : "zero");
    for (int i = 0; i < 11; i++) {
        HWND c = GetDlgItem(d, dlg_ids[i]);
        WCHAR cn[32];
        fill(cn, sizeof cn, 0);
        int n = GetClassNameW(c, cn, 32);
        RECT cr;
        zero(&cr, sizeof cr);
        GetWindowRect(c, &cr);
        MapWindowPoints(0, d, (POINT *)&cr, 2);
        head("dlg-item", dlg_names[i]);
        put_name(cn, n > 0 && n < 32 ? (unsigned)n : 0);
        out(" style=");
        hex((unsigned)GetWindowLongW(c, GWL_STYLE));
        out(" exstyle=");
        hex((unsigned)GetWindowLongW(c, GWL_EXSTYLE));
        out(" id=");
        dec(GetDlgCtrlID(c));
        out(" rect=");
        dec(cr.left);
        out(",");
        dec(cr.top);
        out(",");
        dec(cr.right);
        out(",");
        dec(cr.bottom);
        out(" font=");
        out((HFONT)SendMessageW(c, WM_GETFONT, 0, 0) == f ? "dialog" : "other");
        out("\n");
    }
    obs_zorder("dlg-children-zorder", GetWindow(d, GW_CHILD));
    // Item helpers.
    WCHAR t[32];
    fill(t, sizeof t, 0);
    RK("dlg-getitemtext", GetDlgItemTextW(d, 201, t, 32));
    obs_name("dlg-getitemtext-text", "", t, wlen(t) < 32 ? wlen(t) : 0);
    RK("dlg-getitemtext-short", GetDlgItemTextW(d, 201, t, 2));
    RK("dlg-getitemtext-missing", GetDlgItemTextW(d, 999, t, 32));
    {
        char at[32];
        fill(at, sizeof at, 0);
        RK("dlg-getitemtext-a", GetDlgItemTextA(d, 201, at, 32));
    }
    TRACE("dlg-setitemtext", RK("dlg-setitemtext", SetDlgItemTextW(d, 201, L"xyz")));
    RK("dlg-setitemtext-missing", SetDlgItemTextW(d, 999, L"xyz"));
    BOOL ok = 7;
    RK("dlg-getitemint", GetDlgItemInt(d, 202, &ok, TRUE));
    obs("dlg-getitemint-ok", "", ok);
    SetDlgItemTextW(d, 202, L"-5");
    RK("dlg-getitemint-neg-signed", GetDlgItemInt(d, 202, &ok, TRUE));
    obs("dlg-getitemint-neg-signed-ok", "", ok);
    RK("dlg-getitemint-neg-unsigned", GetDlgItemInt(d, 202, &ok, FALSE));
    obs("dlg-getitemint-neg-unsigned-ok", "", ok);
    SetDlgItemTextW(d, 202, L" 12a");
    RK("dlg-getitemint-trailing", GetDlgItemInt(d, 202, &ok, TRUE));
    obs("dlg-getitemint-trailing-ok", "", ok);
    SetDlgItemTextW(d, 202, L"99999999999");
    RK("dlg-getitemint-overflow", GetDlgItemInt(d, 202, &ok, TRUE));
    obs("dlg-getitemint-overflow-ok", "", ok);
    TRACE("dlg-setitemint", RK("dlg-setitemint", SetDlgItemInt(d, 202, (UINT)-3, TRUE)));
    fill(t, sizeof t, 0);
    GetDlgItemTextW(d, 202, t, 32);
    obs_name("dlg-setitemint-text", "", t, wlen(t) < 32 ? wlen(t) : 0);
    SetDlgItemInt(d, 202, (UINT)-3, FALSE);
    fill(t, sizeof t, 0);
    GetDlgItemTextW(d, 202, t, 32);
    obs_name("dlg-setitemint-unsigned-text", "", t, wlen(t) < 32 ? wlen(t) : 0);
    RK("dlg-getitemint-missing", GetDlgItemInt(d, 999, &ok, TRUE));
    obs("dlg-getitemint-missing-ok", "", ok);
    TRACE("dlg-checkbutton", RK("dlg-checkbutton", CheckDlgButton(d, 203, BST_CHECKED)));
    RK("dlg-isbuttonchecked", IsDlgButtonChecked(d, 203));
    RK("dlg-isbuttonchecked-missing", IsDlgButtonChecked(d, 999));
    TRACE("dlg-checkradio", RK("dlg-checkradio", CheckRadioButton(d, 204, 205, 205)));
    RK("dlg-isbuttonchecked-r1", IsDlgButtonChecked(d, 204));
    RK("dlg-isbuttonchecked-r2", IsDlgButtonChecked(d, 205));
    RK("dlg-senditem-lb-add", SendDlgItemMessageW(d, 206, LB_ADDSTRING, 0, (LPARAM)L"two"));
    RK("dlg-senditem-lb-add2", SendDlgItemMessageW(d, 206, LB_ADDSTRING, 0, (LPARAM)L"one"));
    RK("dlg-senditem-cb-add", SendDlgItemMessageW(d, 207, CB_ADDSTRING, 0, (LPARAM)L"x"));
    RK("dlg-senditem-missing", SendDlgItemMessageW(d, 999, WM_USER, 0, 0));
    RK("dlg-getdefid", SendMessageW(d, DM_GETDEFID, 0, 0));
    RT("dlg-nexttab-from-null", GetNextDlgTabItem(d, 0, FALSE));
    RT("dlg-nexttab-from-ed", GetNextDlgTabItem(d, GetDlgItem(d, 201), FALSE));
    RT("dlg-nexttab-prev-from-ed", GetNextDlgTabItem(d, GetDlgItem(d, 201), TRUE));
    RT("dlg-nexttab-from-cancel", GetNextDlgTabItem(d, GetDlgItem(d, IDCANCEL), FALSE));
    RT("dlg-nextgroup-from-r1", GetNextDlgGroupItem(d, GetDlgItem(d, 204), FALSE));
    RT("dlg-nextgroup-from-r2", GetNextDlgGroupItem(d, GetDlgItem(d, 205), FALSE));
    RT("dlg-nextgroup-prev-from-r1", GetNextDlgGroupItem(d, GetDlgItem(d, 204), TRUE));
    st("dlg-in-init");
}

static void dlg_key(HWND d, WPARAM vk) {
    HWND f = GetFocus();
    PostMessageW(f ? f : d, WM_KEYDOWN, vk, 1);
    PostMessageW(f ? f : d, WM_KEYUP, vk, 0xC0000001);
}

static INT_PTR CALLBACK dlg_proc(HWND d, UINT m, WPARAM wp, LPARAM lp) {
    if (tag_slot(d) < 0)
        tag_set(d, "D");
    trace_msg(d, m, wp, lp);
    switch (m) {
    case WM_INITDIALOG:
        dlg_tag_items(d);
        if (dlg_report) {
            int was = tracing;
            tracing = 0;
            dlg_report_items(d);
            tracing = was;
        }
        if (lp == 1) {
            PostMessageW(d, WM_APP + 1, 0, 0);
            SetTimer(d, 78, 8000, 0);
        }
        return TRUE;
    case WM_TIMER:
        if (wp == 78) {
            obs_s("dlg-timeout", "", "ended");
            EndDialog(d, -2);
        }
        return TRUE;
    case WM_APP + 1: {
        // One step of keyboard traversal per message, so that the
        // dialog's own loop (IsDialogMessage) handles each posted key.
        static const WPARAM keys[] = {VK_TAB, VK_TAB, VK_TAB, VK_TAB, VK_DOWN, VK_UP, VK_TAB, VK_TAB, VK_TAB, 0};
        if (dlg_step > 0) {
            head("dlg-focus-step", num(dlg_step));
            out(wtag(GetFocus()));
            out("\n");
        } else {
            st("dlg-modal-first");
            obs("dlg-modal-visible", "", IsWindowVisible(d));
            obs("dlg-owner-enabled-modal", "", IsWindowEnabled(dlg_owner));
            obs_s("dlg-modal-focus", "", wtag(GetFocus()));
        }
        WPARAM k = keys[dlg_step];
        dlg_step++;
        if (k) {
            dlg_key(d, k);
            PostMessageW(d, WM_APP + 1, 0, 0);
        } else {
            // Enter on the focused control: IDOK through the default button.
            SetFocus(GetDlgItem(d, 201));
            dlg_key(d, VK_RETURN);
        }
        return TRUE;
    }
    case WM_COMMAND:
        if (LOWORD(wp) == IDOK || LOWORD(wp) == IDCANCEL) {
            head("dlg-command", num(LOWORD(wp)));
            out(wtag((HWND)lp));
            out("\n");
            KillTimer(d, 78);
            RK("dlg-enddialog", EndDialog(d, LOWORD(wp) == IDOK ? 42 : 43));
            obs("dlg-visible-after-enddialog", "", IsWindowVisible(d));
            RK("dlg-enddialog-again", EndDialog(d, 44));
        }
        return TRUE;
    }
    return FALSE;
}

static void family_dialog(void) {
    tags_reset();
    HWND a = top("A", 60, 60);
    dlg_owner = a;
    ShowWindow(a, SW_SHOW);
    pump();
    build_template(0);
    dlg_step = 0;
    dlg_report = 1;
    tr_clear();
    tracing = 1;
    SetLastError(12345);
    INT_PTR r = DialogBoxIndirectParamW(inst, (LPCDLGTEMPLATEW)dlg_tpl, a, dlg_proc, 1);
    DWORD e = GetLastError();
    tracing = 0;
    obs2("dlg-modal-result", "", r, e);
    obs_trace("dlg-modal-trace", "");
    dlg_report = 0;
    st("dlg-after-modal");
    obs("dlg-owner-enabled-after", "", IsWindowEnabled(a));
    // Errors.
    // A NULL template faults on Windows (run r1: 0xc0000005); not called.
    RK("dlg-modal-garbage-owner", DialogBoxIndirectParamW(inst, (LPCDLGTEMPLATEW)dlg_tpl, (HWND)0x12345678, dlg_proc, 0));
    RK("dlg-modal-missing-resource", DialogBoxParamW(inst, (LPCWSTR)1, a, dlg_proc, 0));
    RK("dlg-modeless-missing-resource", CreateDialogParamW(inst, (LPCWSTR)1, a, dlg_proc, 0) != 0);
    RK("dlg-enddialog-garbage", EndDialog((HWND)0x12345678, 1));
    RK("dlg-enddialog-not-dialog", EndDialog(a, 1));
    obs("dlg-not-dialog-visible-after-enddialog", "", IsWindowVisible(a));
    // Modeless: IsDialogMessage driven by hand.
    build_template(WS_VISIBLE);
    HWND d;
    TRACE("dlg-modeless-create", d = CreateDialogIndirectParamW(inst, (LPCDLGTEMPLATEW)dlg_tpl, a, dlg_proc, 0));
    obs_w("dlg-modeless", d);
    st("dlg-modeless-after-create");
    obs("dlg-modeless-owner-enabled", "", IsWindowEnabled(a));
    for (int i = 0; i < 5; i++) {
        HWND f = GetFocus();
        MSG msg;
        zero(&msg, sizeof msg);
        msg.hwnd = f ? f : d;
        msg.message = WM_KEYDOWN;
        msg.wParam = VK_TAB;
        msg.lParam = 1;
        tr_clear();
        tracing = 1;
        SetLastError(12345);
        BOOL h = IsDialogMessageW(d, &msg);
        DWORD e2 = GetLastError();
        pump();
        tracing = 0;
        head("dlg-isdialogmessage-tab", num(i));
        dec(h);
        out(" ");
        dec(e2);
        out(" from=");
        out(wtag(f));
        out(" to=");
        out(wtag(GetFocus()));
        out("\n");
        obs_trace("dlg-isdialogmessage-tab-trace", num(i));
    }
    {
        MSG msg;
        zero(&msg, sizeof msg);
        msg.hwnd = a;
        msg.message = WM_KEYDOWN;
        msg.wParam = VK_TAB;
        RK("dlg-isdialogmessage-other-window", IsDialogMessageW(d, &msg));
        msg.hwnd = GetDlgItem(d, 201);
        msg.message = WM_USER + 5;
        RK("dlg-isdialogmessage-user", IsDialogMessageW(d, &msg));
        msg.message = WM_CHAR;
        msg.wParam = 'q';
        TRACE("dlg-isdialogmessage-char", RK("dlg-isdialogmessage-char", IsDialogMessageW(d, &msg)));
        msg.message = WM_KEYDOWN;
        msg.wParam = VK_ESCAPE;
        TRACE("dlg-isdialogmessage-escape", RK("dlg-isdialogmessage-escape", IsDialogMessageW(d, &msg)));
        obs("dlg-modeless-visible-after-escape", "", IsWindowVisible(d));
        obs("dlg-modeless-alive-after-escape", "", IsWindow(d));
        RK("dlg-isdialogmessage-garbage", IsDialogMessageW((HWND)0x12345678, &msg));
        RK("dlg-isdialogmessage-not-dialog", IsDialogMessageW(a, &msg));
    }
    if (IsWindow(d))
        TRACE("dlg-modeless-destroy", DestroyWindow(d));
    DestroyWindow(a);
}

// ------------------------------------------------------------ message boxes

static const WCHAR *box_title;
static const char *box_name;
static int box_action; // 1: WM_CLOSE; 2: IDOK; 3: WM_CLOSE then IDNO
static HANDLE box_thread_done;

static BOOL CALLBACK box_child_cb(HWND h, LPARAM lp) {
    (void)lp;
    WCHAR cn[32], tx[64];
    fill(cn, sizeof cn, 0);
    fill(tx, sizeof tx, 0);
    int n = GetClassNameW(h, cn, 32);
    int m = GetWindowTextW(h, tx, 64);
    head("box-child", box_name);
    put_name(cn, n > 0 && n < 32 ? (unsigned)n : 0);
    out(" id=");
    dec(GetDlgCtrlID(h));
    out(" style=");
    hex((unsigned)GetWindowLongW(h, GWL_STYLE));
    out(" text=");
    put_name(tx, m > 0 && m < 64 ? (unsigned)m : 0);
    out("\n");
    return TRUE;
}

static DWORD WINAPI box_thread(void *p) {
    HWND owner = (HWND)p;
    HWND b = 0;
    for (int i = 0; i < 100 && !b; i++) {
        Sleep(50);
        b = FindWindowW(L"#32770", box_title);
    }
    obs_s("box-found", box_name, b ? "yes" : "no");
    if (b) {
        obs_hex("box-style", box_name, (unsigned)GetWindowLongW(b, GWL_STYLE));
        obs_hex("box-exstyle", box_name, (unsigned)GetWindowLongW(b, GWL_EXSTYLE));
        obs_s("box-owner", box_name, GetWindow(b, GW_OWNER) == owner ? "owner" : wtag(GetWindow(b, GW_OWNER)));
        obs("box-owner-enabled", box_name, owner ? IsWindowEnabled(owner) : -1);
        obs("box-visible", box_name, IsWindowVisible(b));
        obs_s("box-foreground", box_name, GetForegroundWindow() == b ? "box" : "other");
        EnumChildWindows(b, box_child_cb, 0);
        if (box_action == 1 || box_action == 3) {
            PostMessageW(b, WM_CLOSE, 0, 0);
            Sleep(500);
            obs("box-alive-after-close", box_name, IsWindow(b));
        }
        if (IsWindow(b))
            PostMessageW(b, WM_COMMAND, box_action == 3 ? IDNO : IDOK, 0);
        Sleep(500);
        obs("box-alive-after-command", box_name, IsWindow(b));
        // Run r2: MB_OK's one button is id 2, and IDOK did nothing; end
        // the box with whatever id it answers.
        static const WPARAM fb[] = {IDCANCEL, IDNO, IDOK, IDYES};
        for (int i = 0; i < 4 && IsWindow(b); i++) {
            PostMessageW(b, WM_COMMAND, fb[i], 0);
            Sleep(300);
        }
    }
    SetEvent(box_thread_done);
    return 0;
}

static void box(const char *name, HWND owner, const WCHAR *title, UINT type, int action) {
    box_title = title;
    box_name = name;
    box_action = action;
    box_thread_done = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, box_thread, owner, 0, 0);
    tr_clear();
    tracing = 1;
    SetLastError(12345);
    int r = MessageBoxW(owner, L"Probe text", title, type);
    DWORD e = GetLastError();
    tracing = 0;
    head("box-result", name);
    dec(r);
    out(" ");
    dec(e);
    out("\n");
    obs_trace("box-owner-trace", name);
    WaitForSingleObject(box_thread_done, 10000);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    CloseHandle(box_thread_done);
    st(name);
}

static void family_msgbox(void) {
    tags_reset();
    HWND a = top("A", 60, 60);
    ShowWindow(a, SW_SHOW);
    pump();
    box("okcancel-close", a, L"Probe Box 1", MB_OKCANCEL | MB_ICONINFORMATION, 1);
    box("ok-command", a, L"Probe Box 2", MB_OK, 2);
    box("yesno-close-then-no", a, L"Probe Box 3", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2, 3);
    box("ok-no-owner", 0, L"Probe Box 4", MB_OK, 1);
    obs("box-owner-enabled-after", "", IsWindowEnabled(a));
    DestroyWindow(a);
}

// ------------------------------------------------------------ comctl32

typedef HRESULT(CALLBACK *dllver_fn)(DLLVERSIONINFO *);

static void obs_ccver(const char *a, HMODULE m) {
    dllver_fn f = m ? (dllver_fn)(void *)GetProcAddress(m, "DllGetVersion") : 0;
    DLLVERSIONINFO v;
    zero(&v, sizeof v);
    v.cbSize = sizeof v;
    HRESULT h = f ? f(&v) : -1;
    head(a, "");
    hex((unsigned)h);
    out(" ");
    dec(v.dwMajorVersion);
    out(".");
    dec(v.dwMinorVersion);
    out("\n");
}

static void comctl_ops(const char *v, HMODULE m) {
    REPORT(v, m, comctl32_names_);
#define CF(name) ((__typeof__(&name))(void *)res(m, #name))
    INITCOMMONCONTROLSEX ic;
    ic.dwSize = sizeof ic;
    ic.dwICC = ICC_WIN95_CLASSES | ICC_STANDARD_CLASSES;
    RK("cc-init", CF(InitCommonControlsEx)(&ic));
    ic.dwSize = 4;
    RK("cc-init-bad-size", CF(InitCommonControlsEx)(&ic));
    ic.dwSize = sizeof ic;
    ic.dwICC = 0x80000000;
    RK("cc-init-unknown-class", CF(InitCommonControlsEx)(&ic));
    static const WCHAR *classes[] = {L"SysListView32", L"SysTreeView32", L"msctls_progress32", L"ToolbarWindow32",
                                     L"tooltips_class32", L"SysTabControl32", L"msctls_statusbar32", L"ReBarWindow32"};
    for (int i = 0; i < 8; i++) {
        WNDCLASSEXW wc;
        zero(&wc, sizeof wc);
        wc.cbSize = sizeof wc;
        head("cc-class", v);
        put_name(classes[i], wlen(classes[i]));
        out(" ");
        dec(GetClassInfoExW(0, classes[i], &wc));
        out("\n");
    }
    HIMAGELIST il = CF(ImageList_Create)(16, 16, ILC_COLOR32 | ILC_MASK, 4, 4);
    obs_s("cc-il-create", "", il ? "nonzero" : "zero");
    RK("cc-il-count-new", CF(ImageList_GetImageCount)(il));
    HBITMAP img = CreateBitmap(32, 16, 1, 32, 0);
    HBITMAP msk = CreateBitmap(32, 16, 1, 1, 0);
    RK("cc-il-add-two-wide", CF(ImageList_Add)(il, img, msk));
    RK("cc-il-count-after-add", CF(ImageList_GetImageCount)(il));
    RK("cc-il-addmasked", CF(ImageList_AddMasked)(il, img, RGB(255, 0, 255)));
    RK("cc-il-count-after-addmasked", CF(ImageList_GetImageCount)(il));
    int cx = -1, cy = -1;
    RK("cc-il-iconsize", CF(ImageList_GetIconSize)(il, &cx, &cy));
    obs2("cc-il-iconsize-value", "", cx, cy);
    IMAGEINFO ii;
    zero(&ii, sizeof ii);
    RK("cc-il-imageinfo", CF(ImageList_GetImageInfo)(il, 1, &ii));
    obs_rect("cc-il-imageinfo-rect", &ii.rcImage);
    RK("cc-il-imageinfo-bad", CF(ImageList_GetImageInfo)(il, 9, &ii));
    HICON icon = LoadIconW(0, (LPCWSTR)IDI_APPLICATION);
    RK("cc-il-replaceicon-append", CF(ImageList_ReplaceIcon)(il, -1, icon));
    RK("cc-il-replaceicon-0", CF(ImageList_ReplaceIcon)(il, 0, icon));
    RK("cc-il-replaceicon-bad", CF(ImageList_ReplaceIcon)(il, 99, icon));
    HICON got = CF(ImageList_GetIcon)(il, 0, ILD_NORMAL);
    obs_iconinfo("cc-il-geticon-info", got);
    DestroyIcon(got);
    HDC dc = CreateCompatibleDC(0);
    HBITMAP bm = CreateBitmap(32, 32, 1, 32, 0);
    HGDIOBJ old = SelectObject(dc, bm);
    RK("cc-il-draw", CF(ImageList_Draw)(il, 0, dc, 0, 0, ILD_NORMAL));
    RK("cc-il-draw-bad", CF(ImageList_Draw)(il, 99, dc, 0, 0, ILD_NORMAL));
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    RK("cc-il-seticonsize", CF(ImageList_SetIconSize)(il, 24, 24));
    RK("cc-il-count-after-seticonsize", CF(ImageList_GetImageCount)(il));
    CF(ImageList_AddMasked)(il, img, RGB(255, 0, 255));
    RK("cc-il-remove-0", CF(ImageList_Remove)(il, 0));
    RK("cc-il-remove-all", CF(ImageList_Remove)(il, -1));
    RK("cc-il-count-after-remove", CF(ImageList_GetImageCount)(il));
    // Drag images.
    CF(ImageList_SetIconSize)(il, 16, 16);
    CF(ImageList_Add)(il, img, msk);
    HWND a = top("A", 60, 60);
    ShowWindow(a, SW_SHOW);
    pump();
    RK("cc-il-begindrag", CF(ImageList_BeginDrag)(il, 0, 2, 2));
    RK("cc-il-dragenter", CF(ImageList_DragEnter)(a, 10, 10));
    RK("cc-il-dragmove", CF(ImageList_DragMove)(20, 20));
    RK("cc-il-dragshow-false", CF(ImageList_DragShowNolock)(FALSE));
    RK("cc-il-dragshow-true", CF(ImageList_DragShowNolock)(TRUE));
    CF(ImageList_EndDrag)();
    RK("cc-il-dragmove-after-end", CF(ImageList_DragMove)(20, 20));
    DestroyWindow(a);
    RK("cc-il-destroy", CF(ImageList_Destroy)(il));
    RK("cc-il-destroy-null", CF(ImageList_Destroy)(0));
    RK("cc-il-create-zero-size", CF(ImageList_Create)(0, 0, ILC_COLOR32, 1, 1) != 0);
    DeleteObject(img);
    DeleteObject(msk);
    // A property sheet page.
    PROPSHEETPAGEW pg;
    zero(&pg, sizeof pg);
    pg.dwSize = sizeof pg;
    pg.hInstance = inst;
    build_template(0);
    pg.dwFlags = PSP_DLGINDIRECT;
    pg.pResource = (LPCDLGTEMPLATEW)dlg_tpl;
    pg.pfnDlgProc = dlg_proc;
    HPROPSHEETPAGE hp = CF(CreatePropertySheetPageW)(&pg);
    obs_s("cc-psp-create", "", hp ? "nonzero" : "zero");
    RK("cc-psp-destroy", CF(DestroyPropertySheetPage)(hp));
    pg.dwSize = 8;
    RK("cc-psp-create-bad-size", CF(CreatePropertySheetPageW)(&pg) != 0);
    // _TrackMouseEvent with TME_QUERY on no tracking.
    TRACKMOUSEEVENT tme;
    zero(&tme, sizeof tme);
    tme.cbSize = sizeof tme;
    tme.dwFlags = TME_QUERY;
    RK("cc-trackmouseevent-query", CF(_TrackMouseEvent)(&tme));
#undef CF
}

static void family_comctl(void) {
    tags_reset();
    cc5_ = LoadLibraryW(L"comctl32.dll");
    obs_s("cc-v5", "", cc5_ ? "loaded" : "absent");
    obs_ccver("cc-v5-version", cc5_);
    // Version 6 through an activation context, as the targets' manifests ask.
    static const char manifest[] =
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" "
        "name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" "
        "publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency>\r\n"
        "</assembly>\r\n";
    WCHAR path[MAX_PATH + 32];
    DWORD n = GetTempPathW(MAX_PATH, path);
    wput(path + n, L"m9focus-cc6.manifest");
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD wr = 0;
    if (f != INVALID_HANDLE_VALUE) {
        WriteFile(f, manifest, sizeof manifest - 1, &wr, 0);
        CloseHandle(f);
    }
    ACTCTXW ac;
    zero(&ac, sizeof ac);
    ac.cbSize = sizeof ac;
    ac.lpSource = path;
    HANDLE ctx = CreateActCtxW(&ac);
    obs_s("cc-actctx", "", ctx != INVALID_HANDLE_VALUE ? "created" : "failed");
    ULONG_PTR cookie = 0;
    if (ctx != INVALID_HANDLE_VALUE && ActivateActCtx(ctx, &cookie)) {
        cc6_ = LoadLibraryW(L"comctl32.dll");
        obs_s("cc-v6", "", cc6_ == 0 ? "absent" : cc6_ == cc5_ ? "same-as-v5" : "other");
        obs_ccver("cc-v6-version", cc6_);
        WNDCLASSEXW wc;
        zero(&wc, sizeof wc);
        wc.cbSize = sizeof wc;
        RK("cc-v6-button-class", GetClassInfoExW(0, L"Button", &wc));
        if (cc6_)
            comctl_ops("v6", cc6_);
        DeactivateActCtx(0, cookie);
    }
    if (ctx != INVALID_HANDLE_VALUE)
        ReleaseActCtx(ctx);
    DeleteFileW(path);
    if (cc5_)
        comctl_ops("v5", cc5_);
}

// ------------------------------------------------------------ drag and drop

// The interface ids, defined here (no uuid library, no memcmp).
static const GUID iid_unknown_ = {0x00000000, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_dropsource_ = {0x00000121, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_droptarget_ = {0x00000122, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_dataobject_ = {0x0000010E, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static int guid_eq(REFIID a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

static int ds_mode;
static int ds_calls;

static HRESULT STDMETHODCALLTYPE ds_qi(IDropSource *t, REFIID r, void **o) {
    if (guid_eq(r, &iid_unknown_) || guid_eq(r, &iid_dropsource_)) {
        *o = t;
        return S_OK;
    }
    tr("ds.qi-other");
    *o = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE ds_addref(IDropSource *t) {
    (void)t;
    return 2;
}
static ULONG STDMETHODCALLTYPE ds_release(IDropSource *t) {
    (void)t;
    return 1;
}
static HRESULT STDMETHODCALLTYPE ds_qcd(IDropSource *t, BOOL esc, DWORD keys) {
    (void)t;
    char b[64];
    tb_reset();
    tb_s("ds.qcd:");
    tb_n(esc);
    tb_s(",");
    tb_x(keys);
    unsigned k = 0;
    while (tb_[k] && k < sizeof b - 1) {
        b[k] = tb_[k];
        k++;
    }
    b[k] = 0;
    if (ds_calls < 6)
        tr(b);
    ds_calls++;
    if (ds_mode == 0)
        return DRAGDROP_S_CANCEL;
    if (ds_mode == 1)
        return DRAGDROP_S_DROP;
    return ds_calls < 4 ? S_OK : DRAGDROP_S_CANCEL;
}
static HRESULT STDMETHODCALLTYPE ds_gf(IDropSource *t, DWORD effect) {
    (void)t;
    if (ds_calls < 6) {
        char b[48];
        tb_reset();
        tb_s("ds.gf:");
        tb_x(effect);
        unsigned k = 0;
        while (tb_[k] && k < sizeof b - 1) {
            b[k] = tb_[k];
            k++;
        }
        b[k] = 0;
        tr(b);
    }
    return DRAGDROP_S_USEDEFAULTCURSORS;
}
static IDropSourceVtbl ds_vt = {ds_qi, ds_addref, ds_release, ds_qcd, ds_gf};
static IDropSource ds_obj = {&ds_vt};

static HRESULT STDMETHODCALLTYPE do_qi(IDataObject *t, REFIID r, void **o) {
    if (guid_eq(r, &iid_unknown_) || guid_eq(r, &iid_dataobject_)) {
        *o = t;
        return S_OK;
    }
    tr("do.qi-other");
    *o = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE do_addref(IDataObject *t) {
    (void)t;
    return 2;
}
static ULONG STDMETHODCALLTYPE do_release(IDataObject *t) {
    (void)t;
    return 1;
}
static HRESULT STDMETHODCALLTYPE do_getdata(IDataObject *t, FORMATETC *f, STGMEDIUM *m) {
    (void)t;
    (void)f;
    (void)m;
    tr("do.getdata");
    return DV_E_FORMATETC;
}
static HRESULT STDMETHODCALLTYPE do_getdatahere(IDataObject *t, FORMATETC *f, STGMEDIUM *m) {
    (void)t;
    (void)f;
    (void)m;
    tr("do.getdatahere");
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE do_querygetdata(IDataObject *t, FORMATETC *f) {
    (void)t;
    (void)f;
    tr("do.querygetdata");
    return DV_E_FORMATETC;
}
static HRESULT STDMETHODCALLTYPE do_canon(IDataObject *t, FORMATETC *a, FORMATETC *b) {
    (void)t;
    (void)a;
    (void)b;
    tr("do.canonical");
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE do_setdata(IDataObject *t, FORMATETC *f, STGMEDIUM *m, BOOL r) {
    (void)t;
    (void)f;
    (void)m;
    (void)r;
    tr("do.setdata");
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE do_enum(IDataObject *t, DWORD d, IEnumFORMATETC **e) {
    (void)t;
    (void)d;
    tr("do.enumformatetc");
    *e = 0;
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE do_dadvise(IDataObject *t, FORMATETC *f, DWORD a, IAdviseSink *s, DWORD *c) {
    (void)t;
    (void)f;
    (void)a;
    (void)s;
    (void)c;
    tr("do.dadvise");
    return OLE_E_ADVISENOTSUPPORTED;
}
static HRESULT STDMETHODCALLTYPE do_dunadvise(IDataObject *t, DWORD c) {
    (void)t;
    (void)c;
    tr("do.dunadvise");
    return OLE_E_ADVISENOTSUPPORTED;
}
static HRESULT STDMETHODCALLTYPE do_enumdadvise(IDataObject *t, IEnumSTATDATA **e) {
    (void)t;
    tr("do.enumdadvise");
    *e = 0;
    return OLE_E_ADVISENOTSUPPORTED;
}
static IDataObjectVtbl do_vt = {do_qi,     do_addref, do_release,  do_getdata,  do_getdatahere, do_querygetdata,
                                do_canon,  do_setdata, do_enum,    do_dadvise,  do_dunadvise,   do_enumdadvise};
static IDataObject do_obj = {&do_vt};

// A drop target that is never asked anything but registration.
static HRESULT STDMETHODCALLTYPE dt_qi(IDropTarget *t, REFIID r, void **o) {
    if (guid_eq(r, &iid_unknown_) || guid_eq(r, &iid_droptarget_)) {
        *o = t;
        return S_OK;
    }
    *o = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE dt_addref(IDropTarget *t) {
    (void)t;
    return 2;
}
static ULONG STDMETHODCALLTYPE dt_release(IDropTarget *t) {
    (void)t;
    return 1;
}
static HRESULT STDMETHODCALLTYPE dt_enter(IDropTarget *t, IDataObject *d, DWORD k, POINTL p, DWORD *e) {
    (void)t;
    (void)d;
    (void)k;
    (void)p;
    tr("dt.enter");
    *e = DROPEFFECT_NONE;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE dt_over(IDropTarget *t, DWORD k, POINTL p, DWORD *e) {
    (void)t;
    (void)k;
    (void)p;
    *e = DROPEFFECT_NONE;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE dt_leave(IDropTarget *t) {
    (void)t;
    tr("dt.leave");
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE dt_drop(IDropTarget *t, IDataObject *d, DWORD k, POINTL p, DWORD *e) {
    (void)t;
    (void)d;
    (void)k;
    (void)p;
    tr("dt.drop");
    *e = DROPEFFECT_NONE;
    return S_OK;
}
static IDropTargetVtbl dt_vt = {dt_qi, dt_addref, dt_release, dt_enter, dt_over, dt_leave, dt_drop};
static IDropTarget dt_obj = {&dt_vt};

// DoDragDrop asks the source only when input arrives (run r1: with no
// input it waited past the family's 60 s). A helper thread posts mouse
// moves to the window every 100 ms, and Escape after 3 s.
static HWND dd_w;
static volatile LONG dd_running, dd_pokes;
static DWORD WINAPI dd_poke(void *p) {
    (void)p;
    for (int i = 0; i < 80 && dd_running; i++) {
        Sleep(100);
        if (!dd_running)
            break;
        PostMessageW(dd_w, WM_MOUSEMOVE, 0, MAKELPARAM(10 + i, 10));
        dd_pokes++;
        if (i == 30)
            PostMessageW(dd_w, WM_KEYDOWN, VK_ESCAPE, 1);
    }
    return 0;
}

static void dodrag(const char *name, IDataObject *d, IDropSource *s, DWORD ok, int mode) {
    ds_mode = mode;
    ds_calls = 0;
    DWORD eff = 0x55;
    dd_pokes = 0;
    dd_running = 1;
    HANDLE t = CreateThread(0, 0, dd_poke, 0, 0, 0);
    tr_clear();
    tracing = 1;
    HRESULT h = OF(DoDragDrop)(d, s, ok, &eff);
    tracing = 0;
    dd_running = 0;
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    head("dd-dodragdrop", name);
    hex((unsigned)h);
    out(" effect=");
    hex(eff);
    out(" calls=");
    dec(ds_calls);
    out(" pokes=");
    dec(dd_pokes > 0 ? (dd_pokes > 30 ? 2 : 1) : 0);
    out("\n");
    obs_trace("dd-dodragdrop-trace", name);
}

static void family_dragdrop(void) {
    tags_reset();
    ole32_ = LoadLibraryW(L"ole32.dll");
    obs_s("dd-ole32", "", ole32_ ? "loaded" : "absent");
    REPORT("ole32", ole32_, ole32_names_);
    HWND a = top("A", 60, 60);
    dd_w = a;
    ShowWindow(a, SW_SHOW);
    pump();
    dodrag("not-initialized", &do_obj, &ds_obj, DROPEFFECT_COPY, 0);
    obs_hex("dd-coinitialize", "", (unsigned)OF(CoInitializeEx)(0, COINIT_APARTMENTTHREADED));
    dodrag("coinitialized-only", &do_obj, &ds_obj, DROPEFFECT_COPY, 0);
    obs_hex("dd-registerdragdrop-coinit", "", (unsigned)OF(RegisterDragDrop)(a, &dt_obj));
    OF(RevokeDragDrop)(a);
    obs_hex("dd-oleinitialize", "", (unsigned)OF(OleInitialize)(0));
    obs_hex("dd-registerdragdrop", "", (unsigned)OF(RegisterDragDrop)(a, &dt_obj));
    HANDLE pv = GetPropW(a, L"OleDropTargetInterface");
    obs_s("dd-prop-droptarget", "", pv == 0 ? "zero" : pv == (HANDLE)&dt_obj ? "target" : "other");
    HANDLE pm = GetPropW(a, L"OleDropTargetMarshalHwnd");
    obs_s("dd-prop-marshalhwnd", "", pm == 0 ? "zero" : pm == (HANDLE)a ? "self" : "other");
    dodrag("cancel", &do_obj, &ds_obj, DROPEFFECT_COPY, 0);
    dodrag("drop", &do_obj, &ds_obj, DROPEFFECT_COPY | DROPEFFECT_MOVE, 1);
    dodrag("three-then-cancel", &do_obj, &ds_obj, DROPEFFECT_COPY, 2);
    dodrag("null-data", 0, &ds_obj, DROPEFFECT_COPY, 0);
    dodrag("null-source", &do_obj, 0, DROPEFFECT_COPY, 0);
    dodrag("no-effects", &do_obj, &ds_obj, 0, 0);
    // A NULL effect pointer is not called: Windows may write through it.
    obs_hex("dd-revokedragdrop", "", (unsigned)OF(RevokeDragDrop)(a));
    pv = GetPropW(a, L"OleDropTargetInterface");
    obs_s("dd-prop-droptarget-after-revoke", "", pv ? "nonzero" : "zero");
    OF(OleUninitialize)();
    DestroyWindow(a);
}

// ------------------------------------------------------------ desktop

static void family_desktop(void) {
    tags_reset();
    HWND a = top("A", 60, 60), b = top("B", 120, 120);
    ShowWindow(a, SW_SHOW);
    ShowWindow(b, SW_SHOWNOACTIVATE);
    pump();
    FLASHWINFO fw;
    zero(&fw, sizeof fw);
    fw.cbSize = sizeof fw;
    fw.hwnd = b;
    fw.dwFlags = FLASHW_ALL;
    fw.uCount = 1;
    TRACE("desk-flash", RK("desk-flash", FlashWindowEx(&fw)));
    fw.dwFlags = FLASHW_STOP;
    RK("desk-flash-stop", FlashWindowEx(&fw));
    fw.cbSize = 4;
    RK("desk-flash-bad-size", FlashWindowEx(&fw));
    fw.cbSize = sizeof fw;
    fw.hwnd = (HWND)0x12345678;
    RK("desk-flash-garbage", FlashWindowEx(&fw));
    RK("desk-allowfg-any", AllowSetForegroundWindow(ASFW_ANY));
    RK("desk-allowfg-self", AllowSetForegroundWindow(GetCurrentProcessId()));
    RK("desk-allowfg-garbage", AllowSetForegroundWindow(0x7FFFFFF0));
    TRACE("desk-lock-a", RK("desk-lock-a", LockWindowUpdate(a)));
    RK("desk-lock-b-while-locked", LockWindowUpdate(b));
    RK("desk-lock-a-again", LockWindowUpdate(a));
    TRACE("desk-unlock", RK("desk-unlock", LockWindowUpdate(0)));
    RK("desk-unlock-again", LockWindowUpdate(0));
    RK("desk-lock-garbage", LockWindowUpdate((HWND)0x12345678));
    HDC dc = GetDC(a);
    RT("desk-windowfromdc", WindowFromDC(dc));
    ReleaseDC(a, dc);
    HDC dd = GetDC(0);
    RT("desk-windowfromdc-screen", WindowFromDC(dd));
    ReleaseDC(0, dd);
    HDC mdc = CreateCompatibleDC(0);
    RT("desk-windowfromdc-memory", WindowFromDC(mdc));
    DeleteDC(mdc);
    RT("desk-windowfromdc-garbage", WindowFromDC((HDC)0x12345678));
    {
        WINDOWINFO wi;
        zero(&wi, sizeof wi);
        wi.cbSize = sizeof wi;
        RK("desk-windowinfo-b", GetWindowInfo(b, &wi));
        obs_hex("desk-windowinfo-b-status", "", wi.dwWindowStatus);
        wi.cbSize = 4;
        RK("desk-windowinfo-bad-size", GetWindowInfo(a, &wi));
        RK("desk-windowinfo-garbage", GetWindowInfo((HWND)0x12345678, &wi));
    }
    DestroyWindow(b);
    DestroyWindow(a);
}

// ------------------------------------------------------------ helpers

static void family_helpers(void) {
    tags_reset();
    RECT r, s, t;
    RK("help-setrect", SetRect(&r, 1, 2, 30, 40));
    obs_rect("help-rect", &r);
    RK("help-setrect-null", SetRect(0, 1, 2, 3, 4));
    SetRect(&s, 10, 20, 50, 60);
    RK("help-intersect", IntersectRect(&t, &r, &s));
    obs_rect("help-intersect-rect", &t);
    SetRect(&s, 100, 100, 200, 200);
    fill(&t, sizeof t, 0x55);
    RK("help-intersect-empty", IntersectRect(&t, &r, &s));
    obs_rect("help-intersect-empty-rect", &t);
    RK("help-inflate", InflateRect(&r, 5, -3));
    obs_rect("help-inflate-rect", &r);
    RK("help-offset", OffsetRect(&r, -1, 1));
    obs_rect("help-offset-rect", &r);
    POINT p1 = {10, 10}, p2 = {34, 10};
    RK("help-ptinrect-in", PtInRect(&r, p1));
    RK("help-ptinrect-right-edge", PtInRect(&r, p2));
    RK("help-equalrect", EqualRect(&r, &r));
    t = r;
    t.right++;
    RK("help-equalrect-differ", EqualRect(&r, &t));
    RK("help-setrectempty", SetRectEmpty(&r));
    obs_rect("help-setrectempty-rect", &r);
    SetRect(&r, 5, 5, 1, 1);
    SetRect(&s, 0, 0, 10, 10);
    RK("help-intersect-inverted", IntersectRect(&t, &r, &s));
    static const WCHAR chars[] = {'a', 'Z', '5', 0xE9, 0xC9, 0x3B1, 0x391, 0x4E2D, '_', ' ', 0xDF, 0x130, 0};
    for (int i = 0; chars[i]; i++) {
        WCHAR c = chars[i];
        head("help-char", numx(c));
        out("upper=");
        hex((ULONG_PTR)CharUpperW((LPWSTR)(ULONG_PTR)c));
        out(" lower=");
        hex((ULONG_PTR)CharLowerW((LPWSTR)(ULONG_PTR)c));
        out(" alpha=");
        dec(IsCharAlphaW(c));
        out(" alnum=");
        dec(IsCharAlphaNumericW(c));
        out(" isupper=");
        dec(IsCharUpperW(c));
        out(" islower=");
        dec(IsCharLowerW(c));
        out("\n");
    }
    static WCHAR buf[16];
    cp_(buf, L"MiXeD \xC9\x391!", 22);
    RK("help-charlowerbuff", CharLowerBuffW(buf, 5));
    obs_name("help-charlowerbuff-text", "", buf, wlen(buf));
    cp_(buf, L"Abc", 8);
    obs_s("help-charupper-string-same-pointer", "", CharUpperW(buf) == buf ? "same" : "other");
    obs_name("help-charupper-string-text", "", buf, wlen(buf));
    {
        char o[16];
        fill(o, sizeof o, 0);
        RK("help-chartooem", CharToOemA("caf\xe9 \x80", o));
        obs_bytes("help-chartooem-bytes", "", o, slen_(o));
        fill(o, sizeof o, 0);
        RK("help-chartooembuffw", CharToOemBuffW(L"caf\xe9", o, 4));
        obs_bytes("help-chartooembuffw-bytes", "", o, 4);
        char c2[16];
        fill(c2, sizeof c2, 0);
        RK("help-oemtochar", OemToCharA("caf\x82 \xb0", c2));
        obs_bytes("help-oemtochar-bytes", "", c2, slen_(c2));
        fill(c2, sizeof c2, 0);
        RK("help-oemtocharbuff", OemToCharBuffA("\x82\x81", c2, 2));
        obs_bytes("help-oemtocharbuff-bytes", "", c2, 2);
        RK("help-chartooem-same-buffer", CharToOemA(o, o));
    }
    {
        static WCHAR w[128];
        int n = UF(wsprintfW)(w, L"%d|%5d|%-4d|%x|%X|%08x|%u|%s|%c|%ls|%%|%I64d|%p", -12, 42, 7, 255, 255, 0xBEEF,
                              (unsigned)-1, L"str", L'Q', L"wide", -5ll, (void *)0x1234);
        obs("help-wsprintf", "", n);
        obs_name("help-wsprintf-text", "", w, n > 0 && n < 128 ? (unsigned)n : 0);
        n = UF(wsprintfW)(w, L"%hs|%S|%.2s|%5.1s|%-5s|", "ansi", "ANSI", L"abc", L"xyz", L"ab");
        obs("help-wsprintf-2", "", n);
        obs_name("help-wsprintf-2-text", "", w, n > 0 && n < 128 ? (unsigned)n : 0);
    }
    UINT m1 = RegisterWindowMessageW(L"M9FocusProbe Message");
    obs_s("help-registermessage", "", m1 >= 0xC000 ? "c000+" : m1 ? "low" : "zero");
    RK("help-registermessage-same", RegisterWindowMessageW(L"m9focusprobe message") == m1);
    RK("help-registermessage-a", RegisterWindowMessageA("M9FocusProbe Message") == m1);
    RK("help-registermessage-empty", RegisterWindowMessageW(L""));
    RK("help-messagebeep", MessageBeep(MB_OK));
    RK("help-messagebeep-garbage", MessageBeep(0x7777));
    // System colors.
    head("help-syscolors", "");
    for (int i = 0; i <= 30; i++) {
        hex(GetSysColor(i));
        out(" ");
    }
    out("\n");
    RK("help-syscolor-bad", GetSysColor(99));
    HBRUSH br = GetSysColorBrush(COLOR_WINDOW);
    obs_s("help-syscolorbrush", "", br ? "nonzero" : "zero");
    obs_s("help-syscolorbrush-again", "", hrel(GetSysColorBrush(COLOR_WINDOW), br));
    obs_s("help-syscolorbrush-other", "", hrel(GetSysColorBrush(COLOR_BTNFACE), br));
    RK("help-syscolorbrush-bad", GetSysColorBrush(99) != 0);
    RK("help-syscolorbrush-delete", DeleteObject(br));
    obs_s("help-syscolorbrush-after-delete", "", hrel(GetSysColorBrush(COLOR_WINDOW), br));
    // Drawing helpers on a memory DC.
    HDC dc = CreateCompatibleDC(0);
    HBITMAP bm = CreateBitmap(200, 100, 1, 32, 0);
    HGDIOBJ old = SelectObject(dc, bm);
    RECT dr = {0, 0, 0, 0};
    RK("help-drawtext-calc", DrawTextW(dc, L"Hello", -1, &dr, DT_CALCRECT | DT_SINGLELINE));
    obs_rect("help-drawtext-calc-rect", &dr);
    SetRect(&dr, 0, 0, 40, 0);
    RK("help-drawtext-calc-wrap", DrawTextW(dc, L"Hello world again", -1, &dr, DT_CALCRECT | DT_WORDBREAK));
    obs_rect("help-drawtext-calc-wrap-rect", &dr);
    SetRect(&dr, 0, 0, 200, 100);
    RK("help-drawtext", DrawTextW(dc, L"&Hello", -1, &dr, DT_LEFT | DT_TOP));
    RK("help-drawtext-empty", DrawTextW(dc, L"", -1, &dr, 0));
    RK("help-drawtext-bottom", DrawTextW(dc, L"x", -1, &dr, DT_BOTTOM | DT_SINGLELINE));
    {
        DRAWTEXTPARAMS dp;
        zero(&dp, sizeof dp);
        dp.cbSize = sizeof dp;
        dp.iTabLength = 4;
        SetRect(&dr, 0, 0, 0, 0);
        RK("help-drawtextex-calc", DrawTextExW(dc, (LPWSTR)L"a\tb", -1, &dr, DT_CALCRECT | DT_EXPANDTABS | DT_TABSTOP, &dp));
        obs_rect("help-drawtextex-calc-rect", &dr);
        obs("help-drawtextex-length", "", dp.uiLengthDrawn);
    }
    SetRect(&dr, 10, 10, 60, 40);
    RK("help-drawedge", DrawEdge(dc, &dr, EDGE_SUNKEN, BF_RECT | BF_ADJUST));
    obs_rect("help-drawedge-adjusted", &dr);
    RK("help-drawfocusrect", DrawFocusRect(dc, &dr));
    RK("help-framerect", FrameRect(dc, &dr, GetSysColorBrush(COLOR_WINDOWTEXT)));
    RK("help-drawframecontrol", DrawFrameControl(dc, &dr, DFC_BUTTON, DFCS_BUTTONCHECK | DFCS_CHECKED));
    RK("help-drawframecontrol-bad", DrawFrameControl(dc, &dr, 99, 0));
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    // Strings from the application's (absent) table.
    {
        WCHAR sb[16];
        char sa[16];
        RK("help-loadstring-missing", LoadStringW(inst, 1, sb, 16));
        RK("help-loadstring-a-missing", LoadStringA(inst, 1, sa, 16));
        RK("help-loadstring-null-buffer", LoadStringW(inst, 1, 0, 16));
    }
}

void entry(void) {
    if (arg_at("cbchild"))
        cb_child_main();
    tr_init();
    kernel32_ = GetModuleHandleW(L"kernel32.dll");
    user32_ = LoadLibraryW(L"user32.dll");
    gdi32_ = LoadLibraryW(L"gdi32.dll");
    inst = GetModuleHandleW(0);
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    REPORT("kernel32", kernel32_, kernel32_names_);
    REPORT("user32", user32_, user32_names_);
    REPORT("gdi32", gdi32_, gdi32_names_);
    obs_s("gdi32", "", gdi32_ ? "loaded" : "absent");
    desk = GetDesktopWindow();
    obs("desktop-window", "", desk != 0);
    obs("register", "", reg(L"M9Fo", proc_t, 0, 0) != 0);
    obs("acp", "", GetACP());
    obs("oemcp", "", GetOEMCP());
    obs_hex("thread-locale", "", GetThreadLocale());
    obs("mouse-present", "", GetSystemMetrics(SM_MOUSEPRESENT));
    if (fam("activate", family_activate) && fam("threads", family_threads) && fam("owner", family_owner) &&
        fam("props", family_props) && fam("capture", family_capture) && fam("clipboard", family_clipboard) &&
        fam("cursor", family_cursor) && fam("caret", family_caret) && fam("menu", family_menu) &&
        fam("controls", family_controls) && fam("dialog", family_dialog) && fam("comctl", family_comctl) &&
        fam("desktop", family_desktop) && fam("helpers", family_helpers) && fam("msgbox", family_msgbox) &&
        fam("dragdrop", family_dragdrop))
        out("observe done\n");
    ExitProcess(0);
}
