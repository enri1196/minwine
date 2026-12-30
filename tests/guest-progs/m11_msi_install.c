// level: crt
// link: msi advapi32
//
// M11, installer slice 3d (D925, D926): msi.dll's install API on the case's
// install.msi (tests/fixtures/msi/install.msi, which `cargo test -p
// msi-package fixtures` builds), checked against native run 49606840429
// (docs/m11-evidence/msi-install/run-49606840429, the probe
// m11_msi_install_probe.c on the same package).
//
//   errors   a NULL and a missing package, product states of a GUID that is
//            not installed and of a string that is no GUID, removing a
//            product that is not installed
//   fail     FAIL=1: a file missing from the cabinet fails the script, which
//            rolls back
//   stop     STOP=1: an error custom action after InstallFiles
//   block    BLOCK=1: the launch condition
//   install  MsiInstallProduct: the files, the registry values in both
//            views, the registration (Uninstall key, product info, the
//            cached package), the enumerations and the log
//   repeat   the same call on the installed product
//   remove   MsiConfigureProduct(INSTALLSTATE_ABSENT): what goes and what
//            stays
//   driven   a session of the program's own (MsiOpenPackage): costing, the
//            features' states, a folder moved, an action the package lacks,
//            what a feature can be and what it and a component cost (D1633),
//            and MsiDoAction("INSTALL") (Learn; no Windows run, D1198)
//   msiexec  msiexec /i ADDLOCAL=ALL /qn /l*v and /x of the package; /i
//            and /x with /quiet, D921's exit command; /x of a product that
//            is not installed, /i of a missing package and an option
//            msiexec does not take
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any
// failed. Paths, dates and the cache's file names are compared, never
// printed.
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <stdio.h>
#include <string.h>

static int failures;

// Wide strings, without the CRT's wide functions.
static size_t wlen(const WCHAR *s) {
    size_t n = 0;
    while (s[n])
        n++;
    return n;
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// Append `s` to `out`, of room `room`.
static void wcat(WCHAR *out, size_t room, const WCHAR *s) {
    size_t n = wlen(out);
    while (*s && n + 1 < room)
        out[n++] = *s++;
    out[n] = 0;
}

static void wjoin(WCHAR *out, size_t room, const WCHAR *a, const WCHAR *b) {
    out[0] = 0;
    wcat(out, room, a);
    wcat(out, room, b);
}

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok)
        failures++;
}

static void check_code(UINT got, UINT want, const char *id) {
    printf("check %s %s", id, got == want ? "pass" : "fail");
    if (got != want) {
        printf(" got %u want %u", got, want);
        failures++;
    }
    printf("\n");
}

static const WCHAR PRODUCT[] = L"{4D696E77-696E-4500-8000-000000000001}";
static const WCHAR UPGRADE[] = L"{4D696E77-696E-4500-8000-0000000000FF}";
static const WCHAR PACKAGE_CODE[] = L"{4D696E77-696E-4500-8000-0000000000AA}";
static const WCHAR UNINSTALL[] =
    L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{4D696E77-696E-4500-8000-000000000001}";
static const WCHAR FIXTURE_KEY[] = L"SOFTWARE\\MinwineFixture";

static WCHAR package[MAX_PATH];
static WCHAR folder[MAX_PATH];
static WCHAR install_dir[MAX_PATH];

/// `name` under the install folder.
static const WCHAR *in_dir(const WCHAR *name) {
    static WCHAR path[MAX_PATH * 2];
    wjoin(path, MAX_PATH * 2, install_dir, L"\\");
    wcat(path, MAX_PATH * 2, name);
    return path;
}

/// The size of file `path`, or -1.
static long long file_size(const WCHAR *path) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(path, GetFileExInfoStandard, &d) || (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY))
        return -1;
    return ((long long)d.nFileSizeHigh << 32) | d.nFileSizeLow;
}

static int dir_exists(const WCHAR *path) {
    DWORD a = GetFileAttributesW(path);
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
}

