// level: crt
// link: msi advapi32
//
// M11 installer slices 3e and 4a (D887, D895, D896, D897): the exit runs on Microsoft's
// vc_runtimeMinimum_x64.msi of the Visual C++ v14 x64 redistributable
// 14.52.37025.0. Not a conformance case: the package is Microsoft's and is
// never committed (D874). Run by hand from a folder holding the package and
// its external cab1.cab (the bundle's payloads a1 and a4, unpacked as
// docs/m11-evidence/msi-reader/ describes), under the System32 overlay:
//
//   minwine run --system32 <guest/system32> --work-dir <folder> m11_msi_vc_runtime.exe
//
// Its output is filed under docs/m11-evidence/msi-engine/. Phases:
//
//   install    msiexec /i vc_runtimeMinimum_x64.msi /quiet NOVSUI=1
//              MSIFASTINSTALL=7 /l*v vc.log, the properties the bundle
//              passes (its BurnManifest's MsiProperty rows): the product's
//              state and info, the 12 files and their versions, minwine's
//              own msvcp140, vcruntime140 and vcruntime140_1 kept (D891),
//              the Registry table's values, the registration
//   repeat     the same command on the installed product
//   uninstall  msiexec /x {product} /quiet /l*v vcx.log: WixDependencyCheck
//              is a 32-bit DLL custom action (type 1), which msi.dll cannot
//              load until WoW64 (error 193, D897), so the uninstall fails and
//              the product stays; then with IGNOREDEPENDENCIES=ALL, which
//              skips that action: the files, values and registration go
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any
// failed. It prints no paths, sizes of minwine's own files or dates.

#include <windows.h>
#include <msi.h>
#include <stdio.h>

#define PRODUCT L"{CE16724D-0E59-47A4-9E10-6C836A8C069D}"
#define PACKAGE L"vc_runtimeMinimum_x64.msi"

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok) {
        failures++;
    }
}

static void check_code(DWORD got, DWORD want, const char *id) {
    if (got != want) {
        printf("info %s got %lu want %lu\n", id, got, want);
    }
    check(got == want, id);
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static void wcopy(WCHAR *out, size_t cap, const WCHAR *a, const WCHAR *b) {
    size_t n = 0;
    for (const WCHAR *s = a; *s && n + 1 < cap; s++) {
        out[n++] = *s;
    }
    for (const WCHAR *s = b; s && *s && n + 1 < cap; s++) {
        out[n++] = *s;
    }
    out[n] = 0;
}

/// Run `msiexec <args>` and wait: its exit code, or ~0u.
static DWORD msiexec(const WCHAR *args) {
    WCHAR line[1024];
    wcopy(line, 1024, L"msiexec.exe ", args);
    STARTUPINFOW si = {0};
    si.cb = sizeof si;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        printf("info CreateProcessW error %lu\n", GetLastError());
        return ~0u;
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = ~0u;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

// ---------------------------------------------------------------- files

typedef DWORD(WINAPI *SizeFn)(DWORD, LPCWSTR, LPDWORD);
typedef BOOL(WINAPI *InfoFn)(DWORD, LPCWSTR, DWORD, DWORD, LPVOID);
typedef BOOL(WINAPI *QueryFn)(LPCVOID, LPCWSTR, LPVOID *, PUINT);
static SizeFn version_size;
static InfoFn version_info;
static QueryFn version_query;

/// The System32 path of `name`.
static void system32(WCHAR *out, const WCHAR *name) {
    WCHAR dir[MAX_PATH];
    UINT n = GetSystemDirectoryW(dir, MAX_PATH);
    if (n == 0 || n + 2 >= MAX_PATH) {
        out[0] = 0;
        return;
    }
    dir[n] = L'\\';
    dir[n + 1] = 0;
    wcopy(out, MAX_PATH, dir, name);
}

/// The file version of `path`, `MS << 32 | LS`, or 0.
static ULONGLONG file_version(const WCHAR *path) {
    DWORD ignored = 0;
    DWORD size = version_size(0, path, &ignored);
    if (size == 0) {
        return 0;
    }
    BYTE *block = HeapAlloc(GetProcessHeap(), 0, size);
    ULONGLONG v = 0;
    VS_FIXEDFILEINFO *f = NULL;
    UINT len = 0;
    if (block && version_info(0, path, 0, size, block) && version_query(block, L"\\", (void **)&f, &len) &&
        len >= sizeof *f) {
        v = ((ULONGLONG)f->dwFileVersionMS << 32) | f->dwFileVersionLS;
    }
    HeapFree(GetProcessHeap(), 0, block);
    return v;
}

/// The size of `path`, or -1 when it is not there.
static LONGLONG file_size(const WCHAR *path) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(path, GetFileExInfoStandard, &d)) {
        return -1;
    }
    return ((LONGLONG)d.nFileSizeHigh << 32) | d.nFileSizeLow;
}

