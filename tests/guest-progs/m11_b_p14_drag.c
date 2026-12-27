// level: crt
// link: ole32 user32 uuid
//
// M11, D373, self-checking: DoDragDrop's calls of a drop target and of the
// source, with the arguments that IDropTarget documents: the keys, the
// point, which is a POINTL by value (8 bytes: two words of a 32-bit
// program's stack), and the effect. The mouse messages are posted; the
// target is a window under the pointer, wherever that is.
//
// In native run r1 (51923981536, D1403) DoDragDrop answered
// 0x80004021: its objects said to have every interface that they
// were asked for, which they do no more. In native run r2 (52106714478,
// D1419) another window was under the pointer of a desktop where nobody
// works: the source's part is confirmed, what the target is told is not.
#include "m11_b_p14.h"

enum { ALLOWED = DROPEFFECT_COPY | DROPEFFECT_MOVE, KEYS = MK_LBUTTON | MK_CONTROL };
static HWND window;
static int asked, entered, over, left, dropped, bad_keys, bad_point, bad_effect, bad_data, moved;
static DWORD feedback = 77;
static IDataObject data;

static HRESULT query(void *p, REFIID iid, REFIID own, void **o) {
    int has = IsEqualIID(iid, own) || IsEqualIID(iid, &IID_IUnknown);
    return *o = has ? p : NULL, has ? S_OK : E_NOINTERFACE;
}
static HRESULT WINAPI t_query(IDropTarget *p, REFIID iid, void **o) { return query(p, iid, &IID_IDropTarget, o); }
static HRESULT WINAPI s_query(IDropSource *p, REFIID iid, void **o) { return query(p, iid, &IID_IDropSource, o); }
static HRESULT WINAPI d_ask(IDataObject *p, REFIID iid, void **o) { return query(p, iid, &IID_IDataObject, o); }
static ULONG WINAPI count(IUnknown *p) { return (void)p, 1; }

/// What each call of the target has; `place` is where on the stack: a caller
/// that removes too much or too little is not at the same place again.
static void look(DWORD keys, POINTL at, DWORD *effect, void **last, void *place) {
    POINT now;
    GetCursorPos(&now);
    bad_keys += keys != KEYS;
    bad_point += at.x != now.x || at.y != now.y;
    if (IsBadWritePtr(effect, sizeof *effect))
        bad_effect++;
    else
        bad_effect += *effect != ALLOWED, *effect = DROPEFFECT_MOVE;
    moved += *last && *last != place;
    *last = place;
}

static HRESULT WINAPI t_enter(IDropTarget *t, IDataObject *d, DWORD keys, POINTL at, DWORD *effect) {
    static void *last;
    entered++;
    bad_data += d != &data;
    look(keys, at, effect, &last, &t);
    return S_OK;
}
static HRESULT WINAPI t_over(IDropTarget *t, DWORD keys, POINTL at, DWORD *effect) {
    static void *last;
    over++;
    look(keys, at, effect, &last, &t);
    return S_OK;
}
static HRESULT WINAPI t_leave(IDropTarget *t) { return (void)t, left++, S_OK; }
static HRESULT WINAPI t_drop(IDropTarget *t, IDataObject *d, DWORD keys, POINTL at, DWORD *effect) {
    static void *last;
    dropped++;
    bad_data += d != &data;
    look(keys, at, effect, &last, &t);
    return S_OK;
}
static const IDropTargetVtbl target_vt = {t_query, (void *)count, (void *)count, t_enter, t_over, t_leave, t_drop};

static HRESULT WINAPI s_continue(IDropSource *s, BOOL escape, DWORD keys) {
    (void)s;
    bad_keys += keys != KEYS || escape;
    PostMessageW(window, WM_MOUSEMOVE, KEYS, 0);
    return ++asked > 6 ? DRAGDROP_S_DROP : S_OK;
}
static HRESULT WINAPI s_feedback(IDropSource *s, DWORD effect) { return (void)s, feedback = effect, DRAGDROP_S_USEDEFAULTCURSORS; }
static const IDropSourceVtbl source_vt = {s_query, (void *)count, (void *)count, s_continue, s_feedback};

static HRESULT WINAPI d_formats(IDataObject *d, DWORD way, IEnumFORMATETC **e) { return (void)d, (void)way, *e = NULL, E_NOTIMPL; }
static HRESULT WINAPI d_query(IDataObject *d, FORMATETC *f) { return (void)d, (void)f, DV_E_FORMATETC; }
static const IDataObjectVtbl data_vt = {
    .QueryInterface = d_ask, .AddRef = (void *)count, .Release = (void *)count, .QueryGetData = d_query, .EnumFormatEtc = d_formats};

int main(void) {
    WNDCLASSW c = {.lpfnWndProc = DefWindowProcW, .lpszClassName = L"p14 drag"};
    IDropTarget target = {(IDropTargetVtbl *)&target_vt};
    IDropSource source = {(IDropSourceVtbl *)&source_vt};
    DWORD effect = 77;
    POINT at;
    data.lpVtbl = (IDataObjectVtbl *)&data_vt;
    result("init", OleInitialize(NULL), S_OK);
    RegisterClassW(&c);
    SetCursorPos(150, 90);
    GetCursorPos(&at);
    window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, c.lpszClassName, L"", WS_POPUP | WS_VISIBLE, at.x - 100, at.y - 50, 300, 200, NULL, NULL, NULL, NULL);
    int under = WindowFromPoint(at) == window;
    observe("under-pointer", (unsigned long)under);
    result("register", RegisterDragDrop(window, &target), S_OK);
    PostMessageW(window, WM_MOUSEMOVE, KEYS, 0);
    result("drag", DoDragDrop(&data, &source, ALLOWED, &effect), DRAGDROP_S_DROP);
    if (under) {
        check("effect", effect == DROPEFFECT_MOVE && feedback == DROPEFFECT_MOVE);
        check("target-told", entered == 1 && over == 5 && !left && dropped == 1);
    } else {
        check("nobody-told", !entered && !over && !left && !dropped);
    }
    check("data-object", !bad_data);
    check("keys", !bad_keys);
    check("point", !bad_point);
    check("allowed-effects", !bad_effect);
    check("same-stack", !moved);
    result("revoke", RevokeDragDrop(window), S_OK);
    DestroyWindow(window);
    OleUninitialize();
    return finish();
}
