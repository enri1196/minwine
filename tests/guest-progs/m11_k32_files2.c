// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1119, D1120): CreateFile3, CreateDirectory2, RemoveDirectory2,
// DeleteFile2, OpenFileById, GetFileInformationByName and SetSearchPathMode.
// Documented (Learn, the Windows 11 SDK): the prototypes, that a path that
// may not be redirected fails when it leads through a symbolic link, that
// the directory functions work on a link itself, and SetSearchPathMode's
// flags. The error numbers are D1120's inferences. Self-checking (D49):
// Wine lacks most of these. For the link the program turns developer mode on
// in the prefix, as m11_reopen_symlink does. It removes what it writes.

#include "k32.h"

#define NO_REDIRECTS 0x00010000 /* FILE_FLAG_DISALLOW_PATH_REDIRECTS */
#define DIR_NO_REDIRECTS 1      /* DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS */
#define REPARSED 4395           /* ERROR_REPARSE_POINT_ENCOUNTERED */
#define ALL (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
#define NONE INVALID_HANDLE_VALUE

typedef struct {
    DWORD size, attributes, flags, sqos;
    void *sa, *template;
} PARAMETERS;

static HANDLE(WINAPI *create_file3)(LPCWSTR, DWORD, DWORD, DWORD, PARAMETERS *);
static HANDLE(WINAPI *create_directory2w)(LPCWSTR, DWORD, DWORD, DWORD, void *);
static HANDLE(WINAPI *create_directory2a)(LPCSTR, DWORD, DWORD, DWORD, void *);
static BOOL(WINAPI *remove_directory2w)(LPCWSTR, DWORD);
static BOOL(WINAPI *remove_directory2a)(LPCSTR, DWORD);
static BOOL(WINAPI *delete_file2w)(LPCWSTR, DWORD);
static BOOL(WINAPI *delete_file2a)(LPCSTR, DWORD);
static BOOL(WINAPI *by_name)(LPCWSTR, DWORD, void *, ULONG);

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    failures += !ok;
}

/// `label` holds when the call failed with `error`.
static void fails_with(const char *label, int ok, DWORD error) {
    DWORD e = GetLastError();
    verify(label, !ok && e == error);
    if (ok || e != error)
        show("  got", e);
}

static void directories(void) {
    HANDLE h = create_directory2w(L"k2_dir", GENERIC_READ, ALL, 0, 0);
    BY_HANDLE_FILE_INFORMATION i;
    verify("CreateDirectory2W", h != NONE && GetFileInformationByHandle(h, &i) &&
                                    i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY);
    CloseHandle(h);
    fails_with("  again", create_directory2w(L"k2_dir", GENERIC_READ, ALL, 0, 0) != NONE, ERROR_ALREADY_EXISTS);
    fails_with("  no parent", create_directory2w(L"k2_no\\d", GENERIC_READ, ALL, 0, 0) != NONE, ERROR_PATH_NOT_FOUND);
    fails_with("  undefined flag", create_directory2w(L"k2_x", GENERIC_READ, ALL, 8, 0) != NONE,
               ERROR_INVALID_PARAMETER);
    h = create_directory2a("k2_dir\\sub", GENERIC_READ, ALL, DIR_NO_REDIRECTS, 0);
    verify("CreateDirectory2A", h != NONE);
    CloseHandle(h);
    fails_with("RemoveDirectory2W of a full one", remove_directory2w(L"k2_dir", 0), ERROR_DIR_NOT_EMPTY);
    verify("RemoveDirectory2A", remove_directory2a("k2_dir\\sub", DIR_NO_REDIRECTS));
    fails_with("  no such directory", remove_directory2a("k2_dir\\sub", 0), ERROR_FILE_NOT_FOUND);
}

