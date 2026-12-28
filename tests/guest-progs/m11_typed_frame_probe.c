// level: crt
// link: ole32 oleaut32 user32 uuid
//
// M11, D1491, observation only: the property frame of oleaut32 around two
// pages of the program's own, those of m11_b_p15_frame.c, of which native run
// r2 (52106714478) showed nothing: what the frame calls and when, what is in
// its window, what its buttons do, and which arguments it refuses. A thread
// closes a frame that stays open. It prints names, numbers and answers.
#include "m11_typed.h"
#include <ocidl.h>
#include <oleauto.h>
#include <olectl.h>
#undef GUID_NULL
#define GUID_NULL zero_guid
#define check own_check
#define expect own_expect
#define finish own_finish
#define main own_main
#include "m11_b_p15_frame.c"
#undef check
#undef expect
#undef finish
#undef main

static void flush_calls(const char *when) {
    printf("%s: %s\n", when, *calls ? calls : "(no call)");
    fflush(stdout);
    *calls = 0;
}
static HWND root(PageObject *p) { return GetAncestor(p->window, GA_ROOT); }
static HWND top;
static BOOL CALLBACK tells(HWND w, LPARAM depth UNUSED) {
    WCHAR class[64] = L"", text[64] = L"";
    RECT r;
    int d = 0;
    for (HWND p = GetParent(w); p && p != top; p = GetParent(p)) d++;
    GetClassNameW(w, class, 64), GetWindowTextW(w, text, 64), GetWindowRect(w, &r), MapWindowPoints(NULL, top, (POINT *)&r, 2);
    printf("  %*s%ls id %x \"%ls\" style %lx %s %s at %ld,%ld %ldx%ld\n", 2 * d, "", class, (unsigned)GetDlgCtrlID(w) & 0xFFFF, text,
           (unsigned long)GetWindowLongW(w, GWL_STYLE), IsWindowVisible(w) ? "seen" : "hidden", IsWindowEnabled(w) ? "on" : "off", r.left, r.top,
           r.right - r.left, r.bottom - r.top);
    return TRUE;
}
static void whole_window(PageObject *p) {
    WCHAR text[64] = L"", class[64] = L"";
    RECT r;
    top = root(p);
    GetWindowTextW(top, text, 64), GetClassNameW(top, class, 64), GetClientRect(top, &r);
    POINT at = {0, 0};
    ClientToScreen(owner, &at);
    RECT outer;
    GetWindowRect(top, &outer);
    printf("the frame: %ls \"%ls\" style %lx, client %ldx%ld, %ld,%ld from the owner; the owner is its owner %d, the owner is %s\n", class, text,
           (unsigned long)GetWindowLongW(top, GWL_STYLE), r.right, r.bottom, outer.left - at.x, outer.top - at.y, GetWindow(top, GW_OWNER) == owner,
           IsWindowEnabled(owner) ? "on" : "off");
    printf("the page was placed at %ld,%ld to %ld,%ld\n", placed.left, placed.top, placed.right, placed.bottom);
    EnumChildWindows(top, tells, 0);
    fflush(stdout);
}
/// The button with number `id`, wherever it is in the frame.
static HWND found;
static BOOL CALLBACK finds(HWND w, LPARAM id) {
    if (GetDlgCtrlID(w) == (int)id && !found) found = w;
    return TRUE;
}
static HWND control_of(PageObject *p, int id) {
    found = NULL;
    EnumChildWindows(root(p), finds, id);
    return found;
}
enum { APPLY_BUTTON = 0x3021 };
static void presses(PageObject *p, const char *what, int id) {
    HWND b = control_of(p, id);
    printf("press %s: %s\n", what, !b ? "there is none" : IsWindowEnabled(b) ? "on" : "off");
    fflush(stdout);
    if (b) SendMessageW(b, BM_CLICK, 0, 0);
    flush_calls("  calls");
}

