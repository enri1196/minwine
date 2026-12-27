// level: crt
// link: shlwapi advapi32
//
// M11, D1324: shlwapi's registry helpers where Learn and Wine differ, and
// what minwine infers where Learn is silent. The "observe" lines, and every
// check whose name begins "inferred", are for a native run to confirm.
// Native run 52106714478 (x64 and x86) passed the checks below, the "inferred"
// ones too, or they were corrected to its answer (D1418). What it refuted
// without showing Windows' answer is an "observe" line with a comment.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

#define ROOT L"Software\\p17-registry-learn"
#define ROOT_A "Software\\p17-registry-learn"

static DWORD type, size;
static WCHAR w[128];

typedef LSTATUS(WINAPI *from_both_t)(PCWSTR, PCWSTR, DWORD, DWORD *, void *, DWORD *);
typedef BOOL(WINAPI *truth_t)(PCWSTR, PCWSTR, BOOL);

static void paths(void) {
    WCHAR windows[MAX_PATH], path[MAX_PATH], back[MAX_PATH];
    GetWindowsDirectoryW(windows, MAX_PATH);
    swprintf(path, MAX_PATH, L"%ls\\media", windows);
    check("set-path", SHRegSetPathW(HKEY_CURRENT_USER, ROOT, L"media", path, 0) == 0);
    HKEY key;
    RegOpenKeyExW(HKEY_CURRENT_USER, ROOT, 0, KEY_ALL_ACCESS, &key);
    size = sizeof w;
    check("stored", RegQueryValueExW(key, L"media", NULL, &type, (BYTE *)w, &size) == 0 && type == REG_EXPAND_SZ
        && !lstrcmpiW(w, L"%SystemRoot%\\media"));
    check("get-path", SHRegGetPathW(HKEY_CURRENT_USER, ROOT, L"media", back, 0) == 0 && !lstrcmpiW(back, path));
    // Learn: "If the subkey does not exist, SHRegSetPath will fail." It is made
    // (run 52106714478).
    check("set-path-none", SHRegSetPathA(HKEY_CURRENT_USER, ROOT_A "\\made-by-path", "plain", "Q:\\maps", 0) == 0);
    RegSetValueExW(key, L"count", 0, REG_SZ, (const BYTE *)L"-12", 8);
    // One of the two is another on Windows (run 52106714478).
    observe("int of -12", SHRegGetIntW(key, L"count", 5));
    observe("int of none", SHRegGetIntW(key, L"other", 5));
    RegCloseKey(key);
}

static void deletes(void) {
    HUSKEY us = NULL;
    SHSetValueW(HKEY_CURRENT_USER, ROOT, L"tone", REG_SZ, L"low", 8);
    SHSetValueW(HKEY_LOCAL_MACHINE, ROOT, L"tone", REG_SZ, L"high", 10);
    check("us-open", SHRegOpenUSKeyA(ROOT_A, KEY_ALL_ACCESS, NULL, &us, FALSE) == 0);
    check("us-delete", SHRegDeleteUSValueW(us, L"tone", SHREGDEL_HKCU) == 0);
    size = sizeof w;
    check("us-falls-back", SHRegQueryUSValueW(us, L"tone", NULL, w, &size, FALSE, NULL, 0) == 0 && same_w(w, L"high"));
    check("us-delete-default", SHRegDeleteUSValueA(us, "tone", SHREGDEL_DEFAULT) == 0
        && SHRegDeleteUSValueA(us, "tone", SHREGDEL_HKLM) == ERROR_FILE_NOT_FOUND);
    check("us-close", SHRegCloseUSKey(us) == 0);
}

