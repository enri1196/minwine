// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1231): comctl32's window classes come and go with the DLL: they are
// there once it is loaded, before any InitCommonControlsEx, gone after its
// last FreeLibrary, and there again when it is loaded again.
//
// Self-checking. The first part is from Windows run 51756426351
// (docs/m11-evidence/wow64-games: m11_updown, m11_hotkey, m11_comboex), the
// second from Learn (RegisterClassEx: a DLL must unregister its classes when it
// is unloaded). The "observe" lines say what a run on Windows shows.

#include <windows.h>
#include "nocrt32.h"

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

/* How many of the classes there are. */
static int classes(const char *when) {
    static const WCHAR *const names[] = {L"msctls_updown32", L"msctls_hotkey32", L"ComboBoxEx32"};
    WNDCLASSW wc;
    char line[96];
    int i, n = 0;
    for (i = 0; i < 3; i++)
        n += GetClassInfoW(NULL, names[i], &wc) != 0;
    wsprintfA(line, "observe %s: classes %d, comctl32 loaded %d\r\n", when, n, GetModuleHandleW(L"comctl32.dll") != NULL);
    put(line);
    return n;
}

void entry(void) {
    HMODULE m;
    HWND h;
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    check("before", classes("before") == 0);
    m = LoadLibraryW(L"comctl32.dll");
    check("loaded", m && classes("loaded") == 3);
    h = CreateWindowExW(0, L"msctls_updown32", NULL, WS_POPUP, 0, 0, 20, 40, NULL, NULL, NULL, NULL);
    check("a window of one", h != NULL);
    DestroyWindow(h);
    FreeLibrary(m);
    check("unloaded", classes("unloaded") == (GetModuleHandleW(L"comctl32.dll") ? 3 : 0));
    m = LoadLibraryW(L"comctl32.dll");
    check("loaded again", m && classes("loaded again") == 3);
    h = CreateWindowExW(0, L"msctls_updown32", NULL, WS_POPUP, 0, 0, 20, 40, NULL, NULL, NULL, NULL);
    check("a window of it", h != NULL);
    DestroyWindow(h);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
