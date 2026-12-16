// level: crt
// link: msi advapi32
//
// M11 installer slice 4a (D896, D897), self-checking: DLL custom actions
// (type 1) from ca.msi's Binary table, our own 64-bit DLL
// (tests/guest-progs/m11_msi_ca.c, embedded as tests/fixtures/msi/ca64.dll).
// MsiInstallProductW under INSTALLUILEVEL_NONE:
//
//   skip    SKIPCA=1: CaSkip returns ERROR_NO_MORE_ITEMS, which ends the
//           sequence with success; Record and Report do not run
//   fail    FAILCA=1: CaFail returns ERROR_INSTALL_FAILURE after Record:
//           1603, Report does not run
//   run     Record stores ProductName in CA_SEEN (MsiGetPropertyW,
//           MsiSetPropertyW), Report reads it back and writes the values
//           of HKLM\SOFTWARE\MinwineCa (64-bit view): Seen, Scheduled
//           (MsiGetMode, 0 in an immediate action), Language
//           (MsiGetLanguage, ProductLanguage), PropertyRows (the 6 rows of
//           the Property table through MsiGetActiveDatabase and a view)
//
// The package registers no product. The checks follow Microsoft's
// documentation of custom action return values and of each function;
// no native run yet (D896: 4b adds a test EXE and its native run).
// Each check prints "check <id> pass|fail"; the program exits 1 if any
// failed.

#include <windows.h>
#include <msi.h>
#include <stdio.h>
#include <string.h>

#define KEY L"SOFTWARE\\MinwineCa"

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok) failures++;
}

static int key_exists(void) {
    HKEY k;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEY, 0, KEY_READ | KEY_WOW64_64KEY, &k) != ERROR_SUCCESS) return 0;
    RegCloseKey(k);
    return 1;
}

static DWORD dword(const WCHAR *name) {
    DWORD v = 0xFFFFFFFF, size = sizeof v;
    RegGetValueW(HKEY_LOCAL_MACHINE, KEY, name, RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, NULL, &v, &size);
    return v;
}

int main(void) {
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);

    check(MsiInstallProductW(L"ca.msi", L"SKIPCA=1") == ERROR_SUCCESS, "skip-succeeds");
    check(!key_exists(), "skip-report-not-run");

    check(MsiInstallProductW(L"ca.msi", L"FAILCA=1") == ERROR_INSTALL_FAILURE, "fail-1603");
    check(!key_exists(), "fail-report-not-run");

    check(MsiInstallProductW(L"ca.msi", L"") == ERROR_SUCCESS, "run-succeeds");
    WCHAR seen[64];
    DWORD size = sizeof seen;
    LSTATUS r = RegGetValueW(HKEY_LOCAL_MACHINE, KEY, L"Seen", RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, seen, &size);
    check(r == ERROR_SUCCESS && wcscmp(seen, L"Minwine CA Fixture") == 0, "run-property-round-trip");
    check(dword(L"Scheduled") == 0, "run-mode-not-scheduled");
    check(dword(L"Language") == 1033, "run-language");
    check(dword(L"PropertyRows") == 6, "run-active-database");
    check(MsiQueryProductStateW(L"{4D696E77-696E-4500-8000-0000000000C1}") == INSTALLSTATE_UNKNOWN, "run-no-registration");

    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    printf("failures %d\n", failures);
    return failures ? 1 : 0;
}