/// The package's File rows: the name, its FileSize, and minwine's own DLL
/// of that name: 1 at the package's version, which the install keeps
/// (D855, D891); 2 without a version, which the install replaces in the
/// prefix while a read still finds minwine's (D894).
static const struct {
    const WCHAR *name;
    LONGLONG size;
    int minwines;
} FILES[] = {
    {L"concrt140.dll", 0, 0},
    {L"msvcp140.dll", 652224, 1},
    {L"msvcp140_1.dll", 0, 0},
    {L"msvcp140_2.dll", 0, 2},
    {L"msvcp140_atomic_wait.dll", 0, 0},
    {L"msvcp140_codecvt_ids.dll", 0, 0},
    {L"vcamp140.dll", 0, 0},
    {L"vccorlib140.dll", 0, 0},
    {L"vcomp140.dll", 0, 0},
    {L"vcruntime140.dll", 176496, 1},
    {L"vcruntime140_1.dll", 50624, 1},
    {L"vcruntime140_threads.dll", 0, 0},
};
#define NFILES (sizeof FILES / sizeof FILES[0])
/// 14.52.37025.0, the package's File Version column.
#define VERSION ((14ull << 48) | (52ull << 32) | (37025ull << 16))

static void installed_files(const char *phase) {
    char id[96];
    for (size_t i = 0; i < NFILES; i++) {
        WCHAR path[MAX_PATH];
        system32(path, FILES[i].name);
        snprintf(id, sizeof id, "%s-file-%ls", phase, FILES[i].name);
        check(FILES[i].minwines == 2 ? file_size(path) > 0 : file_version(path) == VERSION, id);
        if (FILES[i].minwines == 1) {
            // minwine's own DLL is kept: an equal version and language
            // stays (D891); its size is not the package's FileSize.
            snprintf(id, sizeof id, "%s-kept-%ls", phase, FILES[i].name);
            check(file_size(path) > 0 && file_size(path) != FILES[i].size, id);
        }
    }
}

/// After the uninstall: the package's own files are gone; minwine's own
/// msvcp140, vcruntime140, vcruntime140_1 and msvcp140_2 are still there
/// (they are the overlay's, D894).
static void removed_files(void) {
    char id[96];
    for (size_t i = 0; i < NFILES; i++) {
        WCHAR path[MAX_PATH];
        system32(path, FILES[i].name);
        snprintf(id, sizeof id, "removed-file-%ls", FILES[i].name);
        check(FILES[i].minwines ? file_size(path) > 0 : file_size(path) == -1, id);
    }
}

// ---------------------------------------------------------------- registry

/// The REG_SZ or REG_DWORD value `name` of HKLM `key` in `view`
/// (KEY_WOW64_64KEY or KEY_WOW64_32KEY), as text in `out`; FALSE when the
/// key or the value is not there.
static BOOL reg_text(const WCHAR *key, REGSAM view, const WCHAR *name, WCHAR *out, DWORD cap) {
    HKEY h;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, 0, KEY_QUERY_VALUE | view, &h) != ERROR_SUCCESS) {
        return FALSE;
    }
    BYTE data[512];
    DWORD type = 0, size = sizeof data - 2;
    LONG r = RegQueryValueExW(h, name, NULL, &type, data, &size);
    RegCloseKey(h);
    if (r != ERROR_SUCCESS) {
        return FALSE;
    }
    if (type == REG_DWORD && size == 4) {
        DWORD v;
        memcpy(&v, data, 4);
        swprintf(out, cap, L"#%lu", v);
        return TRUE;
    }
    if (type != REG_SZ) {
        return FALSE;
    }
    data[size] = 0;
    data[size + 1] = 0;
    wcopy(out, cap, (const WCHAR *)data, NULL);
    return TRUE;
}

