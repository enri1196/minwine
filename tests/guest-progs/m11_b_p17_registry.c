// level: crt
// link: shlwapi advapi32
//
// M11, D1324: shlwapi's registry helpers, on a key of this program's below
// HKEY_CURRENT_USER\Software and one below HKEY_LOCAL_MACHINE\Software, by
// Learn's page of each. What Wine answers differently, and what minwine
// infers, is in m11_b_p17_registry_learn.c.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

#define ROOT L"Software\\p17-registry"
#define ROOT_A "Software\\p17-registry"

static DWORD type, size;
static WCHAR w[128];
static char a[128];

static void values(void) {
    check("set", SHSetValueW(HKEY_CURRENT_USER, ROOT L"\\one", L"name", REG_SZ, L"seven", 12) == 0);
    size = sizeof w;
    check("get", SHGetValueW(HKEY_CURRENT_USER, ROOT L"\\one", L"name", &type, w, &size) == 0 && type == REG_SZ && size == 12
        && same_w(w, L"seven"));
    DWORD number = 41;
    check("set-a", SHSetValueA(HKEY_CURRENT_USER, ROOT_A "\\one", "number", REG_DWORD, &number, 4) == 0);
    number = 0;
    size = 4;
    check("get-a", SHGetValueA(HKEY_CURRENT_USER, ROOT_A "\\one", "number", &type, &number, &size) == 0 && type == REG_DWORD
        && number == 41 && size == 4);
    size = sizeof w;
    check("get-none", SHGetValueW(HKEY_CURRENT_USER, ROOT L"\\one", L"other", NULL, w, &size) == ERROR_FILE_NOT_FOUND);
    size = 4;
    check("get-small", SHGetValueW(HKEY_CURRENT_USER, ROOT L"\\one", L"name", NULL, w, &size) == ERROR_MORE_DATA);
    HKEY key;
    RegOpenKeyExW(HKEY_CURRENT_USER, ROOT L"\\one", 0, KEY_ALL_ACCESS, &key);
    size = sizeof a;
    check("query-a", SHQueryValueExA(key, "name", NULL, &type, a, &size) == 0 && same_a(a, "seven") && size == 6);
    RegSetValueExW(key, L"count", 0, REG_SZ, (const BYTE *)L"12", 6);
    check("int", SHRegGetIntW(key, L"count", 5) == 12);
    size = sizeof w;
    check("rgv", SHRegGetValueW(key, NULL, L"name", SRRF_RT_REG_SZ, &type, w, &size) == 0 && same_w(w, L"seven"));
    size = 4;
    check("rgv-type", SHRegGetValueA(key, NULL, "number", SRRF_RT_REG_SZ, NULL, a, &size) == ERROR_UNSUPPORTED_TYPE);
    DWORD keys = 9, key_len = 9, count = 0, value_len = 0;
    check("info", SHQueryInfoKeyW(key, &keys, &key_len, &count, &value_len) == 0 && keys == 0 && count == 3 && value_len == 6);
    DWORD cch = 128;
    size = sizeof w;
    WCHAR name[128];
    check("enum-value", SHEnumValueW(key, 0, name, &cch, &type, w, &size) == 0 && cch == wcslen(name) && size > 0);
    cch = 128;
    check("enum-end", SHEnumValueA(key, 3, a, &cch, NULL, NULL, NULL) == ERROR_NO_MORE_ITEMS);
    HKEY twin = SHRegDuplicateHKey(key);
    RegCloseKey(key);
    size = sizeof w;
    check("duplicate", twin && twin != key && SHQueryValueExW(twin, L"name", NULL, NULL, w, &size) == 0);
    RegCloseKey(twin);
    check("delete-value", SHDeleteValueW(HKEY_CURRENT_USER, ROOT L"\\one", L"name") == 0
        && SHDeleteValueA(HKEY_CURRENT_USER, ROOT_A "\\one", "name") == ERROR_FILE_NOT_FOUND);
}

static void keys(void) {
    HKEY root, copy;
    RegCreateKeyExW(HKEY_CURRENT_USER, ROOT L"\\two\\three", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &root, NULL);
    RegSetValueExW(root, L"deep", 0, REG_SZ, (const BYTE *)L"x", 4);
    RegCloseKey(root);
    RegCreateKeyExW(HKEY_CURRENT_USER, ROOT L"\\copy", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &copy, NULL);
    check("copy", SHCopyKeyW(HKEY_CURRENT_USER, ROOT L"\\two", copy, 0) == 0);
    size = sizeof w;
    check("copied", SHGetValueW(copy, L"three", L"deep", NULL, w, &size) == 0 && same_w(w, L"x"));
    check("copy-none", SHCopyKeyA(HKEY_CURRENT_USER, ROOT_A "\\none", copy, 0) == ERROR_FILE_NOT_FOUND);
    RegCloseKey(copy);
    RegOpenKeyExW(HKEY_CURRENT_USER, ROOT, 0, KEY_ALL_ACCESS, &root);
    DWORD cch = 128, n = 0;
    while (SHEnumKeyExW(root, n, w, &cch) == 0) cch = 128, n++;
    cch = 128;
    check("enum-keys", n == 3 && SHEnumKeyExA(root, 0, a, &cch) == 0 && cch == strlen(a));
    check("not-empty", SHDeleteEmptyKeyW(root, L"two") != 0 && SHDeleteEmptyKeyA(root, "copy") != 0);
    RegCreateKeyExW(root, L"bare", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &copy, NULL);
    RegCloseKey(copy);
    check("empty", SHDeleteEmptyKeyA(root, "bare") == 0 && SHDeleteEmptyKeyW(root, L"bare") == ERROR_FILE_NOT_FOUND);
    check("delete", SHDeleteKeyW(root, L"two") == 0 && SHDeleteKeyA(root, "copy") == 0 && SHDeleteKeyW(root, L"two") != 0);
    RegCloseKey(root);
}