static LONG ended;
/// Close what stays open, and then end what stays.
static DWORD WINAPI watches(void *data UNUSED) {
    Sleep(7000);
    if (ended) return 0;
    puts("it stays open");
    flush_calls("  calls");
    for (int i = 0; i < 2; i++)
        if (pages[i].window) PostMessageW(root(&pages[i]), WM_CLOSE, 0, 0);
    Sleep(3000);
    if (ended) return 0;
    flush_calls("it does not close either");
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
static IUnknown *objects[] = {(IUnknown *)&object};
static OCPFIPARAMS params;
static void ready(void) {
    DWORD cookie;
    CloseHandle(start(watches, NULL));
    for (int i = 0; i < 2; i++) {
        pages[i].i.lpVtbl = &page_vtbl, pages[i].n = i;
        CoRegisterClassObject(&CLASSES[i], (IUnknown *)&factories[i], CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &cookie);
    }
    owner = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 10, 20, 300, 200, NULL, NULL, NULL, NULL);
    params = (OCPFIPARAMS){sizeof params, owner, 5, 6, L"Things", 1, objects, 2, (CLSID *)CLASSES, 0x409, DISPID_UNKNOWN};
}
static void opens(const char *what, void (*f)(PageObject *)) {
    script = f;
    HRESULT hr = OleCreatePropertyFrameIndirect(&params);
    printf("%s: %08lx, the owner is %s, references %ld %ld\n", what, (unsigned long)hr, IsWindowEnabled(owner) ? "on" : "off", pages[0].refs, pages[1].refs);
    flush_calls("  calls at the end");
}
static void done(void) { ended = 1; }

static void cancels(PageObject *p) {
    static int once_only;
    if (once_only++) return;
    flush_calls("before the page is seen"), whole_window(p);
    presses(p, "Cancel", IDCANCEL);
}
static void open_plain(void) { ready(), opens("the frame", cancels), done(); }
static void open_property(void) { ready(), params.dispidInitialProperty = 7, opens("with a property", cancels), done(); }
static void open_other_property(void) { ready(), params.dispidInitialProperty = 8, opens("with a property of no page", cancels), done(); }
static void open_no_owner(void) { ready(), params.hWndOwner = NULL, opens("without an owner", cancels), done(); }
static void open_function(void) {
    ready(), script = cancels;
    printf("the other function: %08lx\n",
           (unsigned long)OleCreatePropertyFrame(owner, 5, 6, L"Other things", 1, objects, 2, (CLSID *)CLASSES, 0x410, 0, NULL));
    flush_calls("  calls at the end"), done();
}
static void open_one(void) { ready(), params.cPages = 1, opens("of one page", cancels), done(); }

static int at_step;
static void uses(PageObject *p) {
    LCID lcid = 0;
    IUnknown *u = (IUnknown *)1;
    switch (at_step++) {
    case 0:
        flush_calls("before the page is seen");
        printf("locale: %08lx %lx", (unsigned long)IPropertyPageSite_GetLocaleID(p->site, &lcid), lcid);
        printf(", container: %08lx %s\n", (unsigned long)IPropertyPageSite_GetPageContainer(p->site, &u), u == (IUnknown *)1 ? "not written" : u ? "one" : "NULL");
        for (int f = 0; f < 16; f++) printf("status %d: %08lx\n", f, (unsigned long)IPropertyPageSite_OnStatusChange(p->site, f));
        flush_calls("  calls");
        presses(p, "Apply", APPLY_BUTTON);
        p->dirty = 1;
        printf("dirty: %08lx\n", (unsigned long)IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY));
        presses(p, "Apply", APPLY_BUTTON);
        presses(p, "Apply again", APPLY_BUTTON);
        p->dirty = 1;
        printf("dirty and validate: %08lx\n", (unsigned long)IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY | PROPPAGESTATUS_VALIDATE));
        flush_calls("  calls");
        p->dirty = 0;
        printf("clean: %08lx\n", (unsigned long)IPropertyPageSite_OnStatusChange(p->site, 4));
        presses(p, "Apply", APPLY_BUTTON);
        presses(p, "Help", IDHELP);
        PostMessageW(p->window, WM_KEYDOWN, VK_F5, 0);
        break;
    case 1: {
        flush_calls("a key");
        HWND tabs = control_of(p, 0x3020);
        RECT r;
        SendMessageW(tabs, TCM_GETITEMRECT, 1, (LPARAM)&r);
        SendMessageW(tabs, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM((r.left + r.right) / 2, (r.top + r.bottom) / 2));
        SendMessageW(tabs, WM_LBUTTONUP, 0, 0);
        break;
    }
    case 2:
        flush_calls("the second tab");
        whole_window(p);
        p->dirty = 1, IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY);
        apply_answer = E_UNEXPECTED;
        presses(p, "OK, and the page fails", IDOK);
        printf("the frame is %s\n", IsWindow(root(p)) ? "there" : "gone");
        apply_answer = S_OK;
        presses(p, "OK", IDOK);
        break;
    }
}
static void use(void) { ready(), opens("used", uses), done(); }
static void closes(PageObject *p) {
    flush_calls("before the page is seen");
    PostMessageW(root(p), WM_CLOSE, 0, 0);
}
static void close_box(void) { ready(), opens("closed", closes), done(); }
static void quits(PageObject *p UNUSED) { flush_calls("before the page is seen"), PostQuitMessage(42); }
static void quit_loop(void) {
    MSG m;
    ready(), opens("quit meanwhile", quits);
    printf("the program's loop: %d\n", PeekMessageW(&m, NULL, 0, 0, PM_REMOVE) && m.message == WM_QUIT ? (int)m.wParam : -1), done();
}
static void ends_dirty(PageObject *p) {
    flush_calls("before the page is seen");
    p->dirty = 1, IPropertyPageSite_OnStatusChange(p->site, PROPPAGESTATUS_DIRTY);
    presses(p, "Cancel with a change", IDCANCEL);
}
static void cancel_dirty(void) { ready(), opens("cancelled with a change", ends_dirty), done(); }
static void fails_first(void) { ready(), activate_answer[0] = E_ACCESSDENIED, opens("a first page that cannot be shown", cancels), done(); }
static void fails_second(void) { ready(), activate_answer[1] = E_ACCESSDENIED, at_step = 1, opens("a second page that cannot be shown", uses), done(); }
static void fails_objects(void) { ready(), objects_answer = E_NOINTERFACE, opens("a page that does not know the object", cancels), done(); }
static void fails_class(void) { ready(), params.cPages = 3, opens("a page that is no class", cancels), done(); }