/// Value `name` of HKLM `key` in `view` (KEY_WOW64_64KEY or _32KEY): its
/// type, the data in `buf`, or 0 when missing.
static DWORD reg_value(const WCHAR *key, REGSAM view, const WCHAR *name, BYTE *buf, DWORD *len) {
    HKEY h;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, 0, KEY_QUERY_VALUE | view, &h) != ERROR_SUCCESS)
        return 0;
    DWORD type = 0;
    LONG r = RegQueryValueExW(h, name, NULL, &type, buf, len);
    RegCloseKey(h);
    return r == ERROR_SUCCESS ? type : 0;
}

static int reg_sz_is(const WCHAR *key, REGSAM view, const WCHAR *name, const WCHAR *want) {
    WCHAR buf[512];
    DWORD len = sizeof buf - sizeof(WCHAR);
    DWORD type = reg_value(key, view, name, (BYTE *)buf, &len);
    if (type != REG_SZ && type != REG_EXPAND_SZ)
        return 0;
    buf[len / sizeof(WCHAR)] = 0;
    return wsame(buf, want);
}

static int reg_dword_is(const WCHAR *key, const WCHAR *name, DWORD want) {
    DWORD v = 0, len = sizeof v;
    return reg_value(key, KEY_WOW64_64KEY, name, (BYTE *)&v, &len) == REG_DWORD && v == want;
}

static int reg_has(const WCHAR *key, REGSAM view, const WCHAR *name) {
    BYTE buf[1024];
    DWORD len = sizeof buf;
    return reg_value(key, view, name, buf, &len) != 0;
}

static int key_exists(const WCHAR *key, REGSAM view) {
    HKEY h;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, 0, KEY_QUERY_VALUE | view, &h) != ERROR_SUCCESS)
        return 0;
    RegCloseKey(h);
    return 1;
}

/// MsiGetProductInfoW of the fixture, or "<error N>".
static const WCHAR *info(const WCHAR *property) {
    static WCHAR buf[MAX_PATH * 2];
    DWORD n = MAX_PATH * 2;
    UINT r = MsiGetProductInfoW(PRODUCT, property, buf, &n);
    if (r != ERROR_SUCCESS)
        wjoin(buf, MAX_PATH * 2, L"<error>", L"");
    return buf;
}

static void nothing_installed(const char *phase) {
    char id[64];
    snprintf(id, sizeof id, "%s-state", phase);
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_UNKNOWN, id);
    snprintf(id, sizeof id, "%s-no-files", phase);
    check(file_size(in_dir(L"app.txt")) < 0 && !dir_exists(install_dir), id);
    snprintf(id, sizeof id, "%s-no-values", phase);
    check(!reg_has(FIXTURE_KEY, KEY_WOW64_64KEY, L"Greeting"), id);
    snprintf(id, sizeof id, "%s-not-registered", phase);
    check(!key_exists(UNINSTALL, KEY_WOW64_64KEY), id);
}

static void error_tests(void) {
    check_code(MsiInstallProductW(NULL, L""), ERROR_INVALID_PARAMETER, "errors-null-package");
    WCHAR missing[MAX_PATH * 2];
    wjoin(missing, MAX_PATH * 2, folder, L"missing.msi");
    check_code(MsiInstallProductW(missing, NULL), ERROR_FILE_NOT_FOUND, "errors-missing-package");
    check(MsiQueryProductStateW(L"{4D696E77-696E-4500-8000-0000000000EE}") == INSTALLSTATE_UNKNOWN,
          "errors-unknown-state");
    check(MsiQueryProductStateW(L"not a guid") == INSTALLSTATE_INVALIDARG, "errors-bad-state");
    check_code(MsiConfigureProductW(PRODUCT, INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT), ERROR_UNKNOWN_PRODUCT,
               "errors-configure-absent");
}

static void failure_tests(void) {
    check_code(MsiInstallProductW(package, L"FAIL=1"), ERROR_INSTALL_FAILURE, "fail-result");
    nothing_installed("fail");
    check_code(MsiInstallProductW(package, L"STOP=1"), ERROR_INSTALL_FAILURE, "stop-result");
    nothing_installed("stop");
    check_code(MsiInstallProductW(package, L"BLOCK=1"), ERROR_INSTALL_FAILURE, "block-result");
    nothing_installed("block");
}

