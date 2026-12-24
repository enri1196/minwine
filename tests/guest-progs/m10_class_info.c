// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: user32
//
// GetClassInfoA, GetClassInfoW, GetClassInfoExA and GetClassInfoExW: a
// program's own classes registered as ANSI and as Unicode ones, global and
// system classes, atoms, a NULL and another instance, unknown classes, cbSize,
// a class's menu name in either character set, and "Edit" and "Button"
// superclassed with GetClassInfoA, RegisterClassA, CreateWindowA and
// CallWindowProcA.
//
// Without an argument it prints what Learn documents and Wine gives alike
// (case m10_class_info, a golden). With `selfcheck` it checks the rest itself
// (case m10_class_info_selfcheck). With `menu` it is the copy of itself that
// `selfcheck` starts with a menu resource. Windows are message-only ones or
// their children: no display is needed.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#ifdef __i386__
#include "seh32.h"
#endif

static HINSTANCE self;
static int fails;

// A structure's size as the 64-bit one's: WNDCLASS and WNDCLASSEX are both 32
// bytes smaller in 32-bit code.
static UINT shown(UINT size) {
    return sizeof(void *) == 4 && (size == sizeof(WNDCLASSA) || size == sizeof(WNDCLASSEXA)) ? size + 32 : size;
}

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static const char *yes(int v) { return v ? "yes" : "no"; }

static LRESULT CALLBACK own_proc_a(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcA(h, m, w, l); }
static LRESULT CALLBACK own_proc_w(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

// caf\xe9: U+00E9 in code page 1252.
#define MENU_A "caf\xe9"
#define MENU_W L"caf\u00e9"

#define EXTRA_C 24
#define EXTRA_W 40

static ATOM register_a(const char *name, UINT style, const char *menu) {
    WNDCLASSEXA c = {sizeof c, style, own_proc_a, EXTRA_C, EXTRA_W, self};
    c.hIcon = LoadIconW(NULL, (PCWSTR)IDI_APPLICATION), c.hCursor = LoadCursorW(NULL, (PCWSTR)IDC_ARROW);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1), c.lpszMenuName = menu, c.lpszClassName = name;
    return RegisterClassExA(&c);
}

static ATOM register_w(const WCHAR *name, UINT style, const WCHAR *menu) {
    WNDCLASSEXW c = {sizeof c, style, own_proc_w, EXTRA_C, EXTRA_W, self};
    c.hIcon = LoadIconW(NULL, (PCWSTR)IDI_APPLICATION), c.hCursor = LoadCursorW(NULL, (PCWSTR)IDC_ARROW);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1), c.lpszMenuName = menu, c.lpszClassName = name;
    return RegisterClassExW(&c);
}

// ------------------------------------------------------------ the fields

static const char *common(UINT style, int c, int w, HINSTANCE i, HICON icon, HCURSOR cursor, HBRUSH brush) {
    static char b[200];
    sprintf(b, "style %x, extra %d %d, instance %s, icon %s, cursor %s, brush %s", style, c, w, yes(i == self),
            yes(icon == LoadIconW(NULL, (PCWSTR)IDI_APPLICATION)),
            yes(cursor == LoadCursorW(NULL, (PCWSTR)IDC_ARROW)), yes(brush == (HBRUSH)(COLOR_WINDOW + 1)));
    return b;
}

static const char *menu_a(const char *m) {
    static char b[40];
    if ((ULONG_PTR)m <= 0xffff)
        sprintf(b, "%d", (int)(ULONG_PTR)m);
    else
        sprintf(b, "%s", strcmp(m, MENU_A) == 0 ? "the string" : "another");
    return b;
}

static const char *menu_w(const WCHAR *m) {
    static char b[40];
    if ((ULONG_PTR)m <= 0xffff)
        sprintf(b, "%d", (int)(ULONG_PTR)m);
    else
        sprintf(b, "%s", wcscmp(m, MENU_W) == 0 ? "the string" : "another");
    return b;
}

