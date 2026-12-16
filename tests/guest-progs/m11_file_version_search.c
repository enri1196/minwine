// level: kernel32-only
// link: ntdll version
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11, Clair Obscur's Unreal bootstrapper (D902): GetFileVersionInfoSizeW,
// GetFileVersionInfoW and the rest of the family search for a bare file
// name (no `\`, `/` or drive) as LoadLibrary does, so the bootstrapper's
// check of "msvcp140_2.dll" and "vcruntime140_1.dll" finds System32's
// copies and their Visual C++ runtime version (D855, D902), and then loads
// them.
//
// Self-checking (D49, oracle = no): the rules are those Windows showed in
// native run 49818248262 (docs/m11-evidence/file-version-search,
// tests/guest-progs/m11_file_version_search_probe.c), whose answers depend
// on Windows' own DLLs and so cannot be a golden:
//   - a bare name only in the application directory is found there, one
//     only in the current directory there, and one in both is the
//     application directory's;
//   - System32's msvcp140_2.dll and vcruntime140_1.dll are found by bare
//     name, with the file version of their full path;
//   - a name found nowhere fails with error 2;
//   - "sub\<name>" is taken from the current directory, and a bare name
//     that only that sub directory has is not found (error 2);
//   - GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL) searches the same
//     (taken from kernelbase.dll, which exports it on Windows too; minwine's
//     version.dll does not forward it).
// The copies are minwine's msvcp140.dll ("A") and vcruntime140.dll ("B"),
// whose version blocks differ in size; a copy is told apart by that size.
// The bootstrapper's own floor, 14.38.33130, is checked for the two runtime
// DLLs, then LoadLibraryW and FreeLibrary of each bare name, as it does.
// Prints "FAIL <what>" for each difference, then
// "m11 file version search: pass|fail"; exits with the failure count.
// Prints no address, pid or host path.

#include "m11probe.h"

typedef DWORD(WINAPI *size_ex_fn)(DWORD, const WCHAR *, DWORD *);

static int failures;
static WCHAR app_[MAX_PATH], work_[MAX_PATH], sub_[MAX_PATH], sys_[MAX_PATH], start_[MAX_PATH];
static WCHAR p1_[MAX_PATH + 64], p2_[MAX_PATH + 64];
static unsigned char blk_[1 << 16];

static void verify(const char *label, const char *what, int ok) {
    out(label);
    out(" ");
    out(what);
    out(ok ? " yes\n" : " no\n");
    if (!ok) {
        failures++;
        out("FAIL ");
        out(label);
        out(" ");
        out(what);
        out("\n");
    }
}

/// The size for the full path `dir` + `name`, 0 if none.
static DWORD size_at(const WCHAR *dir, const WCHAR *name) {
    DWORD h = 0;
    return GetFileVersionInfoSizeW(join_w(p2_, dir, name), &h);
}

/// The file version (MS << 32 | LS) of the block of `name` (as given) whose
/// size is `n`, 0 if none.
static unsigned long long fixed_of(const WCHAR *name, DWORD n) {
    if (!n || n > sizeof blk_ || !GetFileVersionInfoW(name, 0, n, blk_))
        return 0;
    VS_FIXEDFILEINFO *f = 0;
    UINT l = 0;
    if (!VerQueryValueW(blk_, L"\\", (void **)&f, &l) || !f || l < sizeof *f)
        return 0;
    return ((unsigned long long)f->dwFileVersionMS << 32) | f->dwFileVersionLS;
}

static int copy_to(const WCHAR *from, const WCHAR *dir, const WCHAR *name) {
    join_w(p1_, sys_, from);
    join_w(p2_, dir, name);
    return CopyFileW(p1_, p2_, FALSE) != 0;
}

static void del(const WCHAR *dir, const WCHAR *name) {
    DeleteFileW(join_w(p1_, dir, name));
}

/// `name` (as given) is found, and its size is that of `dir` + `file`.
static void found_in(const char *label, const WCHAR *name, const WCHAR *dir, const WCHAR *file) {
    DWORD h = 0;
    SetLastError(12345);
    DWORD n = GetFileVersionInfoSizeW(name, &h);
    verify(label, "size", n != 0);
    if (!n)
        return;
    verify(label, "same-size-as-its-copy", n == size_at(dir, file));
    SetLastError(12345);
    verify(label, "info", n <= sizeof blk_ && GetFileVersionInfoW(name, 0, n, blk_));
    unsigned long long got = fixed_of(name, n);
    join_w(p1_, dir, file);
    verify(label, "fixed-version-of-its-copy", got && got == fixed_of(p1_, size_at(dir, file)));
}