static BOOL key_exists(const WCHAR *key, REGSAM view) {
    HKEY h;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, key, 0, KEY_QUERY_VALUE | view, &h) != ERROR_SUCCESS) {
        return FALSE;
    }
    RegCloseKey(h);
    return TRUE;
}

#define RUNTIMES L"SOFTWARE\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\X64"
#define SERVICING L"SOFTWARE\\Microsoft\\DevDiv\\VC\\Servicing\\14.0"
#define EDITION SERVICING L"\\RuntimeMinimum"
#define DEPENDENCY L"SOFTWARE\\Classes\\Installer\\Dependencies\\Microsoft.VS.VC_RuntimeMinimumVSU_amd64,v14"
#define PRODUCT_NAME L"Microsoft Visual C++ 2022 X64 Minimum Runtime - 14.52.37025"
#define UNINSTALL L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" PRODUCT

/// The package's Registry rows (Root 2, or -1 with ALLUSERS=1: HKLM): the
/// key, the view its component writes (attribute 0x100: 64-bit), the
/// value name and the value as the row formats it.
static const struct {
    const char *tag;
    const WCHAR *key;
    REGSAM view;
    const WCHAR *name;
    const WCHAR *value;
} VALUES[] = {
    {"runtimes", RUNTIMES, KEY_WOW64_64KEY, L"Version", L"v14.52.37025.00"},
    {"runtimes", RUNTIMES, KEY_WOW64_64KEY, L"Installed", L"#1"},
    {"runtimes", RUNTIMES, KEY_WOW64_64KEY, L"Major", L"#14"},
    {"runtimes", RUNTIMES, KEY_WOW64_64KEY, L"Minor", L"#52"},
    {"runtimes", RUNTIMES, KEY_WOW64_64KEY, L"Bld", L"#37025"},
    {"runtimes", RUNTIMES, KEY_WOW64_64KEY, L"Rbld", L"#0"},
    {"runtimes", RUNTIMES, KEY_WOW64_32KEY, L"Version", L"v14.52.37025.00"},
    {"runtimes", RUNTIMES, KEY_WOW64_32KEY, L"Installed", L"#1"},
    {"runtimes", RUNTIMES, KEY_WOW64_32KEY, L"Bld", L"#37025"},
    {"servicing", SERVICING, KEY_WOW64_64KEY, L"SP", L"#0"},
    {"servicing", SERVICING, KEY_WOW64_64KEY, L"SPIndex", L"#0"},
    {"servicing", SERVICING, KEY_WOW64_32KEY, L"SP", L"#0"},
    {"edition", EDITION, KEY_WOW64_64KEY, L"Install", L"#1"},
    {"edition", EDITION, KEY_WOW64_64KEY, L"InstallerType", L"MSI"},
    {"edition", EDITION, KEY_WOW64_64KEY, L"SPName", L"RTM"},
    {"edition", EDITION, KEY_WOW64_64KEY, L"Version", L"14.52.37025"},
    {"edition", EDITION, KEY_WOW64_64KEY, L"UpdateVersion", L"14.52.37025"},
    {"edition", EDITION, KEY_WOW64_32KEY, L"Install", L"#1"},
    {"edition", EDITION, KEY_WOW64_32KEY, L"Version", L"14.52.37025"},
    {"dependency", DEPENDENCY, KEY_WOW64_32KEY, L"", PRODUCT},
    {"dependency", DEPENDENCY, KEY_WOW64_32KEY, L"Version", L"14.52.37025"},
    {"dependency", DEPENDENCY, KEY_WOW64_32KEY, L"DisplayName", PRODUCT_NAME},
};
#define NVALUES (sizeof VALUES / sizeof VALUES[0])