// Every function on one class: what each answers, and whether lpfnWndProc is
// the class's own procedure.
static void fields(const char *what, const char *name_a, const WCHAR *name_w, ATOM atom, void *own) {
    printf("%s:\n", what);
    WNDCLASSA a;
    WNDCLASSW w;
    WNDCLASSEXA ax;
    WNDCLASSEXW wx;
    memset(&a, 0xcc, sizeof a), memset(&w, 0xcc, sizeof w), memset(&ax, 0xcc, sizeof ax), memset(&wx, 0xcc, sizeof wx);
    ax.cbSize = sizeof ax, wx.cbSize = sizeof wx;
    SetLastError(12345);
    BOOL r = GetClassInfoA(self, name_a, &a);
    printf("  A: the atom %s, error %lu, %s\n", yes(r == atom), GetLastError(),
           common(a.style, a.cbClsExtra, a.cbWndExtra, a.hInstance, a.hIcon, a.hCursor, a.hbrBackground));
    printf("     menu %s, name %s, own procedure %s\n", menu_a(a.lpszMenuName), yes(a.lpszClassName == name_a),
           yes((void *)a.lpfnWndProc == own));
    SetLastError(12345);
    r = GetClassInfoW(self, name_w, &w);
    printf("  W: the atom %s, error %lu, %s\n", yes(r == atom), GetLastError(),
           common(w.style, w.cbClsExtra, w.cbWndExtra, w.hInstance, w.hIcon, w.hCursor, w.hbrBackground));
    printf("     menu %s, name %s, own procedure %s\n", menu_w(w.lpszMenuName), yes(w.lpszClassName == name_w),
           yes((void *)w.lpfnWndProc == own));
    SetLastError(12345);
    r = GetClassInfoExA(self, name_a, &ax);
    printf("  ExA: the atom %s, error %lu, %s\n", yes(r == atom), GetLastError(),
           common(ax.style, ax.cbClsExtra, ax.cbWndExtra, ax.hInstance, ax.hIcon, ax.hCursor, ax.hbrBackground));
    printf("     menu %s, name %s, own procedure %s, cbSize %u\n", menu_a(ax.lpszMenuName),
           yes(ax.lpszClassName == name_a), yes((void *)ax.lpfnWndProc == own), shown(ax.cbSize));
    SetLastError(12345);
    r = GetClassInfoExW(self, name_w, &wx);
    printf("  ExW: the atom %s, error %lu, %s\n", yes(r == atom), GetLastError(),
           common(wx.style, wx.cbClsExtra, wx.cbWndExtra, wx.hInstance, wx.hIcon, wx.hCursor, wx.hbrBackground));
    printf("     menu %s, name %s, own procedure %s, cbSize %u\n", menu_w(wx.lpszMenuName),
           yes(wx.lpszClassName == name_w), yes((void *)wx.lpfnWndProc == own), shown(wx.cbSize));
}

// ------------------------------------------------------------ the lookup

static const char *instance_of(HINSTANCE given, HINSTANCE got) {
    return !got ? "NULL" : got == given ? "the one given" : "another";
}

static void look(const char *what, HINSTANCE instance, const char *name_a, const WCHAR *name_w) {
    WNDCLASSA a;
    WNDCLASSW w;
    WNDCLASSEXA ax = {0};
    WNDCLASSEXW wx = {0};
    memset(&a, 0xcc, sizeof a), memset(&w, 0xcc, sizeof w);
    DWORD error[4];
    BOOL found[4];
    HINSTANCE got[4];
    SetLastError(12345), found[0] = GetClassInfoA(instance, name_a, &a), error[0] = GetLastError(), got[0] = a.hInstance;
    SetLastError(12345), found[1] = GetClassInfoW(instance, name_w, &w), error[1] = GetLastError(), got[1] = w.hInstance;
    SetLastError(12345), found[2] = GetClassInfoExA(instance, name_a, &ax), error[2] = GetLastError();
    SetLastError(12345), found[3] = GetClassInfoExW(instance, name_w, &wx), error[3] = GetLastError();
    got[2] = ax.hInstance, got[3] = wx.hInstance;
    printf("  %s:", what);
    for (int i = 0; i < 4; i++)
        if (found[i])
            printf(" found, instance %s;", instance_of(instance, got[i]));
        else
            printf(" 0 %lu;", error[i]);
    // A class not found leaves the caller's structure as it was.
    if (!found[0])
        printf(" untouched %s", yes(a.style == 0xcccccccc && w.style == 0xcccccccc));
    printf("\n");
}

