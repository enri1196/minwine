// level: crt
// link: msi
//
// M11, installer slice 3c (D921, D923, D924): msi.dll's read-only database
// API on the case's package.msi, which `cargo test -p msi-package fixtures`
// builds (Property, Feature, Component, FeatureComponents and Binary
// tables; a 70000-byte and a 3-byte stream; summary information).
//
//   open.*     MsiOpenDatabase W and A, read-only; a missing file, NULL
//              pointers, the database state
//   view.*     a view prepared, executed and fetched: constants, ? markers,
//              ORDER BY, a two-table join, DISTINCT, IS NULL, bad queries,
//              the execute/close rule
//   temp.*     temporary rows (D1197): ALTER TABLE HOLD, MsiViewModify with
//              MSIMODIFY_INSERT_TEMPORARY on a view not executed, a key the
//              table has, the row seen by a query and gone when the file is
//              opened again. Windows does this for the database of a running
//              install; that a database opened read-only takes it is minwine's
//   cols.*     MsiViewGetColumnInfo's names and type texts
//   record.*   records made here: counts, nulls, integers, strings and the
//              ERROR_MORE_DATA protocol, W and A
//   stream.*   a Binary row's stream, its size and its bytes read in parts
//   keys.*     MsiDatabaseGetPrimaryKeys, MsiDatabaseIsTablePersistent
//   summary.*  summary information from the database and from the path
//   handles.*  a view outliving its database's handle, bad handles
//
// "check" lines are Learn's rules (or D923's SQL form, which is
// Microsoft's); "observe" lines print what D924 marks inferred, or what
// minwine answers differently by design (writes), without failing. No
// addresses or paths are printed.
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <msidefs.h>
#include <stdio.h>
#include <string.h>

// Summary information property ids (Learn, "Summary Information Stream
// Property Set"), should msidefs.h lack them.
#ifndef PID_TITLE
#define PID_TITLE 2
#define PID_SUBJECT 3
#define PID_AUTHOR 4
#define PID_TEMPLATE 7
#define PID_REVNUMBER 9
#define PID_CREATE_DTM 12
#define PID_PAGECOUNT 14
#define PID_WORDCOUNT 15
#endif

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static void observe(const char *what, long value) {
    printf("observe %s %ld\n", what, value);
}

static const WCHAR *const PACKAGE = L"package.msi";

// The persistence modes as the W functions take them (msiquery.h defines
// them as LPCTSTR).
#define READONLY_W ((LPCWSTR)0)
#define TRANSACT_W ((LPCWSTR)1)

/// Field `i` of `rec` as text, or "<error>".
static const WCHAR *text(MSIHANDLE rec, UINT i) {
    static WCHAR buf[256];
    DWORD n = 256;
    if (MsiRecordGetStringW(rec, i, buf, &n) != ERROR_SUCCESS)
        wcscpy(buf, L"<error>");
    return buf;
}

/// Open, execute with `params` (0 for none) and fetch one record, or 0.
static MSIHANDLE one_row(MSIHANDLE db, const WCHAR *sql, MSIHANDLE params, MSIHANDLE *view) {
    MSIHANDLE v = 0, rec = 0;
    if (MsiDatabaseOpenViewW(db, sql, &v) != ERROR_SUCCESS)
        return 0;
    if (MsiViewExecute(v, params) != ERROR_SUCCESS || MsiViewFetch(v, &rec) != ERROR_SUCCESS) {
        MsiCloseHandle(v);
        return 0;
    }
    if (view)
        *view = v;
    else
        MsiCloseHandle(v);
    return rec;
}

static MSIHANDLE open_tests(void) {
    MSIHANDLE db = 0, other = 0;
    check(MsiOpenDatabaseW(PACKAGE, READONLY_W, &db) == ERROR_SUCCESS && db != 0, "open.w");
    check(MsiOpenDatabaseA("package.msi", (LPCSTR)MSIDBOPEN_READONLY, &other) == ERROR_SUCCESS && other != 0,
          "open.a");
    check(other != db, "open.distinct-handles");
    MsiCloseHandle(other);
    check(MsiGetDatabaseState(db) == MSIDBSTATE_READ, "open.state-read");
    check(MsiOpenDatabaseW(PACKAGE, READONLY_W, NULL) == ERROR_INVALID_PARAMETER, "open.null-out");
    other = 0;
    observe("open.missing-file", (long)MsiOpenDatabaseW(L"missing.msi", READONLY_W, &other));
    // Writes are not slice 3c's (D924): Windows opens these.
    other = 0;
    UINT r = MsiOpenDatabaseW(PACKAGE, TRANSACT_W, &other);
    observe("open.transact", (long)r);
    if (r == ERROR_SUCCESS)
        MsiCloseHandle(other);
    return db;
}

