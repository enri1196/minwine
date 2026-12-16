// level: kernel32-only
// link: m11_dlldir_dly mingwex
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00 -Wl,-delayload=m11_dlldir_dly.dll
//
// M11 (Clair Obscur's XeLL plugin, D908): an observation-only probe of
// SetDllDirectoryW/A and GetDllDirectoryW/A and of where a load by bare
// name looks once a DLL directory is set. The game calls
// SetDllDirectoryW(<plugin>\Binaries\ThirdParty\Win64) and then reaches
// libxell.dll through a delay-load thunk (LoadLibraryExA(name, NULL, 0));
// minwine refused any directory but NULL and "" (ERROR_NOT_SUPPORTED).
// Microsoft documents the order application directory, DLL directory,
// System32, ...; not observed yet. No verdict and no golden: every line is
// "observe <case>-<name> <values>" and the program exits 0. No address,
// pid or path prints.
//
// Setup. The workflow ships m11_dlldir_tpl.dll, m11_dlldir_user.dll,
// m11_dlldir_dep.dll and m11_dlldir_dly.dll beside the program. It makes an
// m11dd-<pid> directory beside itself with "dd" (the DLL directory) and
// "cwd" (made the current directory) below it, copies m11_dlldir_tpl.dll
// as
//   m11dd-a.dll   into dd and cwd
//   m11dd-b.dll   into the application directory and dd
//   m11dd-c.dll   into dd only
// and moves m11_dlldir_dep.dll (the static import of m11_dlldir_user.dll)
// and m11_dlldir_dly.dll (delay-loaded by this program) into dd. Each is
// moved back and the copies removed at the end.
//
// A load prints "<state>-<name> <where> <error>": where is app, dd, cwd,
// system or other (the directory of GetModuleFileNameW of the module),
// or "fail" with the last error; the module is freed after.
// States, in order:
//   none     nothing set yet
//   set      SetDllDirectoryW(<dd>)
//   empty    SetDllDirectoryW("")
//   null     SetDllDirectoryW(NULL)
//   rel      SetDllDirectoryW("..\dd") with cwd current, then the current
//            directory changed to the m11dd-<pid> root ("rel-moved")
//   ansi     SetDllDirectoryA(<dd>)
//   slash    SetDllDirectoryW(<dd>\) (a trailing backslash)
// and, with <dd> set:
//   flags-<flag>   LoadLibraryExW(m11dd-c.dll) with LOAD_LIBRARY_SEARCH_*
//   static         LoadLibraryW(m11_dlldir_user.dll), whose import only dd
//                  holds ("static-dep" where the import came from), also
//                  before any directory is set ("static-none")
//   delay          a call through the delay-load thunk of dd_dly
//                  (libmingwex's __delayLoadHelper2: LoadLibraryExA);
//                  "delay-none" before the directory is set: its exception
//   ldr            ntdll's LdrLoadDll(NULL, ...) of m11dd-c.dll
// GetDllDirectoryW/A print "get<W|A>-<state> ret=<n|len|len+1> e=<error>
// text=same|empty|other" (len: the length of what was set) and, for set,
// the too-small cases.

#include "m11probe.h"

__declspec(dllimport) int dd_dly(void);

typedef LONG(NTAPI *ldr_load_fn)(PWSTR, PULONG, void *, HANDLE *);
typedef struct {
    USHORT Length, MaximumLength;
    PWSTR Buffer;
} ustr;

static WCHAR app_[MAX_PATH], root_[MAX_PATH], dd_[MAX_PATH], cwd_[MAX_PATH], sys_[MAX_PATH], start_[MAX_PATH];
static WCHAR p1_[MAX_PATH + 64], p2_[MAX_PATH + 64], got_[MAX_PATH + 64];
static char ddA_[MAX_PATH];
static ldr_load_fn ldr_load_;

static int copy_to(const WCHAR *from_dir, const WCHAR *from, const WCHAR *dir, const WCHAR *name) {
    join_w(p1_, from_dir, from);
    join_w(p2_, dir, name);
    return CopyFileW(p1_, p2_, FALSE) != 0;
}

static int move_to(const WCHAR *from_dir, const WCHAR *dir, const WCHAR *name) {
    join_w(p1_, from_dir, name);
    join_w(p2_, dir, name);
    return MoveFileW(p1_, p2_) != 0;
}

static void del(const WCHAR *dir, const WCHAR *name) {
    DeleteFileW(join_w(p1_, dir, name));
}

/// Which directory the module `h` was loaded from.
static const char *where(HMODULE h) {
    DWORD n = GetModuleFileNameW(h, got_, MAX_PATH + 64);
    if (!n || n >= MAX_PATH + 64)
        return "unknown";
    while (n && got_[n - 1] != '\\')
        n--;
    got_[n] = 0;
    return wieq(got_, app_) ? "app" : wieq(got_, dd_) ? "dd" : wieq(got_, cwd_) ? "cwd" : wieq(got_, sys_) ? "system" : "other";
}