static void lookups(ATOM own, ATOM global) {
    HINSTANCE user = GetModuleHandleW(L"user32.dll"), other = GetModuleHandleW(L"kernel32.dll");
    const struct {
        const char *name;
        HINSTANCE instance;
    } from[] = {{"the program's instance", self}, {"NULL", NULL}, {"user32's", user}, {"kernel32's", other}};
    for (int i = 0; i < 4; i++) {
        printf("%s:\n", from[i].name);
        HINSTANCE h = from[i].instance;
        look("a class of the program", h, "OwnA", L"OwnA");
        look("in another case", h, "oWNa", L"oWNa");
        look("by its atom", h, (PCSTR)MAKEINTATOM(own), (PCWSTR)MAKEINTATOM(own));
        look("a global class", h, "GlobalA", L"GlobalA");
        look("by its atom", h, (PCSTR)MAKEINTATOM(global), (PCWSTR)MAKEINTATOM(global));
        look("Edit", h, "Edit", L"Edit");
        look("BUTTON", h, "BUTTON", L"BUTTON");
        look("ListBox", h, "ListBox", L"ListBox");
        look("ComboBox", h, "ComboBox", L"ComboBox");
        look("Static", h, "Static", L"Static");
        look("ScrollBar", h, "ScrollBar", L"ScrollBar");
        look("the dialog class", h, "#32770", L"#32770");
        look("no such class", h, "NoSuchClass", L"NoSuchClass");
    }
}

// cbSize is neither checked nor written.
static void sizes(void) {
    static const UINT size[] = {0, 1, sizeof(WNDCLASSA), sizeof(WNDCLASSEXA), 200};
    for (int i = 0; i < 5; i++) {
        WNDCLASSEXA a = {size[i]};
        WNDCLASSEXW w = {size[i]};
        BOOL ra = GetClassInfoExA(self, "OwnA", &a), rw = GetClassInfoExW(self, L"OwnA", &w);
        printf("cbSize %u: %s %s, afterwards %u %u\n", shown(size[i]), yes(ra), yes(rw), shown(a.cbSize), shown(w.cbSize));
    }
    SetLastError(12345);
    BOOL r = GetClassInfoExA(self, "OwnA", NULL);
    DWORD e = GetLastError();
    SetLastError(12345);
    BOOL s = GetClassInfoExW(self, L"OwnA", NULL);
    printf("Ex without a structure: %d %lu %d %lu\n", r, e, s, GetLastError());
}

// ------------------------------------------------------------ superclasses

static WNDPROC super;
static char seen[200];

static LRESULT CALLBACK super_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_SETTEXT)
        sprintf(seen + strlen(seen), " set '%s'", (const char *)l);
    LRESULT r = CallWindowProcA(super, h, m, w, l);
    if (m == WM_GETTEXT)
        sprintf(seen + strlen(seen), " get '%s'", (const char *)l);
    return r;
}

