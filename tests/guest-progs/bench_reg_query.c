// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `registry-query` (M9 Task 19): one RegOpenKeyExW of a
// key under HKCU\Software, one RegQueryValueExW of a REG_DWORD (its value
// checked) and one RegCloseKey: how a program reads a setting.

#include "bench_reg.h"

#define OPERATIONS 20000

void entry(void) {
    bench_key_name(L"Software\\mwbench-query-");
    HKEY k;
    DWORD v = 0x12345678;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, bench_key, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0) ||
        RegSetValueExW(k, L"Setting", 0, REG_DWORD, (const BYTE *)&v, 4))
        bench_fail("setup");
    RegCloseKey(k);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        HKEY h;
        DWORD got = 0, size = 4, type = 0;
        if (RegOpenKeyExW(HKEY_CURRENT_USER, bench_key, 0, KEY_QUERY_VALUE, &h))
            bench_fail("RegOpenKeyExW");
        if (RegQueryValueExW(h, L"Setting", 0, &type, (BYTE *)&got, &size) || type != REG_DWORD || got != v)
            bench_fail("RegQueryValueExW");
        RegCloseKey(h);
        checked++;
    }
    LONGLONG end = bench_now();
    bench_key_remove(HKEY_CURRENT_USER);
    bench_report("registry-query", OPERATIONS, frequency, start, end, checked);
}