static void install_tests(const WCHAR *log) {
    check_code(MsiInstallProductW(package, L""), ERROR_SUCCESS, "install-result");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "install-state");
    check(MsiQueryProductStateA("{4D696E77-696E-4500-8000-000000000001}") == INSTALLSTATE_DEFAULT,
          "install-state-a");
    // The files, as run 49606840429 lists them.
    check(file_size(in_dir(L"app.txt")) == 21, "install-app-txt");
    check(file_size(in_dir(L"legacy.txt")) == 18, "install-legacy-txt");
    check(file_size(in_dir(L"Read Me.txt")) == 10, "install-read-me");
    check(file_size(in_dir(L"Data Set\\data.bin")) == 5000, "install-data-bin");
    // The registry values, in both views.
    check(reg_sz_is(FIXTURE_KEY, KEY_WOW64_64KEY, L"Greeting", L"Hello from Minwine Fixture"), "install-greeting");
    check(reg_sz_is(FIXTURE_KEY, KEY_WOW64_64KEY, L"Version", L"1.2.3"), "install-version-value");
    check(reg_sz_is(FIXTURE_KEY, KEY_WOW64_64KEY, L"Arch", L"AMD64"), "install-app-search");
    check(reg_dword_is(FIXTURE_KEY, L"Count", 42), "install-dword");
    check(reg_dword_is(FIXTURE_KEY, L"Major", 10), "install-major");
    check(reg_sz_is(FIXTURE_KEY, KEY_WOW64_64KEY, L"AppPath", in_dir(L"app.txt")), "install-formatted-path");
    check(reg_sz_is(FIXTURE_KEY, KEY_WOW64_32KEY, L"View", L"32"), "install-32-bit-view");
    check(key_exists(L"SOFTWARE\\MinwineFixture\\Plus", KEY_WOW64_64KEY), "install-plus-key");
    // The registration (D926).
    check(reg_sz_is(UNINSTALL, KEY_WOW64_64KEY, L"DisplayName", L"Minwine Fixture"), "install-display-name");
    check(reg_sz_is(UNINSTALL, KEY_WOW64_64KEY, L"DisplayVersion", L"1.2.3"), "install-display-version");
    check(reg_dword_is(UNINSTALL, L"Version", 16908291), "install-version-dword");
    check(reg_dword_is(UNINSTALL, L"WindowsInstaller", 1), "install-windows-installer");
    check(reg_sz_is(UNINSTALL, KEY_WOW64_64KEY, L"UninstallString",
                    L"MsiExec.exe /I{4D696E77-696E-4500-8000-000000000001}"),
          "install-uninstall-string");
    check(wsame(info(L"VersionString"), L"1.2.3"), "install-info-version-string");
    check(wsame(info(L"ProductName"), L"Minwine Fixture"), "install-info-product-name");
    check(wsame(info(L"InstalledProductName"), L"Minwine Fixture"), "install-info-installed-name");
    check(wsame(info(L"Publisher"), L"minwine"), "install-info-publisher");
    check(wsame(info(L"Language"), L"1033"), "install-info-language");
    check(wsame(info(L"Version"), L"16908291"), "install-info-version");
    check(wsame(info(L"PackageCode"), PACKAGE_CODE), "install-info-package-code");
    check(wsame(info(L"PackageName"), L"install.msi"), "install-info-package-name");
    check(wsame(info(L"InstallSource"), folder), "install-info-install-source");
    check(wlen(info(L"InstallDate")) == 8, "install-info-install-date");
    check_code(MsiGetProductInfoW(PRODUCT, L"NoSuchProperty", NULL, NULL), ERROR_UNKNOWN_PROPERTY,
               "install-info-unknown-property");
    {
        WCHAR small[4];
        DWORD n = 4;
        UINT r = MsiGetProductInfoW(PRODUCT, L"ProductName", small, &n);
        check(r == ERROR_MORE_DATA && n == 15, "install-info-more-data");
        char a[64];
        n = sizeof a;
        r = MsiGetProductInfoA("{4D696E77-696E-4500-8000-000000000001}", "ProductName", a, &n);
        check(r == ERROR_SUCCESS && n == 15 && strcmp(a, "Minwine Fixture") == 0, "install-info-a");
    }
    // The cached package: a copy of the package.
    {
        WCHAR cached[MAX_PATH * 2];
        wjoin(cached, MAX_PATH * 2, info(L"LocalPackage"), L"");
        check(file_size(cached) == file_size(package) && file_size(cached) > 0, "install-cached-package");
    }
    {
        WCHAR guid[39];
        int found = 0;
        for (DWORD i = 0; MsiEnumProductsW(i, guid) == ERROR_SUCCESS; i++)
            found += wsame(guid, PRODUCT);
        check(found == 1, "install-enum-products");
        UINT r = MsiEnumRelatedProductsW(UPGRADE, 0, 0, guid);
        check(r == ERROR_SUCCESS && wsame(guid, PRODUCT), "install-enum-related");
        check_code(MsiEnumRelatedProductsW(UPGRADE, 0, 1, guid), ERROR_NO_MORE_ITEMS, "install-enum-related-end");
    }
    // The log is UTF-16 (run 49606840429) and has lines.
    {
        HANDLE f = CreateFileW(log, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
        BYTE head[4] = {0};
        DWORD got = 0;
        if (f != INVALID_HANDLE_VALUE) {
            ReadFile(f, head, sizeof head, &got, NULL);
            CloseHandle(f);
        }
        check(got == 4 && head[0] == 0xFF && head[1] == 0xFE, "install-log-utf16");
    }
}

