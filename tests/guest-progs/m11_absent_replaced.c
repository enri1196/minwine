// level: kernel32-only
// link: version
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1215): what a program sees when it installs its own DLL in System32
// under the name of a DLL that minwine only has an empty image for (D735,
// docs/absent-dlls.txt), as a DirectX installer does: the installed file for
// a static import, LoadLibrary, SearchPath, the file functions, a listing and
// the version functions alike, while it is there; the empty image before and
// after. Self-checking (D49): the empty image is minwine's own. The parts
// about the installed file are Windows' ordinary behaviour of a file. It
// writes only into its prefix's System32 and removes what it writes.

#include "k32.h"

#define NAME L"x3daudio1_7.dll"
#define SYS L"C:\\Windows\\System32\\"
#define MINE L"m11_absent_dll.dll"
#define NEWER L"m11_absent_newer.dll"

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    failures += !ok;
}

static void fails_with(const char *label, int ok, DWORD error) {
    DWORD e = GetLastError();
    verify(label, !ok && e == error);
    if (ok || e != error)
        show("  got", ok ? 0 : e);
}

static ULONGLONG size_by_attributes(LPCWSTR path) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(path, GetFileExInfoStandard, &d))
        return 0;
    return (ULONGLONG)d.nFileSizeHigh << 32 | d.nFileSizeLow;
}

static ULONGLONG size_by_handle(LPCWSTR path) {
    LARGE_INTEGER n = {0};
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    GetFileSizeEx(h, &n);
    CloseHandle(h);
    return n.QuadPart;
}

/// The size the only entry of the listing `pattern` has; 0 for none or two.
static ULONGLONG size_by_listing(LPCWSTR pattern) {
    WIN32_FIND_DATAW d;
    HANDLE h = FindFirstFileW(pattern, &d);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    ULONGLONG n = (ULONGLONG)d.nFileSizeHigh << 32 | d.nFileSizeLow;
    if (FindNextFileW(h, &d))
        n = 0;
    FindClose(h);
    return n;
}

/// The file version's first two numbers, 0 without a version resource.
static DWORD version_of(LPCWSTR path) {
    static BYTE block[4096];
    VS_FIXEDFILEINFO *f;
    UINT n;
    DWORD size = GetFileVersionInfoSizeW(path, 0);
    if (!size || size > sizeof block || !GetFileVersionInfoW(path, 0, size, block) ||
        !VerQueryValueW(block, L"\\", (void **)&f, &n) || n != sizeof *f)
        return 0;
    return f->dwFileVersionMS;
}

