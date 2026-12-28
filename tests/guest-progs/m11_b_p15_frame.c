// level: crt
// link: oleaut32 ole32 uuid user32
//
// M11, P15 (D1321, D1491): OleCreatePropertyFrame and OleCreatePropertyFrameIndirect
// with two property pages of the program's own, which write down what the frame
// calls and press its buttons themselves. What is expected is what Windows did in
// native runs D24 (52278536349, m11_typed_frame_probe), D25 (52299831369,
// m11_typed_frame2_probe) and D26 (52313319036, m11_typed_frame3_probe). Each frame
// has a process of its own: in run D27 (52317025655) the second one of a process
// ended it. `ours` is minwine's own: Windows shows a frame without a page when the
// first one fails (in 64 bits), and activates a page twice that turns the frame
// again meanwhile; its "Help" does nothing.
#include "m11_typed.h"

#include <commctrl.h>
#include <ocidl.h>
#include <oleauto.h>
#include <olectl.h>
#undef GUID_NULL
#define GUID_NULL zero_guid

#define STEP (WM_APP + 1)

typedef struct {
    IPropertyPage2 i;
    LONG refs;
    int n, dirty, helps;
    HWND window;
    IPropertyPageSite *site;
} PageObject;

static const CLSID CLASSES[] = {{0x5A0B0C01, 0x1111, 0x2222, {1, 2, 3, 4, 5, 6, 7, 1}}, {0x5A0B0C02, 0x1111, 0x2222, {1, 2, 3, 4, 5, 6, 7, 2}}, {0x5A0B0C03, 0x1111, 0x2222, {1, 2, 3, 4, 5, 6, 7, 3}}};
static PageObject pages[2];
static char calls[1024];
static HWND owner;
static HRESULT apply_answer, objects_answer, activate_answer[2];
static RECT placed;
static void (*script)(PageObject *);

static void note(const char *form, int a, int b) {
    size_t n = strlen(calls);
    snprintf(calls + n, sizeof calls - n, form, a, b);
}

static void called(const char *what, const char *want) {
    if (strcmp(calls, want)) printf("%s: \"%s\"\n", what, calls);
    check(what, !strcmp(calls, want));
    calls[0] = 0;
}

// ---- the pages

#define PAGE(p) ((PageObject *)(p))

static HRESULT STDMETHODCALLTYPE query(IPropertyPage2 *t, REFIID iid, void **out) {
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IPropertyPage) || (IsEqualGUID(iid, &IID_IPropertyPage2) && PAGE(t)->n)) {
        *out = t;
        PAGE(t)->refs++;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE add(IPropertyPage2 *t) { return ++PAGE(t)->refs; }
static ULONG STDMETHODCALLTYPE release(IPropertyPage2 *t) { return --PAGE(t)->refs; }

static HRESULT STDMETHODCALLTYPE set_site(IPropertyPage2 *t, IPropertyPageSite *s) {
    PageObject *p = PAGE(t);
    note("site%d(%d) ", p->n, s != NULL);
    if (p->site) IPropertyPageSite_Release(p->site);
    p->site = s;
    if (s) IPropertyPageSite_AddRef(s);
    return S_OK;
}

static INT_PTR CALLBACK page_proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_INITDIALOG) SetWindowLongPtrW(w, GWLP_USERDATA, lp);
    if (m == STEP) script((PageObject *)GetWindowLongPtrW(w, GWLP_USERDATA));
    return 0;
}

static HRESULT STDMETHODCALLTYPE activate(IPropertyPage2 *t, HWND parent, LPCRECT r, WINBOOL modal) {
    static const struct {
        DLGTEMPLATE t;
        WORD none[3];
    } empty = {{WS_CHILD | DS_CONTROL, WS_EX_CONTROLPARENT, 0, 0, 0, 10, 10}, {0, 0, 0}};
    PageObject *p = PAGE(t);
    note("activate%d(%d) ", p->n, modal);
    placed = *r;
    if (activate_answer[p->n]) return activate_answer[p->n];
    p->window = CreateDialogIndirectParamW(GetModuleHandleW(NULL), &empty.t, parent, page_proc, (LPARAM)p);
    SetWindowPos(p->window, NULL, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER | SWP_NOACTIVATE);
    return p->window ? S_OK : E_UNEXPECTED;
}

