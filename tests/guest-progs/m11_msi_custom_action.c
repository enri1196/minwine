// level: crt
// link: msi advapi32
//
// M11 installer slice 4a (D930, D931), self-checking: DLL custom actions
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
// Slice 4b (D932) adds EXE custom actions running our own 64-bit EXE
// (tests/guest-progs/m11_msi_ca_exe.c, in the Binary table as
// tests/fixtures/msi/caexe64.exe, and by path as m11_msi_ca_exe.exe beside
// this program, property CAEXE). The EXE writes Exe<Name> and Exe<Name>Dir
// (its current directory) under the same key:
//
//   exe        EXE=1: type 2 (Run), Continue over exit 3 (Continue), Async
//              waited for at the sequence's end (Async, after an 8 s wait),
//              Async+Continue not waited for (NoWait, after 30 s, exit 7),
//              type 50 (Property), type 34 in TARGETDIR, set to the Windows
//              directory (Directory); types 2 and 50 run in System32 (D933)
//   exe-fail   EXEFAIL=1: type 2 exits with 3: 1603
//   async-fail ASYNCFAIL=1: an Async action exits with 9 after the next
//              action ran: ignored, the install succeeds (D933)
//
// Slice 4c (D934) adds in-script actions: the DLL's Deferred entries record
// under their CustomActionData what the session gives and their place in
// the order of the recording actions:
//
//   defer      DEFER=1: deferred actions run from the script after the
//              immediate ones, with the data of their scheduling; the
//              commit action after them; no rollback action; MsiGetMode,
//              ProductCode, other properties and MsiGetLanguage there
//   deferfail  a deferred action fails: 1603, the rollback actions written
//              before it run, the later one and the commit action do not
//
// and, from run 49816191734 (D935): MsiSetProperty fails there, no
// database handle, MsiFormatRecord gives nothing (its return printed),
// UserSID in every session, no ProductCode or language in a commit action,
// rollback in reverse order, every rollback action after a failing commit
// action, ERROR_NO_MORE_ITEMS ends the script, the Target of in-script EXE
// actions formatted when scheduled, an async deferred EXE waited for, and
// 1603 for a deferred action after InstallFinalize. Each recorder's values
// are printed too.
//
// The package registers no product. The checks follow Microsoft's
// documentation of custom action return values and of each function, as
// corrected by native runs (D933); all pass in run 49793174197.
// If the skip install fails, its return and the failing lines of its
// Windows Installer log are printed, paths as <path>.
// Each check prints "check <id> pass|fail"; the program exits 1 if any
// failed.

#include <windows.h>
#include <msi.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#define KEY L"SOFTWARE\\MinwineCa"
// winreg.h has it only for Windows 10 targets in some llvm-mingw releases.
#ifndef RRF_SUBKEY_WOW6464KEY
#define RRF_SUBKEY_WOW6464KEY 0x00010000
#endif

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

// Whether string value name equals dir, ignoring case and a trailing '\'.
static int same_dir(const WCHAR *name, const WCHAR *dir) {
    WCHAR v[MAX_PATH];
    DWORD size = sizeof v;
    if (RegGetValueW(HKEY_LOCAL_MACHINE, KEY, name, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, v, &size) != ERROR_SUCCESS)
        return 0;
    size_t a = wcslen(v), b = wcslen(dir);
    if (a && v[a - 1] == L'\\') a--;
    if (b && dir[b - 1] == L'\\') b--;
    return a == b && _wcsnicmp(v, dir, a) == 0;
}

