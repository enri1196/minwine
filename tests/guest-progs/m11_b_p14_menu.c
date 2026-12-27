// level: crt
// link: ole32 user32 uuid
//
// M11 (D1319): the shared menu bar and the accelerators of in-place
// editing: whose messages OleSetMenuDescriptor passes to the object's
// window, and what IsAccelerator and OleTranslateAccelerator find. Its
// menus, tables and messages are its own.
//
// Native run r1 (51923981536, D1403) had this program with windows for
// messages only, where nothing reached the object's: whom each message is for
// is Learn's, and not confirmed. Neither did it in native run r2
// (52106714478, D1419) with these, a frame and a window in it that are not
// shown: those lines are marked "Learn's". Run r1 ended at OleTranslateAccelerator
// without a message, which Windows does not survive and is not called here.
#include "m11_b_p14.h"

static struct {
    int commands, popups, inits, selects, chars;
    WPARAM last;
} seen[2];

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    int i = (int)GetWindowLongPtrW(w, GWLP_USERDATA) & 1;
    switch (m) {
    case WM_COMMAND: seen[i].commands++, seen[i].last = wp; return 100 + i;
    case WM_INITMENU: seen[i].inits++; return 0;
    case WM_INITMENUPOPUP: seen[i].popups++; return 0;
    case WM_MENUSELECT: seen[i].selects++; return 0;
    case WM_MENUCHAR: seen[i].chars++; return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

/// The frame, or the object's window in it; neither is shown.
static HWND window(int i, HWND parent) {
    WNDCLASSW c = {.lpfnWndProc = proc, .lpszClassName = L"P14 menus"};
    RegisterClassW(&c);
    HWND w = CreateWindowExW(0, L"P14 menus", L"", parent ? WS_CHILD : WS_OVERLAPPEDWINDOW, 0, 0, 300, 200, parent, NULL, NULL, NULL);
    SetWindowLongPtrW(w, GWLP_USERDATA, i);
    return w;
}

// ------------------------------------------------------------ a frame

typedef struct {
    IOleInPlaceFrame frame;
    int calls;
    WORD id;
    HRESULT answer;
} Frame;
static HRESULT WINAPI frame_qi(IOleInPlaceFrame *f, REFIID iid, void **out) {
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI frame_ref(IOleInPlaceFrame *f) {
    return 1;
}
static HRESULT WINAPI frame_translate(IOleInPlaceFrame *f, MSG *m, WORD id) {
    ((Frame *)f)->calls++;
    ((Frame *)f)->id = id;
    return ((Frame *)f)->answer;
}

static MSG key(UINT m, WPARAM wp) {
    MSG msg = {NULL, m, wp, 1};
    return msg;
}

static HWND frame, object;

static void messages(void) {
    // File | Edit, Insert | Container | (none) | Window | Help
    HMENU bar = CreateMenu(), pop[6], inner = CreatePopupMenu();
    for (int i = 0; i < 6; i++) {
        pop[i] = CreatePopupMenu();
        AppendMenuW(pop[i], MF_STRING, 200 + (UINT)i, L"entry");
        AppendMenuW(bar, MF_POPUP, (UINT_PTR)pop[i], L"menu");
    }
    AppendMenuW(pop[1], MF_POPUP, (UINT_PTR)inner, L"more");
    OLEMENUGROUPWIDTHS widths = {{1, 2, 1, 0, 1, 1}};

    HOLEMENU h = OleCreateMenuDescriptor(NULL, &widths);
    check("no menu is one too", h != NULL);
    OleDestroyMenuDescriptor(h);
    h = OleCreateMenuDescriptor(bar, &widths);
    check("a descriptor", h != NULL);
    result("no frame window", OleSetMenuDescriptor(h, NULL, object, NULL, NULL), OLE_E_INVALIDHWND);
    SetMenu(frame, bar);
    memset(seen, 0, sizeof seen);
    result("installed", OleSetMenuDescriptor(h, frame, object, NULL, NULL), S_OK);

    SendMessageW(frame, WM_INITMENU, (WPARAM)bar, 0);
    check("WM_INITMENU reaches both (Learn's)", seen[0].inits == 1 && seen[1].inits == 1);
    SendMessageW(frame, WM_INITMENUPOPUP, (WPARAM)pop[0], 0);
    check("the container's File", seen[0].popups == 1 && seen[1].popups == 0);
    check("its command", SendMessageW(frame, WM_COMMAND, 200, 0) == 100 && seen[0].last == 200 && !seen[1].commands);
    SendMessageW(frame, WM_INITMENUPOPUP, (WPARAM)pop[1], 1);
    check("the object's Edit (Learn's)", seen[0].popups == 1 && seen[1].popups == 1);
    SendMessageW(frame, WM_INITMENUPOPUP, (WPARAM)inner, 1);
    check("a menu inside it (Learn's)", seen[0].popups == 1 && seen[1].popups == 2);
    SendMessageW(frame, WM_MENUSELECT, MAKEWPARAM(201, MF_HILITE), (LPARAM)pop[1]);
    check("an entry of it chosen (Learn's)", !seen[0].selects && seen[1].selects == 1);
    check("the object's command (Learn's)", SendMessageW(frame, WM_COMMAND, 201, 0) == 101 && seen[1].last == 201 && seen[0].commands == 1);
    check("an accelerator is the frame's", SendMessageW(frame, WM_COMMAND, MAKEWPARAM(201, 1), 0) == 100);
    check("so is a control's", SendMessageW(frame, WM_COMMAND, 201, (LPARAM)object) == 100);
    SendMessageW(frame, WM_MENUSELECT, MAKEWPARAM(4, MF_POPUP | MF_HILITE), (LPARAM)bar);
    check("the bar's Window (Learn's)", seen[0].selects == 1 && seen[1].selects == 1);
    SendMessageW(frame, WM_MENUSELECT, MAKEWPARAM(2, MF_POPUP | MF_HILITE), (LPARAM)bar);
    check("the bar's Insert (Learn's)", seen[0].selects == 1 && seen[1].selects == 2);
    SendMessageW(frame, WM_MENUSELECT, MAKEWPARAM(0, 0xFFFF), 0);
    check("the menu closed: both (Learn's)", seen[0].selects == 2 && seen[1].selects == 3);
    SendMessageW(frame, WM_INITMENUPOPUP, (WPARAM)CreatePopupMenu(), MAKELPARAM(0, TRUE));
    check("the window menu (Learn's)", seen[0].popups == 2 && seen[1].popups == 2);

    int popups[2] = {seen[0].popups, seen[1].popups};
    result("taken away", OleSetMenuDescriptor(NULL, frame, NULL, NULL, NULL), S_OK);
    SendMessageW(frame, WM_INITMENUPOPUP, (WPARAM)pop[1], 1);
    check("the frame has them all again", seen[0].popups == popups[0] + 1 && seen[1].popups == popups[1]);
    check("and its window procedure", (WNDPROC)GetWindowLongPtrW(frame, GWLP_WNDPROC) == proc);
    result("the descriptor freed", OleDestroyMenuDescriptor(h), S_OK);
}

static void accelerators(void) {
    ACCEL keys[3] = {{FVIRTKEY, 'K', 31}, {0, 'q', 32}, {FVIRTKEY | FCONTROL, 'J', 33}};
    HACCEL table = CreateAcceleratorTableW(keys, 3);
    WORD cmd = 7;
    MSG m = key(WM_KEYDOWN, 'K');
    check("a virtual key", IsAccelerator(table, 3, &m, &cmd) && cmd == 31);
    check("without a place for the command", IsAccelerator(table, 3, &m, NULL));
    check("a smaller count", !IsAccelerator(table, 0, &m, &cmd));
    m = key(WM_CHAR, 'q');
    check("a character", IsAccelerator(table, 3, &m, &cmd) && cmd == 32);
    check("beyond the count", !IsAccelerator(table, 1, &m, &cmd));
    m = key(WM_CHAR, 'K');
    check("a character that is only a key", !IsAccelerator(table, 3, &m, &cmd));
    m = key(WM_SYSCHAR, 'q');
    // Unlike user32's TranslateAccelerator (D409).
    check("a character with Alt", IsAccelerator(table, 3, &m, &cmd) && cmd == 32);
    m = key(WM_KEYUP, 'K');
    check("a key let go", !IsAccelerator(table, 3, &m, &cmd));
    m = key(WM_KEYDOWN, 'J');
    check("Ctrl is not held", !IsAccelerator(table, 3, &m, &cmd));
    m = key(WM_KEYDOWN, 'K');
    check("no table", !IsAccelerator(NULL, 3, &m, &cmd));

    IOleInPlaceFrameVtbl vt = {frame_qi, frame_ref, frame_ref};
    vt.TranslateAccelerator = frame_translate;
    Frame f = {{&vt}, 0, 0, S_OK};
    OLEINPLACEFRAMEINFO info = {sizeof info, FALSE, frame, table, 3};
    result("OleTranslateAccelerator", OleTranslateAccelerator(&f.frame, &info, &m), S_OK);
    check("the frame got the command", f.calls == 1 && f.id == 31);
    f.answer = S_FALSE;
    result("the frame's answer", OleTranslateAccelerator(&f.frame, &info, &m), S_FALSE);
    m = key(WM_KEYDOWN, 'L');
    result("another key", OleTranslateAccelerator(&f.frame, &info, &m), S_FALSE);
    check("which is not the frame's", f.calls == 2);
}

int main(void) {
    frame = window(0, NULL);
    object = window(1, frame);
    part("messages", messages);
    part("accelerators", accelerators);
    return finish();
}