static HRESULT STDMETHODCALLTYPE deactivate(IPropertyPage2 *t) {
    note("deactivate%d(%d) ", PAGE(t)->n, IsWindow(PAGE(t)->window));
    DestroyWindow(PAGE(t)->window);
    PAGE(t)->window = NULL;
    return S_OK;
}

static WCHAR *task_text(const WCHAR *s) {
    WCHAR *t = CoTaskMemAlloc(2 * (wcslen(s) + 1));
    return wcscpy(t, s);
}

static HRESULT STDMETHODCALLTYPE page_info(IPropertyPage2 *t, PROPPAGEINFO *i) {
    PageObject *p = PAGE(t);
    note("info%d(%d) ", p->n, i->cb == sizeof *i);
    i->pszTitle = task_text(p->n ? L"Second" : L"First");
    i->size.cx = p->n ? 440 : 400;
    i->size.cy = p->n ? 80 : 120;
    i->pszDocString = task_text(L"a page");
    i->pszHelpFile = p->helps ? task_text(L"page.hlp") : NULL;
    i->dwHelpContext = 0;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE set_objects(IPropertyPage2 *t, ULONG n, IUnknown **o) {
    note("objects%d(%d) ", PAGE(t)->n, n);
    return PAGE(t)->n && n ? objects_answer : S_OK;
}

static HRESULT STDMETHODCALLTYPE show(IPropertyPage2 *t, UINT how) {
    PageObject *p = PAGE(t);
    note("show%d(%d) ", p->n, how);
    ShowWindow(p->window, how);
    if (how != SW_HIDE) PostMessageW(p->window, STEP, 0, 0);
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE move(IPropertyPage2 *t, LPCRECT r) { return S_OK; }
static HRESULT STDMETHODCALLTYPE is_dirty(IPropertyPage2 *t) { return PAGE(t)->dirty ? S_OK : S_FALSE; }

static HRESULT STDMETHODCALLTYPE apply(IPropertyPage2 *t) {
    note("apply%d ", PAGE(t)->n, 0);
    if (SUCCEEDED(apply_answer)) PAGE(t)->dirty = 0;
    return apply_answer;
}

static HRESULT STDMETHODCALLTYPE help(IPropertyPage2 *t, LPCOLESTR folder) {
    note("help%d(%d) ", PAGE(t)->n, folder != NULL);
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE translate(IPropertyPage2 *t, MSG *m) {
    if (m->message == WM_KEYDOWN) note("key%d(%d) ", PAGE(t)->n, (int)m->wParam);
    if (m->message == WM_KEYDOWN && m->wParam == VK_F5) {
        PostMessageW(PAGE(t)->window, STEP, 0, 0);
        return S_OK;
    }
    return S_FALSE;
}

static HRESULT STDMETHODCALLTYPE edit(IPropertyPage2 *t, DISPID id) {
    note("edit%d(%d) ", PAGE(t)->n, id);
    return S_OK;
}

static IPropertyPage2Vtbl page_vtbl = {query, add, release, set_site, activate, deactivate, page_info, set_objects, show, move, is_dirty, apply, help, translate, edit};

static HRESULT STDMETHODCALLTYPE factory_query(IClassFactory *f, REFIID iid, void **out) {
    *out = IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IClassFactory) ? f : NULL;
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE forever(IClassFactory *f) { return 2; }
static HRESULT STDMETHODCALLTYPE factory_lock(IClassFactory *f, WINBOOL on) { return S_OK; }

typedef struct {
    IClassFactory i;
    int n;
} Factory;

static HRESULT STDMETHODCALLTYPE factory_create(IClassFactory *f, IUnknown *outer, REFIID iid, void **out) {
    return query(&pages[((Factory *)f)->n].i, iid, out);
}
static IClassFactoryVtbl factory_vtbl = {factory_query, forever, forever, factory_create, factory_lock};
static Factory factories[] = {{{&factory_vtbl}, 0}, {{&factory_vtbl}, 1}};

// ---- the object, which knows the page of its properties

static HRESULT STDMETHODCALLTYPE object_query(IPerPropertyBrowsing *o, REFIID iid, void **out) {
    *out = IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IPerPropertyBrowsing) ? o : NULL;
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE object_count(IPerPropertyBrowsing *o) { return 2; }
static HRESULT STDMETHODCALLTYPE shown_as(IPerPropertyBrowsing *o, DISPID id, BSTR *out) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE to_page(IPerPropertyBrowsing *o, DISPID id, CLSID *out) {
    *out = id == 7 ? CLASSES[1] : CLSID_NULL;
    return id == 7 ? S_OK : E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE strings(IPerPropertyBrowsing *o, DISPID id, CALPOLESTR *s, CADWORD *c) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE predefined(IPerPropertyBrowsing *o, DISPID id, DWORD c, VARIANT *v) { return E_NOTIMPL; }
static IPerPropertyBrowsingVtbl object_vtbl = {object_query, object_count, object_count, shown_as, to_page, strings, predefined};
static IPerPropertyBrowsing object = {&object_vtbl};

// ---- what the user does

static HWND frame_of(PageObject *p) { return GetAncestor(p->window, GA_ROOT); }
static HWND button(HWND frame, const WCHAR *text) {
    WCHAR s[32];
    for (HWND w = GetWindow(frame, GW_CHILD); w; w = GetWindow(w, GW_HWNDNEXT)) {
        GetWindowTextW(w, s, 32);
        if (!wcscmp(s, text)) return w;
    }
    return NULL;
}
static void press(HWND frame, const WCHAR *text) { SendMessageW(button(frame, text), BM_CLICK, 0, 0); }
static HWND tabs_of(HWND frame) { return FindWindowExW(frame, NULL, WC_TABCONTROLW, NULL); }
static void press_tab(HWND frame, int i) {
    HWND tabs = tabs_of(frame);
    RECT r;
    SendMessageW(tabs, TCM_GETITEMRECT, i, (LPARAM)&r);
    SendMessageW(tabs, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM((r.left + r.right) / 2, (r.top + r.bottom) / 2));
    SendMessageW(tabs, WM_LBUTTONUP, 0, 0);
}
static int can_apply(HWND frame) { return IsWindowEnabled(button(frame, L"&Apply")); }

static int step;
#define OPENED(i) "site0(1) info0(1) site1(1) info1(1) objects0(" #i ") objects1(" #i ") "

static void whole(PageObject *p) {
    HWND frame = frame_of(p), tabs = tabs_of(frame);
    WCHAR s[32] = L"";
    LCID lcid = 0;
    RECT r;
    IUnknown *u = (IUnknown *)1;
    switch (step++) {
    case 0:
        called("before the first page is seen", OPENED(1) "activate0(1) show0(5) ");
        GetWindowTextW(frame, s, 32);
        check("the caption", !wcscmp(s, L"Things Properties"));
        check("the owner takes no input", GetWindow(frame, GW_OWNER) == owner && !IsWindowEnabled(owner));
        check("a tab for each page", tabs && SendMessageW(tabs, TCM_GETITEMCOUNT, 0, 0) == 2);
        TCITEMW item = {TCIF_TEXT, 0, 0, s, 32};
        SendMessageW(tabs, TCM_GETITEMW, 1, (LPARAM)&item);
        check("  with its title", !wcscmp(s, L"Second"));
        HWND holder = GetParent(p->window);
        GetClientRect(holder, &r);
        check("a window for the page", holder != frame && GetParent(holder) == frame && !placed.left && !placed.top && EqualRect(&r, &placed));
        check("  with room for the largest", placed.right >= 440 && placed.bottom >= 120);
        result("the site's locale", IPropertyPageSite_GetLocaleID(p->site, &lcid), S_OK);
        check("  is the frame's", lcid == 0x410);
        result("the site's container", IPropertyPageSite_GetPageContainer(p->site, &u), E_NOTIMPL);
        check("  is not written", u == (IUnknown *)1);
        POINT at = {0, 0};
        ClientToScreen(owner, &at);
        GetWindowRect(frame, &r);
        check("the place is the owner's", r.left == at.x && r.top == at.y);
        if (r.left != at.x || r.top != at.y) printf("    [%ld, %ld from it]\n", r.left - at.x, r.top - at.y);

        check("nothing to apply", !can_apply(frame));
        result("a change", IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY), S_OK);
        check("  can be applied, whatever the page says", can_apply(frame));
        result("no change", IPropertyPageSite_OnStatusChange(p->site, 4), S_OK);
        check("  cannot", !can_apply(frame));
        result("an unknown status", IPropertyPageSite_OnStatusChange(p->site, 8), S_OK);
        check("  is a change", can_apply(frame));
        result("a change to apply now", IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY | PROPPAGESTATUS_VALIDATE), S_OK);
        called("  is not applied", "");
        press(frame, L"&Apply");
        called("Apply", "apply0 apply0 ");
        check("  once", !can_apply(frame));
        check("no help", !IsWindowVisible(button(frame, L"Help")));
        press(frame, L"Help"), ours("  but the page's, for who presses it", !strcmp(calls, "help0(1) ")), calls[0] = 0;
        // The page has a key first which goes to a control of it.
        HWND edit = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP, 0, 0, 50, 20, p->window, NULL, NULL, NULL);
        SetFocus(edit);
        PostMessageW(edit, WM_KEYDOWN, VK_F5, 0);
        break;
    case 1:
        called("a key", "key0(116) ");
        PostMessageW(button(frame, L"OK"), WM_KEYDOWN, VK_F5, 0);
        press_tab(frame, 1);
        break;
    case 2:
        called("the second tab, and no key of the frame's", "apply0 activate1(1) show1(5) ");
        check("  one page is seen", p == &pages[1] && IsWindowVisible(p->window) && !IsWindowVisible(pages[0].window));
        press_tab(frame, 0);
        called("the first again", "apply1 ");
        check("  is seen", !IsWindowVisible(p->window) && IsWindowVisible(pages[0].window));
        press_tab(frame, 1);
        called("the second again", "apply0 ");
        press(frame, L"&Apply");
        called("nothing to apply, and the button is off", "");
        IPropertyPageSite_OnStatusChange(pages[0].site, PROPPAGESTATUS_DIRTY);
        press(frame, L"&Apply");
        called("Apply", "apply1 apply0 apply1 ");
        apply_answer = E_UNEXPECTED;
        press(frame, L"OK");
        called("a page that fails", "apply1 ");
        check("  keeps the frame", IsWindow(frame) != 0);
        press_tab(frame, 0);
        called("  and is not left", "apply1 ");
        check("  nor hidden", IsWindowVisible(p->window) && SendMessageW(tabs, TCM_GETCURSEL, 0, 0) == 1);
        apply_answer = S_OK;
        press(frame, L"OK");
        called("OK", "apply1 apply0 apply1 ");
        break;
    default:
        check("no more", 0);
    }
}

static const char *before_it;
static void cancel(PageObject *p) {
    called("before the page is seen", before_it);
    IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY);
    press(frame_of(p), L"Cancel");
}
/// A frame in which "Cancel" is pressed; what it called until then and at the end.
static void cancelled(const char *what, HRESULT (*make)(OCPFIPARAMS *), OCPFIPARAMS p, const char *before, const char *end) {
    printf("-- %s\n", what);
    script = cancel, before_it = before;
    result("  it is made", make(&p), S_OK);
    called("  Cancel applies nothing", end);
}
static HRESULT by_structure(OCPFIPARAMS *p) { return OleCreatePropertyFrameIndirect(p); }
static HRESULT by_function(OCPFIPARAMS *p) {
    return OleCreatePropertyFrame(p->hWndOwner, 1, 2, p->lpszCaption, p->cObjects, p->lplpUnk, p->cPages, p->lpPages, p->lcid, 1, (void *)1);
}
#define FIRST OPENED(1) "activate0(1) show0(5) "