static void registry_values(const char *phase) {
    char id[96];
    for (size_t i = 0; i < NVALUES; i++) {
        WCHAR got[300];
        BOOL there = reg_text(VALUES[i].key, VALUES[i].view, VALUES[i].name, got, 300);
        const char *view = VALUES[i].view == KEY_WOW64_64KEY ? "64" : "32";
        snprintf(id, sizeof id, "%s-value-%s%s-%ls", phase, VALUES[i].tag, view, *VALUES[i].name ? VALUES[i].name : L"default");
        if (there && !wsame(got, VALUES[i].value)) {
            printf("info %s = %ls\n", id, got);
        }
        check(there && wsame(got, VALUES[i].value), id);
    }
    // The two rows named "-" (`SOFTWARE\Microsoft\Updates\<ProductName>`)
    // make nothing at install: the Registry table's "-" only deletes the
    // key when its component is removed (Learn, "Registry Table").
}

// ---------------------------------------------------------------- main

static void info_is(const WCHAR *property, const WCHAR *want, const char *id) {
    WCHAR got[300];
    DWORD n = 300;
    UINT r = MsiGetProductInfoW(PRODUCT, property, got, &n);
    if (r == ERROR_SUCCESS && !wsame(got, want)) {
        printf("info %s = %ls\n", id, got);
    }
    check(r == ERROR_SUCCESS && wsame(got, want), id);
}

int main(void) {
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    version_size = (SizeFn)GetProcAddress(kb, "GetFileVersionInfoSizeExW");
    version_info = (InfoFn)GetProcAddress(kb, "GetFileVersionInfoExW");
    version_query = (QueryFn)GetProcAddress(kb, "VerQueryValueW");
    check(version_size && version_info && version_query, "version-functions");
    check(file_size(PACKAGE) > 0 && file_size(L"cab1.cab") > 0, "package-present");
    if (failures) {
        return 1;
    }

    // install
    check_code(msiexec(L"/i " PACKAGE L" /quiet NOVSUI=1 MSIFASTINSTALL=7 /l*v vc.log"), ERROR_SUCCESS, "install");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "install-state");
    info_is(L"VersionString", L"14.52.37025", "install-info-version");
    info_is(L"ProductName", PRODUCT_NAME, "install-info-name");
    info_is(L"Publisher", L"Microsoft Corporation", "install-info-publisher");
    check(file_size(L"vc.log") > 2, "install-log");
    installed_files("install");
    registry_values("install");
    WCHAR got[300];
    check(reg_text(UNINSTALL, KEY_WOW64_64KEY, L"DisplayVersion", got, 300) && wsame(got, L"14.52.37025"),
          "install-uninstall-key");
    WCHAR related[39];
    check(MsiEnumRelatedProductsW(L"{36F68A90-239C-34DF-B58C-64B30153CE35}", 0, 0, related) == ERROR_SUCCESS &&
              wsame(related, PRODUCT),
          "install-upgrade-code");

    // repeat
    check_code(msiexec(L"/i " PACKAGE L" /quiet NOVSUI=1"), ERROR_SUCCESS, "repeat");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "repeat-state");

    // uninstall: WixDependencyCheck is a 32-bit DLL custom action, which
    // msi.dll cannot load before WoW64 (D897): the uninstall rolls back.
    check_code(msiexec(L"/x " PRODUCT L" /quiet /l*v vcx.log"), ERROR_INSTALL_FAILURE, "uninstall-custom-action");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_DEFAULT, "uninstall-custom-action-state");
    installed_files("uninstall-custom-action");
    // IGNOREDEPENDENCIES=ALL is the condition's way past it.
    check_code(msiexec(L"/x " PRODUCT L" /quiet IGNOREDEPENDENCIES=ALL"), ERROR_SUCCESS, "uninstall");
    check(MsiQueryProductStateW(PRODUCT) == INSTALLSTATE_UNKNOWN, "uninstall-state");
    removed_files();
    check(!reg_text(EDITION, KEY_WOW64_64KEY, L"Install", got, 300), "removed-value-edition");
    // The runtime key's values go with their components, as on Windows, the
    // values minwine's seed put there included (D855).
    check(!reg_text(RUNTIMES, KEY_WOW64_64KEY, L"Installed", got, 300), "removed-value-runtimes64");
    check(!key_exists(DEPENDENCY, KEY_WOW64_32KEY), "removed-dependency-key");
    check(!key_exists(UNINSTALL, KEY_WOW64_64KEY), "removed-uninstall-key");

    printf("failures %d\n", failures);
    return failures ? 1 : 0;
}