static void view_tests(MSIHANDLE db) {
    MSIHANDLE v = 0, rec = 0;
    rec = one_row(db, L"SELECT `Value` FROM `Property` WHERE `Property` = 'ProductName'", 0, &v);
    check(rec && wcscmp(text(rec, 1), L"Fixture App") == 0, "view.constant");
    MsiCloseHandle(rec);
    // Learn: with no row left the handle is 0, also over an old one.
    rec = 0x1234;
    check(MsiViewFetch(v, &rec) == ERROR_NO_MORE_ITEMS && rec == 0, "view.no-more-items");
    MsiCloseHandle(v);

    v = 0;
    check(MsiDatabaseOpenViewW(db, L"SELECT * FROM `Feature`", &v) == ERROR_SUCCESS, "view.open");
    check(MsiViewFetch(v, &rec) == ERROR_FUNCTION_FAILED, "view.fetch-before-execute");
    MsiCloseHandle(v);

    MSIHANDLE params = MsiCreateRecord(1);
    MsiRecordSetStringW(params, 1, L"Accent");
    rec = one_row(db, L"select Value from Property where Property = ?", params, NULL);
    check(rec && wcscmp(text(rec, 1), L"Caf\x00e9") == 0, "view.marker-string-utf16");
    MsiCloseHandle(rec);

    MsiRecordSetInteger(params, 1, 1);
    v = 0;
    check(MsiDatabaseOpenViewW(db, L"SELECT `Feature`, `Level` FROM `Feature` WHERE `Level` > ? ORDER BY `Level`",
                               &v) == ERROR_SUCCESS &&
              MsiViewExecute(v, params) == ERROR_SUCCESS,
          "view.order-open");
    MSIHANDLE a = 0, b = 0, c = 0;
    UINT ra = MsiViewFetch(v, &a), rb = MsiViewFetch(v, &b), rc = MsiViewFetch(v, &c);
    check(ra == 0 && rb == 0 && rc == ERROR_NO_MORE_ITEMS, "view.order-count");
    check(ra == 0 && wcscmp(text(a, 1), L"Docs") == 0 && MsiRecordGetInteger(a, 2) == 3, "view.order-first");
    check(rb == 0 && wcscmp(text(b, 1), L"Tools") == 0 && MsiRecordGetInteger(b, 2) == 200, "view.order-second");
    MsiCloseHandle(a);
    MsiCloseHandle(b);
    // Fetched to the end, the view executes again without closing.
    MsiRecordSetInteger(params, 1, 100);
    check(MsiViewExecute(v, params) == ERROR_SUCCESS && MsiViewFetch(v, &a) == ERROR_SUCCESS &&
              MsiRecordGetInteger(a, 2) == 200,
          "view.execute-again");
    MsiCloseHandle(a);
    MsiCloseHandle(v);
    MsiCloseHandle(params);

    v = 0;
    check(MsiDatabaseOpenViewW(db,
                               L"SELECT `FeatureComponents`.`Component_`, `Directory_` FROM `FeatureComponents`, "
                               L"`Component` WHERE `FeatureComponents`.`Component_` = `Component`.`Component` "
                               L"AND `Feature_` = 'Tools'",
                               &v) == ERROR_SUCCESS &&
              MsiViewExecute(v, 0) == ERROR_SUCCESS,
          "view.join-open");
    int cli = 0, core = 0, rows = 0;
    while (MsiViewFetch(v, &rec) == ERROR_SUCCESS) {
        rows++;
        if (wcscmp(text(rec, 2), L"INSTALLDIR") == 0) {
            cli += wcscmp(text(rec, 1), L"Cli") == 0;
            core += wcscmp(text(rec, 1), L"Core") == 0;
        }
        MsiCloseHandle(rec);
    }
    check(rows == 2 && cli == 1 && core == 1, "view.join-rows");
    MsiCloseHandle(v);

    v = 0;
    rows = 0;
    if (MsiDatabaseOpenViewW(db, L"SELECT DISTINCT `Feature_` FROM `FeatureComponents`", &v) == ERROR_SUCCESS &&
        MsiViewExecute(v, 0) == ERROR_SUCCESS)
        while (MsiViewFetch(v, &rec) == ERROR_SUCCESS) {
            rows++;
            MsiCloseHandle(rec);
        }
    check(rows == 3, "view.distinct");
    MsiCloseHandle(v);

    rec = one_row(db, L"SELECT `Feature` FROM `Feature` WHERE `Title` IS NULL", 0, NULL);
    check(rec && wcscmp(text(rec, 1), L"Tools") == 0, "view.is-null");
    MsiCloseHandle(rec);

    v = 0;
    check(MsiDatabaseOpenViewW(db, L"SELECT * FROM `Nope`", &v) == ERROR_BAD_QUERY_SYNTAX, "view.missing-table");
    check(MsiDatabaseOpenViewW(db, L"SELEKT * FROM `Feature`", &v) == ERROR_BAD_QUERY_SYNTAX, "view.bad-syntax");
    check(MsiDatabaseOpenViewW(db, NULL, &v) == ERROR_INVALID_PARAMETER, "view.null-sql");
    observe("view.string-ordered",
            (long)MsiDatabaseOpenViewW(db, L"SELECT * FROM `Feature` WHERE `Title` < 'x'", &v));
    // Writes are not slice 3c's (D924): Windows prepares this.
    UINT r = MsiDatabaseOpenViewW(db, L"DELETE FROM `Property`", &v);
    observe("view.delete", (long)r);
    if (r == ERROR_SUCCESS)
        MsiCloseHandle(v);

    v = 0;
    if (MsiDatabaseOpenViewA(db, "SELECT `Feature` FROM `Feature`", &v) == ERROR_SUCCESS &&
        MsiViewExecute(v, 0) == ERROR_SUCCESS && MsiViewFetch(v, &rec) == ERROR_SUCCESS) {
        // Mid-result: Learn says to close before executing again.
        observe("view.execute-mid-result", (long)MsiViewExecute(v, 0));
        MsiCloseHandle(rec);
        check(MsiViewClose(v) == ERROR_SUCCESS && MsiViewExecute(v, 0) == ERROR_SUCCESS, "view.close-then-execute");
    } else
        check(0, "view.open-a");
    MsiCloseHandle(v);
}

