// level: crt
// link: ole32 oleaut32 user32 uuid
//
// M11, D1491, observation only: what m11_typed_frame_probe.c (native run D24)
// left open of the property frame: a turn to another page and back, "OK" and
// "Apply" with changes on one page and on both, what makes "Apply" go on and
// off, the keys, help, a frame without a caption, one whose owner has a frame
// of its own or is a child, a page that turns the frame again while it is
// activated, and one of which no page can be shown. A timer does the steps, as
// the frame may not tell a page that it is seen again. It prints names, numbers
// and answers.
#define MORE_FRAME_PARTS
#include "m11_typed_frame_probe.c"

static int at_time;
static void (*times)(int);
static int steps;
static void state(const char *what) {
    HWND b = NULL, tabs = NULL;
    PageObject *p = pages[0].window ? &pages[0] : pages[1].window ? &pages[1] : NULL;
    if (p) b = control_of(p, APPLY_BUTTON), tabs = control_of(p, 0x3020);
    printf("%s: %s", what, *calls ? calls : "(no call)");
    printf(" [Apply %s, tab %d, page 0 %s, page 1 %s]\n", !b ? "is not there" : IsWindowEnabled(b) ? "on" : "off",
           tabs ? (int)SendMessageW(tabs, TCM_GETCURSEL, 0, 0) : -9, !pages[0].window ? "none" : IsWindowVisible(pages[0].window) ? "seen" : "hidden",
           !pages[1].window ? "none" : IsWindowVisible(pages[1].window) ? "seen" : "hidden");
    fflush(stdout);
    *calls = 0;
}
static PageObject *there(void) { return pages[0].window ? &pages[0] : &pages[1]; }
static void clicks(const char *what, int id) {
    HWND b = control_of(there(), id);
    if (b) SendMessageW(b, BM_CLICK, 0, 0);
    else printf("%s: there is no such button\n", what);
    if (IsWindow(b)) state(what);
}
static void turns(const char *what, int i) {
    HWND tabs = control_of(there(), 0x3020);
    RECT r;
    SendMessageW(tabs, TCM_GETITEMRECT, i, (LPARAM)&r);
    SendMessageW(tabs, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM((r.left + r.right) / 2, (r.top + r.bottom) / 2));
    SendMessageW(tabs, WM_LBUTTONUP, 0, 0);
    state(what);
}
static void tells_site(const char *what, int page, int dirty, DWORD status) {
    pages[page].dirty = dirty;
    if (status && pages[page].site) IPropertyPageSite_OnStatusChange(pages[page].site, status);
    state(what);
}
static void CALLBACK tick(HWND w UNUSED, UINT m UNUSED, UINT_PTR id, DWORD t UNUSED) {
    static int busy;
    if (busy) return;
    busy = 1;
    if (at_time < steps) times(at_time++);
    else KillTimer(NULL, id);
    busy = 0;
}
static void runs(const char *what, void (*f)(int), int n) {
    times = f, steps = n, at_time = 0;
    SetTimer(NULL, 0, 250, tick);
    script = NULL;
    HRESULT hr = OleCreatePropertyFrameIndirect(&params);
    printf("%s: %08lx, the owner is %s, references %ld %ld\n", what, (unsigned long)hr, IsWindowEnabled(owner) ? "on" : "off", pages[0].refs, pages[1].refs);
    flush_calls("  calls at the end");
    ended = 1;
}

