// level: crt
// link: oleaut32 ole32 uuid user32
//
// M11, P15 (D1321): OleCreatePropertyFrame and OleCreatePropertyFrameIndirect
// with two property pages of the program's own, which write down what the frame
// calls and press its buttons themselves. From Learn: the calls of
// IPropertyPage and their conditions, IPropertyPageSite, the page of the
// initial property, the errors for NULL. Inferred: that a page keeps its window
// when another is shown, that a page which fails ends the whole frame, and the
// error for no page. On Windows (run 52106714478) the program did not end and
// printed nothing, so nothing here is confirmed there.
#include "m11_b_p15_check.h"

#include <commctrl.h>
#include <ocidl.h>

#define STEP (WM_APP + 1)

typedef struct {
    IPropertyPage2 i;
    LONG refs;
    int n, dirty;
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

static void expect(const char *what, const char *want) {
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
    i->pszHelpFile = NULL;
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

static HWND button(HWND frame, const WCHAR *text) {
    WCHAR s[32];
    for (HWND w = GetWindow(frame, GW_CHILD); w; w = GetWindow(w, GW_HWNDNEXT)) {
        GetWindowTextW(w, s, 32);
        if (!wcscmp(s, text)) return w;
    }
    return NULL;
}
static void press(HWND frame, const WCHAR *text) { SendMessageW(button(frame, text), BM_CLICK, 0, 0); }

static int step;

static void whole(PageObject *p) {
    HWND frame = GetParent(p->window), tabs = FindWindowExW(frame, NULL, WC_TABCONTROLW, NULL);
    WCHAR s[32] = L"";
    LCID lcid = 0;
    RECT r;
    IUnknown *u = (IUnknown *)1;
    switch (step++) {
    case 0:
        expect("before the first page is seen", "site0(1) info0(1) objects0(1) site1(1) info1(1) objects1(1) activate0(1) show0(5) ");
        GetWindowTextW(frame, s, 32);
        check("the caption", !wcscmp(s, L"Properties of it"));
        check("the owner takes no input", GetWindow(frame, GW_OWNER) == owner && !IsWindowEnabled(owner));
        check("a tab for each page", tabs && SendMessageW(tabs, TCM_GETITEMCOUNT, 0, 0) == 2);
        TCITEMW item = {TCIF_TEXT, 0, 0, s, 32};
        SendMessageW(tabs, TCM_GETITEMW, 1, (LPARAM)&item);
        check("  with its title", !wcscmp(s, L"Second"));
        GetClientRect(frame, &r);
        check("room for the largest page", placed.right - placed.left >= 440 && placed.bottom - placed.top >= 120 && placed.left > 0 && placed.top > 0 && placed.right <= r.right && placed.bottom <= r.bottom);
        check_hr("the site's locale", IPropertyPageSite_GetLocaleID(p->site, &lcid), S_OK);
        check("  is the frame's", lcid == 0x410);
        check_hr("  nowhere to write it", IPropertyPageSite_GetLocaleID(p->site, NULL), E_POINTER);
        check_hr("the site's container", IPropertyPageSite_GetPageContainer(p->site, &u), E_NOTIMPL);
        check("  is none", !u);
        check_hr("no status", IPropertyPageSite_OnStatusChange(p->site, 0), E_INVALIDARG);
        check_hr("an unknown one", IPropertyPageSite_OnStatusChange(p->site, 8), E_INVALIDARG);
        POINT at = {5, 6};
        ClientToScreen(owner, &at);
        GetWindowRect(frame, &r);
        check("the place in the owner", r.left == at.x && r.top == at.y);
        if (r.left != at.x || r.top != at.y) printf("    [%ld, %ld from it]\n", r.left - at.x, r.top - at.y);

        check("nothing to apply", !IsWindowEnabled(button(frame, L"&Apply")));
        p->dirty = 1;
        check_hr("a change", IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY), S_OK);
        check("  can be applied", IsWindowEnabled(button(frame, L"&Apply")));
        press(frame, L"&Apply");
        expect("  is applied", "apply0 ");
        check("  once", !p->dirty && !IsWindowEnabled(button(frame, L"&Apply")));
        p->dirty = 1;
        check_hr("a change to apply now", IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY | PROPPAGESTATUS_VALIDATE), S_OK);
        expect("  is applied", "apply0 ");
        press(frame, L"Help");
        expect("help", "help0(1) ");
        // The page has a key first.
        PostMessageW(p->window, WM_KEYDOWN, VK_F5, 0);
        break;
    case 1:
        expect("a key", "key0(116) ");
        SendMessageW(tabs, TCM_GETITEMRECT, 1, (LPARAM)&r);
        SendMessageW(tabs, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM((r.left + r.right) / 2, (r.top + r.bottom) / 2));
        SendMessageW(tabs, WM_LBUTTONUP, 0, 0);
        break;
    case 2:
        expect("the second tab", "activate1(1) show0(0) show1(5) ");
        check("  one page is seen", p == &pages[1] && IsWindowVisible(p->window) && !IsWindowVisible(pages[0].window));
        p->dirty = 1;
        apply_answer = E_UNEXPECTED;
        press(frame, L"OK");
        expect("a page that fails", "apply1 ");
        check("  keeps the frame", IsWindow(frame) && p->dirty);
        apply_answer = S_OK;
        press(frame, L"OK");
        expect("OK", "apply1 ");
        break;
    default:
        check("no more", 0);
    }
}