// The second page cannot be shown.
static void stay(PageObject *p) {
    HWND frame = frame_of(p);
    calls[0] = 0;
    press_tab(frame, 1);
    called("a second page that cannot be shown", "apply0 activate1(1) ");
    const int seen = IsWindowVisible(pages[0].window) != 0, at = (int)SendMessageW(tabs_of(frame), TCM_GETCURSEL, 0, 0);
    printf("  the first page is %s, tab %d\n", seen ? "seen" : "hidden", at);
    ours("  leaves the first", p == &pages[0] && seen && !at);
    press(frame, L"Cancel");
}

// "Help" is there when a page has a help file, and is on while that one is seen.
static void helps_there(PageObject *p) {
    HWND frame = frame_of(p), help = button(frame, L"Help");
    if (!p->n) {
        check("  help of the second page", IsWindowVisible(help) && !IsWindowEnabled(help));
        press_tab(frame, 1);
        return;
    }
    check("  when it is seen", IsWindowVisible(help) && IsWindowEnabled(help));
    press_tab(frame, 0);
    check("  and not of the first", IsWindowVisible(help) && !IsWindowEnabled(help));
    press(frame, L"Cancel");
}

static void close_it(PageObject *p) {
    calls[0] = 0;
    PostMessageW(frame_of(p), WM_CLOSE, 0, 0);
}