static void temporary_tests(void) {
    MSIHANDLE db = 0, v = 0, rec = 0;
    MsiOpenDatabaseW(PACKAGE, READONLY_W, &db);
    check(MsiDatabaseOpenViewA(db, "ALTER TABLE `Property` HOLD", &v) == ERROR_SUCCESS, "temp.hold-open");
    check(MsiViewExecute(v, 0) == ERROR_SUCCESS, "temp.hold");
    MsiCloseHandle(v);

    v = 0;
    MsiDatabaseOpenViewA(db, "SELECT * FROM `Property`", &v);
    MSIHANDLE row = MsiCreateRecord(2);
    MsiRecordSetStringW(row, 1, L"Temporary");
    MsiRecordSetStringW(row, 2, L"here");
    check(MsiViewModify(v, MSIMODIFY_INSERT_TEMPORARY, row) == ERROR_SUCCESS, "temp.insert");
    check(MsiViewModify(v, MSIMODIFY_INSERT_TEMPORARY, row) == ERROR_FUNCTION_FAILED, "temp.same-key");
    check(MsiViewModify(v, MSIMODIFY_INSERT_TEMPORARY, 0) == ERROR_INVALID_HANDLE, "temp.no-record");
    check(MsiViewModify(row, MSIMODIFY_INSERT_TEMPORARY, row) == ERROR_INVALID_HANDLE, "temp.not-a-view");
    // Windows writes the database here, when it is open for that.
    MsiRecordSetStringW(row, 1, L"Persistent");
    observe("temp.insert-persistent", (long)MsiViewModify(v, MSIMODIFY_INSERT, row));
    observe("temp.last-error-record", (long)(MsiGetLastErrorRecord() != 0));
    MsiCloseHandle(row);
    MsiCloseHandle(v);

    const WCHAR *query = L"SELECT `Value` FROM `Property` WHERE `Property` = 'Temporary'";
    rec = one_row(db, query, 0, NULL);
    check(rec && wcscmp(text(rec, 1), L"here") == 0, "temp.selected");
    MsiCloseHandle(rec);
    MsiCloseHandle(db);
    MsiOpenDatabaseW(PACKAGE, READONLY_W, &db);
    check(one_row(db, query, 0, NULL) == 0, "temp.gone-when-opened-again");
    MsiCloseHandle(db);
}