// After a failed install: the lines of the Windows Installer log at path
// that say why, with each path replaced by <path> (no host paths in the
// output).
static void why(const WCHAR *path) {
    FILE *f = _wfopen(path, L"rb");
    if (!f) return;
    static unsigned char raw[1 << 20];
    size_t n = fread(raw, 1, sizeof raw, f), len = 0;
    fclose(f);
    static char text[1 << 19];
    int wide = n >= 2 && raw[0] == 0xFF && raw[1] == 0xFE;
    for (size_t i = wide ? 2 : 0; i < n && len < sizeof text - 1; i += wide ? 2 : 1)
        text[len++] = (wide && raw[i + 1]) ? '?' : (char)raw[i];
    text[len] = 0;
    for (char *line = strtok(text, "\r\n"); line; line = strtok(NULL, "\r\n")) {
        if (!strstr(line, "Return value 3") && !strstr(line, "error code") && !strstr(line, "Error ") &&
            !strstr(line, "Note: ") && !strstr(line, "CustomAction "))
            continue;
        printf("log ");
        for (char *c = line; *c; c++) {
            if (((*c >= 'A' && *c <= 'Z') || (*c >= 'a' && *c <= 'z')) && c[1] == ':' && c[2] == '\\') {
                printf("<path>");
                while (c[1] && c[1] != ' ' && c[1] != '"' && c[1] != '\'' && c[1] != ',') c++;
            } else {
                putchar(*c);
            }
        }
        putchar('\n');
    }
}

// ---- slice 4c (D934): in-script actions ----------------------------------

#define ABSENT 0xFFFFFFFF
// MSIRUNMODE_SCHEDULED, _ROLLBACK and _COMMIT as bits of <name>Mode.
#define MODE_SCHEDULED (1u << 16)
#define MODE_ROLLBACK (1u << 17)
#define MODE_COMMIT (1u << 18)

// The names the DLL records under (m11_msi_ca.c, record_session).
static const WCHAR *const recorders[] = {L"Immediate", L"RbOne",   L"DefOne",  L"CmOne",        L"RbTwo",
                                         L"DefTwo",    L"DefImp",  L"DefTs",   L"DefFail",      L"RbLate",
                                         L"CmFail",    L"DefSkip", L"DefAfterSkip", L"DefOut",  L"Changed"};

static DWORD field(const WCHAR *name, const WCHAR *suffix) {
    WCHAR full[96];
    swprintf(full, 96, L"%ls%ls", name, suffix);
    return dword(full);
}

// Each recorder's place in the order and what its session gave.
static void report(const char *scenario) {
    for (size_t i = 0; i < sizeof recorders / sizeof *recorders; i++) {
        const WCHAR *r = recorders[i];
        DWORD order = dword(r);
        if (order == ABSENT) {
            printf("%s %ls absent\n", scenario, r);
            continue;
        }
        WCHAR full[96], format[256];
        swprintf(full, 96, L"%lsFormat", r);
        DWORD size = sizeof format;
        if (RegGetValueW(HKEY_LOCAL_MACHINE, KEY, full, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, format, &size) !=
            ERROR_SUCCESS)
            wcscpy(format, L"<none>");
        printf("%s %ls order %lu mode 0x%lx product %lu name-length %lu sid %lu set %lu set-back %lu language %lu "
               "database %lu format \"%ls\" format-result %lu\n",
               scenario, r, order, field(r, L"Mode"), field(r, L"Product"), field(r, L"NameLength"), field(r, L"Sid"),
               field(r, L"Set"), field(r, L"SetBack"), field(r, L"Language"), field(r, L"Database"), format,
               field(r, L"FormatResult"));
    }
}

// Whether <name>Format, what MsiFormatRecordW gave, is empty.
static int format_empty(const WCHAR *name) {
    WCHAR full[96], v[256];
    swprintf(full, 96, L"%lsFormat", name);
    DWORD size = sizeof v;
    return RegGetValueW(HKEY_LOCAL_MACHINE, KEY, full, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, v, &size) ==
               ERROR_SUCCESS &&
           v[0] == 0;
}

// Install ca.msi with properties after clearing the key; print and return
// the result, and the log's failing lines when it is not expected.
static UINT install(const char *scenario, const WCHAR *properties, UINT expected) {
    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    MsiEnableLogW(INSTALLLOGMODE_VERBOSE, L"defer.log", 0);
    UINT r = MsiInstallProductW(L"ca.msi", properties);
    MsiEnableLogW(0, NULL, 0);
    printf("%s returned %u\n", scenario, r);
    if (r != expected) why(L"defer.log");
    return r;
}