static void repeat_tests(void) {
    check_code(MsiInstallProductW(package, L""), ERROR_SUCCESS, "repeat-result");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "repeat-state");
    check(file_size(in_dir(L"app.txt")) == 21, "repeat-app-txt");
}

static void remove_tests(void) {
    WCHAR cached[MAX_PATH * 2];
    wjoin(cached, MAX_PATH * 2, info(L"LocalPackage"), L"");
    check_code(MsiConfigureProductW(PRODUCT, INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT), ERROR_SUCCESS,
               "remove-result");
    nothing_installed("remove");
    check(file_size(cached) < 0, "remove-cached-package");
    check(!reg_has(FIXTURE_KEY, KEY_WOW64_32KEY, L"View"), "remove-32-bit-view");
    // A "+" key stays, and so does its parent (D926).
    check(key_exists(L"SOFTWARE\\MinwineFixture\\Plus", KEY_WOW64_64KEY), "remove-plus-key-stays");
    WCHAR guid[39];
    check_code(MsiEnumRelatedProductsW(UPGRADE, 0, 0, guid), ERROR_NO_MORE_ITEMS, "remove-enum-related");
    check_code(MsiGetProductInfoW(PRODUCT, L"ProductName", NULL, NULL), ERROR_UNKNOWN_PRODUCT, "remove-info");
}

static void feature_is(MSIHANDLE h, const WCHAR *name, INSTALLSTATE installed, INSTALLSTATE action, const char *id) {
    INSTALLSTATE i = 99, a = 99;
    UINT r = MsiGetFeatureStateW(h, name, &i, &a);
    check(r == ERROR_SUCCESS && i == installed && a == action, id);
}

/// The component of the fixture's extra.txt.
static void extra_component(MSIHANDLE h, WCHAR *out, DWORD room) {
    MSIHANDLE db = MsiGetActiveDatabase(h), view = 0, row = 0;
    out[0] = 0;
    if (MsiDatabaseOpenViewW(db, L"SELECT `Component_`, `FileName` FROM `File`", &view) == ERROR_SUCCESS &&
        MsiViewExecute(view, 0) == ERROR_SUCCESS)
        while (!out[0] && MsiViewFetch(view, &row) == ERROR_SUCCESS) {
            WCHAR name[64];
            DWORD n = 64;
            MsiRecordGetStringW(row, 2, name, &n);
            // "short|long", or the one name.
            if (n >= 9 && wsame(name + n - 9, L"extra.txt")) {
                n = room;
                MsiRecordGetStringW(row, 1, out, &n);
            }
            MsiCloseHandle(row);
        }
    MsiCloseHandle(view);
    MsiCloseHandle(db);
}

