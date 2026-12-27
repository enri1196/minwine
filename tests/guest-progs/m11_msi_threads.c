// level: crt
// link: msi advapi32
//
// D1350, self-checking: msi.dll's objects used by several threads at once,
// and a package that stays open for as long as something uses it. Learn asks
// that a handle is closed by the thread that made it, and each thread here
// closes its own, apart from leak.*.
//
//   fetch.*    eight threads fetch from one executed view of package.msi, a
//              cross join of 180 rows: no row is lost. Windows gives some
//              rows to two threads, and answers some calls with an error
//              (native run 52106714478, D1417); minwine gives each row once
//   stream.*   eight threads read the 70000-byte Binary row 'Blob' through one
//              record, 1000 bytes at a time: each part goes to one of them,
//              once, whole
//   close-all.*  MsiCloseAllHandles "only closes handles allocated by the
//              calling thread, and does not affect handles allocated by other
//              threads" (Learn)
//   open.*     a thread opens and closes sessions over ca.msi with
//              MsiOpenPackage while the main thread installs it: the install's
//              custom action still gets its own database
//              (MsiGetActiveDatabase; PropertyRows, the 6 rows of its table).
//              Windows refuses some of the installs meanwhile (native run
//              52106714478)
//   leak.*     leak.msi is ca.msi with a DLL that closes no handle: its import
//              MsiCloseHandle is renamed MsiGetLanguage, which takes one
//              handle too and changes nothing. While a later action runs, a
//              thread closes every handle of this process, the last one of the
//              package among them: the install goes on reading its package. On
//              Windows the action and its handles are in another process
//
// package.msi is m11_msi_database's and ca.msi m11_msi_custom_action's. Each
// check prints "check <id> pass|fail"; the program exits 1 if any failed.
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <stdio.h>
#include <string.h>

#define THREADS 8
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

static HANDLE go;

/// Run `f` in every thread at once and wait for them all.
static void together(LPTHREAD_START_ROUTINE f) {
    HANDLE t[THREADS];
    go = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < THREADS; i++) t[i] = CreateThread(NULL, 0, f, NULL, 0, NULL);
    SetEvent(go);
    WaitForMultipleObjects(THREADS, t, TRUE, INFINITE);
    for (int i = 0; i < THREADS; i++) CloseHandle(t[i]);
    CloseHandle(go);
}

// ------------------------------------------------------------------ fetch

#define ROWS 180
static MSIHANDLE shared;
static LONG seen[ROWS], bad;

static int index_of(const char *s, const char *const *names, int n) {
    for (int i = 0; i < n; i++)
        if (strcmp(s, names[i]) == 0) return i;
    InterlockedIncrement(&bad);
    return 0;
}

/// The row `rec` holds, 0 to 179.
static int row_of(MSIHANDLE rec) {
    static const char *const pairs[] = {"MainCore", "DocsHelp", "ToolsCli", "ToolsCore"};
    static const char *const properties[] = {"ProductName", "ProductVersion", "Manufacturer", "Accent", "ALLUSERS"};
    static const char *const components[] = {"Core", "Help", "Cli"};
    static const char *const features[] = {"Main", "Docs", "Tools"};
    char f[5][40];
    for (UINT i = 0; i < 5; i++) {
        DWORD n = sizeof f[i];
        if (MsiRecordGetStringA(rec, i + 1, f[i], &n) != ERROR_SUCCESS) f[i][0] = 0;
    }
    strcat(f[0], f[1]);
    int row = index_of(f[0], pairs, 4);
    row = row * 5 + index_of(f[2], properties, 5);
    row = row * 3 + index_of(f[3], components, 3);
    return row * 3 + index_of(f[4], features, 3);
}

static DWORD WINAPI fetcher(void *unused) {
    (void)unused;
    WaitForSingleObject(go, INFINITE);
    MSIHANDLE rec;
    UINT r;
    while ((r = MsiViewFetch(shared, &rec)) == ERROR_SUCCESS) {
        InterlockedIncrement(&seen[row_of(rec)]);
        MsiCloseHandle(rec);
    }
    if (r != ERROR_NO_MORE_ITEMS) InterlockedIncrement(&bad);
    return 0;
}

static void fetch_tests(MSIHANDLE db) {
    check(MsiDatabaseOpenViewW(db,
                               L"SELECT `Feature_`, `Component_`, `Property`, `Component`, `Feature` FROM "
                               L"`FeatureComponents`, `Property`, `Component`, `Feature`",
                               &shared) == ERROR_SUCCESS,
          "fetch.view");
    int twice = 0, never = 0;
    for (int round = 0; round < 10; round++) {
        memset(seen, 0, sizeof seen);
        if (MsiViewExecute(shared, 0) != ERROR_SUCCESS) bad++;
        together(fetcher);
        for (int i = 0; i < ROWS; i++) {
            twice += seen[i] > 1;
            never += seen[i] == 0;
        }
    }
    MsiCloseHandle(shared);
    printf("observe fetch.strange-answers %ld\n", bad);
    printf("observe fetch.rows-twice %d\n", twice);
    check(never == 0, "fetch.no-row-lost");
}

// ----------------------------------------------------------------- stream

#define PART 1000
#define PARTS 70
static LONG parts[PARTS];

static DWORD WINAPI reader(void *unused) {
    (void)unused;
    WaitForSingleObject(go, INFINITE);
    for (;;) {
        unsigned char buf[PART];
        DWORD n = PART;
        if (MsiRecordReadStream(shared, 1, (char *)buf, &n) != ERROR_SUCCESS) {
            InterlockedIncrement(&bad);
            return 0;
        }
        if (n == 0) return 0;
        // Byte i is i * 7 % 251, so a part's bytes say which one it is.
        int found = -1;
        for (int p = 0; p < PARTS && found < 0; p++) {
            DWORD i = 0;
            while (i < n && buf[i] == (unsigned char)((p * PART + i) * 7 % 251)) i++;
            if (i == n) found = p;
        }
        if (n != PART || found < 0) InterlockedIncrement(&bad);
        else InterlockedIncrement(&parts[found]);
    }
}

