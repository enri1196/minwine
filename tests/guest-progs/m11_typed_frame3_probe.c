// level: crt
// link: ole32 oleaut32 user32 uuid
//
// M11, D1491, observation only: what native run D25 left open of the property
// frame: a page's status when nothing is changed, two changed pages of which one
// says that it is clean, a page that is changed while it is hidden and then turned
// to, help on one page only, an owner that is hidden or a popup, and the keys that
// are not sent to a page's control. It prints names, numbers and answers.
#define THIRD_FRAME_PROBE
#include "m11_typed_frame2_probe.c"

static void clean_steps(int i) {
    static const DWORD all[] = {2, 0x100, 8, 4, 6, 3, 1, 4, 1, 2};
    char what[40];
    asks = 1;
    if (i == 10) return clicks("Cancel", IDCANCEL);
    snprintf(what, sizeof what, "it says %lx", all[i]);
    tells_site(what, 0, 0, all[i]);
}
static void clean(void) { prepared(), runs("statuses of a clean page", clean_steps, 11); }
static void two_steps(int i) {
    asks = i < 8;
    switch (i) {
    case 0: turns("to the second", 1); break;
    case 1: tells_site("the first is changed", 0, 1, PROPPAGESTATUS_DIRTY); break;
    case 2: tells_site("the second is changed", 1, 1, PROPPAGESTATUS_DIRTY); break;
    case 3: tells_site("the first says it is clean", 0, 0, PROPPAGESTATUS_CLEAN); break;
    case 4: tells_site("the second says it is clean", 1, 0, PROPPAGESTATUS_CLEAN); break;
    case 5: tells_site("the first is changed while it is hidden", 0, 1, PROPPAGESTATUS_DIRTY); break;
    case 6: turns("to the first", 0); break;
    case 7: clicks("Apply", APPLY_BUTTON); break;
    default: clicks("Cancel", IDCANCEL);
    }
}
static void two(void) { prepared(), runs("two pages", two_steps, 9); }

static int help_kind;
static HRESULT STDMETHODCALLTYPE some_help(IPropertyPage2 *t, PROPPAGEINFO *i) {
    HRESULT hr = page_info(t, i);
    if (help_kind == 2 ? 1 : PAGE(t)->n == help_kind) {
        i->pszHelpFile = help_kind == 2 ? NULL : task_text(L"page.hlp"), i->dwHelpContext = 5;
    }
    return hr;
}
static void help_state(const char *what) {
    HWND b = control_of(there(), IDHELP);
    printf("%s: Help %s\n", what, !b ? "is not there" : !IsWindowVisible(b) ? "is hidden" : IsWindowEnabled(b) ? "is on" : "is off");
}
static void one_help_steps(int i) {
    switch (i) {
    case 0: help_state("the first page"), clicks("Help", IDHELP); break;
    case 1: turns("to the second", 1), help_state("the second page"), clicks("Help", IDHELP); break;
    case 2: turns("to the first", 0), help_state("the first page"); break;
    default: clicks("Cancel", IDCANCEL);
    }
}
static void helps_with(int kind) { help_kind = kind, prepared(), page_vtbl.GetPageInfo = some_help, runs("help", one_help_steps, 4); }
static void help_first(void) { helps_with(0); }
static void help_second(void) { helps_with(1); }
static void help_number(void) { helps_with(2); }

static void owned_by(const char *what, DWORD style, int visible) {
    prepared();
    owner = CreateWindowExW(0, L"STATIC", L"", style, 60, 70, 500, 400, NULL, NULL, NULL, NULL);
    if (visible) ShowWindow(owner, SW_SHOWNOACTIVATE);
    params.hWndOwner = owner;
    runs(what, looks, 2);
}
static void hidden_owner(void) { owned_by("a hidden owner with a frame", WS_OVERLAPPEDWINDOW, 0); }
static void popup_owner(void) { owned_by("a popup owner", WS_POPUP, 1); }

static void posts(const char *what, HWND to, UINT m, WPARAM w) {
    PostMessageW(to, m, w, 1);
    printf("posted %s\n", what);
}
static void other_key_steps(int i) {
    PageObject *p = there();
    if (!i) {
        for (int k = 0; k < 2; k++)
            edits[k] = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP, 5, 5 + 30 * k, 80, 20, p->window, (HMENU)(LONG_PTR)(50 + k), NULL, NULL);
        SetFocus(edits[0]);
    }
    state("before"), where();
    switch (i) {
    case 0: posts("F5 to the page itself", p->window, WM_KEYDOWN, VK_F5); break;
    case 1: posts("F5 to a control that has no focus", edits[1], WM_KEYDOWN, VK_F5); break;
    case 2: posts("F5 up", edits[0], WM_KEYUP, VK_F5); break;
    case 3: posts("Alt+F5", edits[0], WM_SYSKEYDOWN, VK_F5); break;
    case 4: posts("Alt+F5 up", edits[0], WM_SYSKEYUP, VK_F5); break;
    case 5: posts("a dead character", edits[0], WM_DEADCHAR, '^'); break;
    case 6: posts("a button of the mouse", edits[0], WM_LBUTTONDOWN, MK_LBUTTON); break;
    case 7: posts("F5 to the frame", root(p), WM_KEYDOWN, VK_F5); break;
    case 8: SetFocus(control_of(p, IDCANCEL)), posts("F5 to the frame's button", control_of(p, IDCANCEL), WM_KEYDOWN, VK_F5); break;
    case 9: posts("F5 to a page's control, the focus elsewhere", edits[0], WM_KEYDOWN, VK_F5); break;
    case 10: break;
    default: clicks("Cancel", IDCANCEL);
    }
}
static void other_keys(void) { prepared(), runs("other keys", other_key_steps, 12); }

static const Part third_parts[] = {{"clean", clean, 0}, {"two", two, 0}, {"help-first", help_first, 0}, {"help-second", help_second, 0}, {"help-number", help_number, 0},
                                   {"hidden-owner", hidden_owner, 0}, {"popup-owner", popup_owner, 0}, {"other-keys", other_keys, 0}};
int main(int argc, char **argv) {
    (void)more_parts;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(third_parts, sizeof third_parts / sizeof *third_parts, argc, argv);
}