static int which;
static void refuses(void) {
    params = (OCPFIPARAMS){sizeof params, owner, 5, 6, L"Things", 1, objects, 2, (CLSID *)CLASSES, 0x409, DISPID_UNKNOWN};
    HRESULT hr = 0xDEAD;
    switch (which) {
    case 0: params.lpszCaption = NULL, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 1: params.lplpUnk = NULL, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 2: params.lpPages = NULL, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 3: params.cObjects = 0, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 4: params.cPages = 0, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 5: params.cbStructSize = 4, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 6: params.cbStructSize = sizeof params + 8, hr = OleCreatePropertyFrameIndirect(&params); break;
    case 7: hr = OleCreatePropertyFrameIndirect(NULL); break;
    case 8: hr = OleCreatePropertyFrame(owner, 0, 0, L"", 1, objects, 2, (CLSID *)CLASSES, 0, 1, NULL); break;
    case 9: hr = OleCreatePropertyFrame(owner, 0, 0, L"", 1, objects, 2, (CLSID *)CLASSES, 0, 0, (void *)1); break;
    }
    printf("arguments %d: %08lx\n", which, (unsigned long)hr);
    flush_calls("  calls");
}
static void refused(void) {
    ready(), script = closes;
    part("(a crash is an answer here)", refuses);
    fails = 0;
    flush_calls("  calls"), done();
}
/// No caption, objects, pages; none of the objects, of the pages; two wrong
/// sizes; no structure; the two that must be 0.
#define REFUSED(n) static void refused_##n(void) { which = n, refused(); }
REFUSED(0) REFUSED(1) REFUSED(2) REFUSED(3) REFUSED(4) REFUSED(5) REFUSED(6) REFUSED(7) REFUSED(8) REFUSED(9)

static const Part parts[] = {
    {"open-plain", open_plain, 0}, {"open-property", open_property, 0}, {"open-other-property", open_other_property, 0},
    {"open-no-owner", open_no_owner, 0}, {"open-function", open_function, 0}, {"open-one", open_one, 0}, {"use", use, 0},
    {"close-box", close_box, 0}, {"quit-loop", quit_loop, 0}, {"cancel-dirty", cancel_dirty, 0}, {"fails-first", fails_first, 0},
    {"fails-second", fails_second, 0}, {"fails-objects", fails_objects, 0}, {"fails-class", fails_class, 0}, {"refused-0", refused_0, 0},
    {"refused-1", refused_1, 0}, {"refused-2", refused_2, 0}, {"refused-3", refused_3, 0}, {"refused-4", refused_4, 0},
    {"refused-5", refused_5, 0}, {"refused-6", refused_6, 0}, {"refused-7", refused_7, 0}, {"refused-8", refused_8, 0}, {"refused-9", refused_9, 0},
};
#ifndef MORE_FRAME_PARTS
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
#endif