static void cancel(PageObject *p) {
    expect("with an initial property", "site0(1) info0(1) objects0(1) site1(1) info1(1) objects1(1) activate1(1) show1(5) edit1(7) ");
    p->dirty = 1;
    press(GetParent(p->window), L"Cancel");
}

// The second page cannot be shown.
static void stay(PageObject *p) {
    HWND frame = GetParent(p->window), tabs = FindWindowExW(frame, NULL, WC_TABCONTROLW, NULL);
    RECT r;
    calls[0] = 0;
    SendMessageW(tabs, TCM_GETITEMRECT, 1, (LPARAM)&r);
    SendMessageW(tabs, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM((r.left + r.right) / 2, (r.top + r.bottom) / 2));
    SendMessageW(tabs, WM_LBUTTONUP, 0, 0);
    expect("a second page that cannot be shown", "activate1(1) ");
    check("  leaves the first", p == &pages[0] && IsWindowVisible(p->window) && SendMessageW(tabs, TCM_GETCURSEL, 0, 0) == 0);
    press(frame, L"Cancel");
}

static void close_it(PageObject *p) {
    calls[0] = 0;
    PostMessageW(GetParent(p->window), WM_CLOSE, 0, 0);
}

static void quit(PageObject *p) {
    calls[0] = 0;
    PostQuitMessage(42);
}