static void superclass(const char *system, const char *name) {
    WNDCLASSA c;
    BOOL got = GetClassInfoA(NULL, system, &c);
    super = c.lpfnWndProc;
    c.lpfnWndProc = super_proc, c.hInstance = self, c.lpszClassName = name;
    ATOM atom = RegisterClassA(&c);
    seen[0] = 0;
    HWND h = CreateWindowA(name, "x\xe9", WS_CHILD, 0, 0, 200, 50, HWND_MESSAGE, (HMENU)5, self, NULL);
    printf("%s from %s: %s, registered %s, made %s, Unicode %d\n", name, system, yes(got), yes(atom), yes(h != NULL),
           IsWindowUnicode(h));
    char a[32] = {0};
    WCHAR w[32] = {0};
    int na = GetWindowTextA(h, a, 32), nw = GetWindowTextW(h, w, 32);
    printf("  its text: %d %s, %d %s\n", na, yes(strcmp(a, "x\xe9") == 0), nw, yes(wcscmp(w, L"x\u00e9") == 0));
    SetWindowTextA(h, "caf\xe9 \x80");
    nw = GetWindowTextW(h, w, 32);
    printf("  set as ANSI: %d %s\n", nw, yes(wcscmp(w, L"caf\u00e9 \u20ac") == 0));
    SetWindowTextW(h, L"\u20ac\u00fc");
    na = GetWindowTextA(h, a, 32);
    printf("  set as Unicode: %d %s\n", na, yes(strcmp(a, "\x80\xfc") == 0));
    // A console may show the bytes in any code page: their count and values.
    int high = 0;
    for (char *p = seen; *p; p++)
        high += (unsigned char)*p >= 0x80;
    printf("  its procedure saw %d messages, %d high bytes\n", (int)(strstr(seen, "set") != 0) + (strstr(seen, "get") != 0),
           high);
    DestroyWindow(h);
}

// ------------------------------------------------------------ class longs

static void class_longs(void) {
    HWND a = CreateWindowExA(0, "OwnA", "", WS_POPUP, 0, 0, 9, 9, HWND_MESSAGE, 0, self, 0);
    HWND w = CreateWindowExW(0, L"OwnW", L"", WS_POPUP, 0, 0, 9, 9, HWND_MESSAGE, 0, self, 0);
    HWND window[2] = {a, w};
    for (int i = 0; i < 2; i++) {
        printf("GetClassLongPtr's menu name, %s: %s", i ? "OwnW" : "OwnA",
               menu_a((const char *)GetClassLongPtrA(window[i], GCLP_MENUNAME)));
        printf(", %s\n", menu_w((const WCHAR *)GetClassLongPtrW(window[i], GCLP_MENUNAME)));
    }
    SetClassLongPtrA(a, GCLP_MENUNAME, (LONG_PTR) "other");
    WNDCLASSW cw;
    WNDCLASSA ca;
    BOOL got = GetClassInfoW(self, L"OwnA", &cw) && GetClassInfoA(self, "OwnA", &ca);
    printf("changed as ANSI: %s %s %s\n", yes(got), yes(wcscmp(cw.lpszMenuName, L"other") == 0),
           yes(strcmp(ca.lpszMenuName, "other") == 0));
    SetClassLongPtrW(a, GCLP_MENUNAME, 7);
    got = GetClassInfoW(self, L"OwnA", &cw) && GetClassInfoA(self, "OwnA", &ca);
    printf("changed to an ordinal: %s %s", yes(got), menu_w(cw.lpszMenuName));
    printf(" %s\n", menu_a(ca.lpszMenuName));
    DestroyWindow(a);
    DestroyWindow(w);
}

// ------------------------------------------------------------ selfcheck

