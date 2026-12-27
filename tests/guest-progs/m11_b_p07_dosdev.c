// level: crt
//
// M11, D1304: DefineDosDevice and QueryDosDevice, and what a drive letter a
// program defines means to the drive functions. The order of the mappings, how
// one is removed and the two NULs at the end are Learn's; the error codes are
// those of the native run 52106714478 (D1416).
#include "m11_b_p07.h"

#define NAME L"m11_b_p07_dev"
static wchar_t letter[4]; // a drive letter nobody uses: `P:`

static void undefine(void) {
    // Everything this program may have left. A removal succeeds with nothing
    // to remove, too.
    wchar_t w[600];
    const wchar_t *names[] = {NAME, NAME L":", letter};
    for (int i = 0; i < 3; i++)
        for (int n = 0; n < 9 && names[i][0] && QueryDosDeviceW(names[i], w, 600); n++)
            DefineDosDeviceW(DDD_REMOVE_DEFINITION | DDD_NO_BROADCAST_SYSTEM, names[i], NULL);
}

// Is `name` one of the strings of the list?
static int in_list(const wchar_t *list, const wchar_t *name) {
    for (; *list; list += wcslen(list) + 1)
        if (!_wcsicmp(list, name)) return 1;
    return 0;
}

static wchar_t all[65536];

