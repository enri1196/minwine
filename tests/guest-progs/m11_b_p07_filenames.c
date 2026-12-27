// level: crt
//
// M11, D1304: the names of a file (FindFirstFileName, FindNextFileName), short
// names, the bandwidth of a file, and the ReplaceFile without a letter. That
// the names begin at the volume's root, the short buffer and the last name are
// Learn's; the order, and what files without short names answer, are inferred
// (D1304). On Windows (run 52106714478, D1416) the program crashed in the call
// without a length, which is gone: what followed it is not confirmed there.
#include "m11_b_p07.h"

typedef HANDLE(WINAPI *First)(LPCWSTR, DWORD, LPDWORD, PWSTR);
typedef BOOL(WINAPI *Next)(HANDLE, LPDWORD, PWSTR);
typedef BOOL(WINAPI *Enabled)(HANDLE, BOOL *);
typedef BOOL(WINAPI *Replace)(LPCWSTR, LPCWSTR, LPCWSTR, DWORD, LPVOID, LPVOID);

static void links(void) {
    PROC(First, FindFirstFileNameW);
    PROC(Next, FindNextFileNameW);
    wchar_t want[3][MAX_PATH], got[MAX_PATH];
    int seen[3] = {0};
    CreateDirectoryW(L"deep", NULL);
    spill(L"One", "1", 1);
    spill(L"alone", "1", 1);
    DOES(CreateHardLinkW(L"deep\\two", L"One", NULL));
    DOES(CreateHardLinkW(L"three", L"One", NULL));
    // Each name from the root of the volume: without `C:`, and with the long
    // names of the folders, which the path of the temporary folder may not have.
    static const wchar_t *const names[] = {L"One", L"deep\\two", L"three", L"alone"};
    wchar_t alone[MAX_PATH];
    for (int i = 0; i < 4; i++) {
        GetFullPathNameW(names[i], MAX_PATH, got, NULL);
        DOES(GetLongPathNameW(got, i < 3 ? want[i] : alone, MAX_PATH));
    }
    DWORD n = 2;
    BAD(p_FindFirstFileNameW(L"alone", 0, &n, got), ERROR_MORE_DATA);
    SAME(n, wcslen(alone + 2) + 1);
    n = 0;
    BAD(p_FindFirstFileNameW(L"alone", 0, &n, NULL), ERROR_MORE_DATA);
    HANDLE h = p_FindFirstFileNameW(L"alone", 0, &n, got);
    check("the one name of a file", h != INVALID_HANDLE_VALUE && !wcscmp(wcsrchr(got, L'\\'), L"\\alone") && got[0] == L'\\');
    n = MAX_PATH;
    FAILS(p_FindNextFileNameW(h, &n, got), ERROR_HANDLE_EOF);
    DOES(FindClose(h));

    n = MAX_PATH;
    h = p_FindFirstFileNameW(L"deep\\two", 0, &n, got);
    check("the names of a file", h != INVALID_HANDLE_VALUE);
    observe("the name asked by is first", !_wcsicmp(got, want[1] + 2));
    int count = 0;
    BOOL more = h != INVALID_HANDLE_VALUE;
    while (more && count < 9) {
        observe("the length counts the NUL", n == wcslen(got) + 1);
        for (int i = 0; i < 3; i++) seen[i] += !_wcsicmp(got, want[i] + 2);
        count++;
        if (count == 1) {
            // A short buffer does not lose the name.
            n = 1;
            FAILS(p_FindNextFileNameW(h, &n, got), ERROR_MORE_DATA);
            check("the length it takes", n > 1 && n < MAX_PATH);
        } else {
            n = MAX_PATH;
        }
        more = p_FindNextFileNameW(h, &n, got);
    }
    SAME(GetLastError(), ERROR_HANDLE_EOF);
    check("each of the three names once", count == 3 && seen[0] == 1 && seen[1] == 1 && seen[2] == 1);
    DOES(FindClose(h));
    n = MAX_PATH;
    BAD(p_FindFirstFileNameW(L"none", 0, &n, got), ERROR_FILE_NOT_FOUND);
    BAD(p_FindFirstFileNameW(L"One", 1, &n, got), ERROR_INVALID_PARAMETER);
}

