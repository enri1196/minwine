// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 (Clair Obscur's Unreal bootstrapper): an observation-only probe of
// where GetFileVersionInfoSizeW and GetFileVersionInfoW look for a file
// named without a path. The bootstrapper passes the bare names
// "msvcp140_2.dll" and "vcruntime140_1.dll" and shows "Microsoft Visual
// C++ Runtime is required" when the lookup fails; minwine opens the bare
// name in the current directory only. Microsoft documents a LoadLibrary
// search for a name without a full path; the order is not observed yet.
// No verdict and no golden: every line is "observe <case>-<name> <values>"
// and the program exits 0.
//
// The program copies two system DLLs with version blocks of different
// sizes (kernel32.dll as "A", version.dll as "B") under made-up names:
// into its own directory (the application directory), into an m11fv-<pid>
// work directory that becomes the current directory, and into a "sub"
// directory below it. A copy is told apart by the size
// GetFileVersionInfoSizeW returns for it by full path. Each case prints
//   size     yes/no and the error
//   found    which copy the size matches: app, cwd, system, sub or other
//   info     GetFileVersionInfoW with that size: yes/no and the error
//   fixed    the VS_FIXEDFILEINFO version matches the copy's (yes/no)
// The cases:
//   app-only     a name only in the application directory
//   cwd-only     a name only in the current directory
//   app-and-cwd  the same name in both (A in the app directory, B in cwd)
//   sys-and-app  "dbghelp.dll", in System32 and as a copy of A in the
//                application directory (removed again before the end)
//   system       "msvcp140_2.dll", "vcruntime140_1.dll", "kernel32.dll"
//   missing      a name nowhere
//   relative     "sub\<name>", only in the sub directory
//   ex-flags     GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL) on cwd-only
// The copies and directories are removed.

#include "m11probe.h"

typedef DWORD(WINAPI *size_fn)(const WCHAR *, DWORD *);
typedef BOOL(WINAPI *info_fn)(const WCHAR *, DWORD, DWORD, void *);
typedef DWORD(WINAPI *size_ex_fn)(DWORD, const WCHAR *, DWORD *);
typedef BOOL(WINAPI *query_fn)(const void *, const WCHAR *, void **, UINT *);

static size_fn size_;
static info_fn info_;
static size_ex_fn size_ex_;
static query_fn query_;

static WCHAR app_[MAX_PATH], work_[MAX_PATH], sub_[MAX_PATH], sys_[MAX_PATH], start_[MAX_PATH];
static WCHAR p1_[MAX_PATH + 64], p2_[MAX_PATH + 64];
static unsigned char blk_[1 << 20];

/// The size for the full path `dir` + `name`, 0 if none.
static DWORD size_at(const WCHAR *dir, const WCHAR *name) {
    DWORD h = 0;
    return size_(join_w(p2_, dir, name), &h);
}

/// The version (MS << 32 | LS) in the block of `path`, 0 if none.
static unsigned long long fixed_of(const WCHAR *path, DWORD n) {
    if (!n || n > sizeof blk_ || !info_(path, 0, n, blk_))
        return 0;
    VS_FIXEDFILEINFO *f = 0;
    UINT l = 0;
    if (!query_ || !query_(blk_, L"\\", (void **)&f, &l) || !f || l < sizeof *f)
        return 0;
    return ((unsigned long long)f->dwFileVersionMS << 32) | f->dwFileVersionLS;
}

static int copy_to(const WCHAR *from_dir, const WCHAR *from, const WCHAR *dir, const WCHAR *name) {
    join_w(p1_, from_dir, from);
    join_w(p2_, dir, name);
    return CopyFileW(p1_, p2_, FALSE) != 0;
}

static void del(const WCHAR *dir, const WCHAR *name) {
    DeleteFileW(join_w(p1_, dir, name));
}

/// Look up `name` as given and print the lines for `label`. `cands` are
/// the directories it might come from, with their labels.
static void look(const char *label, const WCHAR *name, const WCHAR *const *dirs, const char *const *dir_names,
                 const WCHAR *const *dir_files, unsigned ndirs) {
    DWORD h = 0;
    SetLastError(12345);
    DWORD n = size_(name, &h);
    DWORD e = GetLastError();
    head(label, "size"), out(yn(n != 0)), out(" "), dec(n ? 0 : (long long)e), out("\n");
    if (!n)
        return;
    const char *which = "other";
    unsigned idx = ndirs;
    for (unsigned i = 0; i < ndirs; i++) {
        if (size_at(dirs[i], dir_files[i]) == n) {
            which = dir_names[i], idx = i;
            break;
        }
    }
    obs_s(label, "found", which);
    SetLastError(12345);
    BOOL ok = n <= sizeof blk_ && info_(name, 0, n, blk_);
    e = GetLastError();
    head(label, "info"), out(yn(ok)), out(" "), dec(ok ? 0 : (long long)e), out("\n");
    if (ok && idx < ndirs) {
        VS_FIXEDFILEINFO *f = 0;
        UINT l = 0;
        unsigned long long got = 0;
        if (query_ && query_(blk_, L"\\", (void **)&f, &l) && f && l >= sizeof *f)
            got = ((unsigned long long)f->dwFileVersionMS << 32) | f->dwFileVersionLS;
        join_w(p1_, dirs[idx], dir_files[idx]);
        unsigned long long want = fixed_of(p1_, size_at(dirs[idx], dir_files[idx]));
        obs_yn(label, "fixed", got && got == want);
    }
}

