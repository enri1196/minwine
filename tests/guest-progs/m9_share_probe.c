// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 4: an observation-only probe of share modes,
// delete-on-close, the delete disposition and rename across processes on
// native Windows. It makes no verdict and has no golden: every line is
// "observe <name> <value>". For a call the value is its Win32 error (0 for
// success) and, after a failure, "st=" and RtlGetLastNtStatus in hex; for a
// child the value is its exit code (its call's Win32 error, 0 for success);
// "exists" lines are 1 if GetFileAttributesW finds the name. Families:
// - share: a child holds the file with given access and share; this process
//   opens it with others (and the same pairs within one process); an
//   attribute-only holder, a DELETE-access holder; a holder that is
//   terminated; an inherited handle that outlives the parent's; a narrowed
//   duplicate; a hard link;
// - delete: FILE_FLAG_DELETE_ON_CLOSE held by a child or by this process
//   while the other holds the file; the delete disposition (classic, reset,
//   and POSIX) with another process holding the file; new opens of a file
//   with a delete pending; a child terminated with a delete pending, alone
//   and with this process holding the file; DeleteFileW and a
//   delete-on-close open against a holder with and without FILE_SHARE_DELETE;
// - rename: MoveFileExW of a file another process holds, with and without
//   FILE_SHARE_DELETE; MOVEFILE_REPLACE_EXISTING over a held target (share
//   delete, no share delete, attribute-only); a POSIX rename over a held
//   target; a directory renamed while a child holds a file inside it.
//
// No call blocks without a bound: a child is waited for with a timeout and
// then terminated. The program runs children of itself ("c <op> ..."),
// prints "m9 share probe: done" and exits 0.

#include "k32.h"

typedef LONG(NTAPI *last_fn)(void);
typedef BOOL(WINAPI *hardlink_fn)(const WCHAR *, const WCHAR *, void *);

static last_fn RtlGetLastNtStatus_;
static hardlink_fn CreateHardLinkW_;

#define SHARE_R FILE_SHARE_READ
#define SHARE_RW (FILE_SHARE_READ | FILE_SHARE_WRITE)
#define SHARE_RWD (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
#define RW (GENERIC_READ | GENERIC_WRITE)
#define ATTRS FILE_READ_ATTRIBUTES

// FILE_INFO_BY_HANDLE_CLASS values and flags, spelled here so the probe does
// not depend on the headers' version.
#define FileDispositionInfo_ 4
#define FileDispositionInfoEx_ 21
#define FileRenameInfoEx_ 22
#define DISPOSITION_DELETE 1
#define DISPOSITION_POSIX 2
#define RENAME_REPLACE 1
#define RENAME_POSIX 2