static void column_tests(MSIHANDLE db) {
    MSIHANDLE v = 0, names = 0, types = 0;
    MsiDatabaseOpenViewW(db, L"SELECT * FROM `Feature`", &v);
    check(MsiViewGetColumnInfo(v, MSICOLINFO_NAMES, &names) == ERROR_SUCCESS &&
              MsiRecordGetFieldCount(names) == 6,
          "cols.names-count");
    check(wcscmp(text(names, 1), L"Feature") == 0 && wcscmp(text(names, 2), L"Feature_Parent") == 0 &&
              wcscmp(text(names, 6), L"Attributes") == 0,
          "cols.names");
    check(MsiViewGetColumnInfo(v, MSICOLINFO_TYPES, &types) == ERROR_SUCCESS, "cols.types");
    check(wcscmp(text(types, 1), L"s38") == 0 && wcscmp(text(types, 2), L"S38") == 0 &&
              wcscmp(text(types, 3), L"L64") == 0 && wcscmp(text(types, 4), L"I2") == 0 &&
              wcscmp(text(types, 5), L"i2") == 0,
          "cols.type-texts");
    MsiCloseHandle(names);
    MsiCloseHandle(types);
    MsiCloseHandle(v);
}

static void record_tests(void) {
    MSIHANDLE r = MsiCreateRecord(3);
    check(r != 0 && MsiRecordGetFieldCount(r) == 3, "record.count");
    check(MsiRecordIsNull(r, 1) && MsiRecordIsNull(r, 9), "record.null-and-past-count");
    check(MsiRecordGetInteger(r, 1) == MSI_NULL_INTEGER, "record.null-integer");
    check(MsiRecordSetInteger(r, 1, 42) == ERROR_SUCCESS && MsiRecordGetInteger(r, 1) == 42, "record.integer");
    check(MsiRecordDataSize(r, 1) == sizeof(int), "record.integer-size");
    check(wcscmp(text(r, 1), L"42") == 0, "record.integer-as-text");
    check(MsiRecordSetInteger(r, 4, 1) == ERROR_INVALID_PARAMETER, "record.set-past-count");
    check(MsiRecordSetStringW(r, 2, L"17") == ERROR_SUCCESS && MsiRecordGetInteger(r, 2) == 17,
          "record.string-as-integer");
    MsiRecordSetStringW(r, 3, L"hello");
    check(MsiRecordDataSize(r, 3) == 5, "record.string-size");

    WCHAR w[8] = L"";
    DWORD n = 0;
    check(MsiRecordGetStringW(r, 3, w, &n) == ERROR_MORE_DATA && n == 5, "record.size-query");
    n = 6;
    check(MsiRecordGetStringW(r, 3, w, &n) == ERROR_SUCCESS && n == 5 && wcscmp(w, L"hello") == 0, "record.exact-room");
    n = 3;
    check(MsiRecordGetStringW(r, 3, w, &n) == ERROR_MORE_DATA && n == 5, "record.short-room");
    char a[8] = "";
    n = 8;
    check(MsiRecordGetStringA(r, 3, a, &n) == ERROR_SUCCESS && n == 5 && strcmp(a, "hello") == 0, "record.ansi");
    check(MsiRecordSetStringA(r, 2, "-9") == ERROR_SUCCESS && MsiRecordGetInteger(r, 2) == -9, "record.ansi-set");
    n = 8;
    check(MsiRecordGetStringW(r, 1, w, NULL) == ERROR_INVALID_PARAMETER, "record.null-count");

    check(MsiRecordClearData(r) == ERROR_SUCCESS && MsiRecordIsNull(r, 1) && MsiRecordIsNull(r, 3),
          "record.clear");
    n = 8;
    check(MsiRecordGetStringW(r, 1, w, &n) == ERROR_SUCCESS && n == 0 && w[0] == 0, "record.null-as-empty");
    MsiCloseHandle(r);
    check(MsiRecordGetFieldCount(r) == (UINT)-1, "record.closed-count");
    check(MsiRecordSetInteger(r, 1, 1) == ERROR_INVALID_HANDLE, "record.closed-set");
    observe("record.too-many-fields", (long)(MsiCreateRecord(65536) != 0));
}