void entry(void) {
    HMODULE v = LoadLibraryA("version.dll");
    obs_yn("probe", "version-loaded", v != 0);
    size_ = OPT(size_fn, v, "GetFileVersionInfoSizeW");
    info_ = OPT(info_fn, v, "GetFileVersionInfoW");
    size_ex_ = OPT(size_ex_fn, v, "GetFileVersionInfoSizeExW");
    query_ = OPT(query_fn, v, "VerQueryValueW");
    if (!size_ || !info_) {
        out("observe done 1\n");
        ExitProcess(0);
    }
    own_dir(app_, MAX_PATH);
    GetCurrentDirectoryW(MAX_PATH, start_);
    UINT sl = GetSystemDirectoryW(sys_, MAX_PATH);
    sys_[sl] = '\\', sys_[sl + 1] = 0;
    WCHAR *e = wput(work_, app_);
    e = wput(e, L"m11fv-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    obs_yn("probe", "work-directory", CreateDirectoryW(work_, 0) != 0);
    join_w(sub_, work_, L"sub\\");
    obs_yn("probe", "sub-directory", CreateDirectoryW(sub_, 0) != 0);

    DWORD a = size_at(sys_, L"kernel32.dll"), b = size_at(sys_, L"version.dll");
    obs_yn("probe", "a-b-differ", a && b && a != b);

    obs_yn("probe", "copies",
           copy_to(sys_, L"kernel32.dll", app_, L"m11fv-app.dll") &&
               copy_to(sys_, L"version.dll", work_, L"m11fv-cwd.dll") &&
               copy_to(sys_, L"kernel32.dll", app_, L"m11fv-both.dll") &&
               copy_to(sys_, L"version.dll", work_, L"m11fv-both.dll") &&
               copy_to(sys_, L"version.dll", sub_, L"m11fv-sub.dll"));
    obs_yn("probe", "cwd-set", SetCurrentDirectoryW(work_) != 0);

    {
        const WCHAR *d[] = {app_, work_, sys_};
        const char *n[] = {"app", "cwd", "system"};
        const WCHAR *f[] = {L"m11fv-app.dll", L"m11fv-app.dll", L"m11fv-app.dll"};
        look("app-only", L"m11fv-app.dll", d, n, f, 3);
    }
    {
        const WCHAR *d[] = {app_, work_, sys_};
        const char *n[] = {"app", "cwd", "system"};
        const WCHAR *f[] = {L"m11fv-cwd.dll", L"m11fv-cwd.dll", L"m11fv-cwd.dll"};
        look("cwd-only", L"m11fv-cwd.dll", d, n, f, 3);
    }
    {
        const WCHAR *d[] = {app_, work_};
        const char *n[] = {"app", "cwd"};
        const WCHAR *f[] = {L"m11fv-both.dll", L"m11fv-both.dll"};
        look("app-and-cwd", L"m11fv-both.dll", d, n, f, 2);
    }
    {
        // A copy of A named dbghelp.dll in the application directory; the
        // system's dbghelp.dll has its own block size.
        int c = copy_to(sys_, L"kernel32.dll", app_, L"dbghelp.dll");
        obs_yn("sys-and-app", "copied", c);
        obs_yn("sys-and-app", "sizes-differ", size_at(sys_, L"dbghelp.dll") != size_at(app_, L"dbghelp.dll"));
        const WCHAR *d[] = {app_, sys_};
        const char *n[] = {"app", "system"};
        const WCHAR *f[] = {L"dbghelp.dll", L"dbghelp.dll"};
        if (c)
            look("sys-and-app", L"dbghelp.dll", d, n, f, 2);
        del(app_, L"dbghelp.dll");
    }
    {
        const WCHAR *names[] = {L"msvcp140_2.dll", L"vcruntime140_1.dll", L"kernel32.dll"};
        const char *labels[] = {"system-msvcp140_2", "system-vcruntime140_1", "system-kernel32"};
        for (int i = 0; i < 3; i++) {
            obs_yn(labels[i], "in-system32", size_at(sys_, names[i]) != 0);
            const WCHAR *d[] = {sys_, app_, work_};
            const char *n[] = {"system", "app", "cwd"};
            const WCHAR *f[] = {names[i], names[i], names[i]};
            look(labels[i], names[i], d, n, f, 3);
        }
    }
    {
        const WCHAR *d[] = {app_};
        const char *n[] = {"app"};
        const WCHAR *f[] = {L"m11fv-missing.dll"};
        look("missing", L"m11fv-missing.dll", d, n, f, 1);
    }
    {
        const WCHAR *d[] = {sub_, app_};
        const char *n[] = {"sub", "app"};
        const WCHAR *f[] = {L"m11fv-sub.dll", L"m11fv-sub.dll"};
        look("relative", L"sub\\m11fv-sub.dll", d, n, f, 2);
        look("relative-bare", L"m11fv-sub.dll", d, n, f, 2);
    }
    if (size_ex_) {
        DWORD h = 0;
        SetLastError(12345);
        DWORD n = size_ex_(2 /* FILE_VER_GET_NEUTRAL */, L"m11fv-cwd.dll", &h);
        DWORD er = GetLastError();
        head("ex-flags", "size"), out(yn(n != 0)), out(" "), dec(n ? 0 : (long long)er), out("\n");
        obs_yn("ex-flags", "matches-cwd", n && n == size_at(work_, L"m11fv-cwd.dll"));
    }

    SetCurrentDirectoryW(start_);
    del(app_, L"m11fv-app.dll");
    del(app_, L"m11fv-both.dll");
    del(work_, L"m11fv-cwd.dll");
    del(work_, L"m11fv-both.dll");
    del(sub_, L"m11fv-sub.dll");
    obs_yn("probe", "sub-removed", RemoveDirectoryW(sub_) != 0);
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(work_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