// A procedure of the other character set is one for CallWindowProc (Learn,
// WNDCLASS), the same each time and the one GetClassLongPtr gives.
static void procedures(void) {
    WNDCLASSA a, again;
    WNDCLASSW w;
    HWND ha = CreateWindowExA(0, "OwnA", "", WS_POPUP, 0, 0, 9, 9, HWND_MESSAGE, 0, self, 0);
    HWND hw = CreateWindowExW(0, L"OwnW", L"", WS_POPUP, 0, 0, 9, 9, HWND_MESSAGE, 0, self, 0);
    GetClassInfoA(self, "OwnW", &a), GetClassInfoA(self, "OwnW", &again), GetClassInfoW(self, L"OwnA", &w);
    check("the A form of a Unicode class", (void *)a.lpfnWndProc != (void *)own_proc_w &&
                                               a.lpfnWndProc == again.lpfnWndProc &&
                                               (LONG_PTR)a.lpfnWndProc == GetClassLongPtrA(hw, GCLP_WNDPROC));
    check("the W form of an ANSI class", (void *)w.lpfnWndProc != (void *)own_proc_a &&
                                             (LONG_PTR)w.lpfnWndProc == GetClassLongPtrW(ha, GCLP_WNDPROC));
    // A Unicode window given text through its A procedure.
    CallWindowProcA(a.lpfnWndProc, hw, WM_SETTEXT, 0, (LPARAM)MENU_A);
    WCHAR text[16] = {0};
    GetWindowTextW(hw, text, 16);
    check("ANSI text through it", wcscmp(text, MENU_W) == 0);
    // A class registered with the procedure as it came.
    a.lpszClassName = "Again", a.lpszMenuName = NULL;
    check("registered with it", RegisterClassA(&a) != 0);
    HWND h = CreateWindowA("Again", MENU_A, WS_POPUP, 0, 0, 9, 9, HWND_MESSAGE, 0, self, 0);
    memset(text, 0, sizeof text);
    char ansi[16] = {0};
    check("its window's text", GetWindowTextW(h, text, 16) == 4 && wcscmp(text, MENU_W) == 0 &&
                                   GetWindowTextA(h, ansi, 16) == 4 && strcmp(ansi, MENU_A) == 0);
    printf("observe its window: Unicode %d\n", IsWindowUnicode(h));
    DestroyWindow(h), DestroyWindow(ha), DestroyWindow(hw);
    check("the longs' errors", GetClassLongPtrA(ha, GCLP_MENUNAME) == 0 && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
}

// The caller's strings are its own again after the registration.
static void copied(void) {
    char name[8] = MENU_A;
    WNDCLASSA c = {0};
    c.lpfnWndProc = own_proc_a, c.hInstance = self, c.lpszClassName = "Copied", c.lpszMenuName = name;
    RegisterClassA(&c);
    WCHAR wide[8] = MENU_W;
    WNDCLASSEXW x = {sizeof x};
    x.lpfnWndProc = own_proc_w, x.hInstance = self, x.lpszClassName = L"CopiedW", x.lpszMenuName = wide;
    RegisterClassExW(&x);
    memset(name, 'z', 7), wide[0] = 'z';
    WNDCLASSW w;
    check("RegisterClassA copies the menu's name",
          GetClassInfoA(self, "Copied", &c) && strcmp(c.lpszMenuName, MENU_A) == 0 &&
              GetClassInfoW(self, L"Copied", &w) && wcscmp(w.lpszMenuName, MENU_W) == 0);
    check("RegisterClassExW too", GetClassInfoA(self, "CopiedW", &c) && strcmp(c.lpszMenuName, MENU_A) == 0 &&
                                      GetClassInfoW(self, L"CopiedW", &w) && wcscmp(w.lpszMenuName, MENU_W) == 0);
    check("unregistered", UnregisterClassA("Copied", self) && !GetClassInfoA(self, "Copied", &c) &&
                              GetLastError() == ERROR_CLASS_DOES_NOT_EXIST);
}

// Where GetClassInfoEx gives ERROR_NOACCESS, GetClassInfo writes to the
// caller's address itself.
static int raises(WNDCLASSA *at, int wide) {
#ifdef __i386__
    struct frame32 f;
    if (GUARD32(f))
        wide ? GetClassInfoW(self, L"OwnA", (WNDCLASSW *)at) : GetClassInfoA(self, "OwnA", at);
    unguard32(&f);
    return f.code == EXCEPTION_ACCESS_VIOLATION;
#else
    __try {
        if (wide)
            GetClassInfoW(self, L"OwnA", (WNDCLASSW *)at);
        else
            GetClassInfoA(self, "OwnA", at);
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION) {
        return 1;
    }
    return 0;
#endif
}

// 0 with ERROR_NOACCESS is 1, an access violation 2.
static int refused(void *at, int wide) {
    SetLastError(12345);
#ifdef __i386__
    struct frame32 f;
    volatile BOOL r = 1;
    if (GUARD32(f))
        r = wide ? GetClassInfoExW(self, L"OwnA", at) : GetClassInfoExA(self, "OwnA", at);
    unguard32(&f);
    if (f.code)
        return 2;
#else
    BOOL r = 1;
    __try {
        r = wide ? GetClassInfoExW(self, L"OwnA", at) : GetClassInfoExA(self, "OwnA", at);
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION) {
        return 2;
    }
#endif
    return r == 0 && GetLastError() == ERROR_NOACCESS;
}

static void bad_pointers(void) {
    void *page = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    check("GetClassInfo without a structure", raises(NULL, 0) && raises(NULL, 1));
    check("GetClassInfo at a bad address", raises(page, 0) && raises(page, 1));
    check("GetClassInfoEx without one", refused(NULL, 0) == 1 && refused(NULL, 1) == 1);
    // Which of the two is not documented.
    check("GetClassInfoEx at a bad address", refused(page, 0) && refused(page, 1));
    // The class is looked for first: nothing is written.
    SetLastError(12345);
    check("an unknown class without one", !GetClassInfoA(self, "None", NULL) && GetLastError() == 1411);
}

// This program again with a menu, which a class names by a string.
static const WORD menu_template[] = {0, 0, 0x80, 41, 'G', 'o', 0};

// A message-only window keeps no menu: the one its creation says it has.
static int items, first;

static LRESULT CALLBACK menu_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NCCREATE) {
        HMENU menu = ((CREATESTRUCTW *)l)->hMenu;
        items = GetMenuItemCount(menu), first = GetMenuItemID(menu, 0);
    }
    return DefWindowProcW(h, m, w, l);
}