/// What Learn says of MsiGetFeatureValidStates, MsiGetFeatureCost and
/// MsiEnumComponentCosts, in a session that has costed. Extra is a feature with
/// one small file in a cabinet, not selected.
static void cost_tests(MSIHANDLE h) {
    DWORD states = 0, room = 8, drive_room = 1;
    INT cost = -1, temporary = -1;
    WCHAR component[80], drive[8] = L"";
    char drive_a[8] = "";
    check(MsiGetFeatureValidStatesW(h, L"Extra", &states) == ERROR_SUCCESS && (states & (1u << INSTALLSTATE_LOCAL)) &&
              (states & (1u << INSTALLSTATE_ABSENT)) && !(states & (1u << INSTALLSTATE_SOURCE)),
          "driven-valid-states");
    check_code(MsiGetFeatureValidStatesA(h, "NoSuchFeature", &states), ERROR_UNKNOWN_FEATURE, "driven-valid-unknown");
    check_code(MsiGetFeatureValidStatesW(0, L"Extra", &states), ERROR_INVALID_HANDLE, "driven-valid-no-session");
    // In units of 512 bytes.
    check(MsiGetFeatureCostW(h, L"Extra", MSICOSTTREE_SELFONLY, INSTALLSTATE_LOCAL, &cost) == ERROR_SUCCESS && cost == 1,
          "driven-feature-cost");
    check(MsiGetFeatureCostA(h, "Extra", MSICOSTTREE_CHILDREN, INSTALLSTATE_ABSENT, &cost) == ERROR_SUCCESS && cost == 0,
          "driven-feature-cost-absent");
    check_code(MsiGetFeatureCostW(h, L"NoSuchFeature", MSICOSTTREE_SELFONLY, INSTALLSTATE_LOCAL, &cost),
               ERROR_UNKNOWN_FEATURE, "driven-cost-unknown");
    extra_component(h, component, 80);
    check(component[0] && MsiEnumComponentCostsW(h, component, 0, INSTALLSTATE_LOCAL, drive, &room, &cost, &temporary) ==
                              ERROR_SUCCESS &&
              wsame(drive, L"C:") && room == 2 && cost == 1 && temporary == 0,
          "driven-component-cost");
    room = 8;
    check_code(MsiEnumComponentCostsW(h, component, 1, INSTALLSTATE_LOCAL, drive, &room, &cost, &temporary),
               ERROR_NO_MORE_ITEMS, "driven-component-cost-end");
    check(MsiEnumComponentCostsW(h, component, 0, INSTALLSTATE_LOCAL, drive, &drive_room, &cost, &temporary) ==
                  ERROR_MORE_DATA &&
              drive_room == 2,
          "driven-component-cost-room");
    room = 8;
    check_code(MsiEnumComponentCostsA(h, "NoSuchComponent", 0, INSTALLSTATE_LOCAL, drive_a, &room, &cost, &temporary),
               ERROR_UNKNOWN_COMPONENT, "driven-component-unknown");
    // The installer's own cost.
    room = 8;
    check(MsiEnumComponentCostsA(h, NULL, 0, INSTALLSTATE_LOCAL, drive_a, &room, &cost, &temporary) == ERROR_SUCCESS &&
              strcmp(drive_a, "C:") == 0,
          "driven-installer-cost");
}