/// "observe <state>-<label> <where>|fail <error>" for LoadLibraryExW(name, flags).
static void load(const char *state, const char *label, const WCHAR *name, DWORD flags) {
    SetLastError(12345);
    HMODULE h = LoadLibraryExW(name, 0, flags);
    DWORD e = GetLastError();
    head(state, label);
    if (h) {
        out(where(h));
        FreeLibrary(h);
    } else {
        out("fail ");
        dec(e);
    }
    out("\n");
}

/// The three template copies, by bare name.
static void loads(const char *state) {
    load(state, "a", L"m11dd-a.dll", 0);
    load(state, "b", L"m11dd-b.dll", 0);
    load(state, "c", L"m11dd-c.dll", 0);
}

static unsigned set_len_;
static const WCHAR *set_text_;

/// "observe getW-<state> ret=... e=... text=..." for GetDllDirectoryW(size).
static void get_w(const char *state, DWORD size) {
    static WCHAR buf[2 * MAX_PATH];
    buf[0] = 'Z', buf[1] = 0;
    SetLastError(12345);
    DWORD r = GetDllDirectoryW(size, size ? buf : 0);
    DWORD e = GetLastError();
    head("getW", state);
    out("ret=");
    if (set_len_ && r == set_len_)
        out("len");
    else if (set_len_ && r == set_len_ + 1)
        out("len+1");
    else
        dec(r);
    out(" e=");
    dec(e);
    out(" text=");
    if (!size)
        out("none");
    else if (buf[0] == 'Z' && buf[1] == 0)
        out("untouched");
    else if (!buf[0])
        out("empty");
    else
        out(set_text_ && weq(buf, set_text_) ? "same" : "other");
    out("\n");
}

static void get_a(const char *state, const char *expect) {
    static char buf[2 * MAX_PATH];
    buf[0] = 'Z', buf[1] = 0;
    SetLastError(12345);
    DWORD r = GetDllDirectoryA(sizeof buf, buf);
    DWORD e = GetLastError();
    head("getA", state);
    out("ret=");
    unsigned l = 0;
    while (expect && expect[l])
        l++;
    if (l && r == l)
        out("len");
    else
        dec(r);
    out(" e=");
    dec(e);
    int same = expect != 0;
    for (unsigned i = 0; same && i <= l; i++)
        same = buf[i] == expect[i];
    out(" text=");
    out(!buf[0] ? "empty" : same ? "same" : "other");
    out("\n");
}

static void set_w(const char *state, const WCHAR *dir) {
    SetLastError(12345);
    BOOL ok = SetDllDirectoryW(dir);
    DWORD e = GetLastError();
    head("set", state);
    out(ok ? "yes " : "no ");
    dec(e);
    out("\n");
    set_text_ = dir && *dir ? dir : 0;
    set_len_ = set_text_ ? wlen(set_text_) : 0;
}

static void ldr(const char *state, const WCHAR *name) {
    if (!ldr_load_)
        return;
    ustr us = {(USHORT)(2 * wlen(name)), (USHORT)(2 * wlen(name) + 2), (PWSTR)name};
    HANDLE h = 0;
    LONG s = ldr_load_(0, 0, &us, &h);
    head("ldr", state);
    if (s == 0) {
        out(where((HMODULE)h));
        FreeLibrary((HMODULE)h);
    } else {
        out("fail ");
        hex((unsigned long)s);
    }
    out("\n");
}

static void static_case(const char *state, const char *dep_label) {
    SetLastError(12345);
    HMODULE h = LoadLibraryW(L"m11_dlldir_user.dll");
    DWORD e = GetLastError();
    head("static", state);
    if (!h) {
        out("fail ");
        dec(e);
        out("\n");
        return;
    }
    out(where(h));
    out("\n");
    HMODULE d = GetModuleHandleW(L"m11_dlldir_dep.dll");
    obs_s("static", dep_label, d ? where(d) : "not-loaded");
    FreeLibrary(h);
}

