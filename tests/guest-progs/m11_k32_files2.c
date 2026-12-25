// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1119, D1120): CreateFile3, CreateDirectory2, RemoveDirectory2,
// DeleteFile2, OpenFileById, GetFileInformationByName and SetSearchPathMode.
// Documented (Learn, the Windows 11 SDK): the prototypes, that
// the directory functions work on a link itself, and SetSearchPathMode's
// flags. The error numbers and what data files, _lopen and the profile
// structures answer are those of Windows Server 2025 in runs 51620172278
// (D1158) and 51756426351 (D1261), or inferred where a line says so. Self-checking (D49): Wine lacks
// or answers otherwise. For the link the program turns developer mode on in
// the prefix, as m11_reopen_symlink does. It removes what it writes.

#include "k32.h"

#define NO_REDIRECTS 0x00010000 /* FILE_FLAG_DISALLOW_PATH_REDIRECTS */
#define DIR_NO_REDIRECTS 1      /* DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS */
#define REPARSED 4395           /* ERROR_REPARSE_POINT_ENCOUNTERED */
#define ALL (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
#define NONE INVALID_HANDLE_VALUE
#define DIR_ACCESS (GENERIC_READ | SYNCHRONIZE)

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
    // The run refused every call without SYNCHRONIZE.
    fails_with("CreateDirectory2W without SYNCHRONIZE", create_directory2w(L"k2_dir", GENERIC_READ, ALL, 0, 0) != NONE,
               ERROR_INVALID_PARAMETER);
    HANDLE h = create_directory2w(L"k2_dir", DIR_ACCESS, ALL, 0, 0);
    BY_HANDLE_FILE_INFORMATION i;
    verify("CreateDirectory2W", h != NONE && GetFileInformationByHandle(h, &i) &&
                                    i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY);
    CloseHandle(h);
    fails_with("  again", create_directory2w(L"k2_dir", DIR_ACCESS, ALL, 0, 0) != NONE, ERROR_ALREADY_EXISTS);
    fails_with("  no parent", create_directory2w(L"k2_no\\d", DIR_ACCESS, ALL, 0, 0) != NONE, ERROR_PATH_NOT_FOUND);
    h = create_directory2w(L"k2_x", DIR_ACCESS, ALL, 8, 0);
    verify("  undefined flag", h != NONE);
    CloseHandle(h);
    RemoveDirectoryW(L"k2_x");
    // Against Learn, the one flag there is fails without a link too.
    fails_with("  redirects disallowed", create_directory2w(L"k2_x", DIR_ACCESS, ALL, DIR_NO_REDIRECTS, 0) != NONE,
               ERROR_INVALID_PARAMETER);
    fails_with("  and nothing is made", RemoveDirectoryW(L"k2_x"), ERROR_FILE_NOT_FOUND);
    h = create_directory2a("k2_dir\\sub", DIR_ACCESS, ALL, 0, 0);
    verify("CreateDirectory2A", h != NONE);
    CloseHandle(h);
    fails_with("RemoveDirectory2W of a full one", remove_directory2w(L"k2_dir", 0), ERROR_DIR_NOT_EMPTY);
    verify("RemoveDirectory2A", remove_directory2a("k2_dir\\sub", DIR_NO_REDIRECTS));
    fails_with("  no such directory", remove_directory2a("k2_dir\\sub", 0), ERROR_FILE_NOT_FOUND);
}