static void menu(void) {
    WNDCLASSA a = {0};
    a.lpfnWndProc = menu_proc, a.hInstance = self, a.lpszClassName = "MenuA", a.lpszMenuName = "ITSMENU";
    RegisterClassA(&a);
    WNDCLASSW w = {0};
    w.lpfnWndProc = menu_proc, w.hInstance = self, w.lpszClassName = L"MenuW", w.lpszMenuName = L"ITSMENU";
    RegisterClassW(&w);
    static const char *const name[] = {"MenuA", "MenuW"};
    for (int i = 0; i < 2; i++) {
        items = first = 0;
        HWND h = CreateWindowExA(0, name[i], "", WS_OVERLAPPED, 0, 0, 9, 9, HWND_MESSAGE, 0, self, 0);
        check(name[i], h && items == 1 && first == 41);
        DestroyWindow(h);
    }
}

static void run_menu(void) {
    WCHAR me[MAX_PATH], dir[MAX_PATH], exe[MAX_PATH + 20], cmd[] = L"classmenu menu";
    GetModuleFileNameW(NULL, me, MAX_PATH);
    GetTempPathW(MAX_PATH, dir);
    swprintf(exe, MAX_PATH + 20, L"%lsclassmenu.exe", dir);
    CopyFileW(me, exe, FALSE);
    HANDLE u = BeginUpdateResourceW(exe, FALSE);
    UpdateResourceW(u, (PCWSTR)RT_MENU, L"ITSMENU", 0, (void *)menu_template, sizeof menu_template);
    check("the menu resource", EndUpdateResourceW(u, FALSE));
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 99;
    if (CreateProcessW(exe, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    DeleteFileW(exe);
    check("a class's menu by its name", code == 0);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    self = GetModuleHandleW(NULL);
    if (argc > 1 && strcmp(argv[1], "menu") == 0) {
        menu();
        return fails;
    }
    ATOM a = register_a("OwnA", CS_DBLCLKS, MENU_A), w = register_w(L"OwnW", CS_HREDRAW, MENU_W);
    ATOM global = register_a("GlobalA", CS_GLOBALCLASS, (PCSTR)MAKEINTRESOURCEA(12));
    if (argc > 1) {
        procedures();
        copied();
        bad_pointers();
        run_menu();
        printf("m10 class info: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    fields("a class registered as ANSI", "OwnA", L"OwnA", a, own_proc_a);
    fields("a class registered as Unicode", "OwnW", L"OwnW", w, own_proc_w);
    fields("a menu's ordinal", "GlobalA", L"GlobalA", global, own_proc_a);
    lookups(a, global);
    sizes();
    superclass("Edit", "MyEdit");
    superclass("BUTTON", "MyButton");
    class_longs();
    return 0;
}