static void stream_tests(MSIHANDLE db) {
    int twice = 0, never = 0;
    bad = 0;
    for (int round = 0; round < 10; round++) {
        MSIHANDLE view = 0;
        shared = 0;
        MsiDatabaseOpenViewW(db, L"SELECT `Data` FROM `Binary` WHERE `Name` = 'Blob'", &view);
        MsiViewExecute(view, 0);
        if (MsiViewFetch(view, &shared) != ERROR_SUCCESS) bad++;
        MsiCloseHandle(view);
        memset(parts, 0, sizeof parts);
        together(reader);
        for (int i = 0; i < PARTS; i++) {
            twice += parts[i] > 1;
            never += parts[i] == 0;
        }
        MsiCloseHandle(shared);
    }
    check(bad == 0, "stream.parts-whole");
    check(twice == 0, "stream.no-part-twice");
    check(never == 0, "stream.no-part-lost");
}

// ----------------------------------------------------------------- install

static volatile LONG installing;

static DWORD dword(const WCHAR *name) {
    DWORD v = 0xFFFFFFFF, size = sizeof v;
    RegGetValueW(HKEY_LOCAL_MACHINE, KEY, name, RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, NULL, &v, &size);
    return v;
}

/// Install `package` while `f` runs in a thread of its own.
static UINT install_with(LPTHREAD_START_ROUTINE f, const WCHAR *package, const WCHAR *properties) {
    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    installing = 1;
    HANDLE t = CreateThread(NULL, 0, f, NULL, 0, NULL);
    UINT r = MsiInstallProductW(package, properties);
    installing = 0;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return r;
}

static DWORD WINAPI opener(void *unused) {
    (void)unused;
    while (installing) {
        MSIHANDLE product = 0;
        if (MsiOpenPackageW(L"ca.msi", &product) == ERROR_SUCCESS) MsiCloseHandle(product);
    }
    return 0;
}

static void open_tests(void) {
    int refused = 0, rows = 1;
    UINT last = 0;
    for (int round = 0; round < 10; round++) {
        UINT r = install_with(opener, L"ca.msi", L"");
        if (r == ERROR_SUCCESS) {
            rows &= dword(L"PropertyRows") == 6;
        } else {
            refused++;
            last = r;
        }
    }
    printf("observe open.installs-refused %d, the last with %u\n", refused, last);
    check(rows, "open.action-has-its-database");
}

/// Write leak.msi; how many names changed.
static int write_leak(void) {
    static char bytes[1 << 17];
    DWORD n = 0, put = 0;
    int changed = 0;
    HANDLE f = CreateFileW(L"ca.msi", GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(f, bytes, sizeof bytes, &n, NULL);
    CloseHandle(f);
    for (DWORD i = 0; i + 15 <= n; i++)
        if (memcmp(bytes + i, "MsiCloseHandle", 15) == 0) {
            memcpy(bytes + i, "MsiGetLanguage", 15);
            changed++;
        }
    f = CreateFileW(L"leak.msi", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, bytes, n, &put, NULL);
    CloseHandle(f);
    return changed;
}

/// When the EXE action after the DLL's has run, close every handle.
static DWORD WINAPI closer(void *unused) {
    (void)unused;
    while (installing && dword(L"ExeAfter") == 0xFFFFFFFF) {
    }
    if (installing)
        for (MSIHANDLE h = 1; h < 64; h++) MsiCloseHandle(h);
    return 0;
}

static void leak_tests(void) {
    check(write_leak() > 0, "leak.package-written");
    // The sequence: Report, ExeAfter, then DLL actions from the Binary table.
    UINT r = install_with(closer, L"leak.msi", L"ASYNCFAIL=1 DEFER=1");
    DeleteFileW(L"leak.msi");

    check(r == ERROR_SUCCESS, "leak.install-goes-on");
    check(dword(L"Immediate") != 0xFFFFFFFF, "leak.later-action-ran");
}

// --------------------------------------------------------------- close-all

static MSIHANDLE others[2];

static DWORD WINAPI close_all(void *unused) {
    (void)unused;
    others[0] = MsiCreateRecord(1);
    others[1] = MsiCreateRecord(2);
    MsiCloseAllHandles();
    return 0;
}

static void close_all_tests(MSIHANDLE db) {
    MSIHANDLE record = MsiCreateRecord(3);
    HANDLE t = CreateThread(NULL, 0, close_all, NULL, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    check(MsiRecordGetFieldCount(others[0]) == (UINT)-1 && MsiRecordGetFieldCount(others[1]) == (UINT)-1,
          "close-all.own-handles-closed");
    check(MsiRecordGetFieldCount(record) == 3 && MsiGetDatabaseState(db) == MSIDBSTATE_READ,
          "close-all.others-stay");
    MsiCloseHandle(record);
}

int main(void) {
    MsiSetInternalUI(INSTALLUILEVEL_NONE, NULL);
    MSIHANDLE db = 0;
    check(MsiOpenDatabaseW(L"package.msi", (LPCWSTR)0, &db) == ERROR_SUCCESS, "database");
    fetch_tests(db);
    stream_tests(db);
    close_all_tests(db);
    MsiCloseHandle(db);
    open_tests();
    leak_tests();
    RegDeleteKeyExW(HKEY_LOCAL_MACHINE, KEY, KEY_WOW64_64KEY, 0);
    printf("failures %d\n", failures);
    return failures != 0;
}