static void driven_tests(void) {
    MSIHANDLE h = 0, second = 0;
    WCHAR missing[MAX_PATH * 2], path[MAX_PATH * 2], want[MAX_PATH * 2];
    DWORD n = MAX_PATH * 2;
    wjoin(missing, MAX_PATH * 2, folder, L"missing.msi");
    check_code(MsiOpenPackageW(missing, &h), ERROR_FILE_NOT_FOUND, "driven-missing-package");
    check_code(MsiOpenPackageW(package, NULL), ERROR_INVALID_PARAMETER, "driven-no-handle");
    check_code(MsiOpenPackageW(package, &h), ERROR_SUCCESS, "driven-open");
    check(MsiGetPropertyW(h, L"ProductName", path, &n) == ERROR_SUCCESS && wsame(path, L"Minwine Fixture"),
          "driven-property");
    second = MsiGetActiveDatabase(h);
    check(second != 0 && MsiCloseHandle(second) == ERROR_SUCCESS, "driven-database");
    check_code(MsiSetFeatureStateW(h, L"Extra", INSTALLSTATE_LOCAL), ERROR_UNKNOWN_FEATURE, "driven-before-costing");
    {
        WCHAR drive[8];
        DWORD room = 8;
        INT cost, temporary;
        check_code(MsiEnumComponentCostsW(h, NULL, 0, INSTALLSTATE_LOCAL, drive, &room, &cost, &temporary),
                   ERROR_FUNCTION_NOT_CALLED, "driven-cost-too-early");
    }
    check_code(MsiDoActionW(h, L"CostInitialize"), ERROR_SUCCESS, "driven-cost-initialize");
    check_code(MsiDoActionA(h, "FileCost"), ERROR_SUCCESS, "driven-file-cost");
    check_code(MsiDoActionW(h, L"CostFinalize"), ERROR_SUCCESS, "driven-cost-finalize");
    check_code(MsiDoActionW(h, L"NoSuchAction"), ERROR_FUNCTION_NOT_CALLED, "driven-no-such-action");
    check_code(MsiSequenceW(h, L"NoSuchTable", 0), ERROR_INSTALL_FAILURE, "driven-no-such-sequence");
    feature_is(h, L"Extra", INSTALLSTATE_ABSENT, INSTALLSTATE_UNKNOWN, "driven-extra-not-selected");
    cost_tests(h);
    check_code(MsiSetFeatureStateW(h, L"Extra", INSTALLSTATE_LOCAL), ERROR_SUCCESS, "driven-select-extra");
    feature_is(h, L"Extra", INSTALLSTATE_ABSENT, INSTALLSTATE_LOCAL, "driven-extra-selected");
    check_code(MsiSetFeatureStateA(h, "NoSuchFeature", INSTALLSTATE_LOCAL), ERROR_UNKNOWN_FEATURE,
               "driven-unknown-feature");
    check_code(MsiSetTargetPathW(h, L"NoSuchFolder", L"C:\\x"), ERROR_DIRECTORY, "driven-unknown-folder");
    wjoin(want, MAX_PATH * 2, install_dir, L"\\Moved");
    check_code(MsiSetTargetPathW(h, L"DATADIR", want), ERROR_SUCCESS, "driven-move-folder");
    wcat(want, MAX_PATH * 2, L"\\");
    n = MAX_PATH * 2;
    check(MsiGetTargetPathW(h, L"DATADIR", path, &n) == ERROR_SUCCESS && wsame(path, want), "driven-moved-folder");
    nothing_installed("driven");
    // The install costs again, so the features come from ADDLOCAL.
    MsiSetPropertyW(h, L"ADDLOCAL", L"ALL");
    check_code(MsiDoActionW(h, L"INSTALL"), ERROR_SUCCESS, "driven-install");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "driven-install-state");
    check(file_size(in_dir(L"extra.txt")) > 0, "driven-install-extra");
    check_code(MsiCloseHandle(h), ERROR_SUCCESS, "driven-close");
    check_code(MsiDoActionW(h, L"CostInitialize"), ERROR_INVALID_HANDLE, "driven-closed");
    check_code(MsiConfigureProductW(PRODUCT, INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT), ERROR_SUCCESS,
               "driven-remove");
    nothing_installed("driven-removed");
}