static void stream_tests(MSIHANDLE db) {
    MSIHANDLE rec = one_row(db, L"SELECT `Name`, `Data` FROM `Binary` WHERE `Name` = 'Blob'", 0, NULL);
    check(rec != 0, "stream.row");
    if (!rec)
        return;
    check(MsiRecordDataSize(rec, 2) == 70000, "stream.size");
    DWORD n = 0;
    check(MsiRecordReadStream(rec, 2, NULL, &n) == ERROR_SUCCESS && n == 70000, "stream.size-query");
    static char buf[70000];
    DWORD done = 0, parts = 0;
    for (;;) {
        n = 30000;
        if (MsiRecordReadStream(rec, 2, buf + done, &n) != ERROR_SUCCESS || n == 0)
            break;
        done += n;
        parts++;
    }
    int same = done == 70000;
    for (DWORD i = 0; same && i < done; i++)
        same = (unsigned char)buf[i] == (unsigned char)(i * 7 % 251);
    check(same && parts == 3, "stream.bytes-in-parts");
    n = 4;
    check(MsiRecordReadStream(rec, 2, buf, &n) == ERROR_SUCCESS && n == 0, "stream.at-end");
    WCHAR w[8];
    n = 8;
    observe("stream.as-string", (long)MsiRecordGetStringW(rec, 2, w, &n));
    n = 4;
    observe("stream.not-a-stream", (long)MsiRecordReadStream(rec, 1, buf, &n));
    MsiCloseHandle(rec);

    rec = one_row(db, L"SELECT `Data` FROM `Binary` WHERE `Name` = 'Tiny'", 0, NULL);
    n = 8;
    check(rec && MsiRecordReadStream(rec, 1, buf, &n) == ERROR_SUCCESS && n == 3 && memcmp(buf, "abc", 3) == 0,
          "stream.tiny");
    MsiCloseHandle(rec);
}

static void key_tests(MSIHANDLE db) {
    MSIHANDLE keys = 0;
    check(MsiDatabaseGetPrimaryKeysW(db, L"FeatureComponents", &keys) == ERROR_SUCCESS &&
              MsiRecordGetFieldCount(keys) == 2,
          "keys.count");
    check(wcscmp(text(keys, 0), L"FeatureComponents") == 0 && wcscmp(text(keys, 1), L"Feature_") == 0 &&
              wcscmp(text(keys, 2), L"Component_") == 0,
          "keys.names");
    MsiCloseHandle(keys);
    check(MsiDatabaseGetPrimaryKeysA(db, "Property", &keys) == ERROR_SUCCESS && MsiRecordGetFieldCount(keys) == 1,
          "keys.ansi");
    MsiCloseHandle(keys);
    check(MsiDatabaseGetPrimaryKeysW(db, L"Nope", &keys) == ERROR_INVALID_TABLE, "keys.missing-table");
    check(MsiDatabaseIsTablePersistentW(db, L"Feature") == MSICONDITION_TRUE, "keys.persistent");
    check(MsiDatabaseIsTablePersistentA(db, "Nope") == MSICONDITION_NONE, "keys.persistent-none");
}