static void quit(PageObject *p) {
    calls[0] = 0;
    PostQuitMessage(42);
}

// A page that turns the frame to itself while it is activated.
static HRESULT STDMETHODCALLTYPE turns_it(IPropertyPage2 *t, HWND parent, LPCRECT r, WINBOOL modal) {
    HWND frame = GetAncestor(parent, GA_ROOT);
    NMHDR h = {tabs_of(frame), 0x3020, TCN_SELCHANGE};
    if (PAGE(t)->n && !PAGE(t)->window) SendMessageW(frame, WM_NOTIFY, 0x3020, (LPARAM)&h);
    return activate(t, parent, r, modal);
}
static void turn_once(PageObject *p) {
    if (!p->n) {
        calls[0] = 0;
        press_tab(frame_of(p), 1);
        return;
    }
    called("a turn within a turn", "apply0 activate1(1) show1(5) ");
    press(frame_of(p), L"Cancel");
}

// ---- the frames

static IUnknown *known[] = {(IUnknown *)&object};
static OCPFIPARAMS usual;
static void set_up(void) {
    DWORD cookie;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    for (int i = 0; i < 2; i++) {
        pages[i].i.lpVtbl = &page_vtbl, pages[i].n = i;
        result("a page's class", CoRegisterClassObject(&CLASSES[i], (IUnknown *)&factories[i], CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &cookie), S_OK);
    }
    owner = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 10, 20, 300, 200, NULL, NULL, NULL, NULL);
    usual = (OCPFIPARAMS){sizeof usual, owner, 0, 0, L"Things", 1, known, 2, (CLSID *)CLASSES, 0x409, DISPID_UNKNOWN};
}
static void no_reference_left(void) { check("no reference is left", !pages[0].refs && !pages[1].refs); }

