// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11 (D839): CreateHardLinkW/A, which kernelbase builds on
// NtSetInformationFile(FileLinkInformation). A second name of one file:
// both names read and write the same data, GetFileInformationByHandle
// counts the links, deleting one name leaves the other. An existing name
// is ERROR_ALREADY_EXISTS (a file or a directory, never replaced), a
// missing source ERROR_FILE_NOT_FOUND, a missing target directory
// ERROR_PATH_NOT_FOUND. Prints result lines; the golden is Wine's
// (cargo xtask oracle). It removes what it writes.

#include "k32.h"

static WCHAR dir_[MAX_PATH], a_[MAX_PATH + 32], b_[MAX_PATH + 32], c_[MAX_PATH + 32], d_[MAX_PATH + 32],
    sub_[MAX_PATH + 32], miss_[MAX_PATH + 32];
static char an_[MAX_PATH + 32], cn_[MAX_PATH + 32];

/// `dir_\name` in `buf`.
static WCHAR *path(WCHAR *buf, const WCHAR *name) {
    unsigned n = 0;
    for (unsigned i = 0; dir_[i]; i++)
        buf[n++] = dir_[i];
    buf[n++] = '\\';
    for (unsigned i = 0; name[i]; i++)
        buf[n++] = name[i];
    buf[n] = 0;
    return buf;
}

/// The ASCII path of `w` in `buf` (the temporary directory is ASCII here).
static char *narrow(char *buf, const WCHAR *w) {
    unsigned n = 0;
    for (; w[n]; n++)
        buf[n] = (char)w[n];
    buf[n] = 0;
    return buf;
}

static int write_file(const WCHAR *name, const char *text, DWORD disposition) {
    HANDLE h = CreateFileW(name, GENERIC_WRITE, FILE_SHARE_READ, 0, disposition, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD n = 0, w = 0;
    while (text[n])
        n++;
    int ok = WriteFile(h, text, n, &w, 0) && w == n;
    CloseHandle(h);
    return ok;
}

/// The file `name` holds exactly `want`.
static int holds(const WCHAR *name, const char *want) {
    HANDLE h = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    char b[32];
    DWORD got = 0, n = 0;
    while (want[n])
        n++;
    int ok = ReadFile(h, b, sizeof b, &got, 0) && got == n;
    for (DWORD i = 0; ok && i < n; i++)
        ok = b[i] == want[i];
    CloseHandle(h);
    return ok;
}

/// `nNumberOfLinks` of `name`, or -1.
static long links(const WCHAR *name) {
    HANDLE h = CreateFileW(name, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return -1;
    BY_HANDLE_FILE_INFORMATION info;
    long n = GetFileInformationByHandle(h, &info) ? (long)info.nNumberOfLinks : -1;
    CloseHandle(h);
    return n;
}

static void show_links(const char *label, const WCHAR *name) {
    out(label);
    out(" ");
    dec(links(name));
    out("\n");
}

void entry(void) {
    DWORD n = GetTempPathW(MAX_PATH, dir_);
    if (n == 0 || n > MAX_PATH - 20)
        ExitProcess(1);
    const WCHAR *leaf = L"mw_hardlink";
    for (unsigned i = 0; leaf[i]; i++)
        dir_[n++] = leaf[i];
    dir_[n] = 0;
    CreateDirectoryW(dir_, 0);
    path(a_, L"a.txt");
    path(b_, L"b.txt");
    path(c_, L"c.txt");
    path(d_, L"d.txt");
    path(sub_, L"sub");
    path(miss_, L"missing\\x.txt");

    check("setup", write_file(a_, "first", CREATE_ALWAYS) && CreateDirectoryW(sub_, 0));
    show_links("links-before", a_);

    // Success's last error is not compared: no native run observed it.
    check("link-w", CreateHardLinkW(b_, a_, 0));
    check("link-reads-same", holds(b_, "first"));
    show_links("links-after", a_);
    show_links("links-of-new-name", b_);
    check("write-through-new", write_file(b_, "second", TRUNCATE_EXISTING));
    check("old-name-sees-write", holds(a_, "second"));

    SetLastError(12345);
    result("link-existing-file", CreateHardLinkW(b_, a_, 0));
    check("existing-file-kept", holds(b_, "second"));
    SetLastError(12345);
    result("link-existing-directory", CreateHardLinkW(sub_, a_, 0));
    SetLastError(12345);
    result("link-missing-source", CreateHardLinkW(c_, d_, 0));
    SetLastError(12345);
    result("link-missing-directory", CreateHardLinkW(miss_, a_, 0));

    check("link-a", CreateHardLinkA(narrow(cn_, c_), narrow(an_, a_), 0));
    check("link-a-reads-same", holds(c_, "second"));
    show_links("links-three", a_);

    check("delete-first-name", DeleteFileW(a_));
    check("others-remain", holds(b_, "second") && holds(c_, "second"));
    show_links("links-after-delete", b_);

    DeleteFileW(b_);
    DeleteFileW(c_);
    RemoveDirectoryW(sub_);
    check("cleanup", RemoveDirectoryW(dir_));
    ExitProcess(0);
}