/// `name` (as given) is not found: size 0 and error 2.
static void not_found(const char *label, const WCHAR *name) {
    DWORD h = 0;
    SetLastError(12345);
    DWORD n = GetFileVersionInfoSizeW(name, &h);
    DWORD e = GetLastError();
    verify(label, "size-0", n == 0);
    verify(label, "error-2", e == ERROR_FILE_NOT_FOUND);
    SetLastError(12345);
    verify(label, "info-fails", !GetFileVersionInfoW(name, 0, sizeof blk_, blk_));
    verify(label, "info-error-2", GetLastError() == ERROR_FILE_NOT_FOUND);
}

/// The bootstrapper's check of one runtime DLL: the bare name's version is
/// System32's and at least 14.38.33130, then the DLL loads.
static void runtime(const char *label, const WCHAR *name, const char *ansi) {
    found_in(label, name, sys_, name);
    DWORD h = 0;
    unsigned long long v = fixed_of(name, GetFileVersionInfoSizeW(name, &h));
    unsigned long long floor = (14ull << 48) | (38ull << 32) | (33130ull << 16);
    verify(label, "at-least-14.38.33130", v >= floor);
    verify(label, "ansi-size", GetFileVersionInfoSizeA(ansi, &h) != 0);
    HMODULE m = LoadLibraryW(name);
    verify(label, "load", m != 0);
    if (m)
        verify(label, "free", FreeLibrary(m));
}

void entry(void) {
    own_dir(app_, MAX_PATH);
    GetCurrentDirectoryW(MAX_PATH, start_);
    UINT sl = GetSystemDirectoryW(sys_, MAX_PATH);
    sys_[sl] = '\\', sys_[sl + 1] = 0;
    WCHAR *e = wput(work_, app_);
    e = wput(e, L"m11fvs-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    verify("setup", "work-directory", CreateDirectoryW(work_, 0) != 0);
    join_w(sub_, work_, L"sub\\");
    verify("setup", "sub-directory", CreateDirectoryW(sub_, 0) != 0);
    DWORD a = size_at(sys_, L"msvcp140.dll"), b = size_at(sys_, L"vcruntime140.dll");
    verify("setup", "a-b-differ", a && b && a != b);
    verify("setup", "copies",
          copy_to(L"msvcp140.dll", app_, L"m11fvs-app.dll") && copy_to(L"vcruntime140.dll", work_, L"m11fvs-cwd.dll") &&
              copy_to(L"msvcp140.dll", app_, L"m11fvs-both.dll") &&
              copy_to(L"vcruntime140.dll", work_, L"m11fvs-both.dll") &&
              copy_to(L"vcruntime140.dll", sub_, L"m11fvs-sub.dll"));
    verify("setup", "cwd-set", SetCurrentDirectoryW(work_) != 0);

    runtime("system-msvcp140_2", L"msvcp140_2.dll", "msvcp140_2.dll");
    runtime("system-vcruntime140_1", L"vcruntime140_1.dll", "vcruntime140_1.dll");
    found_in("app-only", L"m11fvs-app.dll", app_, L"m11fvs-app.dll");
    found_in("cwd-only", L"m11fvs-cwd.dll", work_, L"m11fvs-cwd.dll");
    found_in("app-and-cwd", L"m11fvs-both.dll", app_, L"m11fvs-both.dll");
    not_found("missing", L"m11fvs-missing.dll");
    found_in("relative", L"sub\\m11fvs-sub.dll", sub_, L"m11fvs-sub.dll");
    not_found("relative-bare", L"m11fvs-sub.dll");
    {
        size_ex_fn size_ex = OPT(size_ex_fn, LoadLibraryA("kernelbase.dll"), "GetFileVersionInfoSizeExW");
        DWORD h = 0;
        DWORD n = size_ex ? size_ex(FILE_VER_GET_NEUTRAL, L"m11fvs-cwd.dll", &h) : 0;
        verify("ex-flags", "matches-cwd", n && n == size_at(work_, L"m11fvs-cwd.dll"));
    }

    SetCurrentDirectoryW(start_);
    del(app_, L"m11fvs-app.dll");
    del(app_, L"m11fvs-both.dll");
    del(work_, L"m11fvs-cwd.dll");
    del(work_, L"m11fvs-both.dll");
    del(sub_, L"m11fvs-sub.dll");
    verify("cleanup", "sub-removed", RemoveDirectoryW(sub_) != 0);
    verify("cleanup", "work-directory-removed", RemoveDirectoryW(work_) != 0);
    out(failures ? "m11 file version search: fail\n" : "m11 file version search: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