static void short_names(void) {
    PROC(Enabled, AreShortNamesEnabled);
    HANDLE h = CreateFileW(L"alone", GENERIC_ALL, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    HANDLE r = CreateFileW(L"alone", GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    BOOL on = 7, legal = 7, spaces = 7;
    DOES(p_AreShortNamesEnabled(h, &on));
    observe("short names are enabled", on);
    check("a BOOL", on == FALSE || on == TRUE);
    FAILS(p_AreShortNamesEnabled(h, NULL), ERROR_INVALID_PARAMETER);
    FAILS(p_AreShortNamesEnabled((HANDLE)0x7ff0, &on), ERROR_INVALID_HANDLE);
    DOES(SetFileShortNameW(h, L""));
    DOES(SetFileShortNameA(h, ""));
    FAILS(SetFileShortNameW(h, L"much too long.name"), ERROR_INVALID_PARAMETER);
    FAILS(SetFileShortNameW(h, NULL), ERROR_INVALID_PARAMETER);
    if (!on) {
        FAILS(SetFileShortNameW(h, L"ALONE~1.X"), 305 /* ERROR_SHORT_NAMES_NOT_ENABLED_ON_VOLUME */);
        FAILS(SetFileShortNameA(h, "ALONE~1.X"), 305);
    }
    FAILS(SetFileShortNameW(r, L"ALONE~1.X"), ERROR_ACCESS_DENIED);

    char oem[16];
    memset(oem, 'x', sizeof oem);
    DOES(CheckNameLegalDOS8Dot3W(L"Read me.txt", oem, sizeof oem, &spaces, &legal));
    check("an 8.3 name with a space", legal && spaces == TRUE && !strcmp(oem, "READ ME.TXT"));
    DOES(CheckNameLegalDOS8Dot3A("setup.exe", oem, sizeof oem, &spaces, &legal));
    check("one without", legal && spaces == FALSE && !strcmp(oem, "SETUP.EXE"));
    DOES(CheckNameLegalDOS8Dot3W(L"longer than that.txt", NULL, 0, NULL, &legal));
    check("no 8.3 name", !legal);
    DOES(CheckNameLegalDOS8Dot3A("a.b.c", NULL, 0, NULL, &legal));
    check("two dots", !legal);
    FAILS(CheckNameLegalDOS8Dot3W(L"a", NULL, 5, NULL, &legal), ERROR_INVALID_PARAMETER);
    FAILS(CheckNameLegalDOS8Dot3W(NULL, NULL, 0, NULL, &legal), ERROR_INVALID_PARAMETER);

    DWORD a, b, c, d;
    BOOL e;
    observe("a bandwidth", GetFileBandwidthReservation(h, &a, &b, &e, &c, &d));
    observe("its error", GetLastError());
    observe("a reservation", SetFileBandwidthReservation(h, 1000, 65536, FALSE, &c, &d));
    observe("its error", GetLastError());
    FAILS(GetFileBandwidthReservation((HANDLE)0x7ff0, &a, &b, &e, &c, &d), ERROR_INVALID_HANDLE);
    FAILS(SetFileBandwidthReservation((HANDLE)0x7ff0, 1000, 65536, FALSE, &c, &d), ERROR_INVALID_HANDLE);
    CloseHandle(h);
    CloseHandle(r);
}

int main(void) {
    enter(L"filenames");
    links();
    short_names();
    PROC(Replace, ReplaceFile);
    char c = 0;
    spill(L"old", "o", 1);
    spill(L"new", "n", 1);
    DOES(p_ReplaceFile(L"old", L"new", L"kept", 0, NULL, NULL));
    check("the file is replaced", slurp(L"old", &c, 1) == 1 && c == 'n' && GetFileAttributesW(L"new") == INVALID_FILE_ATTRIBUTES);
    check("and kept", slurp(L"kept", &c, 1) == 1 && c == 'o');
    return leave();
}