static void delay_case(const char *state) {
    DWORD x = 0;
    int v = 0;
    __try {
        v = dd_dly();
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    head("delay", state);
    if (x) {
        out("exception ");
        hex(x);
    } else {
        out(v == 99 ? "called " : "wrong ");
        HMODULE d = GetModuleHandleW(L"m11_dlldir_dly.dll");
        out(d ? where(d) : "not-loaded");
    }
    out("\n");
}

void entry(void) {
    ldr_load_ = OPT(ldr_load_fn, GetModuleHandleA("ntdll.dll"), "LdrLoadDll");
    own_dir(app_, MAX_PATH);
    GetCurrentDirectoryW(MAX_PATH, start_);
    UINT sl = GetSystemDirectoryW(sys_, MAX_PATH);
    sys_[sl] = '\\', sys_[sl + 1] = 0;
    WCHAR *e = wput(root_, app_);
    e = wput(e, L"m11dd-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    join_w(dd_, root_, L"dd\\");
    join_w(cwd_, root_, L"cwd\\");
    obs_yn("probe", "directories",
           CreateDirectoryW(root_, 0) && CreateDirectoryW(dd_, 0) && CreateDirectoryW(cwd_, 0));
    obs_yn("probe", "copies",
           copy_to(app_, L"m11_dlldir_tpl.dll", dd_, L"m11dd-a.dll") &&
               copy_to(app_, L"m11_dlldir_tpl.dll", cwd_, L"m11dd-a.dll") &&
               copy_to(app_, L"m11_dlldir_tpl.dll", app_, L"m11dd-b.dll") &&
               copy_to(app_, L"m11_dlldir_tpl.dll", dd_, L"m11dd-b.dll") &&
               copy_to(app_, L"m11_dlldir_tpl.dll", dd_, L"m11dd-c.dll"));
    obs_yn("probe", "moves", move_to(app_, dd_, L"m11_dlldir_dep.dll") && move_to(app_, dd_, L"m11_dlldir_dly.dll"));
    obs_yn("probe", "cwd-set", SetCurrentDirectoryW(cwd_) != 0);
    // The directory without its trailing backslash, as the game passes it.
    static WCHAR dd_bare[MAX_PATH];
    wput(dd_bare, dd_);
    dd_bare[wlen(dd_bare) - 1] = 0;
    for (unsigned i = 0; dd_bare[i]; i++)
        ddA_[i] = (char)dd_bare[i];

    get_w("none", MAX_PATH);
    get_w("none-null", 0);
    loads("none");
    static_case("none", "none-dep");
    delay_case("none");
    ldr("none", L"m11dd-c.dll");

    set_w("set", dd_bare);
    get_w("set", MAX_PATH);
    get_w("set-null", 0);
    get_w("set-exact", set_len_);
    get_w("set-plus1", set_len_ + 1);
    get_w("set-one", 1);
    get_a("set", ddA_);
    loads("set");
    load("flags", "default-dirs", L"m11dd-c.dll", 0x1000);
    load("flags", "user-dirs", L"m11dd-c.dll", 0x400);
    load("flags", "system32", L"m11dd-c.dll", 0x800);
    load("flags", "application-dir", L"m11dd-c.dll", 0x200);
    load("flags", "altered", L"m11dd-c.dll", 0x8);
    static_case("set", "set-dep");
    delay_case("set");
    ldr("set", L"m11dd-c.dll");

    set_w("empty", L"");
    get_w("empty", MAX_PATH);
    loads("empty");

    set_w("null", 0);
    get_w("null", MAX_PATH);
    loads("null");

    set_w("rel", L"..\\dd");
    get_w("rel", MAX_PATH);
    load("rel", "c", L"m11dd-c.dll", 0);
    SetCurrentDirectoryW(root_);
    load("rel-moved", "c", L"m11dd-c.dll", 0);
    SetCurrentDirectoryW(cwd_);

    SetLastError(12345);
    BOOL ok = SetDllDirectoryA(ddA_);
    DWORD er = GetLastError();
    head("set", "ansi"), out(ok ? "yes " : "no "), dec(er), out("\n");
    set_text_ = dd_bare, set_len_ = wlen(dd_bare);
    get_w("ansi", MAX_PATH);
    load("ansi", "c", L"m11dd-c.dll", 0);

    set_w("slash", dd_);
    get_w("slash", MAX_PATH);
    load("slash", "c", L"m11dd-c.dll", 0);

    set_w("end", 0);
    SetCurrentDirectoryW(start_);
    del(app_, L"m11dd-b.dll");
    del(cwd_, L"m11dd-a.dll");
    del(dd_, L"m11dd-a.dll");
    del(dd_, L"m11dd-b.dll");
    del(dd_, L"m11dd-c.dll");
    // The delay-loaded DLL stays loaded: free the helper's reference
    // before it moves back.
    HMODULE d = GetModuleHandleW(L"m11_dlldir_dly.dll");
    if (d)
        FreeLibrary(d);
    obs_yn("probe", "moved-back", move_to(dd_, app_, L"m11_dlldir_dep.dll") && move_to(dd_, app_, L"m11_dlldir_dly.dll"));
    obs_yn("probe", "removed", RemoveDirectoryW(dd_) && RemoveDirectoryW(cwd_) && RemoveDirectoryW(root_));
    out("observe done 1\n");
    ExitProcess(0);
}