int main(void) {
    CoInitialize(NULL);
    DWORD cookies[2];
    for (int i = 0; i < 2; i++) {
        pages[i].i.lpVtbl = &page_vtbl;
        pages[i].n = i;
        check_hr("a page's class", CoRegisterClassObject(&CLASSES[i], (IUnknown *)&factories[i], CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &cookies[i]), S_OK);
    }
    owner = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 10, 20, 300, 200, NULL, NULL, NULL, NULL);
    IUnknown *objects[] = {(IUnknown *)&object};

    script = whole;
    check_hr("OleCreatePropertyFrame", OleCreatePropertyFrame(owner, 5, 6, L"Properties of it", 1, objects, 2, (CLSID *)CLASSES, 0x410, 0, NULL), S_OK);
    expect("the end", "deactivate0(1) deactivate1(1) objects0(0) site0(0) objects1(0) site1(0) ");
    check("  every step", step == 3);
    check("  the owner takes input again", IsWindowEnabled(owner));
    check("  no reference is left", !pages[0].refs && !pages[1].refs && !pages[0].site && !pages[1].site);

    OCPFIPARAMS p = {sizeof p, owner, 0, 0, L"Properties", 1, objects, 2, (CLSID *)CLASSES, 0x409, 7};
    script = cancel;
    check_hr("OleCreatePropertyFrameIndirect", OleCreatePropertyFrameIndirect(&p), S_OK);
    expect("Cancel applies nothing", "deactivate1(1) objects0(0) site0(0) objects1(0) site1(0) ");
    pages[1].dirty = 0;

    p.dispidInitialProperty = 8;
    p.hWndOwner = NULL;
    script = close_it;
    check_hr("without an owner", OleCreatePropertyFrameIndirect(&p), S_OK);
    expect("the first page, closed", "deactivate0(1) objects0(0) site0(0) objects1(0) site1(0) ");
    p.dispidInitialProperty = DISPID_UNKNOWN;
    script = quit;
    check_hr("the program ends meanwhile", OleCreatePropertyFrameIndirect(&p), S_OK);
    MSG m;
    check("  its own loop hears of it", PeekMessageW(&m, NULL, 0, 0, PM_REMOVE) && m.message == WM_QUIT && m.wParam == 42);
    calls[0] = 0;

    // Inferred.
    activate_answer[0] = E_ACCESSDENIED;
    check_hr("a first page that cannot be shown", OleCreatePropertyFrameIndirect(&p), E_ACCESSDENIED);
    expect("  the pages are let go", "site0(1) info0(1) objects0(1) site1(1) info1(1) objects1(1) activate0(1) objects0(0) site0(0) objects1(0) site1(0) ");
    activate_answer[0] = S_OK;
    activate_answer[1] = E_ACCESSDENIED;
    script = stay;
    check_hr("the frame stays", OleCreatePropertyFrameIndirect(&p), S_OK);
    calls[0] = 0;
    activate_answer[1] = S_OK;

    objects_answer = E_NOINTERFACE;
    check_hr("a page that does not know the object", OleCreatePropertyFrameIndirect(&p), E_NOINTERFACE);
    expect("  the pages are let go", "site0(1) info0(1) objects0(1) site1(1) info1(1) objects1(1) objects1(0) site1(0) objects0(0) site0(0) ");
    objects_answer = S_OK;
    p.cPages = 3;
    check_hr("a page that is no class", OleCreatePropertyFrameIndirect(&p), REGDB_E_CLASSNOTREG);
    check("  no reference is left", !pages[0].refs && !pages[1].refs);
    calls[0] = 0;

    check_hr("no caption", OleCreatePropertyFrame(owner, 0, 0, NULL, 1, objects, 2, (CLSID *)CLASSES, 0, 0, NULL), E_POINTER);
    check_hr("no objects", OleCreatePropertyFrame(owner, 0, 0, L"", 1, NULL, 2, (CLSID *)CLASSES, 0, 0, NULL), E_POINTER);
    check_hr("no pages", OleCreatePropertyFrame(owner, 0, 0, L"", 1, objects, 2, NULL, 0, 0, NULL), E_POINTER);
    check_hr("none of them", OleCreatePropertyFrame(owner, 0, 0, L"", 1, objects, 0, (CLSID *)CLASSES, 0, 0, NULL), E_INVALIDARG);
    check_hr("no object", OleCreatePropertyFrame(owner, 0, 0, L"", 0, objects, 2, (CLSID *)CLASSES, 0, 0, NULL), E_INVALIDARG);
    check_hr("what must be 0", OleCreatePropertyFrame(owner, 0, 0, L"", 1, objects, 2, (CLSID *)CLASSES, 0, 1, NULL), E_INVALIDARG);
    check_hr("no structure", OleCreatePropertyFrameIndirect(NULL), E_POINTER);
    p.cbStructSize = 4;
    check_hr("another size", OleCreatePropertyFrameIndirect(&p), E_INVALIDARG);
    expect("nothing was called", "");

    DestroyWindow(owner);
    for (int i = 0; i < 2; i++) CoRevokeClassObject(cookies[i]);
    CoUninitialize();
    return finish();
}