static int asks;
static HRESULT STDMETHODCALLTYPE asked_dirty(IPropertyPage2 *t) {
    if (asks) note("dirty%d(%d) ", PAGE(t)->n, PAGE(t)->dirty);
    return PAGE(t)->dirty ? S_OK : S_FALSE;
}
static HRESULT STDMETHODCALLTYPE no_script(IPropertyPage2 *t, UINT how) {
    note("show%d(%d) ", PAGE(t)->n, how);
    ShowWindow(PAGE(t)->window, how);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE hears_keys(IPropertyPage2 *t, MSG *m) {
    if (m->message != WM_TIMER) note("message%d(%x", PAGE(t)->n, m->message), note(" %x) ", (int)m->wParam, 0);
    return S_FALSE;
}
static void prepared(void) {
    ready();
    page_vtbl.IsPageDirty = asked_dirty, page_vtbl.Show = no_script, page_vtbl.TranslateAccelerator = hears_keys;
}

static void turn_steps(int i) {
    switch (i) {
    case 0: state("opened"); break;
    case 1: turns("to the second page", 1); break;
    case 2: whole_window(there()); break;
    case 3: turns("back to the first", 0); break;
    case 4: turns("to the second again", 1); break;
    case 5: turns("to the second, which is there", 1); break;
    case 6: tells_site("the first is changed", 0, 1, PROPPAGESTATUS_DIRTY), clicks("Apply", APPLY_BUTTON); break;
    case 7: tells_site("both are changed", 0, 1, PROPPAGESTATUS_DIRTY), tells_site("both are changed", 1, 1, PROPPAGESTATUS_DIRTY), clicks("Apply", APPLY_BUTTON); break;
    case 8: tells_site("the second is changed", 1, 1, PROPPAGESTATUS_DIRTY), turns("to the first", 0); break;
    case 9: apply_answer = E_UNEXPECTED, tells_site("a change that fails", 0, 1, PROPPAGESTATUS_DIRTY), clicks("Apply", APPLY_BUTTON); break;
    case 10: turns("to the second", 1); break;
    case 11: clicks("OK", IDOK); break;
    case 12: apply_answer = S_OK, clicks("OK that works", IDOK); break;
    }
}
static void turn(void) { prepared(), runs("turns", turn_steps, 13); }
static void ok_steps(int i UNUSED) { clicks("OK without a change", IDOK); }
static void ok_clean(void) { prepared(), runs("OK", ok_steps, 1); }
static void ok_two_steps(int i) {
    if (!i) turns("to the second page", 1);
    else tells_site("the first is changed", 0, 1, PROPPAGESTATUS_DIRTY), clicks("OK", IDOK);
}
static void ok_two(void) { prepared(), runs("OK with the other one changed", ok_two_steps, 2); }
static void status_steps(int i) {
    static const struct { const char *what; int dirty; DWORD status; } all[] = {
        {"not dirty, says dirty", 0, 1}, {"not dirty, says clean", 0, 4}, {"dirty, says dirty", 1, 1}, {"dirty, says validate", 1, 2},
        {"dirty, says clean", 1, 4}, {"dirty, says nothing", 1, 0}, {"dirty, says dirty and clean", 1, 5}, {"dirty, says 8", 1, 8}, {"dirty, says 0", 1, 0x100}};
    asks = 1;
    if (i < 9) tells_site(all[i].what, 0, all[i].dirty, all[i].status);
    else clicks("Cancel", IDCANCEL);
}
static void status(void) { prepared(), runs("status", status_steps, 10); }
static HWND edits[2];
static void key(const char *what, UINT m, WPARAM w) {
    MSG none;
    PostMessageW(GetFocus() ? GetFocus() : root(there()), m, w, 1), (void)none;
    printf("posted %s\n", what);
}
static void where(void) {
    HWND f = GetFocus();
    printf("  the focus: %s\n", !f ? "none" : f == edits[0] ? "the first" : f == edits[1] ? "the second" : IsChild(root(there()), f) ? "another control" : "elsewhere");
    if (f && f != edits[0] && f != edits[1]) printf("  its number: %x\n", (unsigned)GetDlgCtrlID(f) & 0xFFFF);
}
static void key_steps(int i) {
    PageObject *p = there();
    if (!i) {
        for (int k = 0; k < 2; k++)
            edits[k] = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP, 5, 5 + 30 * k, 80, 20, p->window, (HMENU)(LONG_PTR)(50 + k), NULL, NULL);
        SetFocus(edits[0]);
    }
    state("before"), where();
    switch (i) {
    case 0: key("F5", WM_KEYDOWN, VK_F5); break;
    case 1: key("a", WM_CHAR, 'a'); break;
    case 2: key("a tab", WM_KEYDOWN, VK_TAB); break;
    case 3: key("a tab", WM_KEYDOWN, VK_TAB); break;
    case 4: key("a tab", WM_KEYDOWN, VK_TAB); break;
    case 5: SetFocus(edits[0]), key("Alt+A", WM_SYSCHAR, 'a'); break;
    case 6: SetFocus(edits[0]), key("Return", WM_KEYDOWN, VK_RETURN); break;
    case 7: SetFocus(edits[0]), key("Escape", WM_KEYDOWN, VK_ESCAPE); break;
    default: clicks("Cancel", IDCANCEL);
    }
}
static void keys(void) { prepared(), runs("keys", key_steps, 9); }
static HRESULT STDMETHODCALLTYPE with_help(IPropertyPage2 *t, PROPPAGEINFO *i) {
    HRESULT hr = page_info(t, i);
    i->pszHelpFile = task_text(L"page.hlp"), i->dwHelpContext = 5;
    return hr;
}
static void help_steps(int i) {
    if (!i) whole_window(there());
    else if (i == 1) clicks("Help", IDHELP);
    else clicks("Cancel", IDCANCEL);
}
static void helps(void) { prepared(), page_vtbl.GetPageInfo = with_help, runs("help", help_steps, 3); }
static void looks(int i) {
    if (!i) whole_window(there());
    else clicks("Cancel", IDCANCEL);
}
static void no_caption(void) { prepared(), params.lpszCaption = NULL, runs("no caption", looks, 2); }
static void framed_owner(void) {
    prepared();
    owner = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 60, 70, 500, 400, NULL, NULL, NULL, NULL);
    ShowWindow(owner, SW_SHOWNOACTIVATE);
    params.hWndOwner = owner;
    runs("an owner with a frame", looks, 2);
}
static void child_owner(void) {
    prepared();
    HWND top_owner = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 60, 70, 500, 400, NULL, NULL, NULL, NULL);
    ShowWindow(top_owner, SW_SHOWNOACTIVATE);
    owner = CreateWindowExW(0, L"STATIC", L"", WS_CHILD | WS_VISIBLE, 40, 50, 100, 100, top_owner, NULL, NULL, NULL);
    params.hWndOwner = owner;
    runs("a child as the owner", looks, 2);
}
static HRESULT STDMETHODCALLTYPE turns_again(IPropertyPage2 *t, HWND parent, LPCRECT r, WINBOOL modal) {
    PageObject *p = PAGE(t);
    if (p->n && !p->window) {
        static int again;
        HWND frame = GetAncestor(parent, GA_ROOT), tabs = NULL;
        found = NULL, EnumChildWindows(frame, finds, 0x3020), tabs = found;
        NMHDR h = {tabs, 0x3020, TCN_SELCHANGE};
        if (!again++) note("(again ", 0, 0), SendMessageW(frame, WM_NOTIFY, 0x3020, (LPARAM)&h), note(") ", 0, 0);
    }
    return activate(t, parent, r, modal);
}
static void again_steps(int i) {
    if (!i) turns("to a page that turns the frame again", 1);
    else if (i == 1) whole_window(there());
    else clicks("Cancel", IDCANCEL);
}
static void again(void) { prepared(), page_vtbl.Activate = turns_again, runs("a turn within a turn", again_steps, 3); }
static void none_steps(int i UNUSED) { state("nothing to see"); }
static void none_shown(void) { prepared(), activate_answer[0] = activate_answer[1] = E_ACCESSDENIED, runs("no page can be shown", none_steps, 1); }
static void apply_fails_steps(int i) {
    if (!i) apply_answer = E_UNEXPECTED, tells_site("a change that fails", 0, 1, PROPPAGESTATUS_DIRTY), turns("to the second", 1);
    else apply_answer = S_OK, clicks("Cancel", IDCANCEL);
}
static void apply_fails(void) { prepared(), runs("a turn from a page that fails", apply_fails_steps, 2); }

static const Part more_parts[] = {
    {"turn", turn, 0}, {"ok-clean", ok_clean, 0}, {"ok-two", ok_two, 0}, {"status", status, 0}, {"keys", keys, 0}, {"helps", helps, 0},
    {"no-caption", no_caption, 0}, {"framed-owner", framed_owner, 0}, {"child-owner", child_owner, 0}, {"again", again, 0},
    {"none-shown", none_shown, 0}, {"apply-fails", apply_fails, 0},
};
#ifndef THIRD_FRAME_PROBE
int main(int argc, char **argv) {
    (void)parts;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(more_parts, sizeof more_parts / sizeof *more_parts, argc, argv);
}
#endif