static void summary_tests(MSIHANDLE db) {
    MSIHANDLE si = 0;
    check(MsiGetSummaryInformationW(db, NULL, 0, &si) == ERROR_SUCCESS && si != 0, "summary.open");
    UINT count = 0, type = 0;
    INT ival = 0;
    FILETIME ft = {0, 0};
    WCHAR w[64];
    DWORD n = 64;
    check(MsiSummaryInfoGetPropertyCount(si, &count) == ERROR_SUCCESS && count > 0, "summary.count");
    check(MsiSummaryInfoGetPropertyW(si, PID_TITLE, &type, &ival, &ft, w, &n) == ERROR_SUCCESS && type == VT_LPSTR &&
              n == 21 && wcscmp(w, L"Installation Database") == 0,
          "summary.title");
    n = 64;
    check(MsiSummaryInfoGetPropertyW(si, PID_TEMPLATE, &type, &ival, &ft, w, &n) == ERROR_SUCCESS &&
              wcscmp(w, L"x64;1033") == 0,
          "summary.template");
    check(MsiSummaryInfoGetPropertyW(si, PID_PAGECOUNT, &type, &ival, &ft, NULL, NULL) == ERROR_SUCCESS &&
              type == VT_I4 && ival == 500,
          "summary.page-count");
    check(MsiSummaryInfoGetPropertyW(si, PID_WORDCOUNT, &type, &ival, &ft, NULL, NULL) == ERROR_SUCCESS &&
              type == VT_I4 && ival == 2,
          "summary.word-count");
    ULONGLONG want = (1700000000ULL + 11644473600ULL) * 10000000ULL;
    check(MsiSummaryInfoGetPropertyW(si, PID_CREATE_DTM, &type, &ival, &ft, NULL, NULL) == ERROR_SUCCESS &&
              type == VT_FILETIME && ((ULONGLONG)ft.dwHighDateTime << 32 | ft.dwLowDateTime) == want,
          "summary.create-time");
    check(MsiSummaryInfoGetPropertyW(si, PID_REVNUMBER, &type, &ival, &ft, NULL, NULL) == ERROR_SUCCESS &&
              type == VT_EMPTY,
          "summary.absent-empty");
    n = 4;
    check(MsiSummaryInfoGetPropertyW(si, PID_TITLE, &type, &ival, &ft, w, &n) == ERROR_MORE_DATA && n == 21,
          "summary.short-room");
    char a[64];
    n = 64;
    check(MsiSummaryInfoGetPropertyA(si, PID_AUTHOR, &type, &ival, &ft, a, &n) == ERROR_SUCCESS &&
              strcmp(a, "minwine") == 0,
          "summary.ansi");
    observe("summary.pid-past-19", (long)MsiSummaryInfoGetPropertyW(si, 20, &type, &ival, &ft, NULL, NULL));
    MsiCloseHandle(si);

    si = 0;
    check(MsiGetSummaryInformationW(0, PACKAGE, 0, &si) == ERROR_SUCCESS && si != 0, "summary.by-path");
    n = 64;
    check(MsiSummaryInfoGetPropertyW(si, PID_SUBJECT, &type, &ival, &ft, w, &n) == ERROR_SUCCESS &&
              wcscmp(w, L"minwine fixture") == 0,
          "summary.by-path-subject");
    MsiCloseHandle(si);
    check(MsiGetSummaryInformationW(db, NULL, 0, NULL) == ERROR_INVALID_PARAMETER, "summary.null-out");
}

static void handle_tests(void) {
    MSIHANDLE db = 0, v = 0, rec = 0;
    MsiOpenDatabaseW(PACKAGE, READONLY_W, &db);
    WCHAR path[8];
    DWORD room = 8;
    check(MsiGetTargetPathW(db, L"TARGETDIR", path, &room) == ERROR_INVALID_HANDLE, "handles.not-a-session");
    MsiDatabaseOpenViewW(db, L"SELECT `Property` FROM `Property`", &v);
    MsiViewExecute(v, 0);
    check(MsiCloseHandle(db) == ERROR_SUCCESS, "handles.close-database");
    check(MsiViewFetch(v, &rec) == ERROR_SUCCESS && rec != 0, "handles.view-outlives-database");
    MsiCloseHandle(rec);
    check(MsiCloseHandle(v) == ERROR_SUCCESS, "handles.close-view");
    check(MsiCloseHandle(v) == ERROR_INVALID_HANDLE, "handles.close-twice");
    check(MsiDatabaseOpenViewW(db, L"SELECT * FROM `Feature`", &v) == ERROR_INVALID_HANDLE, "handles.closed-database");
    observe("handles.close-zero", (long)MsiCloseHandle(0));
}

int main(void) {
    MSIHANDLE db = open_tests();
    if (db) {
        view_tests(db);
        column_tests(db);
        stream_tests(db);
        key_tests(db);
        summary_tests(db);
        MsiCloseHandle(db);
    }
    temporary_tests();
    record_tests();
    handle_tests();
    printf("failures %d\n", failures);
    return failures ? 1 : 0;
}
