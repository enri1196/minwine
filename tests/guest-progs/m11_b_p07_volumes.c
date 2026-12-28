// level: crt
// link: shell32
//
// M11, D1304: the volumes' names, mounted folders and labels. What the
// functions do is Learn's; who may do it (an administrator) follows from
// Learn's pages on disk management; the error codes but ERROR_DIR_NOT_EMPTY,
// ERROR_MORE_DATA and the end of a search are inferred (D1304). Windows (run
// 52106714478, D1416) confirmed the search of volumes, then the program crashed
// where it closed a search that was none; `roots` is what its probe
// m11_waves_open_probe had. The rest is not confirmed.
//
// Mounted folders and labels take an administrator: the program starts itself
// once more with the verb `runas` for them. The label it changes is put back.
#include "m11_b_p07.h"
#include <shellapi.h>

static wchar_t c_guid[60], z_guid[60], old_label[40], mnt[MAX_PATH + 48];
static int labelled;

static int guid_path(const wchar_t *p) {
    return wcslen(p) == 49 && !wcsncmp(p, L"\\\\?\\Volume{", 11) && !wcscmp(p + 47, L"}\\");
}
static int in_list(const wchar_t *list, const wchar_t *name) {
    for (; *list; list += wcslen(list) + 1)
        if (!_wcsicmp(list, name)) return 1;
    return 0;
}

static BOOL is_elevated(void) {
    HANDLE t;
    TOKEN_ELEVATION e = {0};
    DWORD n;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    GetTokenInformation(t, TokenElevation, &e, sizeof e, &n);
    CloseHandle(t);
    return e.TokenIsElevated != 0;
}

static void find(void) {
    wchar_t w[60], short_one[49];
    char a[60];
    int count = 1, c = 0;
    HANDLE h = FindFirstVolumeW(w, 60);
    check("a first volume", h != INVALID_HANDLE_VALUE && guid_path(w));
    c = !wcscmp(w, c_guid);
    FAILS(FindNextVolumeW(h, short_one, 49), ERROR_FILENAME_EXCED_RANGE);
    while (FindNextVolumeW(h, w, 50)) {
        count++;
        c |= !wcscmp(w, c_guid);
        check("another volume", guid_path(w));
        check("it has a drive type", GetDriveTypeW(w) > DRIVE_NO_ROOT_DIR);
    }
    SAME(GetLastError(), ERROR_NO_MORE_FILES);
    check("C:'s is one of them", c);
    DOES(FindVolumeClose(h));
    BAD(FindFirstVolumeW(short_one, 49), ERROR_FILENAME_EXCED_RANGE);
    h = FindFirstVolumeA(a, 60);
    check("a first volume, ANSI", h != INVALID_HANDLE_VALUE && strlen(a) == 49);
    int again = 1;
    while (FindNextVolumeA(h, a, 60)) again++;
    check("as many", again == count);
    FindVolumeClose(h);
    BAD(FindFirstVolumeA(a, 20), ERROR_FILENAME_EXCED_RANGE);
}

