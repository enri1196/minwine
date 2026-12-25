// level: kernel32-only
// link: m11_dlldir_dly mingwex
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00 -Wl,-delayload=m11_dlldir_dly.dll
//
// M11, Clair Obscur's XeLL plugin (D908): SetDllDirectoryW/A put a
// directory into the standard DLL search order after the application
// directory and before System32, for LoadLibrary(Ex) without
// LOAD_LIBRARY_SEARCH_* flags, for the static imports of a DLL loaded
// after the call, for a delay-load thunk (libmingwex's
// __delayLoadHelper2, LoadLibraryExA as the game's thunk) and for
// LOAD_LIBRARY_SEARCH_USER_DIRS and _DEFAULT_DIRS; GetDllDirectoryW/A
// return it.
//
// Self-checking (D49, oracle = no): the rules Windows showed in native run
// 49848658812 of tests/guest-progs/m11_dll_directory_probe.c (Windows
// Server 2025 10.0.26100; docs/m11-evidence/dll-directory/run-49848658812/;
// D908, D912), and the documented rank of the current directory after
// System32 (the run shows its presence only). Not a golden: Wine keeps
// the current directory after SetDllDirectoryW("") (D908). The checks:
//   - GetDllDirectoryW with none set: 0, an empty string, last error 0;
//     with a NULL buffer: 1, last error 0;
//   - a bare name only the current directory holds loads from there with
//     no DLL directory set and after SetDllDirectoryW(NULL), not with a
//     directory set nor after SetDllDirectoryW(""); the application
//     directory's copy wins over the current directory's;
//   - after SetDllDirectoryW(<dd>): the length without the NUL and the
//     same string, last error 0; a buffer of exactly that length or of one
//     unit: the length plus one, an empty string, last error 0;
//     GetDllDirectoryA: the string, the last error left as it was, and
//     the length (minwine's rule: the run's return differs from it and
//     cannot be worked out, D912);
//   - a bare name only <dd> holds loads from <dd>; one the application
//     directory also holds loads from there;
//   - LOAD_LIBRARY_SEARCH_USER_DIRS and _DEFAULT_DIRS find the <dd> copy,
//     LOAD_LIBRARY_SEARCH_SYSTEM32 does not;
//   - m11_dlldir_user.dll (beside the program) loads only once <dd> is
//     set, its import m11_dlldir_dep.dll then from <dd>;
//   - the delay-loaded m11_dlldir_dly.dll resolves from <dd>;
//   - after SetDllDirectoryW(NULL), the <dd>-only name fails with
//     ERROR_MOD_NOT_FOUND and GetDllDirectoryW is 0 again; SetDllDirectoryA
//     sets it again.
//   - the directories of PATH end the standard order (D1210: Microsoft
//     documents it, no Windows run has shown it here): a name only one of
//     them holds loads from it with no DLL directory, with one and after
//     SetDllDirectoryW(""); the application directory's, the current
//     directory's and <dd>'s copies win over it; search flags leave it
//     out; it is the variable of the moment, and without the directory in
//     it the name is not found.
// The program makes an m11ddc-<pid> directory beside itself with "dd",
// "path" and "cwd" below it; "cwd" is the current directory while it runs.
// The DLLs beside the program: m11_dlldir_tpl.dll (copied under other
// names), m11_dlldir_user.dll, and m11_dlldir_dep.dll and
// m11_dlldir_dly.dll, which the program moves into <dd> and back.
// Prints "FAIL <what>" for each difference, then
// "m11 dll directory: pass|fail"; exits with the failure count. Prints no
// address, pid or host path.

#include "m11probe.h"

__declspec(dllimport) int dd_dly(void);

static int failures;
static WCHAR app_[MAX_PATH], root_[MAX_PATH], dd_[MAX_PATH], dd_bare_[MAX_PATH], cwd_[MAX_PATH], start_[MAX_PATH];
static WCHAR pd_[MAX_PATH], path_[32768], new_path_[32768 + MAX_PATH];
static WCHAR p1_[MAX_PATH + 64], p2_[MAX_PATH + 64], got_[MAX_PATH + 64];
static char dd_a_[MAX_PATH];