static void files(void) {
    PARAMETERS p = {sizeof p, FILE_ATTRIBUTE_NORMAL, 0, 0, 0, 0};
    DWORD n = 0;
    HANDLE h = create_file3(L"k2_dir\\f.txt", GENERIC_READ | GENERIC_WRITE, ALL, CREATE_NEW, &p);
    verify("CreateFile3", h != NONE && WriteFile(h, "hello", 5, &n, 0) && n == 5);
    fails_with("  CREATE_NEW again", create_file3(L"k2_dir\\f.txt", GENERIC_READ, ALL, CREATE_NEW, &p) != NONE,
               ERROR_FILE_EXISTS);
    HANDLE r = create_file3(L"k2_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, 0);
    verify("  no parameters", r != NONE);
    CloseHandle(r);
    p.flags = NO_REDIRECTS; // fails without a link too, as CreateDirectory2 does
    fails_with("  redirects disallowed", create_file3(L"k2_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p) != NONE,
               ERROR_BAD_ARGUMENTS);
    p.flags = 0;
    p.size = 7;
    fails_with("  a short size", create_file3(L"k2_dir\\f.txt", GENERIC_READ, ALL, OPEN_EXISTING, &p) != NONE,
               ERROR_INVALID_PARAMETER);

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
    d.dwSize = 5;
    fails_with("  a short descriptor", OpenFileById(hint, &d, GENERIC_READ, ALL, 0, 0) != NONE, ERROR_INVALID_PARAMETER);
    d.dwSize = sizeof d;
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
    fails_with("  case sensitivity", by_name(L"k2_dir", 2, &sensitive, 4), ERROR_ACCESS_DENIED);
    verify("  the effective access", by_name(L"k2_dir\\g.txt", 0, s, sizeof s) && (DWORD)(s[8] >> 32) == FILE_ALL_ACCESS);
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
               ERROR_BAD_ARGUMENTS);
    fails_with("CreateDirectory2W, redirects disallowed",
               create_directory2w(L"k2_link\\d", DIR_ACCESS, ALL, DIR_NO_REDIRECTS, 0) != NONE,
               ERROR_INVALID_PARAMETER);
    fails_with("DeleteFile2W, redirects disallowed", delete_file2w(L"k2_link\\g.txt", NO_REDIRECTS), REPARSED);
    // An undefined flag is not looked at.
    fails_with("  undefined flag", delete_file2w(L"k2_dir\\none", 1), ERROR_FILE_NOT_FOUND);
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
    verify("  safe for good again",
           SetSearchPathMode(BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE | BASE_SEARCH_PATH_PERMANENT));
    fails_with("  no way back", SetSearchPathMode(BASE_SEARCH_PATH_DISABLE_SAFE_SEARCHMODE), ERROR_ACCESS_DENIED);
    DeleteFileW(L"ntdll.dll");
}

static void data_files(void) {
    HANDLE f = CreateFileW(L"k2_bad.dll", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD n;
    WriteFile(f, "not an image", 12, &n, 0);
    CloseHandle(f);
    fails_with("a data file that is no image", LoadLibraryExW(L"k2_bad.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0,
               ERROR_BAD_EXE_FORMAT);
    fails_with("  as an image resource", LoadLibraryExW(L"k2_bad.dll", 0, LOAD_LIBRARY_AS_IMAGE_RESOURCE) != 0,
               ERROR_BAD_EXE_FORMAT);
    DeleteFileW(L"k2_bad.dll");
    fails_with("  no such file", LoadLibraryExW(L"k2_none.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0, ERROR_FILE_NOT_FOUND);
    fails_with("  no such directory", LoadLibraryExW(L"C:\\k2_no\\a.dll", 0, LOAD_LIBRARY_AS_DATAFILE) != 0,
               ERROR_FILE_NOT_FOUND);
    fails_with("  no name", LoadLibraryExW(L"", 0, LOAD_LIBRARY_AS_DATAFILE) != 0, ERROR_INVALID_PARAMETER);
    HMODULE m = LoadLibraryExW(L"kernel32.dll", 0, LOAD_LIBRARY_AS_DATAFILE);
    verify("  a loaded module is itself", m == GetModuleHandleW(L"kernel32.dll"));
    FreeLibrary(m);
    SetLastError(0);
    m = LoadLibraryExW(L"shell32.dll", 0, LOAD_LIBRARY_AS_DATAFILE);
    verify("  a system DLL, last error kept", ((ULONG_PTR)m & 3) == 1 && GetLastError() == 0);
    WCHAR name[MAX_PATH];
    fails_with("  its file name", GetModuleFileNameW(m, name, MAX_PATH) != 0, ERROR_MOD_NOT_FOUND);
    fails_with("  its functions", GetProcAddress(m, "ShellExecuteW") != 0, ERROR_MOD_NOT_FOUND);
    verify("  freed", FreeLibrary(m));
    fails_with("  and again", FreeLibrary(m), ERROR_BAD_EXE_FORMAT);
}

static void old_files(void) {
    HFILE h = _lcreat("k2_l.txt", 0);
    verify("_lwrite", _lwrite(h, "0123456789", 10) == 10);
    _llseek(h, 4, 0);
    verify("  of nothing cuts the file", _lwrite(h, "", 0) == 0 && _llseek(h, 0, 2) == 4);
    _lclose(h);
    h = _lopen("k2_l.txt", 3);
    verify("_lopen, mode 3", h != HFILE_ERROR);
    _lclose(h);
    h = _lopen("k2_l.txt", 0x50);
    verify("  sharing mode 0x50", h != HFILE_ERROR);
    _lclose(h);
    DeleteFileA("k2_l.txt");

    char ini[MAX_PATH];
    unsigned char data[4] = {1, 0xAB, 0xFF, 0}, back[4];
    GetFullPathNameA("k2.ini", MAX_PATH, ini, 0);
    fails_with("a structure of no file", GetPrivateProfileStructA("s", "k", back, 4, ini), ERROR_BAD_LENGTH);
    verify("  written and read", WritePrivateProfileStructA("s", "k", data, 4, ini) &&
                                     GetPrivateProfileStructA("s", "k", back, 4, ini) && back[1] == 0xAB);
    fails_with("  another size", GetPrivateProfileStructA("s", "k", back, 3, ini), ERROR_BAD_LENGTH);
    fails_with("  no such key", GetPrivateProfileStructA("s", "none", back, 4, ini), ERROR_BAD_LENGTH);
    WritePrivateProfileStringA("s", "k", "01ABFF00AC", ini);
    fails_with("  a wrong checksum", GetPrivateProfileStructA("s", "k", back, 4, ini), ERROR_INVALID_DATA);
    DeleteFileA(ini);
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
    data_files();
    old_files();
    out(failures ? "done with failures\n" : "done\n");
    ExitProcess(failures);
}