static WCHAR exe[MAX_PATH];
static WCHAR cmd[1024];
static unsigned char buf[256];
static DWORD tag;

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static void rec(const char *what, BOOL ok) {
    DWORD e = ok ? 0 : GetLastError();
    out("observe ");
    out(what);
    out(" ");
    dec(e);
    if (!ok && RtlGetLastNtStatus_) {
        out(" st=");
        hex((unsigned long)RtlGetLastNtStatus_());
    }
    out("\n");
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static WCHAR *wnum(WCHAR *d, unsigned long long v) {
    WCHAR t[24];
    int n = 0;
    do {
        t[n++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d = 0;
    return d;
}

/// "sp-<i>.dat" in a static buffer (two at a time: `which` 0 or 1).
static WCHAR names[2][32];
static const WCHAR *nm(int i, int which) {
    wput(wnum(wput(names[which], L"sp-"), (unsigned)i), L".dat");
    return names[which];
}

static void make(const WCHAR *p) {
    HANDLE h = CreateFileW(p, GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    for (unsigned i = 0; i < 100; i++)
        buf[i] = (unsigned char)i;
    DWORD w = 0;
    WriteFile(h, buf, 100, &w, 0);
    CloseHandle(h);
}

static int exists(const WCHAR *p) {
    return GetFileAttributesW(p) != INVALID_FILE_ATTRIBUTES;
}

static HANDLE op(const WCHAR *p, DWORD access, DWORD share, DWORD flags, BOOL inherit) {
    SECURITY_ATTRIBUTES sa;
    zero(&sa, sizeof sa);
    sa.nLength = sizeof sa;
    sa.bInheritHandle = inherit;
    return CreateFileW(p, access, share, &sa, OPEN_EXISTING, flags ? flags : FILE_ATTRIBUTE_NORMAL, 0);
}

/// Open, observe the outcome, close.
static void try_open(const char *what, const WCHAR *p, DWORD access, DWORD share, DWORD flags) {
    HANDLE h = op(p, access, share, flags, FALSE);
    rec(what, h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
}

static BOOL disposition(HANDLE h, BOOL del) {
    BOOLEAN d = (BOOLEAN)del;
    return SetFileInformationByHandle(h, (FILE_INFO_BY_HANDLE_CLASS)FileDispositionInfo_, &d, sizeof d);
}

static BOOL disposition_ex(HANDLE h, DWORD flags) {
    return SetFileInformationByHandle(h, (FILE_INFO_BY_HANDLE_CLASS)FileDispositionInfoEx_, &flags, sizeof flags);
}

/// FILE_RENAME_INFO with Flags (FileRenameInfoEx): Flags at 0, RootDirectory
/// at 8, FileNameLength at 16, FileName at 20.
static BOOL rename_ex(HANDLE h, const WCHAR *to, DWORD flags) {
    static unsigned char info[20 + 2 * MAX_PATH];
    zero(info, sizeof info);
    *(DWORD *)info = flags;
    DWORD n = 0;
    while (to[n])
        n++;
    *(DWORD *)(info + 16) = 2 * n;
    for (DWORD i = 0; i < n; i++)
        ((WCHAR *)(info + 20))[i] = to[i];
    return SetFileInformationByHandle(h, (FILE_INFO_BY_HANDLE_CLASS)FileRenameInfoEx_, info, 20 + 2 * n + 2);
}

// ------------------------------------------------------------ children

static unsigned long long num(const WCHAR **p) {
    while (**p == L' ')
        (*p)++;
    unsigned long long v = 0;
    while (**p >= L'0' && **p <= L'9')
        v = v * 10 + (unsigned long long)(*(*p)++ - L'0');
    return v;
}

static WCHAR ready_name[64], go_name[64];

static void event_names(DWORD t) {
    wnum(wput(ready_name, L"m9shareprobe-ready-"), t);
    wnum(wput(go_name, L"m9shareprobe-go-"), t);
}

/// `c <op> <handle> <access> <share> <flags> <file> <tag>`. Its exit code is
/// the open's Win32 error (0 for success) or 1000 + a setup failure.
static void child(const WCHAR *p) {
    WCHAR o = *p++;
    HANDLE h = (HANDLE)(ULONG_PTR)num(&p);
    DWORD access = (DWORD)num(&p), share = (DWORD)num(&p), flags = (DWORD)num(&p);
    int file = (int)num(&p);
    event_names((DWORD)num(&p));
    const WCHAR *path = nm(file, 0);
    if (o == L'o') {
        HANDLE f = op(path, access, share, flags, FALSE);
        ExitProcess(f == INVALID_HANDLE_VALUE ? GetLastError() : 0);
    }
    if (o != L'n') {
        h = op(path, access, share, flags, FALSE);
        if (h == INVALID_HANDLE_VALUE)
            ExitProcess(GetLastError());
    }
    if ((o == L'x' || o == L'X') && !disposition(h, TRUE))
        ExitProcess(2000 + GetLastError());
    HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, ready_name);
    HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, go_name);
    if (!ready || !go)
        ExitProcess(1002);
    SetEvent(ready);
    if (o == L'k' || o == L'x')
        Sleep(30000);
    else if (WaitForSingleObject(go, 30000) != WAIT_OBJECT_0)
        ExitProcess(1003);
    ExitProcess(0);
}

static PROCESS_INFORMATION pi;

static BOOL spawn(WCHAR o, HANDLE h, DWORD access, DWORD share, DWORD flags, int file) {
    WCHAR *d = wput(cmd, L"\"");
    d = wput(d, exe);
    d = wput(d, L"\" c ");
    *d++ = o;
    *d++ = L' ';
    unsigned long long args[5] = {(ULONG_PTR)h, access, share, flags, (unsigned)file};
    for (int i = 0; i < 5; i++) {
        d = wnum(d, args[i]);
        *d++ = L' ';
    }
    wnum(d, tag);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    zero(&pi, sizeof pi);
    return CreateProcessW(exe, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi);
}

static long long finish(void) {
    long long code;
    if (WaitForSingleObject(pi.hProcess, 15000) != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 9999);
        WaitForSingleObject(pi.hProcess, 5000);
        code = -2;
    } else {
        DWORD c = 0;
        GetExitCodeProcess(pi.hProcess, &c);
        code = c;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static HANDLE ready_ev, go_ev;

/// Start a holding child; 1 once it reports ready, else 0 (its exit code is
/// observed as `name`).
static int hold(const char *name, WCHAR o, HANDLE h, DWORD access, DWORD share, DWORD flags, int file) {
    tag++;
    event_names(tag);
    ready_ev = CreateEventW(0, TRUE, FALSE, ready_name);
    go_ev = CreateEventW(0, TRUE, FALSE, go_name);
    if (!spawn(o, h, access, share, flags, file)) {
        observe(name, -1);
        return 0;
    }
    HANDLE both[2] = {ready_ev, pi.hProcess};
    if (WaitForMultipleObjects(2, both, FALSE, 15000) == WAIT_OBJECT_0) {
        observe(name, 0);
        return 1;
    }
    observe(name, finish());
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
    return 0;
}

static void release(const char *name) {
    SetEvent(go_ev);
    observe(name, finish());
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
}

static void kill_holder(const char *name) {
    TerminateProcess(pi.hProcess, 77);
    observe(name, finish());
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
}

// ------------------------------------------------------------ share modes

/// The opens tried against a holder of `f`.
static void contend(const char *prefix, const WCHAR *f) {
    static char n[96];
    const char *cases[] = {"r-shRWD", "w-shRWD", "r-shR", "attrs-sh0", "delete-shRWD", "r-sh0", "rw-shRW"};
    DWORD acc[] = {GENERIC_READ, GENERIC_WRITE, GENERIC_READ, ATTRS, DELETE, GENERIC_READ, RW};
    DWORD sh[] = {SHARE_RWD, SHARE_RWD, SHARE_R, 0, SHARE_RWD, 0, SHARE_RW};
    for (int i = 0; i < 7; i++) {
        int k = 0;
        for (const char *s = prefix; *s; s++)
            n[k++] = *s;
        n[k++] = '-';
        for (const char *s = cases[i]; *s; s++)
            n[k++] = *s;
        n[k] = 0;
        try_open(n, f, acc[i], sh[i], 0);
    }
}

static void share(void) {
    const WCHAR *f = nm(0, 1);
    make(f);
    // Cross-process: a child holds it.
    if (hold("x-rw-shR-ready", L'h', 0, RW, SHARE_R, 0, 0))
        contend("x-rw-shR", f), release("x-rw-shR-exit");
    if (hold("x-r-shRW-ready", L'h', 0, GENERIC_READ, SHARE_RW, 0, 0))
        contend("x-r-shRW", f), release("x-r-shRW-exit");
    if (hold("x-attrs-sh0-ready", L'h', 0, ATTRS, 0, 0, 0))
        contend("x-attrs-sh0", f), release("x-attrs-sh0-exit");
    if (hold("x-delete-shRW-ready", L'h', 0, DELETE, SHARE_RW, 0, 0))
        contend("x-delete-shRW", f), release("x-delete-shRW-exit");
    if (hold("x-rw-sh0-ready", L'h', 0, RW, 0, 0, 0))
        contend("x-rw-sh0", f), release("x-rw-sh0-exit");
    // The same holders within this process.
    HANDLE h = op(f, RW, SHARE_R, 0, FALSE);
    contend("in-rw-shR", f);
    CloseHandle(h);
    h = op(f, DELETE, SHARE_RW, 0, FALSE);
    contend("in-delete-shRW", f);
    CloseHandle(h);
    h = op(f, ATTRS, 0, 0, FALSE);
    contend("in-attrs-sh0", f);
    CloseHandle(h);
    // A holder that is terminated.
    if (hold("kill-ready", L'k', 0, RW, 0, 0, 0)) {
        try_open("kill-r-before", f, GENERIC_READ, SHARE_RWD, 0);
        kill_holder("kill-exit");
        try_open("kill-r-after", f, GENERIC_READ, SHARE_RWD, 0);
    }
    // An inherited handle that outlives the parent's own.
    h = op(f, RW, SHARE_R, 0, TRUE);
    rec("inherit-open", h != INVALID_HANDLE_VALUE);
    if (hold("inherit-ready", L'n', h, 0, 0, 0, 0)) {
        CloseHandle(h);
        try_open("inherit-w-after-parent-close", f, GENERIC_WRITE, SHARE_RWD, 0);
        release("inherit-exit");
        try_open("inherit-w-after-child-exit", f, GENERIC_WRITE, SHARE_RWD, 0);
    } else {
        CloseHandle(h);
    }
    // A narrowed duplicate keeps the original open's access for sharing.
    h = op(f, RW, SHARE_R, 0, FALSE);
    HANDLE d = 0;
    rec("dup-narrow", DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &d, GENERIC_READ, FALSE, 0));
    CloseHandle(h);
    try_open("dup-narrow-w-after", f, GENERIC_WRITE, SHARE_RWD, 0);
    CloseHandle(d);
    // A hard link reaches the same file.
    if (CreateHardLinkW_) {
        rec("link-create", CreateHardLinkW_(L"sp-0b.dat", f, 0));
        if (hold("link-ready", L'h', 0, RW, 0, 0, 0)) {
            try_open("link-r-through-link", L"sp-0b.dat", GENERIC_READ, SHARE_RWD, 0);
            release("link-exit");
        }
        DeleteFileW(L"sp-0b.dat");
    } else {
        observe("link-create", -1);
    }
}

// ------------------------------------------------------------ delete

static void deletes(void) {
    const WCHAR *f;
    // D1: a child holds it with FILE_FLAG_DELETE_ON_CLOSE.
    f = nm(1, 1);
    make(f);
    if (hold("doc-child-ready", L'h', 0, RW | DELETE, SHARE_RWD, FILE_FLAG_DELETE_ON_CLOSE, 1)) {
        try_open("doc-child-r-shRWD", f, GENERIC_READ, SHARE_RWD, 0);
        try_open("doc-child-r-shRW", f, GENERIC_READ, SHARE_RW, 0);
        HANDLE h = op(f, GENERIC_READ, SHARE_RWD, 0, FALSE);
        rec("doc-child-hold-open", h != INVALID_HANDLE_VALUE);
        release("doc-child-exit");
        observe("doc-child-exists-after-exit", exists(f));
        try_open("doc-child-new-open-after-exit", f, GENERIC_READ, SHARE_RWD, 0);
        DWORD n = 0;
        rec("doc-child-read-after-exit", ReadFile(h, buf, 4, &n, 0));
        CloseHandle(h);
        observe("doc-child-exists-after-all-closed", exists(f));
    }
    // D2: this process holds FILE_FLAG_DELETE_ON_CLOSE, a child the file.
    f = nm(2, 1);
    make(f);
    HANDLE h = op(f, RW | DELETE, SHARE_RWD, FILE_FLAG_DELETE_ON_CLOSE, FALSE);
    rec("doc-parent-open", h != INVALID_HANDLE_VALUE);
    if (hold("doc-parent-child-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 2)) {
        CloseHandle(h);
        observe("doc-parent-exists-after-close", exists(f));
        try_open("doc-parent-new-open-after-close", f, GENERIC_READ, SHARE_RWD, 0);
        release("doc-parent-child-exit");
        observe("doc-parent-exists-after-child-exit", exists(f));
    } else {
        CloseHandle(h);
    }
    // D8: a delete-on-close open while a child holds it without share delete.
    f = nm(8, 1);
    make(f);
    if (hold("doc-noshare-ready", L'h', 0, GENERIC_READ, SHARE_RW, 0, 8)) {
        try_open("doc-noshare-open", f, RW | DELETE, SHARE_RWD, FILE_FLAG_DELETE_ON_CLOSE);
        release("doc-noshare-exit");
    }
    // D3: the delete disposition, then reset, while a child holds it.
    f = nm(3, 1);
    make(f);
    h = op(f, RW | DELETE, SHARE_RWD, 0, FALSE);
    if (hold("disp-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 3)) {
        rec("disp-set", disposition(h, TRUE));
        observe("disp-exists-pending", exists(f));
        try_open("disp-new-open-pending", f, GENERIC_READ, SHARE_RWD, 0);
        rec("disp-reset", disposition(h, FALSE));
        try_open("disp-new-open-after-reset", f, GENERIC_READ, SHARE_RWD, 0);
        rec("disp-set-again", disposition(h, TRUE));
        CloseHandle(h);
        observe("disp-exists-after-setter-close", exists(f));
        try_open("disp-new-open-after-setter-close", f, GENERIC_READ, SHARE_RWD, 0);
        release("disp-child-exit");
        observe("disp-exists-after-all-closed", exists(f));
    } else {
        CloseHandle(h);
    }
    // D4: the POSIX delete disposition while a child holds it.
    f = nm(4, 1);
    make(f);
    h = op(f, RW | DELETE, SHARE_RWD, 0, FALSE);
    if (hold("posix-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 4)) {
        rec("posix-set", disposition_ex(h, DISPOSITION_DELETE | DISPOSITION_POSIX));
        observe("posix-exists", exists(f));
        HANDLE n = CreateFileW(f, RW, SHARE_RWD, 0, CREATE_NEW, 0, 0);
        rec("posix-create-new-name", n != INVALID_HANDLE_VALUE);
        if (n != INVALID_HANDLE_VALUE)
            CloseHandle(n);
        DWORD k = 0;
        rec("posix-read-old-handle", ReadFile(h, buf, 4, &k, 0));
        CloseHandle(h);
        release("posix-child-exit");
        DeleteFileW(f);
    } else {
        CloseHandle(h);
    }
    // D5: a child sets the delete disposition and is terminated, alone.
    f = nm(5, 1);
    make(f);
    if (hold("crash-alone-ready", L'x', 0, RW | DELETE, SHARE_RWD, 0, 5)) {
        observe("crash-alone-exists-pending", exists(f));
        kill_holder("crash-alone-exit");
        observe("crash-alone-exists-after", exists(f));
    }
    // D6: the same with this process holding the file.
    f = nm(6, 1);
    make(f);
    h = op(f, GENERIC_READ, SHARE_RWD, 0, FALSE);
    if (hold("crash-held-ready", L'x', 0, RW | DELETE, SHARE_RWD, 0, 6)) {
        kill_holder("crash-held-exit");
        observe("crash-held-exists-after-kill", exists(f));
        try_open("crash-held-new-open-after-kill", f, GENERIC_READ, SHARE_RWD, 0);
        CloseHandle(h);
        observe("crash-held-exists-after-close", exists(f));
    } else {
        CloseHandle(h);
    }
    // D7: DeleteFileW against a holder with and without share delete.
    f = nm(7, 1);
    make(f);
    if (hold("delfile-shRW-ready", L'h', 0, GENERIC_READ, SHARE_RW, 0, 7)) {
        rec("delfile-shRW", DeleteFileW(f));
        release("delfile-shRW-exit");
    }
    if (hold("delfile-shRWD-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 7)) {
        rec("delfile-shRWD", DeleteFileW(f));
        observe("delfile-shRWD-exists", exists(f));
        release("delfile-shRWD-exit");
        observe("delfile-shRWD-exists-after-exit", exists(f));
    }
}

// ------------------------------------------------------------ rename

static void renames(void) {
    // R1, R2: rename a file a child holds.
    make(nm(10, 1));
    if (hold("mv-src-shRWD-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 10)) {
        rec("mv-src-shRWD", MoveFileExW(L"sp-10.dat", L"sp-11.dat", 0));
        observe("mv-src-shRWD-old-exists", exists(L"sp-10.dat"));
        release("mv-src-shRWD-exit");
        MoveFileExW(L"sp-11.dat", L"sp-10.dat", 0);
    }
    if (hold("mv-src-shRW-ready", L'h', 0, GENERIC_READ, SHARE_RW, 0, 10)) {
        rec("mv-src-shRW", MoveFileExW(L"sp-10.dat", L"sp-11.dat", 0));
        release("mv-src-shRW-exit");
        MoveFileExW(L"sp-11.dat", L"sp-10.dat", 0);
    }
    // R3, R4, R6: replace a target a child holds.
    DWORD shares[] = {SHARE_RWD, SHARE_RW, 0};
    DWORD access[] = {GENERIC_READ, GENERIC_READ, ATTRS};
    const char *names_[] = {"mv-over-shRWD", "mv-over-shRW", "mv-over-attrs-sh0"};
    const char *ready_[] = {"mv-over-shRWD-ready", "mv-over-shRW-ready", "mv-over-attrs-sh0-ready"};
    const char *exit_[] = {"mv-over-shRWD-exit", "mv-over-shRW-exit", "mv-over-attrs-sh0-exit"};
    for (int i = 0; i < 3; i++) {
        make(nm(12, 1));
        make(nm(13, 1));
        if (hold(ready_[i], L'h', 0, access[i], shares[i], 0, 13)) {
            rec(names_[i], MoveFileExW(L"sp-12.dat", L"sp-13.dat", MOVEFILE_REPLACE_EXISTING));
            release(exit_[i]);
        }
    }
    // R5: a POSIX rename over a target a child holds.
    make(nm(12, 1));
    make(nm(13, 1));
    if (hold("posixmv-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 13)) {
        HANDLE s = op(L"sp-12.dat", GENERIC_READ | DELETE, SHARE_RWD, 0, FALSE);
        rec("posixmv", rename_ex(s, L"sp-13.dat", RENAME_REPLACE | RENAME_POSIX));
        observe("posixmv-src-exists", exists(L"sp-12.dat"));
        CloseHandle(s);
        release("posixmv-exit");
    }
    // R7: a directory renamed while a child holds a file inside it.
    CreateDirectoryW(L"sp-dir", 0);
    make(L"sp-dir\\sp-9.dat");
    // The child opens "sp-9.dat" relative to its directory: run it there.
    SetCurrentDirectoryW(L"sp-dir");
    int held = hold("dirmv-ready", L'h', 0, GENERIC_READ, SHARE_RWD, 0, 9);
    SetCurrentDirectoryW(L"..");
    if (held) {
        rec("dirmv", MoveFileExW(L"sp-dir", L"sp-dir2", 0));
        release("dirmv-exit");
    }
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    if (nt)
        RtlGetLastNtStatus_ = (last_fn)GetProcAddress(nt, "RtlGetLastNtStatus");
    if (k32)
        CreateHardLinkW_ = (hardlink_fn)GetProcAddress(k32, "CreateHardLinkW");
    GetModuleFileNameW(0, exe, MAX_PATH);
    const WCHAR *p = GetCommandLineW();
    if (*p == L'"') {
        p++;
        while (*p && *p != L'"')
            p++;
        if (*p)
            p++;
    } else {
        while (*p && *p != L' ')
            p++;
    }
    while (*p == L' ')
        p++;
    if (p[0] == L'c' && p[1] == L' ') {
        child(p + 2);
        ExitProcess(1000);
    }
    tag = GetCurrentProcessId() * 100;
    share();
    deletes();
    renames();
    out("m9 share probe: done\n");
    ExitProcess(0);
}
