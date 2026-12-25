// level: crt
//
// Hundreds of window classes in one process (D1226), as a program of the
// Unreal Engine 2 and its libraries register: each has an atom of its own and
// makes a window; the last one's window answers its procedure; an unregistered
// class is gone, by name and by atom, and its name can be registered again.
//
// It is a self-check: each line is `label yes|no`, and the exit code is the
// number of `no` lines.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

#define COUNT 600
static ATOM atoms[COUNT];
static int failures;

static void expect(const char *label, int ok) {
    printf("%s %s\n", label, ok ? "yes" : "no");
    failures += !ok;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_APP) return (LRESULT)GetClassLongW(h, GCL_CBCLSEXTRA) + (LRESULT)w;
    return DefWindowProcW(h, m, w, l);
}

static int order(const void *a, const void *b) {
    return *(const ATOM *)a - *(const ATOM *)b;
}

static ATOM reg(int i) {
    WCHAR name[32];
    wsprintfW(name, L"many classes %d", i);
    WNDCLASSW wc = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(0), .lpszClassName = name, .cbClsExtra = 8};
    return RegisterClassW(&wc);
}

int main(void) {
    HINSTANCE me = GetModuleHandleW(0);
    int made = 0, windows = 0, distinct = 1;
    for (int i = 0; i < COUNT; i++) made += (atoms[i] = reg(i)) != 0;
    expect("600 classes registered", made == COUNT);
    for (int i = 0; i < COUNT; i += 37) {
        WCHAR name[32];
        wsprintfW(name, L"many classes %d", i);
        HWND h = CreateWindowExW(0, name, L"", WS_POPUP, 0, 0, 10, 10, 0, 0, me, 0);
        windows += h && GetClassLongW(h, GCW_ATOM) == atoms[i] && DestroyWindow(h);
    }
    expect("their windows have their atoms", windows == (COUNT + 36) / 37);
    HWND h = CreateWindowExW(0, (LPCWSTR)(ULONG_PTR)atoms[COUNT - 1], L"", WS_POPUP, 0, 0, 10, 10, 0, 0, me, 0);
    expect("the last one's window answers", h && SendMessageW(h, WM_APP, 5, 0) == 13);
    SetLastError(0);
    expect("no class of a window goes", !UnregisterClassW((LPCWSTR)(ULONG_PTR)atoms[COUNT - 1], me) &&
                                            GetLastError() == ERROR_CLASS_HAS_WINDOWS);
    DestroyWindow(h);
    WNDCLASSW wc;
    expect("one unregistered is gone", UnregisterClassW(L"many classes 5", me) && !GetClassInfoW(me, L"many classes 5", &wc) &&
                                           GetLastError() == ERROR_CLASS_DOES_NOT_EXIST);
    expect("and registered again", (atoms[5] = reg(5)) != 0 && GetClassInfoW(me, L"many classes 5", &wc));
    qsort(atoms, COUNT, sizeof *atoms, order);
    for (int i = 1; i < COUNT; i++) distinct &= atoms[i] != atoms[i - 1];
    expect("no atom twice", distinct);
    return failures;
}
