// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `registry-enum` (M9 Task 19): one RegEnumKeyExW of a key
// with 64 subkeys, the index cycling over them; each name's length is
// checked.

#include "bench_reg.h"

#define OPERATIONS 50000
#define SUBKEYS 64

void entry(void) {
    bench_key_name(L"Software\\mwbench-enum-");
    HKEY k;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, bench_key, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0))
        bench_fail("setup");
    for (int i = 0; i < SUBKEYS; i++) {
        WCHAR n[8] = {L'k', L'e', L'y', (WCHAR)(L'0' + i / 10), (WCHAR)(L'0' + i % 10), 0};
        HKEY s;
        if (RegCreateKeyExW(k, n, 0, 0, 0, KEY_ALL_ACCESS, 0, &s, 0))
            bench_fail("subkey");
        RegCloseKey(s);
    }
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        WCHAR name[32];
        DWORD cch = 32;
        if (RegEnumKeyExW(k, i % SUBKEYS, name, &cch, 0, 0, 0, 0) || cch != 5)
            bench_fail("RegEnumKeyExW");
        checked++;
    }
    LONGLONG end = bench_now();
    RegCloseKey(k);
    bench_key_remove(HKEY_CURRENT_USER);
    bench_report("registry-enum", OPERATIONS, frequency, start, end, checked);
}