static const char *where(const WCHAR *name, const WCHAR *cwd, const WCHAR *system, const WCHAR *windows,
                         const WCHAR *temp, const WCHAR *exedir) {
    return same_dir(name, cwd)       ? "caller"
           : same_dir(name, system)  ? "system"
           : same_dir(name, windows) ? "windows"
           : same_dir(name, temp)    ? "temp"
           : same_dir(name, exedir)  ? "exe-folder"
                                     : "other";
}

static void in_script(const WCHAR *exe, const WCHAR *windows, const WCHAR *cwd, const WCHAR *system,
                      const WCHAR *temp, const WCHAR *exedir) {
    // A deferred action runs from the script, after every immediate action,
    // with the CustomActionData of its scheduling; commit actions run after
    // the script, rollback actions do not run (Learn, D934).
    check(install("defer", L"DEFER=1", ERROR_SUCCESS) == ERROR_SUCCESS, "defer-succeeds");
    report("defer");
    check(dword(L"Immediate") == 1 && dword(L"DefOne") == 2 && dword(L"DefTwo") == 3, "defer-after-immediate-actions");
    check(dword(L"Changed") == ABSENT, "defer-data-taken-when-scheduled");
    check(dword(L"RbOne") == ABSENT && dword(L"RbTwo") == ABSENT && dword(L"RbLate") == ABSENT,
          "defer-rollback-not-run");
    DWORD last = dword(L"DefTwo");
    if (dword(L"DefImp") != ABSENT && dword(L"DefImp") > last) last = dword(L"DefImp");
    if (dword(L"DefTs") != ABSENT && dword(L"DefTs") > last) last = dword(L"DefTs");
    check(dword(L"CmOne") != ABSENT && dword(L"CmOne") > last, "defer-commit-after-script");
    check(field(L"DefOne", L"Mode") == MODE_SCHEDULED, "defer-mode-scheduled-only");
    check(field(L"CmOne", L"Mode") == MODE_COMMIT, "commit-mode-commit-only");
    check((field(L"Immediate", L"Mode") & (MODE_SCHEDULED | MODE_ROLLBACK | MODE_COMMIT)) == 0,
          "immediate-mode-not-in-script");
    check(field(L"DefOne", L"Product") == 1, "defer-product-code");
    check(field(L"DefOne", L"NameLength") == 0, "defer-other-property-empty");
    check(field(L"DefOne", L"Language") == 1033, "defer-language");
    // Run 49816191734 (D935).
    check(field(L"DefOne", L"Set") == ERROR_INVALID_HANDLE && field(L"DefOne", L"SetBack") == 0 &&
              field(L"CmOne", L"Set") == ERROR_INVALID_HANDLE,
          "defer-set-property-fails");
    check(field(L"DefOne", L"Database") == 0 && field(L"CmOne", L"Database") == 0, "defer-no-active-database");
    check(format_empty(L"DefOne") && format_empty(L"CmOne"), "defer-format-record-gives-nothing");
    check(field(L"Immediate", L"Sid") == 1 && field(L"DefOne", L"Sid") == 1 && field(L"CmOne", L"Sid") == 1,
          "user-sid-in-every-session");
    check(field(L"CmOne", L"Product") == 0 && field(L"CmOne", L"Language") == 0, "commit-no-product-code-or-language");

    // A failing deferred action: rollback actions written before it run,
    // the one after it and the commit action do not (Learn, D934).
    check(install("deferfail", L"DEFER=1 DEFERFAIL=1", ERROR_INSTALL_FAILURE) == ERROR_INSTALL_FAILURE,
          "deferfail-1603");
    report("deferfail");
    DWORD failed = dword(L"DefFail");
    check(failed != ABSENT && dword(L"RbOne") != ABSENT && dword(L"RbOne") > failed && dword(L"RbTwo") != ABSENT &&
              dword(L"RbTwo") > failed,
          "deferfail-rollback-ran");
    check(dword(L"RbLate") == ABSENT, "deferfail-later-rollback-not-run");
    check(dword(L"CmOne") == ABSENT, "deferfail-commit-not-run");
    check(field(L"RbOne", L"Mode") == MODE_ROLLBACK, "rollback-mode-rollback-only");
    check(failed != ABSENT && dword(L"RbTwo") == failed + 1 && dword(L"RbOne") == failed + 2,
          "deferfail-rollback-reverse-order");

    // A failing commit action: 1603, every rollback action written so far
    // runs, in reverse order (run 49816191734, D935).
    check(install("commitfail", L"DEFER=1 COMMITFAIL=1", ERROR_INSTALL_FAILURE) == ERROR_INSTALL_FAILURE,
          "commitfail-1603");
    report("commitfail");
    DWORD commit_failed = dword(L"CmFail");
    check(commit_failed != ABSENT && dword(L"CmOne") < commit_failed && dword(L"RbLate") == commit_failed + 1 &&
              dword(L"RbTwo") == commit_failed + 2 && dword(L"RbOne") == commit_failed + 3,
          "commitfail-every-rollback-action-runs");
    // ERROR_NO_MORE_ITEMS ends the script with success (D935).
    check(install("deferskip", L"DEFERSKIP=1", ERROR_SUCCESS) == ERROR_SUCCESS, "deferskip-succeeds");
    report("deferskip");
    check(dword(L"DefSkip") != ABSENT && dword(L"DefAfterSkip") == ABSENT, "deferskip-rest-of-script-skipped");
    WCHAR command[3 * MAX_PATH];
    swprintf(command, 3 * MAX_PATH, L"DEFEREXE=1 CAEXE=\"%ls\" TARGETDIR=\"%ls\"", exe, windows);
    // The Target is formatted when the action is scheduled (D935).
    check(install("deferexe", command, ERROR_SUCCESS) == ERROR_SUCCESS && dword(L"ExeDefExe") == 1 &&
              same_dir(L"ExeDefExeDir", windows),
          "deferexe-target-formatted-when-scheduled");
    printf("deferexe ran %lu directory %s\n", dword(L"ExeDefExe"),
           where(L"ExeDefExeDir", cwd, system, windows, temp, exedir));
    swprintf(command, 3 * MAX_PATH, L"DEFERPROP=1 CAEXE=\"%ls\"", exe);
    check(install("deferprop", command, ERROR_SUCCESS) == ERROR_SUCCESS && dword(L"ExeDefProp") == 1 &&
              same_dir(L"ExeDefPropDir", system),
          "deferprop-runs-in-system32");
    printf("deferprop ran %lu directory %s\n", dword(L"ExeDefProp"),
           where(L"ExeDefPropDir", cwd, system, windows, temp, exedir));
    // An asynchronous deferred EXE is waited for (D935).
    check(install("deferasync", L"DEFERASYNC=1", ERROR_SUCCESS) == ERROR_SUCCESS && dword(L"ExeDefAsync") == 1,
          "deferasync-waited-for");
    printf("deferasync ran-at-return %lu\n", dword(L"ExeDefAsync"));
    int waited = 0;
    while (dword(L"ExeDefAsync") != 1 && waited < 10000) Sleep(100), waited += 100;
    printf("deferasync ran-within-10s %lu\n", dword(L"ExeDefAsync"));
    // After InstallFinalize: error 2762, 1603 (D935).
    check(install("deferout", L"DEFEROUT=1", ERROR_INSTALL_FAILURE) == ERROR_INSTALL_FAILURE && dword(L"DefOut") == ABSENT,
          "deferout-1603");
    report("deferout");
}