// The names a volume's root has, and what is told of the others.
static void roots(void) {
    static const struct {
        const wchar_t *path;
        DWORD error, type; // of GetVolumeInformation; GetDriveType's answer
    } of[] = {{L"C:\\", 0, DRIVE_FIXED},
              {L"C:/", 0, DRIVE_FIXED},
              {L"\\\\?\\C:\\", 0, DRIVE_FIXED},
              {L"\\\\.\\C:\\", 0, DRIVE_FIXED},
              {L"C:\\windows\\", ERROR_DIR_NOT_ROOT, DRIVE_FIXED},
              {L"\\\\?\\C:\\windows\\", ERROR_DIR_NOT_ROOT, DRIVE_FIXED},
              {L"C:", ERROR_INVALID_NAME, DRIVE_FIXED},
              {L"C:\\windows", ERROR_INVALID_NAME, DRIVE_NO_ROOT_DIR},
              {L"\\\\?\\C:", ERROR_INVALID_NAME, DRIVE_NO_ROOT_DIR},
              {L"\\\\?\\c:/", ERROR_INVALID_NAME, DRIVE_NO_ROOT_DIR},
              {L"C:\\no folder\\", ERROR_FILE_NOT_FOUND, DRIVE_NO_ROOT_DIR},
              {L"", ERROR_PATH_NOT_FOUND, DRIVE_NO_ROOT_DIR}};
    wchar_t w[8];
    for (int i = 0; i < (int)(sizeof of / sizeof *of); i++) {
        SetLastError(0);
        BOOL got = GetVolumeInformationW(of[i].path, NULL, 0, NULL, NULL, NULL, NULL, 0);
        DWORD error = GetLastError();
        if (got != !of[i].error || error != of[i].error || GetDriveTypeW(of[i].path) != of[i].type) {
            printf("%ls: %d, error %lu, type %u: ", of[i].path, got, error, GetDriveTypeW(of[i].path));
            check("a root", 0);
        }
    }
    FAILS(GetVolumePathNameW(L"C:\\windows", w, 0), ERROR_INVALID_PARAMETER);
    FAILS(GetVolumePathNameW(L"C:\\windows", w, 1), ERROR_FILENAME_EXCED_RANGE);
    FAILS(GetVolumePathNameW(L"C:\\windows", w, 2), ERROR_FILENAME_EXCED_RANGE);
    DOES(GetVolumePathNameW(L"C:\\windows", w, 4));
    check("the root of a folder", !wcscmp(w, L"C:\\"));
    FAILS(GetVolumePathNameW(L"", w, 8), ERROR_INVALID_NAME);
}

static void names(void) {
    wchar_t w[300], path[400];
    char a[300], narrow[60];
    DWORD n = 0, m = 0;
    DOES(GetVolumeNameForVolumeMountPointA("C:\\", a, 60));
    WideCharToMultiByte(CP_ACP, 0, c_guid, -1, narrow, 60, NULL, NULL);
    check("the same name in ANSI", !strcmp(a, narrow));
    FAILS(GetVolumeNameForVolumeMountPointA("C:\\", a, 49), ERROR_FILENAME_EXCED_RANGE);
    FAILS(GetVolumeNameForVolumeMountPointA(NULL, a, 60), ERROR_INVALID_PARAMETER);
    DOES(GetVolumePathNamesForVolumeNameA(narrow, a, sizeof a, &n));
    check("C:'s paths in ANSI", n >= 5 && !memcmp(a, "C:\\", 4) && !a[n - 1] && !a[n - 2]);
    a[0] = 'x';
    FAILS(GetVolumePathNamesForVolumeNameA(narrow, a, 3, &m), ERROR_MORE_DATA);
    check("the room it takes", m == n && a[0] == 'x');

    // Files by a volume's name.
    spill(L"f", "x", 1);
    swprintf(path, 400, L"%ls%ls\\f", c_guid, here + 3);
    check("a file by its volume's name", slurp(path, a, 1) == 1);
    DOES(GetVolumePathNameW(path, w, 300));
    check("the path name is the volume's", !_wcsicmp(w, c_guid));
    DOES(GetVolumeInformationW(c_guid, NULL, 0, &n, NULL, NULL, NULL, 0));
    DOES(GetVolumeInformationW(L"C:\\", NULL, 0, &m, NULL, NULL, NULL, 0));
    SAME(n, m);

    typedef HRESULT(WINAPI *SpaceW)(LPCWSTR, DISK_SPACE_INFORMATION *);
    typedef HRESULT(WINAPI *SpaceA)(LPCSTR, DISK_SPACE_INFORMATION *);
    PROC(SpaceW, GetDiskSpaceInformationW);
    PROC(SpaceA, GetDiskSpaceInformationA);
    DISK_SPACE_INFORMATION s, t;
    ULARGE_INTEGER free_, total;
    memset(&s, 0xAA, sizeof s);
    SAME(p_GetDiskSpaceInformationW(L"C:\\", &s), S_OK);
    GetDiskFreeSpaceExW(L"C:\\", NULL, &total, &free_);
    ULONGLONG unit = (ULONGLONG)s.SectorsPerAllocationUnit * s.BytesPerSector;
    SAME(s.ActualTotalAllocationUnits * unit, total.QuadPart);
    check("less is available than there is", s.CallerAvailableAllocationUnits <= s.ActualAvailableAllocationUnits &&
                                                 s.ActualAvailableAllocationUnits < s.ActualTotalAllocationUnits);
    check("and some is used", s.UsedAllocationUnits && s.UsedAllocationUnits < s.ActualTotalAllocationUnits);
    SAME(p_GetDiskSpaceInformationA("C:\\", &t), S_OK);
    SAME(t.ActualTotalAllocationUnits, s.ActualTotalAllocationUnits);
    SAME(p_GetDiskSpaceInformationA(NULL, &t), S_OK);
    // Any directory will do (run 52280766861, typed/B26).
    SAME(p_GetDiskSpaceInformationW(L"C:\\Windows", &t), S_OK);
}