int main(void) {
    HUSKEY us = NULL, below = NULL;
    HKEY key;
    SHDeleteKeyW(HKEY_CURRENT_USER, ROOT);
    SHDeleteKeyW(HKEY_LOCAL_MACHINE, ROOT);
    check("create", SHRegCreateUSKeyW(ROOT, KEY_ALL_ACCESS, NULL, &us, SHREGSET_DEFAULT) == 0 && us);
    check("create-both", RegOpenKeyExW(HKEY_CURRENT_USER, ROOT, 0, KEY_READ, &key) == 0 && RegCloseKey(key) == 0
        && RegOpenKeyExW(HKEY_LOCAL_MACHINE, ROOT, 0, KEY_READ, &key) == 0 && RegCloseKey(key) == 0);
    check("create-below", SHRegCreateUSKeyA("lower", KEY_ALL_ACCESS, us, &below, SHREGSET_HKCU) == 0 && below);
    check("create-one", RegOpenKeyExW(HKEY_CURRENT_USER, ROOT L"\\lower", 0, KEY_READ, &key) == 0 && RegCloseKey(key) == 0
        && RegOpenKeyExW(HKEY_LOCAL_MACHINE, ROOT L"\\lower", 0, KEY_READ, &key) == ERROR_FILE_NOT_FOUND);
    // The key that is not there is made by a write (Learn: "Write to
    // HKEY_LOCAL_MACHINE").
    check("inferred write-makes", SHRegWriteUSValueA(below, "a", REG_SZ, "b", 2, SHREGSET_FORCE_HKLM) == 0
        && RegOpenKeyExW(HKEY_LOCAL_MACHINE, ROOT L"\\lower", 0, KEY_READ, &key) == 0 && RegCloseKey(key) == 0);
    // "Write to HKEY_LOCAL_MACHINE if empty": a value that is there stays.
    check("inferred write-soft", SHRegWriteUSValueA(below, "a", REG_SZ, "other", 6, SHREGSET_HKLM) == 0);
    char a[16];
    size = sizeof a;
    check("write-kept", SHRegQueryUSValueA(below, "a", &type, a, &size, TRUE, NULL, 0) == 0 && same_a(a, "b") && type == REG_SZ
        && size == 2);
    check("close", SHRegCloseUSKey(below) == 0);
    // Values do not count (run 52106714478).
    check("delete-full", SHRegDeleteEmptyUSKeyW(us, L"lower", SHREGDEL_HKLM) == 0
        && RegOpenKeyExW(HKEY_LOCAL_MACHINE, ROOT L"\\lower", 0, KEY_READ, &key) == ERROR_FILE_NOT_FOUND);
    check("delete-empty", SHRegDeleteEmptyUSKeyA(us, "lower", SHREGDEL_HKCU) == 0);
    check("inferred no-root", SHRegCreateUSKeyW(ROOT, KEY_READ, NULL, &below, 0) == ERROR_INVALID_PARAMETER && !below
        && SHRegSetUSValueW(ROOT, L"x", REG_SZ, L"y", 4, 0) == ERROR_INVALID_PARAMETER);
    // Others on Windows (run 52106714478).
    observe("bad-handle", SHRegCloseUSKey(NULL));
    DWORD cch = 128;
    observe("enum-both", SHRegEnumUSKeyW(us, 0, w, &cch, SHREGENUM_BOTH));
    check("close-root", SHRegCloseUSKey(us) == 0);

    SHSetValueW(HKEY_LOCAL_MACHINE, ROOT L"\\lower", L"a", REG_SZ, L"b", 4);
    check("inferred not-empty", SHDeleteEmptyKeyW(HKEY_LOCAL_MACHINE, ROOT) == ERROR_DIR_NOT_EMPTY);

    // A string with a variable comes back expanded, and as REG_SZ.
    SHSetValueW(HKEY_CURRENT_USER, ROOT, L"folder", REG_EXPAND_SZ, L"%SystemRoot%", 26);
    WCHAR windows[MAX_PATH];
    GetWindowsDirectoryW(windows, MAX_PATH);
    size = sizeof w;
    check("expanded", SHRegGetValueW(HKEY_CURRENT_USER, ROOT, L"folder", SRRF_RT_REG_SZ, &type, w, &size) == 0 && type == REG_SZ
        && !lstrcmpiW(w, windows));
    size = sizeof w;
    check("not-expanded", SHRegGetValueW(HKEY_CURRENT_USER, ROOT, L"folder", SRRF_RT_ANY | SRRF_NOEXPAND, &type, w, &size) == 0
        && type == REG_EXPAND_SZ && same_w(w, L"%SystemRoot%"));
    size = sizeof w;
    check("inferred get-expanded", SHGetValueW(HKEY_CURRENT_USER, ROOT, L"folder", &type, w, &size) == 0 && type == REG_SZ
        && !lstrcmpiW(w, windows));
    size = sizeof w;
    check("boot-mode", SHRegGetValueW(HKEY_CURRENT_USER, ROOT, L"folder", SRRF_RT_ANY | SRRF_RM_NORMAL, NULL, w, &size) == 0);
    size = sizeof w;
    check("inferred safe-mode", SHRegGetValueW(HKEY_CURRENT_USER, ROOT, L"folder", SRRF_RT_ANY | SRRF_RM_SAFE, NULL, w, &size)
        == ERROR_GEN_FAILURE);

    from_both_t from_both = (from_both_t)(void *)proc_of("shlwapi.dll", "SHRegGetValueFromHKCUHKLM");
    truth_t truth = (truth_t)(void *)proc_of("shlwapi.dll", "SHRegGetBoolValueFromHKCUHKLM");
    SHSetValueW(HKEY_LOCAL_MACHINE, ROOT, L"only", REG_SZ, L"machine", 16);
    size = sizeof w;
    check("both-machine", from_both(ROOT, L"only", SRRF_RT_REG_SZ, &type, w, &size) == 0 && same_w(w, L"machine") && size == 16);
    SHSetValueW(HKEY_CURRENT_USER, ROOT, L"only", REG_SZ, L"user", 10);
    size = sizeof w;
    check("both-user", from_both(ROOT, L"only", SRRF_RT_REG_SZ, NULL, w, &size) == 0 && same_w(w, L"user"));
    size = 4;
    check("both-small", from_both(ROOT, L"only", SRRF_RT_REG_SZ, NULL, w, &size) == ERROR_MORE_DATA && size >= 10);
    size = sizeof w;
    check("both-no-type", from_both(ROOT, L"only", 0, NULL, w, &size) == ERROR_INVALID_PARAMETER);

    DWORD off = 0;
    SHSetValueW(HKEY_CURRENT_USER, ROOT, L"off", REG_DWORD, &off, 4);
    check("inferred truth", truth(ROOT, L"off", TRUE) == FALSE && truth(ROOT, L"none", TRUE) == TRUE && !truth(ROOT, L"none", FALSE));
    // Learn: "TRUE if the evaluation matches the fDefault value".
    observe("truth of 0, default 0", truth(ROOT, L"off", FALSE));
    SHSetValueW(HKEY_CURRENT_USER, ROOT, L"word", REG_SZ, L"perhaps", 16);
    check("inferred bool-other", SHRegGetBoolUSValueW(ROOT, L"word", FALSE, TRUE) && !SHRegGetBoolUSValueW(ROOT, L"word", FALSE, FALSE));

    paths();
    deletes();
    check("inferred set-makes", SHRegSetUSValueA(ROOT_A "\\made", "v", REG_SZ, "w", 2, SHREGSET_FORCE_HKCU) == 0
        && RegOpenKeyExW(HKEY_CURRENT_USER, ROOT L"\\made", 0, KEY_READ, &key) == 0 && RegCloseKey(key) == 0);

    // By its ordinal, as Learn says older programs do.
    int(WINAPI * number)(HKEY, PCWSTR, int) = (void *)GetProcAddress(GetModuleHandleW(L"shlwapi.dll"), MAKEINTRESOURCEA(280));
    RegOpenKeyExW(HKEY_CURRENT_USER, ROOT, 0, KEY_ALL_ACCESS, &key);
    RegSetValueExW(key, L"n", 0, REG_SZ, (const BYTE *)L"31", 6);
    check("ordinal 280", number && number(key, L"n", 0) == 31);
    observe("int of a DWORD", SHRegGetIntW(key, L"off", 77));
    RegCloseKey(key);
    check("cleanup", SHDeleteKeyW(HKEY_CURRENT_USER, ROOT) == 0 && SHDeleteKeyW(HKEY_LOCAL_MACHINE, ROOT) == 0);
    printf("failures: %d\n", fails);
    return fails != 0;
}