/// What m11_absent_static.exe exits with.
static DWORD child(const WCHAR *arg) {
    WCHAR line[64];
    int n = 0;
    for (const WCHAR *s = L"m11_absent_static.exe "; *s; s++)
        line[n++] = *s;
    for (; *arg; arg++)
        line[n++] = *arg;
    line[n] = 0;
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0xFFFF;
    if (!CreateProcessW(L"m11_absent_static.exe", line, 0, 0, FALSE, 0, 0, 0, &si, &pi))
        return GetLastError() + 0x10000;
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

/// What the function of the DLL `name` returns: -1 without the DLL, -2
/// without the function.
static int load_and_call(LPCWSTR name) {
    HMODULE m = LoadLibraryW(name);
    if (!m)
        return -1;
    int (*f)(void) = (int (*)(void))GetProcAddress(m, "absent_value");
    int v = f ? f() : -2;
    FreeLibrary(m);
    return v;
}

static void the_empty_image(const char *when) {
    out(when);
    out(":\n");
    verify("  the file is there", GetFileAttributesW(SYS NAME) != INVALID_FILE_ATTRIBUTES);
    ULONGLONG n = size_by_attributes(SYS NAME);
    verify("  one size", n && size_by_handle(SYS NAME) == n && size_by_listing(SYS NAME) == n &&
                             size_by_listing(SYS L"x3daudio1_7.*") == n);
    fails_with("  no version", GetFileVersionInfoSizeW(SYS NAME, 0) != 0, ERROR_RESOURCE_TYPE_NOT_FOUND);
    verify("  loads, without the function", load_and_call(NAME) == -2);
    verify("  a program that imports it starts", child(L"") == 1);
}

static void installed(const char *when, LPCWSTR source, WORD minor) {
    out(when);
    out(":\n");
    ULONGLONG n = size_by_attributes(source);
    verify("  size by GetFileAttributesEx", n && size_by_attributes(SYS NAME) == n);
    verify("  by CreateFile", size_by_handle(SYS NAME) == n);
    verify("  by CreateFile, another case", size_by_handle(L"c:\\WINDOWS\\system32\\X3DAudio1_7.DLL") == n);
    verify("  by FindFirstFile", size_by_listing(SYS NAME) == n);
    verify("  by a listing, once", size_by_listing(SYS L"x3daudio1_7.*") == n);
    verify("  its version", version_of(SYS NAME) == MAKELONG(minor, 9));
    verify("  its version by bare name", version_of(NAME) == MAKELONG(minor, 9));
    WCHAR path[MAX_PATH], *file;
    DWORD len = SearchPathW(0, NAME, 0, MAX_PATH, path, &file);
    verify("  SearchPath finds it",
           len && len < MAX_PATH && lstrcmpiW(path, SYS NAME) == 0 && size_by_handle(path) == n);
    verify("  LoadLibrary by name", load_and_call(NAME) == 28);
    verify("  LoadLibrary by path", load_and_call(SYS NAME) == 28);
    verify("  a static import", child(L"call") == 28);
}

/// `MINE` as `NEWER`, with the minor version 29: another file under the name.
static int make_newer(void) {
    static BYTE b[65536];
    DWORD n = 0, w = 0, done = 0;
    HANDLE h = CreateFileW(MINE, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    ReadFile(h, b, sizeof b - 16, &n, 0);
    CloseHandle(h);
    for (DWORD i = 0; i + 16 < n; i += 4)
        if (*(DWORD *)(b + i) == VS_FFI_SIGNATURE && *(DWORD *)(b + i + 8) == MAKELONG(28, 9)) {
            *(DWORD *)(b + i + 8) = MAKELONG(29, 9);
            done++;
        }
    // Another size too.
    h = CreateFileW(NEWER, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    int ok = WriteFile(h, b, n + 16, &w, 0) && w == n + 16;
    CloseHandle(h);
    return ok && done == 1;
}

void entry(void) {
    // Beside the DLL and the child.
    WCHAR dir[MAX_PATH];
    DWORD n = GetModuleFileNameW(0, dir, MAX_PATH);
    while (n && dir[n - 1] != '\\')
        n--;
    dir[n] = 0;
    SetCurrentDirectoryW(dir);
    verify("a newer DLL made", make_newer());
    the_empty_image("before the install");

    // An installer that keeps an existing file still installs its own.
    verify("CopyFile, fail if it exists", CopyFileW(MINE, SYS NAME, TRUE));
    installed("installed", MINE, 28);
    fails_with("  CopyFile again, fail if it exists", CopyFileW(NEWER, SYS NAME, TRUE), ERROR_FILE_EXISTS);
    fails_with("  CREATE_NEW", CreateFileW(SYS NAME, GENERIC_WRITE, 0, 0, CREATE_NEW, 0, 0) != INVALID_HANDLE_VALUE,
               ERROR_FILE_EXISTS);

    verify("CopyFile over it", CopyFileW(NEWER, SYS NAME, FALSE));
    installed("overwritten", NEWER, 29);

    // An installer that puts the old file aside, then its own in its place.
    verify("moved aside", MoveFileExW(SYS NAME, SYS L"x3daudio1_7.old", 0));
    verify("  under its new name", version_of(SYS L"x3daudio1_7.old") == MAKELONG(29, 9));
    verify("  the empty image again", version_of(SYS NAME) == 0 && load_and_call(NAME) == -2);
    verify("moved back, nothing to replace", MoveFileExW(SYS L"x3daudio1_7.old", SYS NAME, 0));
    verify("  installed again", version_of(SYS NAME) == MAKELONG(29, 9));
    CopyFileW(MINE, SYS L"x3daudio1_7.new", FALSE);
    fails_with("  another moved there", MoveFileExW(SYS L"x3daudio1_7.new", SYS NAME, 0), ERROR_ALREADY_EXISTS);
    verify("  another moved over it", MoveFileExW(SYS L"x3daudio1_7.new", SYS NAME, MOVEFILE_REPLACE_EXISTING) &&
                                          version_of(SYS NAME) == MAKELONG(28, 9));

    verify("deleted", DeleteFileW(SYS NAME));
    the_empty_image("after the uninstall");
    HANDLE h = CreateFileW(SYS NAME, GENERIC_WRITE, 0, 0, CREATE_NEW, 0, 0);
    verify("CREATE_NEW", h != INVALID_HANDLE_VALUE);
    CloseHandle(h);
    verify("  an empty file is there",
           GetFileAttributesW(SYS NAME) != INVALID_FILE_ATTRIBUTES && !size_by_attributes(SYS NAME));
    verify("  deleted", DeleteFileW(SYS NAME));
    DeleteFileW(NEWER);
    out(failures ? "done with failures\n" : "done\n");
    ExitProcess(failures);
}
