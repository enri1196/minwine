// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `registry-hkcr` (M9 Task 19): a COM-style class lookup.
// One RegOpenKeyExW of HKEY_CLASSES_ROOT\<class>\CLSID, where the class is
// only in the machine half (HKLM\SOFTWARE\Classes), so the user half is
// tried first; one RegQueryValueExW of its default value (checked) and one
// RegCloseKey.

#include "bench_reg.h"

#define OPERATIONS 20000

static WCHAR machine[96], sub[96];

static WCHAR *put(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

void entry(void) {
    bench_key_name(L"mwbench.class.");
    put(put(put(machine, L"SOFTWARE\\Classes\\"), bench_key), L"\\CLSID");
    put(put(sub, bench_key), L"\\CLSID");
    static const WCHAR clsid[] = L"{0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0}";
    HKEY k;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, machine, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0) ||
        RegSetValueExW(k, 0, 0, REG_SZ, (const BYTE *)clsid, sizeof clsid))
        bench_fail("setup");
    RegCloseKey(k);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        HKEY h;
        WCHAR got[48];
        DWORD size = sizeof got, type = 0;
        if (RegOpenKeyExW(HKEY_CLASSES_ROOT, sub, 0, KEY_QUERY_VALUE, &h))
            bench_fail("RegOpenKeyExW");
        if (RegQueryValueExW(h, 0, 0, &type, (BYTE *)got, &size) || type != REG_SZ || size != sizeof clsid ||
            got[1] != L'0' || got[36] != L'0')
            bench_fail("RegQueryValueExW");
        RegCloseKey(h);
        checked++;
    }
    LONGLONG end = bench_now();
    WCHAR top[96];
    put(put(top, L"SOFTWARE\\Classes\\"), bench_key);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, top);
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, top);
    bench_report("registry-hkcr", OPERATIONS, frequency, start, end, checked);
}
