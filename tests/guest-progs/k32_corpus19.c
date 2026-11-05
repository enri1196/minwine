// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 19 (D178): the kernel32 calls the static MSVC CRT of ninja and
// sqlite3 reached at startup. InitializeCriticalSectionEx and
// InitializeCriticalSectionAndSpinCount return a nonzero BOOL (not ntdll's
// NTSTATUS); LCMapStringW and LCMapStringEx case mapping over ASCII and
// Latin-1 with the documented counts, sizing query, in-place use and
// errors. Golden from the oracle; the retained-subset limits are in
// k32_corpus19_subset.

#include "k32.h"

static void units(const WCHAR *w, int n) {
    for (int i = 0; i < n; i++) {
        out(" ");
        hex(w[i]);
    }
    out("\n");
}

static void map(const char *label, LCID lcid, DWORD flags, const WCHAR *src, int n, int cap) {
    WCHAR dst[32];
    for (int i = 0; i < 32; i++) dst[i] = 0xeeee;
    SetLastError(0x1234);
    int r = LCMapStringW(lcid, flags, src, n, cap ? dst : NULL, cap);
    out(label);
    out(" ");
    dec(r);
    out(" err ");
    dec(GetLastError());
    if (r > 0 && cap) units(dst, r + 1);
    else out("\n");
}

void entry(void) {
    CRITICAL_SECTION cs;
    SetLastError(0x1234);
    result("InitializeCriticalSectionEx", InitializeCriticalSectionEx(&cs, 4000, 0));
    EnterCriticalSection(&cs);
    LeaveCriticalSection(&cs);
    DeleteCriticalSection(&cs);
    result("InitializeCriticalSectionEx no debug info", InitializeCriticalSectionEx(&cs, 0, CRITICAL_SECTION_NO_DEBUG_INFO));
    DeleteCriticalSection(&cs);
    SetLastError(0x1234);
    result("InitializeCriticalSectionAndSpinCount", InitializeCriticalSectionAndSpinCount(&cs, 100));
    DeleteCriticalSection(&cs);

    static const WCHAR latin[] = {'a', 'Z', '0', 0xe9, 0xc9, 0xff, 0xdf, 0xd7, 0xf7, 0};
    map("upper", LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, latin, -1, 32);
    map("lower", LOCALE_USER_DEFAULT, LCMAP_LOWERCASE, latin, -1, 32);
    map("upper 0x409", 0x409, LCMAP_UPPERCASE, latin, 3, 32);
    map("lower system", LOCALE_SYSTEM_DEFAULT, LCMAP_LOWERCASE | LCMAP_LINGUISTIC_CASING, latin, 3, 32);
    map("upper invariant", LOCALE_INVARIANT, LCMAP_UPPERCASE, latin, 2, 32);
    map("size query", LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, latin, -1, 0);
    map("explicit count", LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, latin, 4, 0);
    map("too small", LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, latin, -1, 3);
    map("zero count", LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, latin, 0, 32);
    map("no flags", LOCALE_USER_DEFAULT, 0, latin, -1, 32);
    map("bad flags", LOCALE_USER_DEFAULT, 0x80000000, latin, -1, 32);
    map("both cases", LOCALE_USER_DEFAULT, LCMAP_UPPERCASE | LCMAP_LOWERCASE | 0x40000000, latin, -1, 32);
    WCHAR inplace[] = {'m', 'i', 'X', 'e', 'd', 0};
    SetLastError(0x1234);
    int r = LCMapStringW(LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, inplace, -1, inplace, 6);
    out("in place ");
    dec(r);
    units(inplace, 6);
    WCHAR dst[16];
    SetLastError(0x1234);
    r = LCMapStringEx(NULL, LCMAP_LOWERCASE, L"ABC", -1, dst, 16, NULL, NULL, 0);
    out("ex user default ");
    dec(r);
    units(dst, r);
    r = LCMapStringEx(L"en-US", LCMAP_UPPERCASE, L"abc", 3, dst, 16, NULL, NULL, 0);
    out("ex en-US ");
    dec(r);
    units(dst, r);
    r = LCMapStringEx(LOCALE_NAME_INVARIANT, LCMAP_UPPERCASE, L"x", -1, NULL, 0, NULL, NULL, 0);
    out("ex invariant size ");
    dec(r);
    out("\n");
    ExitProcess(0);
}
