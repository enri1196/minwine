// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `registry-set` (M9 Task 19): one RegSetValueExW of a
// REG_DWORD whose data changes every time, on an open key under
// HKCU\Software. The last value is read back and checked.

#include "bench_reg.h"

#define OPERATIONS 20000

void entry(void) {
    bench_key_name(L"Software\\mwbench-set-");
    HKEY k;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, bench_key, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0))
        bench_fail("setup");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (DWORD i = 0; i < OPERATIONS; i++) {
        DWORD v = i + 1;
        if (RegSetValueExW(k, L"Counter", 0, REG_DWORD, (const BYTE *)&v, 4))
            bench_fail("RegSetValueExW");
        checked++;
    }
    LONGLONG end = bench_now();
    DWORD got = 0, size = 4;
    if (RegQueryValueExW(k, L"Counter", 0, 0, (BYTE *)&got, &size) || got != OPERATIONS)
        bench_fail("final value");
    RegCloseKey(k);
    bench_key_remove(HKEY_CURRENT_USER);
    bench_report("registry-set", OPERATIONS, frequency, start, end, checked);
}