static void paths(void) {
    check("set-path-a", SHRegSetPathA(HKEY_CURRENT_USER, ROOT_A "\\one", "plain", "Q:\\maps", 0) == 0
        && SHRegGetPathA(HKEY_CURRENT_USER, ROOT_A "\\one", "plain", a, 0) == 0 && same_a(a, "Q:\\maps"));
}

static void user_keys(void) {
    HUSKEY us = NULL, below = NULL;
    HKEY key;
    RegCreateKeyExW(HKEY_CURRENT_USER, ROOT L"\\us", 0, NULL, 0, KEY_READ, NULL, &key, NULL);
    RegCloseKey(key);
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, ROOT L"\\us", 0, NULL, 0, KEY_READ, NULL, &key, NULL);
    RegCloseKey(key);
    check("us-set", SHRegSetUSValueW(ROOT L"\\us", L"tone", REG_SZ, L"low", 8, SHREGSET_FORCE_HKCU) == 0
        && SHRegSetUSValueW(ROOT L"\\us", L"tone", REG_SZ, L"high", 10, SHREGSET_FORCE_HKLM) == 0);
    size = sizeof w;
    check("us-get", SHRegGetUSValueW(ROOT L"\\us", L"tone", &type, w, &size, FALSE, NULL, 0) == 0 && same_w(w, L"low") && size == 8);
    size = sizeof a;
    check("us-get-machine", SHRegGetUSValueA(ROOT_A "\\us", "tone", &type, a, &size, TRUE, NULL, 0) == 0 && same_a(a, "high"));
    size = sizeof w;
    check("us-default", SHRegGetUSValueW(ROOT L"\\us", L"none", NULL, w, &size, FALSE, (void *)L"spare", 12) == 0
        && same_w(w, L"spare") && size == 12);
    size = sizeof w;
    check("us-none", SHRegGetUSValueW(ROOT L"\\us", L"none", NULL, w, &size, FALSE, NULL, 0) == ERROR_FILE_NOT_FOUND);
    check("us-open", SHRegOpenUSKeyW(ROOT, KEY_READ, NULL, &us, FALSE) == 0 && us);
    check("us-open-below", SHRegOpenUSKeyA("us", KEY_ALL_ACCESS, us, &below, FALSE) == 0 && below);
    size = sizeof w;
    check("us-query", SHRegQueryUSValueW(below, L"tone", NULL, w, &size, FALSE, NULL, 0) == 0 && same_w(w, L"low"));
    size = sizeof a;
    check("us-query-a", SHRegQueryUSValueA(below, "tone", NULL, a, &size, TRUE, NULL, 0) == 0 && same_a(a, "high"));
    check("us-write", SHRegWriteUSValueW(below, L"more", REG_SZ, L"yes", 8, SHREGSET_FORCE_HKCU) == 0);
    size = sizeof w;
    check("us-write-new", SHRegQueryUSValueW(below, L"more", NULL, w, &size, FALSE, NULL, 0) == 0 && same_w(w, L"yes"));
    DWORD keys = 9, count = 9, cch = 128;
    check("us-info", SHRegQueryInfoUSKeyW(below, &keys, NULL, &count, NULL, SHREGENUM_HKCU) == 0 && keys == 0 && count == 2);
    check("us-info-machine", SHRegQueryInfoUSKeyA(below, NULL, NULL, &count, NULL, SHREGENUM_HKLM) == 0 && count == 1);
    check("us-enum-key", SHRegEnumUSKeyW(us, 0, w, &cch, SHREGENUM_HKLM) == 0 && same_w(w, L"us") && cch == 2);
    cch = 128;
    check("us-enum-end", SHRegEnumUSKeyA(us, 9, a, &cch, SHREGENUM_DEFAULT) == ERROR_NO_MORE_ITEMS);
    cch = 128;
    check("us-enum-value", SHRegEnumUSValueW(below, 0, w, &cch, &type, NULL, NULL, SHREGENUM_HKLM) == 0 && same_w(w, L"tone")
        && type == REG_SZ);
    cch = 128;
    check("us-enum-value-a", SHRegEnumUSValueA(below, 2, a, &cch, NULL, NULL, NULL, SHREGENUM_HKCU) == ERROR_NO_MORE_ITEMS);
    check("us-close", SHRegCloseUSKey(below) == 0 && SHRegCloseUSKey(us) == 0);
    check("us-bool", SHRegGetBoolUSValueW(ROOT L"\\us", L"more", FALSE, FALSE) == TRUE
        && SHRegGetBoolUSValueA(ROOT_A "\\us", "none", FALSE, TRUE) == TRUE && !SHRegGetBoolUSValueA(ROOT_A "\\us", "none", FALSE, FALSE));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    SHDeleteKeyW(HKEY_CURRENT_USER, ROOT);
    values();
    keys();
    paths();
    user_keys();
    check("cleanup", SHDeleteKeyW(HKEY_CURRENT_USER, ROOT) == 0 && SHDeleteKeyA(HKEY_LOCAL_MACHINE, ROOT_A) == 0);
    printf("failures: %d\n", fails);
    return fails != 0;
}