// What a standard user, or anybody, is refused.
static void refusals(void) {
    wchar_t w[60];
    FAILS(SetVolumeMountPointW(NULL, z_guid), ERROR_INVALID_PARAMETER);
    FAILS(SetVolumeMountPointW(mnt, L"C:\\"), ERROR_INVALID_NAME);
    FAILS(SetVolumeMountPointW(L"C:\\nowhere", z_guid), ERROR_INVALID_NAME);
    FAILS(DeleteVolumeMountPointW(L"C:"), ERROR_INVALID_NAME);
    FAILS(DeleteVolumeMountPointA(NULL), ERROR_INVALID_PARAMETER);
    BAD(FindFirstVolumeMountPointW(L"nothing", w, 60), ERROR_INVALID_NAME);
    BAD(FindFirstVolumeMountPointW(NULL, w, 60), ERROR_INVALID_PARAMETER);
    FAILS(SetVolumeLabelW(L"C:", L"x"), ERROR_INVALID_NAME);
    if (is_elevated()) return;
    FAILS(SetVolumeMountPointW(mnt, z_guid), ERROR_ACCESS_DENIED);
    FAILS(DeleteVolumeMountPointW(mnt), ERROR_ACCESS_DENIED);
    BAD(FindFirstVolumeMountPointW(c_guid, w, 60), ERROR_ACCESS_DENIED);
    FAILS(SetVolumeLabelW(L"C:\\", L"x"), ERROR_ACCESS_DENIED);
}

static void unlabel(void) {
    if (labelled) SetVolumeLabelW(L"C:\\", old_label[0] ? old_label : NULL);
}

static void labels(void) {
    wchar_t w[40], x[34];
    char a[40];
    GetVolumeInformationW(L"C:\\", old_label, 40, NULL, NULL, NULL, NULL, 0);
    labelled = 1;
    undo = unlabel;
    DOES(SetVolumeLabelW(L"C:\\", L"Games \xe8"));
    DOES(GetVolumeInformationW(L"C:\\", w, 40, NULL, NULL, NULL, NULL, 0));
    check("the label", !wcscmp(w, L"Games \xe8"));
    DOES(GetVolumeInformationA("C:\\", a, 40, NULL, NULL, NULL, NULL, 0));
    check("the label in ANSI", !strcmp(a, "Games \xe8"));
    check("a buffer too short", !GetVolumeInformationW(L"C:\\", w, 7, NULL, NULL, NULL, NULL, 0));
    observe("its error", GetLastError());
    for (int i = 0; i < 33; i++) x[i] = L'n';
    x[33] = 0;
    FAILS(SetVolumeLabelW(L"C:\\", x), ERROR_LABEL_TOO_LONG);
    x[32] = 0;
    DOES(SetVolumeLabelW(c_guid, x));
    DOES(GetVolumeInformationW(L"C:\\", w, 40, NULL, NULL, NULL, NULL, 0));
    check("32 characters", !wcscmp(w, x));
    // No root: the current directory's volume. No label: none.
    DOES(SetVolumeLabelA(NULL, "of the directory"));
    DOES(GetVolumeInformationW(L"C:\\", w, 40, NULL, NULL, NULL, NULL, 0));
    check("the label of the directory's volume", !wcscmp(w, L"of the directory"));
    DOES(SetVolumeLabelW(L"C:\\", NULL));
    DOES(GetVolumeInformationW(L"C:\\", w, 40, NULL, NULL, NULL, NULL, 0));
    check("no label", !w[0]);
    FAILS(SetVolumeLabelW(L"C:\\Windows\\", L"x"), ERROR_DIR_NOT_ROOT);
    unlabel();
}