int main(void) {
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);

    MsiEnableLogW(INSTALLLOGMODE_VERBOSE, L"skip.log", 0);
    UINT skip = MsiInstallProductW(L"ca.msi", L"SKIPCA=1");
    MsiEnableLogW(0, NULL, 0);
    check(skip == ERROR_SUCCESS, "skip-succeeds");
    if (skip != ERROR_SUCCESS) {
        printf("skip returned %u\n", skip);
        why(L"skip.log");
    }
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
    // The feature is absent and is being installed (D1133).
    check(dword(L"FeatureError") == ERROR_SUCCESS && dword(L"FeatureInstalled") == INSTALLSTATE_ABSENT &&
              dword(L"FeatureAction") == INSTALLSTATE_LOCAL,
          "run-feature-state");
    check(dword(L"NoFeature") == ERROR_UNKNOWN_FEATURE, "run-unknown-feature");
    check(dword(L"NoComponent") == ERROR_UNKNOWN_COMPONENT, "run-unknown-component");
    check(MsiQueryProductStateW(L"{4D696E77-696E-4500-8000-0000000000C1}") == INSTALLSTATE_UNKNOWN, "run-no-registration");

    // EXE actions (D932): the EXE beside this program, by path.
    WCHAR exe[MAX_PATH], windows[MAX_PATH], cwd[MAX_PATH], command[3 * MAX_PATH];
    DWORD n = GetModuleFileNameW(NULL, exe, MAX_PATH);
    while (n && exe[n - 1] != L'\\') n--;
    wcscpy(exe + n, L"m11_msi_ca_exe.exe");
    GetWindowsDirectoryW(windows, MAX_PATH);
    GetCurrentDirectoryW(MAX_PATH, cwd);
    swprintf(command, 3 * MAX_PATH, L"EXE=1 CAEXE=\"%ls\" TARGETDIR=\"%ls\"", exe, windows);
    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    check(MsiInstallProductW(L"ca.msi", command) == ERROR_SUCCESS, "exe-succeeds");
    check(dword(L"ExeRun") == 1, "exe-binary-ran");
    WCHAR system[MAX_PATH], temp[MAX_PATH], exedir[MAX_PATH];
    GetSystemDirectoryW(system, MAX_PATH);
    check(same_dir(L"ExeRunDir", system) && same_dir(L"ExePropertyDir", system), "exe-runs-in-system32");
    // Where each EXE ran, as a relation to known folders (D932 observation).
    GetTempPathW(MAX_PATH, temp);
    wcscpy(exedir, exe);
    exedir[n] = 0;
    static const WCHAR *const ran[] = {L"ExeRunDir", L"ExePropertyDir", L"ExeDirectoryDir", L"ExeAsyncDir"};
    for (int i = 0; i < 4; i++) {
        const char *where = same_dir(ran[i], cwd)       ? "caller"
                            : same_dir(ran[i], system)  ? "system"
                            : same_dir(ran[i], windows) ? "windows"
                            : same_dir(ran[i], temp)    ? "temp"
                            : same_dir(ran[i], exedir)  ? "exe-folder"
                                                        : "other";
        printf("directory %ls %s\n", ran[i], where);
    }
    check(dword(L"ExeContinue") == 1, "exe-continue-ignores-exit-code");
    check(dword(L"ExeAsync") == 1, "exe-async-waited-for");
    check(dword(L"ExeNoWait") == 0xFFFFFFFF, "exe-no-wait-not-waited-for");
    check(dword(L"ExeProperty") == 1, "exe-property-path");
    check(same_dir(L"ExeDirectoryDir", windows), "exe-directory-working-directory");
    int waited = 0;
    while (dword(L"ExeNoWait") != 1 && waited < 90000) Sleep(100), waited += 100;
    check(dword(L"ExeNoWait") == 1, "exe-no-wait-ran");

    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    check(MsiInstallProductW(L"ca.msi", L"EXEFAIL=1") == ERROR_INSTALL_FAILURE, "exe-fail-1603");

    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    UINT async_fail = MsiInstallProductW(L"ca.msi", L"ASYNCFAIL=1");
    printf("async-fail returned %u\n", async_fail);
    check(async_fail == ERROR_SUCCESS, "async-fail-exit-code-ignored");
    check(dword(L"ExeAfter") == 1, "async-fail-later-action-ran");

    in_script(exe, windows, cwd, system, temp, exedir);

    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    printf("failures %d\n", failures);
    return failures ? 1 : 0;
}