/// Run `msiexec <args>` and wait: its exit code, or ~0u.
static DWORD msiexec(const WCHAR *args) {
    WCHAR line[1024];
    wjoin(line, 1024, L"msiexec.exe ", args);
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    ZeroMemory(&si, sizeof si);
    si.cb = sizeof si;
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return ~0u;
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = ~0u;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static void msiexec_tests(void) {
    WCHAR args[MAX_PATH * 3];
    wjoin(args, MAX_PATH * 3, L"/i \"", package);
    wcat(args, MAX_PATH * 3, L"\" ADDLOCAL=ALL /qn /l*v msiexec.log");
    check_code(msiexec(args), ERROR_SUCCESS, "msiexec-install");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "msiexec-install-state");
    check(file_size(in_dir(L"app.txt")) == 21, "msiexec-install-app-txt");
    check(file_size(L"msiexec.log") > 2, "msiexec-log");
    DeleteFileW(L"msiexec.log");
    wjoin(args, MAX_PATH * 3, L"/x \"", package);
    wcat(args, MAX_PATH * 3, L"\" /qn");
    check_code(msiexec(args), ERROR_SUCCESS, "msiexec-uninstall-package");
    nothing_installed("msiexec");
    // D921's exit: msiexec /i <package> /quiet, the default features.
    wjoin(args, MAX_PATH * 3, L"/i \"", package);
    wcat(args, MAX_PATH * 3, L"\" /quiet");
    check_code(msiexec(args), ERROR_SUCCESS, "msiexec-install-quiet");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "msiexec-install-quiet-state");
    check(file_size(in_dir(L"app.txt")) == 21, "msiexec-install-quiet-app-txt");
    wjoin(args, MAX_PATH * 3, L"/x \"", package);
    wcat(args, MAX_PATH * 3, L"\" /quiet");
    check_code(msiexec(args), ERROR_SUCCESS, "msiexec-uninstall-quiet");
    nothing_installed("msiexec-quiet");
    // Run 49606840429: an absent product, a missing package.
    check_code(msiexec(L"/x {4D696E77-696E-4500-8000-000000000001} /quiet"), ERROR_UNKNOWN_PRODUCT,
               "msiexec-uninstall-absent");
    check_code(msiexec(L"/i missing.msi /qn"), ERROR_INSTALL_PACKAGE_OPEN_FAILED, "msiexec-missing-package");
    check_code(msiexec(L"/i install.msi /bogus"), ERROR_INVALID_COMMAND_LINE, "msiexec-bad-option");
}

int main(void) {
    // The case's install.msi is in the current directory.
    WCHAR *file_part = NULL;
    GetFullPathNameW(L"install.msi", MAX_PATH, package, &file_part);
    size_t end = wlen(package);
    while (end > 0 && package[end - 1] != L'\\')
        end--;
    package[end] = 0;
    wjoin(folder, MAX_PATH, package, L"");
    wcat(package, MAX_PATH, L"install.msi");
#ifdef _WIN64
    ExpandEnvironmentStringsW(L"%ProgramFiles%\\Minwine Fixture", install_dir, MAX_PATH);
#else
    // The package installs to ProgramFiles64Folder, whoever asks (D1151).
    ExpandEnvironmentStringsW(L"%ProgramW6432%\\Minwine Fixture", install_dir, MAX_PATH);
#endif
    WCHAR log[MAX_PATH * 2];
    GetTempPathW(MAX_PATH, log);
    wcat(log, MAX_PATH * 2, L"m11_msi_install.log");
    DeleteFileW(log);

    INSTALLUILEVEL previous = MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    check(MsiSetInternalUI(INSTALLUILEVEL_NOCHANGE, NULL) == INSTALLUILEVEL_NONE && previous != INSTALLUILEVEL_NONE,
          "ui-level");
    check_code(MsiEnableLogW(INSTALLLOGMODE_VERBOSE, log, 0), ERROR_SUCCESS, "log-enable");

    error_tests();
    failure_tests();
    install_tests(log);
    repeat_tests();
    remove_tests();
    driven_tests();
    msiexec_tests();
    MsiEnableLogW(0, NULL, 0);
    DeleteFileW(log);
    printf("failures %d\n", failures);
    return failures ? 1 : 0;
}
