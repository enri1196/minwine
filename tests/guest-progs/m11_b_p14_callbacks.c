// level: crt
// link: user32 dbghelp
//
// M11, self-checking: the functions a program gives user32 and dbghelp to
// call for each thing in a list get the arguments their types document. In a
// 32-bit program such a function removes its arguments from the stack, so a
// caller that passes one too many or a 64-bit one as one word is at another
// place on the stack at each call: every function looks at where it is.
#include "m11_b_p14.h"
#include <dbghelp.h>

static int calls, moved, wrong;
static char *place;

/// A call with its first argument at `at`.
static void called(void *at) {
    moved += calls++ && place != at;
    place = at;
}
static void none(void) { calls = moved = wrong = 0; }
static void all(const char *what, int ok) {
    check(what, ok && !wrong);
    printf("%s-", what);
    check("same-stack", calls > 1 && !moved);
}

enum { DATA = 0x1234567 };
static HWND top[4], child[4];
static int seen;

static BOOL CALLBACK one_window(HWND h, LPARAM data) {
    called(&h);
    wrong += data != DATA;
    for (int i = 0; i < 4; i++) seen += h == top[i] || h == child[i];
    return TRUE;
}
static const WCHAR *const props[] = {L"p14 one", L"p14 two", L"p14 three"};
static void one_of(LPCWSTR name, HANDLE value) {
    for (int i = 0; i < 3; i++) seen += !wcscmp(name, props[i]) && value == (HANDLE)(UINT_PTR)(i + 5);
}
static BOOL CALLBACK one_prop(HWND h, LPCWSTR name, HANDLE value) {
    called(&h);
    wrong += h != top[0];
    one_of(name, value);
    return TRUE;
}
static BOOL CALLBACK one_prop_ex(HWND h, LPWSTR name, HANDLE value, ULONG_PTR data) {
    called(&h);
    wrong += h != top[0] || data != DATA;
    one_of(name, value);
    return TRUE;
}
static BOOL CALLBACK one_module(PCSTR name, DWORD64 base, ULONG size, PVOID data) {
    called(&name);
    HMODULE m = GetModuleHandleA(name);
    wrong += data != &seen || !m || base != (UINT_PTR)m || !size || size % 4096;
    seen++;
    return TRUE;
}

int main(void) {
    for (int i = 0; i < 4; i++) top[i] = CreateWindowExW(0, L"static", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    for (int i = 0; i < 4; i++) child[i] = CreateWindowExW(0, L"static", L"", WS_CHILD, 0, 0, 5, 5, top[0], NULL, NULL, NULL);
    for (int i = 0; i < 3; i++) SetPropW(top[0], props[i], (HANDLE)(UINT_PTR)(i + 5));
    seen = 0, none();
    check("windows-end", EnumWindows(one_window, DATA));
    all("windows", seen == 4);
    seen = 0, none();
    check("thread-windows-end", EnumThreadWindows(GetCurrentThreadId(), one_window, DATA));
    all("thread-windows", seen >= 4);
    seen = 0, none();
    EnumChildWindows(top[0], one_window, DATA);
    all("child-windows", seen == 4 && calls == 4);
    seen = 0, none();
    check("props-end", EnumPropsW(top[0], one_prop) == TRUE);
    all("props", seen == 3 && calls == 3);
    seen = 0, none();
    check("props-ex-end", EnumPropsExW(top[0], one_prop_ex, DATA) == TRUE);
    all("props-ex", seen == 3 && calls == 3);
    seen = 0, none();
    check("modules-end", EnumerateLoadedModules64(GetCurrentProcess(), one_module, &seen));
    all("modules", seen > 3);
    for (int i = 0; i < 4; i++) DestroyWindow(top[i]);
    return finish();
}
