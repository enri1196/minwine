// What the user32 programs of D1314 share: the printed checks, and calls to
// functions that the import library of the toolchain does not name.

#pragma once

#define WIN32_LEAN_AND_MEAN
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#include <windows.h>

#ifndef _WIN64
#include "nocrt32.h"
#endif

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

// A check that Windows answered otherwise in native run r2 (52106714478, D1419),
// and why or how is not known, or that asks for what is minwine's own; the last
// error is shown for a later run.
__attribute__((unused)) static void minwine_own(const char *name, BOOL ok) {
    char digits[12];
    DWORD e = GetLastError();
    int n = 0;
    put(name);
    put(" (minwine's own, error ");
    do digits[n++] = (char)('0' + e % 10);
    while (e /= 10);
    for (char one[2] = {0}; n; put(one)) one[0] = digits[--n];
    check(")", ok);
}

// `call` failed with the last error `error`.
#define FAILS(name, call, error) (SetLastError(0xBEEF), check(name, !(call) && GetLastError() == (error)))
#define OWN_FAILS(name, call, error) (SetLastError(0xBEEF), minwine_own(name, !(call) && GetLastError() == (error)))

// user32's `name` as a function pointer of the type `type`.
#define USER32(type, name) ((type)(void *)GetProcAddress(GetModuleHandleA("user32.dll"), name))

static void begin(void) { out = GetStdHandle(STD_OUTPUT_HANDLE); }
static void end(void) { ExitProcess(fails != 0); }

__attribute__((unused)) static ATOM reg(const WCHAR *name, WNDPROC f) {
    static WNDCLASSW c;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = f;
    c.lpszClassName = name;
    return RegisterClassW(&c);
}