static void names(void) {
    wchar_t w[300], one[MAX_PATH], two[MAX_PATH], nt[MAX_PATH + 8];
    char a[300];
    DWORD n = QueryDosDeviceW(NULL, all, 65536);
    check("the list of names", n > 4 && !all[n - 1] && !all[n - 2]);
    check("it has C:, NUL and PIPE", in_list(all, L"C:") && in_list(all, L"NUL") && in_list(all, L"PIPE"));
    check("and not this program's", !in_list(all, NAME));
    DOES(QueryDosDeviceW(L"NUL", w, 300));
    check("the device of NUL", !wcscmp(w, L"\\Device\\Null"));
    DOES(QueryDosDeviceA("pipe", a, 300));
    check("the device of PIPE", !strcmp(a, "\\Device\\NamedPipe"));
    FAILS(QueryDosDeviceW(NAME, w, 300), ERROR_FILE_NOT_FOUND);
    FAILS(QueryDosDeviceW(NULL, all, 8), ERROR_INSUFFICIENT_BUFFER);

    // Two definitions: the newest is on top. Without the raw flag the target
    // is a DOS path, also one from the current directory.
    CreateDirectoryW(L"one", NULL);
    CreateDirectoryW(L"two", NULL);
    GetFullPathNameW(L"one", MAX_PATH, one, NULL);
    GetFullPathNameW(L"two", MAX_PATH, two, NULL);
    spill(L"one\\f", "1", 1);
    spill(L"two\\f", "2", 1);
    DWORD quiet = DDD_NO_BROADCAST_SYSTEM;
    DOES(DefineDosDeviceW(quiet, NAME, L"one"));
    swprintf(nt, MAX_PATH + 8, L"\\??\\%ls", one);
    n = QueryDosDeviceW(NAME, w, 300);
    check("the mapping of a DOS path", n == wcslen(nt) + 2 && !wcscmp(w, nt) && !w[n - 1]);
    DOES(DefineDosDeviceW(quiet | DDD_RAW_TARGET_PATH, NAME, L"\\Device\\Null"));
    n = QueryDosDeviceW(NAME, w, 300);
    check("the newest mapping", n && !wcscmp(w, L"\\Device\\Null") && !w[n - 1]);
    // Learn: the current one, then the prior ones. The run says no more than
    // that Windows' answer was another.
    observe("both mappings", n == wcslen(nt) + 15 && !wcscmp(w + 13, nt));
    char ansi[2 * MAX_PATH];
    check("as many characters in ANSI", QueryDosDeviceA("M11_B_P07_DEV", ansi, sizeof ansi) == n);
    FAILS(QueryDosDeviceW(NAME, w, n - 1), ERROR_INSUFFICIENT_BUFFER);
    QueryDosDeviceW(NULL, all, 65536);
    check("the name is listed", in_list(all, NAME));

    // What the name is, opened: the null device, then the folder.
    HANDLE h = CreateFileW(L"\\\\.\\" NAME, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD put = 0;
    check("the null device by the name", h != INVALID_HANDLE_VALUE && WriteFile(h, "abc", 3, &put, NULL) && put == 3);
    CloseHandle(h);
    FAILS(DefineDosDeviceW(quiet | DDD_REMOVE_DEFINITION | DDD_RAW_TARGET_PATH | DDD_EXACT_MATCH_ON_REMOVE, NAME, L"\\Device"),
          ERROR_FILE_NOT_FOUND);
    DOES(DefineDosDeviceW(quiet | DDD_REMOVE_DEFINITION | DDD_RAW_TARGET_PATH, NAME, L"\\Device"));
    DOES(QueryDosDeviceW(NAME, w, 300));
    check("the older one again", !wcscmp(w, nt));
    check("a file through the name", slurp(L"\\\\.\\" NAME L"\\f", a, 1) == 1 && a[0] == '1');
    FAILS(DefineDosDeviceW(quiet | DDD_REMOVE_DEFINITION, NAME, two), ERROR_FILE_NOT_FOUND);
    DOES(DefineDosDeviceW(quiet | DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE, NAME, one));
    FAILS(QueryDosDeviceW(NAME, w, 300), ERROR_FILE_NOT_FOUND);
    // Nothing to remove, without a target.
    DOES(DefineDosDeviceW(quiet | DDD_REMOVE_DEFINITION, NAME, NULL));

    // Arguments that make no sense.
    FAILS(DefineDosDeviceW(quiet, NAME, NULL), ERROR_INVALID_PARAMETER);
    FAILS(DefineDosDeviceW(quiet | DDD_EXACT_MATCH_ON_REMOVE, NAME, one), ERROR_INVALID_PARAMETER);
    FAILS(DefineDosDeviceW(0x80000000, NAME, one), ERROR_INVALID_PARAMETER);
    DOES(DefineDosDeviceW(quiet, NAME L":", one));
    DOES(DefineDosDeviceW(quiet | DDD_REMOVE_DEFINITION, NAME L":", one));
    FAILS(DefineDosDeviceW(quiet, NAME L"\\", one), ERROR_PATH_NOT_FOUND);
}

static void a_letter(void) {
    wchar_t w[300], roots[200], name[60];
    char a[300], narrow[] = "?:";
    DWORD drives = GetLogicalDrives();
    for (wchar_t c = L'P'; c > L'C' && !letter[0]; c--)
        if (!(drives >> (c - L'A') & 1)) letter[0] = c, letter[1] = L':';
    narrow[0] = (char)letter[0];
    wchar_t root[] = {letter[0], L':', L'\\', 0}, file[] = {letter[0], L':', L'\\', L'f', 0};
    DWORD bit = 1u << (letter[0] - L'A');
    SAME(GetDriveTypeW(root), DRIVE_NO_ROOT_DIR);
    SAME(GetFileAttributesW(root), INVALID_FILE_ATTRIBUTES);
    DWORD before = GetLogicalDriveStringsW(200, roots);

    DOES(DefineDosDeviceA(DDD_NO_BROADCAST_SYSTEM, narrow, "two"));
    check("one more drive", GetLogicalDrives() == (drives | bit));
    SAME(GetLogicalDriveStringsW(200, roots), before + 4);
    check("its root is listed", in_list(roots, root));
    SAME(GetLogicalDriveStringsW(before, roots), before + 5);
    SAME(GetLogicalDriveStringsA(sizeof a, a), before + 4);
    check("GetDriveType: a drive", GetDriveTypeW(root) > DRIVE_NO_ROOT_DIR);
    check("a file on it", slurp(file, a, 1) == 1 && a[0] == '2');
    WIN32_FIND_DATAW d;
    HANDLE h = FindFirstFileW((wchar_t[]){letter[0], L':', L'\\', L'*', 0}, &d);
    check("its files are listed", h != INVALID_HANDLE_VALUE);
    FindClose(h);
    check("a new file on it", CopyFileW(file, (wchar_t[]){letter[0], L':', L'\\', L'g', 0}, TRUE) && slurp(L"two\\g", a, 1) == 1);
    DOES(MoveFileW((wchar_t[]){letter[0], L':', L'\\', L'g', 0}, (wchar_t[]){letter[0], L':', L'\\', L'h', 0}));
    check("moved on it", slurp(L"two\\h", a, 1) == 1);
    DOES(SetCurrentDirectoryW(root));
    check("the current directory", slurp(L"f", a, 1) == 1);
    SetCurrentDirectoryW(here);
    SetLastError(5);
    check("an empty path has no volume", !GetVolumePathNameW(L"", w, 300) && !GetVolumePathNameA("", a, 300));
    FAILS(GetVolumePathNameW(file, w, 300), ERROR_INVALID_PARAMETER);
    ULARGE_INTEGER size;
    DOES(GetDiskFreeSpaceExW(root, NULL, &size, NULL));
    // The folder is no volume of its own: it has no volume name.
    FAILS(GetVolumeNameForVolumeMountPointW(root, name, 60), ERROR_INVALID_PARAMETER);

    // Defined for a whole volume it has the volume's name, and is still not
    // among the volume's paths.
    wchar_t c[60], target[300];
    DWORD n = 0;
    GetVolumeNameForVolumeMountPointW(L"C:\\", c, 60);
    QueryDosDeviceW(L"C:", target, 300);
    DOES(DefineDosDeviceW(DDD_NO_BROADCAST_SYSTEM | DDD_RAW_TARGET_PATH, letter, target));
    DOES(QueryDosDeviceW(letter, w, 300));
    check("the letter leads to the volume", !wcscmp(w, target));
    check("GetFileAttributes on it", GetFileAttributesW((wchar_t[]){letter[0], L':', L'\\', L'W', L'i', L'n', L'd', L'o', L'w', L's', 0}) & FILE_ATTRIBUTE_DIRECTORY);
    check("the volume's name by it", GetVolumeNameForVolumeMountPointW(root, name, 60) && !wcscmp(name, c));
    check("not among the volume's paths", GetVolumePathNamesForVolumeNameW(c, w, 300, &n) && !in_list(w, root));
    DOES(DefineDosDeviceW(DDD_NO_BROADCAST_SYSTEM | DDD_REMOVE_DEFINITION, letter, NULL));
    DOES(DefineDosDeviceW(DDD_NO_BROADCAST_SYSTEM | DDD_REMOVE_DEFINITION, letter, NULL));
    check("the drive is gone", GetLogicalDrives() == drives && GetFileAttributesW(root) == INVALID_FILE_ATTRIBUTES);
}

// minwine's Z: is the host's root: a name for one of the host's devices, as a
// serial port is reached (D1305).
static void a_host_device(void) {
    if (GetFileAttributesW(L"Z:\\dev\\null") == INVALID_FILE_ATTRIBUTES) return;
    DWORD put = 0;
    DOES(DefineDosDeviceW(DDD_NO_BROADCAST_SYSTEM | DDD_RAW_TARGET_PATH, NAME, L"\\??\\Z:\\dev\\null"));
    HANDLE h = CreateFileW(L"\\\\.\\" NAME, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    check("a host device by the name", h != INVALID_HANDLE_VALUE && WriteFile(h, "abc", 3, &put, NULL) && put == 3);
    CloseHandle(h);
    DOES(DefineDosDeviceW(DDD_NO_BROADCAST_SYSTEM | DDD_REMOVE_DEFINITION, NAME, NULL));
}

int main(void) {
    enter(L"dosdev");
    undo = undefine;
    names();
    a_host_device();
    a_letter();
    return leave();
}