static void verify(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static int copy_to(const WCHAR *dir, const WCHAR *name) {
    join_w(p1_, app_, L"m11_dlldir_tpl.dll");
    join_w(p2_, dir, name);
    return CopyFileW(p1_, p2_, FALSE) != 0;
}

static int move_to(const WCHAR *from_dir, const WCHAR *dir, const WCHAR *name) {
    join_w(p1_, from_dir, name);
    join_w(p2_, dir, name);
    return MoveFileW(p1_, p2_) != 0;
}

/// Whether module `h` came from directory `dir`.
static int from(HMODULE h, const WCHAR *dir) {
    DWORD n = GetModuleFileNameW(h, got_, MAX_PATH + 64);
    if (!n || n >= MAX_PATH + 64)
        return 0;
    while (n && got_[n - 1] != '\\')
        n--;
    got_[n] = 0;
    return wieq(got_, dir);
}

/// LoadLibraryExW(name, flags) loads from `dir` (NULL: fails with
/// ERROR_MOD_NOT_FOUND); the module is freed again.
static void load_from(const char *what, const WCHAR *name, DWORD flags, const WCHAR *dir) {
    SetLastError(12345);
    HMODULE h = LoadLibraryExW(name, 0, flags);
    DWORD e = GetLastError();
    if (!dir) {
        verify(what, !h && e == ERROR_MOD_NOT_FOUND);
    } else {
        verify(what, h && from(h, dir));
    }
    if (h)
        FreeLibrary(h);
}

void entry(void) {
    own_dir(app_, MAX_PATH);
    WCHAR *e = wput(root_, app_);
    e = wput(e, L"m11ddc-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    join_w(dd_, root_, L"dd\\");
    join_w(cwd_, root_, L"cwd\\");
    join_w(pd_, root_, L"path\\");
    GetCurrentDirectoryW(MAX_PATH, start_);
    wput(dd_bare_, dd_);
    dd_bare_[wlen(dd_bare_) - 1] = 0;
    for (unsigned i = 0; dd_bare_[i]; i++)
        dd_a_[i] = (char)dd_bare_[i];
    unsigned len = wlen(dd_bare_);
    verify("setup: directories", CreateDirectoryW(root_, 0) && CreateDirectoryW(dd_, 0) && CreateDirectoryW(cwd_, 0) &&
                                     CreateDirectoryW(pd_, 0));
    verify("setup: copies", copy_to(dd_, L"m11ddc-only.dll") && copy_to(dd_, L"m11ddc-both.dll") &&
                                copy_to(app_, L"m11ddc-both.dll") && copy_to(cwd_, L"m11ddc-cwd.dll") &&
                                copy_to(cwd_, L"m11ddc-appcwd.dll") && copy_to(app_, L"m11ddc-appcwd.dll"));
    verify("setup: copies for PATH", copy_to(pd_, L"m11ddc-path.dll") && copy_to(pd_, L"m11ddc-only.dll") &&
                                         copy_to(pd_, L"m11ddc-both.dll") && copy_to(pd_, L"m11ddc-cwd.dll"));
    verify("setup: current directory", SetCurrentDirectoryW(cwd_));
    verify("setup: moves", move_to(app_, dd_, L"m11_dlldir_dep.dll") && move_to(app_, dd_, L"m11_dlldir_dly.dll"));

    static WCHAR buf[2 * MAX_PATH];
    static char abuf[2 * MAX_PATH];
    buf[0] = 'Z';
    SetLastError(12345);
    verify("GetDllDirectoryW none: 0", GetDllDirectoryW(MAX_PATH, buf) == 0 && buf[0] == 0);
    verify("GetDllDirectoryW none: error 0", GetLastError() == 0);
    SetLastError(12345);
    verify("GetDllDirectoryW none NULL: 1", GetDllDirectoryW(0, 0) == 1);
    verify("GetDllDirectoryW none NULL: error 0", GetLastError() == 0);
    load_from("LoadLibraryW none: dd-only not found", L"m11ddc-only.dll", 0, 0);
    load_from("LoadLibraryW none: cwd-only from cwd", L"m11ddc-cwd.dll", 0, cwd_);
    load_from("LoadLibraryW none: app before cwd", L"m11ddc-appcwd.dll", 0, app_);
    load_from("LoadLibraryExW system32 only: not cwd", L"m11ddc-cwd.dll", 0x800, 0);
    load_from("LoadLibraryExW default dirs: not cwd", L"m11ddc-cwd.dll", 0x1000, 0);
    load_from("LoadLibraryW none: user not found", L"m11_dlldir_user.dll", 0, 0);

    verify("SetDllDirectoryW dd", SetDllDirectoryW(dd_bare_));
    SetLastError(12345);
    verify("GetDllDirectoryW: length", GetDllDirectoryW(MAX_PATH, buf) == len);
    verify("GetDllDirectoryW: error 0", GetLastError() == 0);
    verify("GetDllDirectoryW: text", weq(buf, dd_bare_));
    SetLastError(12345);
    verify("GetDllDirectoryW exact: needs length + 1", GetDllDirectoryW(len, buf) == len + 1 && buf[0] == 0);
    verify("GetDllDirectoryW exact: error 0", GetLastError() == 0);
    SetLastError(12345);
    verify("GetDllDirectoryW one: needs length + 1", GetDllDirectoryW(1, buf) == len + 1 && buf[0] == 0);
    verify("GetDllDirectoryW one: error 0", GetLastError() == 0);
    SetLastError(12345);
    verify("GetDllDirectoryW NULL: needs length + 1", GetDllDirectoryW(0, 0) == len + 1);
    verify("GetDllDirectoryW NULL: error 0", GetLastError() == 0);
    SetLastError(12345);
    verify("GetDllDirectoryA: length", GetDllDirectoryA(sizeof abuf, abuf) == len);
    verify("GetDllDirectoryA: error left", GetLastError() == 12345);
    int same = 1;
    for (unsigned i = 0; i <= len; i++)
        same &= abuf[i] == dd_a_[i];
    verify("GetDllDirectoryA: text", same);

    load_from("LoadLibraryW dd-only", L"m11ddc-only.dll", 0, dd_);
    load_from("LoadLibraryW app and dd: app first", L"m11ddc-both.dll", 0, app_);
    load_from("LoadLibraryW dd set: cwd-only not found", L"m11ddc-cwd.dll", 0, 0);
    load_from("LoadLibraryExW user dirs", L"m11ddc-only.dll", 0x400, dd_);
    load_from("LoadLibraryExW default dirs", L"m11ddc-only.dll", 0x1000, dd_);
    load_from("LoadLibraryExW system32 only", L"m11ddc-only.dll", 0x800, 0);

    SetLastError(12345);
    HMODULE u = LoadLibraryW(L"m11_dlldir_user.dll");
    verify("static: user loads", u && from(u, app_));
    HMODULE d = GetModuleHandleW(L"m11_dlldir_dep.dll");
    verify("static: its import from dd", d && from(d, dd_));
    if (u) {
        int (*f)(void) = (int (*)(void))(void *)GetProcAddress(u, "dd_user");
        verify("static: dd_user", f && f() == 42);
        FreeLibrary(u);
    }

    DWORD x = 0;
    int v = 0;
    __try {
        v = dd_dly();
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    verify("delay: no exception", x == 0);
    verify("delay: dd_dly", v == 99);
    HMODULE dl = GetModuleHandleW(L"m11_dlldir_dly.dll");
    verify("delay: from dd", dl && from(dl, dd_));

    verify("SetDllDirectoryW NULL", SetDllDirectoryW(0));
    verify("GetDllDirectoryW NULL: 0", GetDllDirectoryW(MAX_PATH, buf) == 0 && buf[0] == 0);
    load_from("LoadLibraryW after NULL: not found", L"m11ddc-only.dll", 0, 0);
    load_from("LoadLibraryW after NULL: cwd-only from cwd", L"m11ddc-cwd.dll", 0, cwd_);
    verify("SetDllDirectoryA dd", SetDllDirectoryA(dd_a_));
    verify("GetDllDirectoryW after A: text", GetDllDirectoryW(MAX_PATH, buf) == len && weq(buf, dd_bare_));
    load_from("LoadLibraryW after A", L"m11ddc-only.dll", 0, dd_);
    verify("SetDllDirectoryW empty", SetDllDirectoryW(L""));
    verify("GetDllDirectoryW empty: 0", GetDllDirectoryW(MAX_PATH, buf) == 0);
    load_from("LoadLibraryW after empty: not found", L"m11ddc-only.dll", 0, 0);
    load_from("LoadLibraryW after empty: cwd-only not found", L"m11ddc-cwd.dll", 0, 0);
    load_from("LoadLibraryW after empty: app copy", L"m11ddc-appcwd.dll", 0, app_);
    verify("SetDllDirectoryW NULL again", SetDllDirectoryW(0));
    load_from("LoadLibraryW NULL again: cwd-only from cwd", L"m11ddc-cwd.dll", 0, cwd_);

    DWORD had = GetEnvironmentVariableW(L"PATH", path_, 32768);
    load_from("PATH without it: not found", L"m11ddc-path.dll", 0, 0);
    e = wput(new_path_, pd_);
    if (had) {
        e = wput(e, L";");
        wput(e, path_);
    }
    verify("PATH set", had < 32768 && SetEnvironmentVariableW(L"PATH", new_path_));
    load_from("PATH: from it", L"m11ddc-path.dll", 0, pd_);
    load_from("PATH: app first", L"m11ddc-both.dll", 0, app_);
    load_from("PATH: cwd first", L"m11ddc-cwd.dll", 0, cwd_);
    load_from("PATH: not with system32 only", L"m11ddc-path.dll", 0x800, 0);
    load_from("PATH: not with default dirs", L"m11ddc-path.dll", 0x1000, 0);
    verify("PATH: SetDllDirectoryW dd", SetDllDirectoryW(dd_bare_));
    load_from("PATH, dd: from it", L"m11ddc-path.dll", 0, pd_);
    load_from("PATH, dd: dd first", L"m11ddc-only.dll", 0, dd_);
    load_from("PATH, dd: no cwd", L"m11ddc-cwd.dll", 0, pd_);
    verify("PATH: SetDllDirectoryW empty", SetDllDirectoryW(L""));
    load_from("PATH, empty: from it", L"m11ddc-path.dll", 0, pd_);
    load_from("PATH, empty: no cwd", L"m11ddc-cwd.dll", 0, pd_);
    verify("PATH: SetDllDirectoryW NULL", SetDllDirectoryW(0));
    verify("PATH put back", SetEnvironmentVariableW(L"PATH", had ? path_ : 0));
    load_from("PATH put back: not found", L"m11ddc-path.dll", 0, 0);
    SetCurrentDirectoryW(start_);

    if (dl)
        FreeLibrary(dl);
    DeleteFileW(join_w(p1_, dd_, L"m11ddc-only.dll"));
    DeleteFileW(join_w(p1_, dd_, L"m11ddc-both.dll"));
    DeleteFileW(join_w(p1_, app_, L"m11ddc-both.dll"));
    DeleteFileW(join_w(p1_, app_, L"m11ddc-appcwd.dll"));
    DeleteFileW(join_w(p1_, cwd_, L"m11ddc-appcwd.dll"));
    DeleteFileW(join_w(p1_, cwd_, L"m11ddc-cwd.dll"));
    DeleteFileW(join_w(p1_, pd_, L"m11ddc-path.dll"));
    DeleteFileW(join_w(p1_, pd_, L"m11ddc-only.dll"));
    DeleteFileW(join_w(p1_, pd_, L"m11ddc-both.dll"));
    DeleteFileW(join_w(p1_, pd_, L"m11ddc-cwd.dll"));
    verify("cleanup: moved back",
           move_to(dd_, app_, L"m11_dlldir_dep.dll") && move_to(dd_, app_, L"m11_dlldir_dly.dll"));
    verify("cleanup: removed", RemoveDirectoryW(dd_) && RemoveDirectoryW(cwd_) && RemoveDirectoryW(pd_) &&
                                    RemoveDirectoryW(root_));
    out(failures ? "m11 dll directory: fail\n" : "m11 dll directory: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