static void frame_used(void) {
    set_up(), script = whole;
    result("OleCreatePropertyFrame", OleCreatePropertyFrame(owner, 5, 6, L"Things", 1, known, 2, (CLSID *)CLASSES, 0x410, 0, NULL), S_OK);
    called("the end", "deactivate1(1) deactivate0(1) ");
    check("  every step", step == 3);
    check("  the owner takes input again", IsWindowEnabled(owner));
    no_reference_left();
}
static void frame_of_a_property(void) {
    set_up(), usual.dispidInitialProperty = 7;
    cancelled("the page of a property", by_structure, usual, OPENED(1) "activate1(1) show1(5) edit1(7) ", "deactivate1(1) ");
    no_reference_left();
}
static void frame_of_no_page(void) {
    set_up(), usual.dispidInitialProperty = 8;
    cancelled("a property of no page", by_structure, usual, FIRST, "deactivate0(1) ");
}
static void frame_closed(void) {
    set_up(), usual.hWndOwner = NULL, script = close_it;
    result("without an owner", OleCreatePropertyFrameIndirect(&usual), S_OK);
    called("  closed", "deactivate0(1) ");
}
static void frame_quits_it(void) {
    MSG m;
    set_up(), usual.hWndOwner = NULL, script = quit;
    result("the program ends meanwhile", OleCreatePropertyFrameIndirect(&usual), S_OK);
    check("  its own loop hears of it", PeekMessageW(&m, NULL, 0, 0, PM_REMOVE) && m.message == WM_QUIT && m.wParam == 42);
}
static void frame_has_help(void) {
    set_up(), pages[1].helps = 1, script = helps_there;
    result("a page with help", OleCreatePropertyFrameIndirect(&usual), S_OK);
}
static void frame_stays(void) {
    set_up(), activate_answer[1] = E_ACCESSDENIED, script = stay;
    result("the frame stays", OleCreatePropertyFrameIndirect(&usual), S_OK);
    called("  until it is closed", "deactivate0(1) ");
}
static void frame_no_first(void) {
    set_up(), activate_answer[0] = E_ACCESSDENIED;
    cancelled("a first page that cannot be shown", by_structure, usual, OPENED(1) "activate0(1) activate1(1) show1(5) ", "deactivate1(1) ");
}
static void frame_no_page(void) {
    set_up(), activate_answer[0] = activate_answer[1] = E_ACCESSDENIED;
    result("none can be shown", OleCreatePropertyFrameIndirect(&usual), S_OK);
    called("  and it ends", OPENED(1) "activate0(1) activate1(1) ");
}
static void frame_turns_again(void) {
    set_up(), page_vtbl.Activate = turns_it, script = turn_once;
    result("a page that turns the frame", OleCreatePropertyFrameIndirect(&usual), S_OK);
    called("  its window goes once", "deactivate1(1) deactivate0(1) ");
}
static void frame_not_its_object(void) {
    set_up(), objects_answer = E_NOINTERFACE;
    cancelled("a page that does not know the object", by_structure, usual, FIRST, "deactivate0(1) ");
}
static void frame_no_class(void) {
    set_up(), usual.cPages = 3;
    cancelled("a page that is no class", by_structure, usual, FIRST, "deactivate0(1) ");
}
static void frame_no_caption(void) {
    set_up(), usual.lpszCaption = NULL;
    cancelled("no caption, and what must be 0", by_function, usual, FIRST, "deactivate0(1) ");
}
static void frame_no_object(void) {
    set_up(), usual.cObjects = 0;
    cancelled("no object", by_function, usual, OPENED(0) "activate0(1) show0(5) ", "deactivate0(1) ");
}
static void frame_other_size(void) {
    set_up(), usual.cbStructSize = 4;
    cancelled("another size", by_structure, usual, FIRST, "deactivate0(1) ");
    no_reference_left();
}
static void frame_refused_ones(void) {
    set_up();
    result("no objects", OleCreatePropertyFrame(owner, 0, 0, L"", 1, NULL, 2, (CLSID *)CLASSES, 0, 0, NULL), E_INVALIDARG);
    result("no pages", OleCreatePropertyFrame(owner, 0, 0, L"", 1, known, 2, NULL, 0, 0, NULL), E_INVALIDARG);
    result("none of them", OleCreatePropertyFrame(owner, 0, 0, L"", 1, known, 0, (CLSID *)CLASSES, 0, 0, NULL), E_FAIL);
    result("no structure", OleCreatePropertyFrameIndirect(NULL), E_POINTER);
    called("nothing was called", "");
}

static const Part frames[] = {
    {"used", frame_used, 0}, {"of-a-property", frame_of_a_property, 0}, {"of-no-page", frame_of_no_page, 0}, {"closed", frame_closed, 0},
    {"quits", frame_quits_it, 0}, {"has-help", frame_has_help, 0}, {"stays", frame_stays, 0}, {"no-first", frame_no_first, 1}, {"no-page", frame_no_page, 1},
    {"turns", frame_turns_again, 1}, {"not-its-object", frame_not_its_object, 0}, {"no-class", frame_no_class, 0}, {"no-caption", frame_no_caption, 0},
    {"no-object", frame_no_object, 0}, {"other-size", frame_other_size, 0}, {"refused", frame_refused_ones, 0},
};
int main(int argc, char **argv) { return run_parts(frames, sizeof frames / sizeof *frames, argc, argv); }