static void mounted(void) {
    wchar_t w[400], path[400], rel[400];
    char a[400];
    DWORD n = 0;
    CreateDirectoryW(L"mnt", NULL);
    CreateDirectoryW(L"full", NULL);
    spill(L"full\\f", "x", 1);
    swprintf(path, 400, L"%ls\\full\\", here);
    FAILS(SetVolumeMountPointW(path, z_guid), ERROR_DIR_NOT_EMPTY);
    FAILS(DeleteVolumeMountPointW(path), ERROR_NOT_A_REPARSE_POINT);
    check("and is still there", slurp(L"full\\f", a, 1) == 1);
    FAILS(DeleteVolumeMountPointW(L"C:\\no such folder\\"), ERROR_FILE_NOT_FOUND);
    FAILS(SetVolumeMountPointW(mnt, L"\\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\"), ERROR_FILE_NOT_FOUND);
    FAILS(SetVolumeMountPointW(L"Q:\\", z_guid), ERROR_INVALID_PARAMETER);
    FAILS(GetVolumeNameForVolumeMountPointW(mnt, w, 60), ERROR_NOT_A_REPARSE_POINT);

    DOES(SetVolumeMountPointW(mnt, z_guid));
    FAILS(SetVolumeMountPointW(mnt, z_guid), ERROR_DIR_NOT_EMPTY);
    DOES(GetVolumeNameForVolumeMountPointW(mnt, w, 60));
    check("the volume there", !wcscmp(w, z_guid));
    check("it is a mount point", (GetFileAttributesW(L"mnt") & 0x410) == 0x410);
    WIN32_FIND_DATAW d;
    HANDLE h = FindFirstFileW(L"mnt", &d);
    SAME(d.dwReserved0, IO_REPARSE_TAG_MOUNT_POINT);
    FindClose(h);
    // The same volume, by its letter and by the folder.
    DWORD z = 0, m = 1;
    GetVolumeInformationW(L"Z:\\", NULL, 0, &z, NULL, NULL, NULL, 0);
    GetVolumeInformationW(mnt, NULL, 0, &m, NULL, NULL, NULL, 0);
    SAME(m, z);
    swprintf(path, 400, L"%lsnone\\at all", mnt);
    DOES(GetVolumePathNameW(path, w, 400));
    check("the path name of a file in it", !_wcsicmp(w, mnt));
    DOES(GetVolumePathNamesForVolumeNameW(z_guid, w, 400, &n));
    check("the paths of the volume", in_list(w, L"Z:\\") && in_list(w, mnt) && !w[n - 1] && !w[n - 2]);
    FAILS(GetVolumePathNamesForVolumeNameW(z_guid, w, n - 1, &m), ERROR_MORE_DATA);
    SAME(m, n);

    // The search gives it from the root of the volume it is on.
    int seen = 0;
    wcscpy(rel, mnt + 3);
    h = FindFirstVolumeMountPointW(c_guid, w, 400);
    check("a first mounted folder", h != INVALID_HANDLE_VALUE);
    do seen |= !_wcsicmp(w, rel);
    while (FindNextVolumeMountPointW(h, w, 400));
    SAME(GetLastError(), ERROR_NO_MORE_FILES);
    check("it is found", seen);
    DOES(FindVolumeMountPointClose(h));
    char narrow[60];
    WideCharToMultiByte(CP_ACP, 0, c_guid, -1, narrow, 60, NULL, NULL);
    h = FindFirstVolumeMountPointA(narrow, a, sizeof a);
    check("in ANSI", h != INVALID_HANDLE_VALUE && strlen(a) > 4 && a[strlen(a) - 1] == '\\');
    while (FindNextVolumeMountPointA(h, a, sizeof a)) {}
    SAME(GetLastError(), ERROR_NO_MORE_FILES);
    FindVolumeMountPointClose(h);
    BAD(FindFirstVolumeMountPointW(c_guid, w, 3), ERROR_FILENAME_EXCED_RANGE);
    BAD(FindFirstVolumeMountPointW(z_guid, w, 400), ERROR_NO_MORE_FILES);

    DOES(DeleteVolumeMountPointW(mnt));
    SAME(GetFileAttributesW(L"mnt") & 0x410, 0x10);
    h = FindFirstFileW(L"mnt\\*", &d);
    int more = 0;
    while (FindNextFileW(h, &d)) more += wcscmp(d.cFileName, L"..") != 0;
    FindClose(h);
    check("it is an empty folder again", !more);
    FAILS(DeleteVolumeMountPointW(mnt), ERROR_NOT_A_REPARSE_POINT);
    char dos[MAX_PATH + 48];
    WideCharToMultiByte(CP_ACP, 0, mnt, -1, dos, sizeof dos, NULL, NULL);
    WideCharToMultiByte(CP_ACP, 0, z_guid, -1, narrow, 60, NULL, NULL);
    DOES(SetVolumeMountPointA(dos, narrow));
    DOES(DeleteVolumeMountPointA(dos));
    // A mounted folder that is removed is gone, and what is there stays.
    DOES(SetVolumeMountPointW(mnt, z_guid));
    DOES(RemoveDirectoryW(L"mnt"));
    BAD(FindFirstVolumeMountPointW(c_guid, w, 400), ERROR_NO_MORE_FILES);
    check("the other volume is as it was", GetFileAttributesW(L"Z:\\") != INVALID_FILE_ATTRIBUTES);
}

static int as_administrator(void) {
    swprintf(mnt, MAX_PATH + 48, L"%ls\\mnt\\", here);
    refusals();
    labels();
    mounted();
    return fails != 0;
}

int main(int argc, char **argv) {
    if (argc > 1) {
        // The program run as an administrator, in the first one's directory.
        freopen("out.txt", "w", stdout);
        guard();
        GetCurrentDirectoryW(MAX_PATH, here);
        GetVolumeNameForVolumeMountPointW(L"C:\\", c_guid, 60);
        GetVolumeNameForVolumeMountPointW(L"Z:\\", z_guid, 60);
        return as_administrator();
    }
    enter(L"volumes");
    DOES(GetVolumeNameForVolumeMountPointW(L"C:\\", c_guid, 60));
    if (!GetVolumeNameForVolumeMountPointW(L"Z:\\", z_guid, 60)) wcscpy(z_guid, c_guid);
    swprintf(mnt, MAX_PATH + 48, L"%ls\\mnt\\", here);
    find();
    roots();
    names();
    if (is_elevated()) {
        as_administrator();
        return leave();
    }
    refusals();
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    SHELLEXECUTEINFOW i = {sizeof i, SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI, NULL, L"runas", self, L"child", here, SW_HIDE};
    check("run as an administrator", ShellExecuteExW(&i) && i.hProcess);
    DWORD code = 1;
    WaitForSingleObject(i.hProcess, 40000);
    GetExitCodeProcess(i.hProcess, &code);
    CloseHandle(i.hProcess);
    static char out[65536];
    int n = slurp(L"out.txt", out, sizeof out);
    printf("--- as an administrator\n%.*s---\n", n < 0 ? 0 : n, out);
    SAME(code, 0);
    return leave();
}
