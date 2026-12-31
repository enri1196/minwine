// level: crt
// link: shlwapi
// cflags: -fms-extensions -Wno-format -Wno-unused-function
//
// D1451, an observation (run B44): what SHRegGetBoolUSValue answers when there is no value, and
// what the end of a key's values and keys is in the forms that run B43 did not ask. The 32-bit
// program, m11_wow64_kernelbase_rest2_probe.c, includes this file.
#include "edges.h"

#include <shlwapi.h>

#define KEY L"Software\\MinwineRestProbe2"
#define KEY_A "Software\\MinwineRestProbe2"

static const BOOL others[] = {0, 1, 2, 5, 0x100, (BOOL)0x80000000, -1};
static void bools(const char *what, BOOL ignore) {
    printf("%s, ignore %d: W", what, ignore);
    for (int i = 0; i < 7; i++) printf(" %x", SHRegGetBoolUSValueW(KEY, L"v", ignore, others[i]));
    printf(", A");
    for (int i = 0; i < 7; i++) printf(" %x", SHRegGetBoolUSValueA(KEY_A, "v", ignore, others[i]));
    printf("\n");
}
static void put(HKEY root, const WCHAR *name, const WCHAR *text) {
    HKEY key;
    if (RegCreateKeyExW(root, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)) return;
    RegSetValueExW(key, name, 0, REG_SZ, (const BYTE *)text, (DWORD)(2 * wcslen(text) + 2));
    RegCloseKey(key);
}
static void clear(void) { RegDeleteTreeW(HKEY_CURRENT_USER, KEY), RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEY); }

static void r_bools(void) {
    clear(), bools("no key", FALSE), bools("no key", TRUE);
    put(HKEY_CURRENT_USER, L"other", L"x"), bools("no value, the user's key", FALSE), bools("no value, the user's key", TRUE);
    clear(), put(HKEY_LOCAL_MACHINE, L"other", L"x"), bools("no value, the machine's key", FALSE), bools("no value, the machine's key", TRUE);
    put(HKEY_CURRENT_USER, L"v", L"perhaps"), bools("the user's is none", FALSE);
    clear(), put(HKEY_CURRENT_USER, L"v", L""), bools("the user's is empty", FALSE);
    clear(), put(HKEY_CURRENT_USER, L"", L"yes");
    printf("the default value: %x %x\n", SHRegGetBoolUSValueW(KEY, L"", FALSE, 5), SHRegGetBoolUSValueW(KEY, NULL, FALSE, 5));
    clear();
}

static void r_ends(void) {
    clear(), put(HKEY_CURRENT_USER, L"v", L"abc");
    HKEY key;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_ALL_ACCESS, &key)) return;
    char name[10] = "qqqqqqqqq", data[20] = "qqqqqqqqq";
    WCHAR name_w[10] = L"qqqqqqqqq";
    DWORD names = 10, size = 20, kind = 77, classes = 10;
    LONG r = RegEnumValueA(key, 1, name, &names, NULL, NULL, NULL, &size);
    printf("A, size alone: %ld, name %lu size %lu\n", r, names, size);
    names = 10, size = 20;
    r = RegEnumValueA(key, 1, name, &names, NULL, &kind, NULL, &size), printf("A, type and size: %ld, type %lu size %lu\n", r, kind, size);
    kind = 77, r = RegEnumValueA(key, 1, name, &names, NULL, &kind, NULL, NULL), printf("A, type alone: %ld, type %lu\n", r, kind);
    kind = 77, size = 20;
    r = RegEnumValueW(key, 1, name_w, &names, NULL, &kind, NULL, &size), printf("W, type and size: %ld, type %lu size %lu\n", r, kind, size);
    kind = 77, r = RegEnumValueW(key, 1, name_w, &names, NULL, &kind, NULL, NULL), printf("W, type alone: %ld, type %lu\n", r, kind);
    FILETIME time = {7, 7};
    names = 10, r = RegEnumKeyExA(key, 0, name, &names, NULL, data, &classes, &time);
    printf("key A: %ld, name %lu class %lu time %lu \"%.3s\" \"%.3s\"\n", r, names, classes, time.dwLowDateTime, name, data);
    names = 10, classes = 10, r = RegEnumKeyExA(key, 0, name, &names, NULL, NULL, &classes, NULL);
    printf("key A, the class's size alone: %ld, class %lu\n", r, classes);
    names = 10, classes = 10, r = RegEnumKeyExW(key, 0, name_w, &names, NULL, NULL, &classes, NULL);
    printf("key W, the class's size alone: %ld, class %lu\n", r, classes);
    RegCloseKey(key), clear();
}

static const struct part parts[] = {{"R-bools", r_bools, ASKED}, {"R-ends", r_ends, ASKED}};
EDGES("m11_kernelbase_rest2_probe", parts)