static void files(void) {
    PARAMETERS p = {sizeof p, FILE_ATTRIBUTE_NORMAL, NO_REDIRECTS, 0, 0, 0};
    DWORD n = 0;
    HANDLE h = create_file3(L"k2_dir\\f.txt", GENERIC_READ | GENERIC_WRITE, ALL, CREATE_NEW, &p);
    verify("CreateFile3", h != NONE && WriteFile(h, "hello", 5, &n, 0) && n == 5);
    fails_with("  CREATE_NEW again", create_file3(L"k2_dir\\f.txt", GENERIC_READ, ALL, CREATE_NEW, &p) != NONE,
               ERROR_FILE_EXISTS);
    HANDLE r = create_file3(L"k2_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, 0);
    verify("  no parameters", r != NONE);
    CloseHandle(r);

    // The file again by its two ids, after a rename too.
    HANDLE hint = CreateFileW(L"k2_dir", 0, ALL, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    BY_HANDLE_FILE_INFORMATION i;
    FILE_ID_INFO wide;
    verify("ids", GetFileInformationByHandle(h, &i) && GetFileInformationByHandleEx(h, FileIdInfo, &wide, sizeof wide));
    CloseHandle(h);
    FILE_ID_DESCRIPTOR d = {sizeof d, FileIdType, {{0}}};
    d.FileId.LowPart = i.nFileIndexLow;
    d.FileId.HighPart = (LONG)i.nFileIndexHigh;
    char b[8];
    h = OpenFileById(hint, &d, GENERIC_READ, ALL, 0, 0);
    verify("OpenFileById", h != NONE && ReadFile(h, b, 8, &n, 0) && n == 5 && b[0] == 'h' && b[4] == 'o');
    CloseHandle(h);
    MoveFileW(L"k2_dir\\f.txt", L"k2_dir\\g.txt");
    d.Type = ExtendedFileIdType;
    d.ExtendedFileId = wide.FileId;
    h = OpenFileById(hint, &d, GENERIC_READ, ALL, 0, 0);
    verify("  a renamed file, extended id", h != NONE && ReadFile(h, b, 8, &n, 0) && n == 5);
    CloseHandle(h);
    d.Type = FileIdType;
    d.FileId.QuadPart = 0x7777777777;
    fails_with("  no such id", OpenFileById(hint, &d, GENERIC_READ, ALL, 0, 0) != NONE, ERROR_INVALID_PARAMETER);
    d.Type = 9;
    fails_with("  no such type", OpenFileById(hint, &d, GENERIC_READ, ALL, 0, 0) != NONE, ERROR_INVALID_PARAMETER);
    d.Type = FileIdType;
    fails_with("  a bad volume hint", OpenFileById((HANDLE)0x1234, &d, GENERIC_READ, ALL, 0, 0) != NONE,
               ERROR_INVALID_HANDLE);
    CloseHandle(hint);

    // FILE_STAT_BASIC_INFORMATION: the id, the size and the attributes.
    ULONGLONG s[13] = {0};
    verify("GetFileInformationByName", by_name(L"k2_dir\\g.txt", 3, s, sizeof s));
    verify("  id, size, attributes",
           (DWORD)s[0] == i.nFileIndexLow && s[6] == 5 && (DWORD)s[7] == GetFileAttributesW(L"k2_dir\\g.txt"));
    verify("  links, volume, extended id", (DWORD)s[8] == 1 && s[10] == wide.VolumeSerialNumber &&
                                                s[11] == *(ULONGLONG *)wide.FileId.Identifier);
    DWORD sensitive = 9;
    verify("  case sensitivity of a directory", by_name(L"k2_dir", 2, &sensitive, 4) && sensitive == 0);
    fails_with("  no such file", by_name(L"k2_dir\\none", 3, s, sizeof s), ERROR_FILE_NOT_FOUND);
    fails_with("  a short buffer", by_name(L"k2_dir\\g.txt", 3, s, 8), ERROR_BAD_LENGTH);
    fails_with("  no such class", by_name(L"k2_dir\\g.txt", 99, s, sizeof s), ERROR_INVALID_PARAMETER);
}

static void links(void) {
    static const WCHAR UNLOCK[] = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock";
    static const WCHAR DEV[] = L"AllowDevelopmentWithoutDevLicense";
    HKEY k = 0;
    DWORD on = 1, old = 0, cb = sizeof old, type = 0;
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, UNLOCK, 0, 0, 0, KEY_QUERY_VALUE | KEY_SET_VALUE, 0, &k, 0);
    LSTATUS had = RegQueryValueExW(k, DEV, 0, &type, (BYTE *)&old, &cb);
    RegSetValueExW(k, DEV, 0, REG_DWORD, (const BYTE *)&on, sizeof on);
    verify("a directory link", CreateSymbolicLinkW(L"k2_link", L"k2_dir", SYMBOLIC_LINK_FLAG_DIRECTORY | 2));

    PARAMETERS p = {sizeof p, 0, NO_REDIRECTS, 0, 0, 0};
    HANDLE h = create_file3(L"k2_link\\g.txt", GENERIC_READ, ALL, OPEN_EXISTING, 0);
    verify("CreateFile3 through it", h != NONE);
    CloseHandle(h);
    fails_with("  redirects disallowed", create_file3(L"k2_link\\g.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p) != NONE,
               REPARSED);
    fails_with("CreateDirectory2W, redirects disallowed",
               create_directory2w(L"k2_link\\d", GENERIC_READ, ALL, DIR_NO_REDIRECTS, 0) != NONE, REPARSED);
    fails_with("DeleteFile2W, redirects disallowed", delete_file2w(L"k2_link\\g.txt", NO_REDIRECTS), REPARSED);
    fails_with("  undefined flag", delete_file2w(L"k2_dir\\g.txt", 1), ERROR_INVALID_PARAMETER);
    verify("DeleteFile2W through the link", delete_file2w(L"k2_link\\g.txt", 0));
    fails_with("DeleteFile2A of no file", delete_file2a("k2_dir\\g.txt", NO_REDIRECTS), ERROR_FILE_NOT_FOUND);
    verify("RemoveDirectory2W of the link", remove_directory2w(L"k2_link", 0));
    verify("  its target stays", GetFileAttributesW(L"k2_dir") == FILE_ATTRIBUTE_DIRECTORY);
    verify("RemoveDirectory2W", remove_directory2w(L"k2_dir", DIR_NO_REDIRECTS));

    if (had == ERROR_SUCCESS)
        RegSetValueExW(k, DEV, 0, type, (const BYTE *)&old, cb);
    else
        RegDeleteValueW(k, DEV);
    RegCloseKey(k);
}

/// Whether SearchPathW finds ntdll.dll in the current directory.
static int in_current(void) {
    static WCHAR found[MAX_PATH], here[MAX_PATH];
    GetFullPathNameW(L"ntdll.dll", MAX_PATH, here, 0);
    return SearchPathW(0, L"ntdll.dll", 0, MAX_PATH, found, 0) && lstrcmpiW(found, here) == 0;
}

static void search(void) {
    CloseHandle(CreateFileW(L"ntdll.dll", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0));
    verify("SearchPathW: the current directory first", in_current());
    fails_with("SetSearchPathMode of 0", SetSearchPathMode(0), ERROR_INVALID_PARAMETER);
    verify("  safe", SetSearchPathMode(BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE));
    verify("  the system directory first", !in_current());
    verify("  not safe", SetSearchPathMode(BASE_SEARCH_PATH_DISABLE_SAFE_SEARCHMODE) && in_current());
    verify("  safe for good",
           SetSearchPathMode(BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE | BASE_SEARCH_PATH_PERMANENT) && !in_current());
    fails_with("  no way back", SetSearchPathMode(BASE_SEARCH_PATH_DISABLE_SAFE_SEARCHMODE), ERROR_ACCESS_DENIED);
    DeleteFileW(L"ntdll.dll");
}

void entry(void) {
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    *(FARPROC *)&create_file3 = GetProcAddress(k, "CreateFile3");
    *(FARPROC *)&create_directory2w = GetProcAddress(k, "CreateDirectory2W");
    *(FARPROC *)&create_directory2a = GetProcAddress(k, "CreateDirectory2A");
    *(FARPROC *)&remove_directory2w = GetProcAddress(k, "RemoveDirectory2W");
    *(FARPROC *)&remove_directory2a = GetProcAddress(k, "RemoveDirectory2A");
    *(FARPROC *)&delete_file2w = GetProcAddress(k, "DeleteFile2W");
    *(FARPROC *)&delete_file2a = GetProcAddress(k, "DeleteFile2A");
    *(FARPROC *)&by_name = GetProcAddress(k, "GetFileInformationByName");
    directories();
    files();
    links();
    search();
    out(failures ? "done with failures\n" : "done\n");
    ExitProcess(failures);
}
