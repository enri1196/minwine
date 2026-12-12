// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md, item 1): an
// observation-only probe of the file and memory functions the three games
// import and minwine lacks: ReOpenFile, CreateSymbolicLinkW, VirtualAlloc2,
// VirtualAlloc2FromApp and NtAllocateVirtualMemoryEx. No verdict and no
// golden: every line is "observe <family>-<name> <values>" and the program
// exits 0. Every function under study is resolved at run time ("observe
// missing <name>" where it is absent).
//
// It works in a directory it makes beside itself and removes it. No path,
// SID or user name is printed; paths are compared ("yes"/"no").
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   reopen    ReOpenFile: access, sharing and flags against the original
//             handle's, independent file positions, a renamed file, a
//             directory, a pipe, bad handles
//   symlink   CreateSymbolicLinkW for files and directories, absolute and
//             relative, missing targets, existing names, unknown flags; the
//             link's attributes, its reparse data (tag, flags, the
//             substitute and print names against the target given),
//             FindFirstFileW's view, opening through it; then the same
//             without SeCreateSymbolicLinkPrivilege (removed from the
//             token), with and without
//             SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE. Whether the
//             token is elevated and Developer Mode's value are printed
//             first: they decide the unprivileged answers.
//   valloc2   VirtualAlloc2: plain reserve and commit; MEM_ADDRESS_
//             REQUIREMENTS (lowest, highest, alignment) and their errors;
//             the NUMA node parameter; unknown parameter types;
//             placeholders (reserve, split, replace, release)
//   fromapp   VirtualAlloc2FromApp, with executable protections
//   ntex      NtAllocateVirtualMemoryEx's statuses for the same cases

#include "m11probe.h"

static HMODULE k32_, kb_, nt_;
static WCHAR dir_[MAX_PATH], p1_[MAX_PATH + 64], p2_[MAX_PATH + 64], p3_[MAX_PATH + 64];
static unsigned char rb_[16384];

static WCHAR *path(WCHAR *o, const WCHAR *name) {
    return join_w(o, dir_, name);
}

static int write_file(const WCHAR *p, const char *text) {
    HANDLE h = CreateFileW(p, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD n = 0, w = 0;
    while (text[n])
        n++;
    WriteFile(h, text, n, &w, 0);
    CloseHandle(h);
    return w == n;
}

/// Read up to 15 bytes from `h` at its position, as a C string in rb_.
static const char *read_some(HANDLE h, DWORD n) {
    DWORD got = 0;
    zero(rb_, 16);
    if (!ReadFile(h, rb_, n < 15 ? n : 15, &got, 0))
        return "(failed)";
    return (const char *)rb_;
}

static int ends_with_w(const WCHAR *s, const WCHAR *tail) {
    unsigned a = wlen(s), b = wlen(tail);
    if (b > a)
        return 0;
    for (unsigned i = 0; i < b; i++) {
        WCHAR x = s[a - b + i], y = tail[i];
        if (x >= 'A' && x <= 'Z')
            x = (WCHAR)(x + 32);
        if (y >= 'A' && y <= 'Z')
            y = (WCHAR)(y + 32);
        if (x != y)
            return 0;
    }
    return 1;
}

// ------------------------------------------------------------ reopen

typedef HANDLE(WINAPI *reopen_fn)(HANDLE, DWORD, DWORD, DWORD);
static reopen_fn reopen_;

static void re_line(const char *label, HANDLE h, HANDLE r, DWORD e) {
    head("reopen", label);
    out(yn(r != INVALID_HANDLE_VALUE && r != 0));
    out(" ");
    dec(r != INVALID_HANDLE_VALUE && r != 0 ? 0 : (long long)e);
    if (r != INVALID_HANDLE_VALUE && r != 0)
        out(" distinct="), out(yn(r != h));
    if (r == 0)
        out(" null");
    out("\n");
}

#define REOPEN(label, h, acc, share, flags)                                                                            \
    do {                                                                                                               \
        SetLastError(12345);                                                                                           \
        HANDLE r_ = INVALID_HANDLE_VALUE;                                                                              \
        DWORD x_ = 0;                                                                                                  \
        __try {                                                                                                        \
            r_ = reopen_(h, acc, share, flags);                                                                        \
        } __except (x_ = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                              \
        }                                                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        if (x_)                                                                                                        \
            obs_hex("reopen-exception", label, x_);                                                                    \
        else                                                                                                           \
            re_line(label, h, r_, e_);                                                                                 \
        last_ = r_;                                                                                                    \
    } while (0)

static HANDLE last_;

static void close_last(void) {
    if (last_ != INVALID_HANDLE_VALUE && last_)
        CloseHandle(last_);
    last_ = INVALID_HANDLE_VALUE;
}

static void reopen(void) {
    reopen_ = OPT(reopen_fn, k32_, "ReOpenFile");
    if (!reopen_)
        return;
    if (kb_)
        obs_yn("reopen", "kernelbase-same-address", GetProcAddress(kb_, "ReOpenFile") == (FARPROC)reopen_);
    path(p1_, L"r.txt");
    write_file(p1_, "0123456789");
    HANDLE h = CreateFileW(p1_, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    obs_yn("reopen", "original-opened", h != INVALID_HANDLE_VALUE);
    REOPEN("read-share-rw", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    if (last_ != INVALID_HANDLE_VALUE) {
        SetFilePointer(h, 5, 0, FILE_BEGIN);
        obs_a("reopen", "read-share-rw-reads-from-0", read_some(last_, 2));
        obs("reopen", "original-position-after", SetFilePointer(h, 0, 0, FILE_CURRENT));
        static WCHAR a[MAX_PATH + 16], b[MAX_PATH + 16];
        DWORD na = GetFinalPathNameByHandleW(h, a, MAX_PATH + 16, 0);
        DWORD nb = GetFinalPathNameByHandleW(last_, b, MAX_PATH + 16, 0);
        obs_yn("reopen", "same-final-path", na && na == nb && weq(a, b));
        DWORD w = 0;
        obs_yn("reopen", "read-only-reopen-write-fails", !WriteFile(last_, "x", 1, &w, 0));
        obs("reopen", "read-only-reopen-write-error", GetLastError());
    }
    close_last();
    REOPEN("write-share-rw", h, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    if (last_ != INVALID_HANDLE_VALUE) {
        DWORD w = 0;
        WriteFile(last_, "AB", 2, &w, 0);
        SetFilePointer(h, 0, 0, FILE_BEGIN);
        obs_a("reopen", "write-visible-through-original", read_some(h, 4));
    }
    close_last();
    REOPEN("read-share-none", h, GENERIC_READ, 0, 0);
    close_last();
    REOPEN("read-share-read-only", h, GENERIC_READ, FILE_SHARE_READ, 0);
    close_last();
    REOPEN("access-0", h, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    REOPEN("delete-access", h, DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    REOPEN("flag-overlapped", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_OVERLAPPED);
    close_last();
    REOPEN("flag-no-buffering", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_NO_BUFFERING);
    close_last();
    REOPEN("flag-sequential", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_SEQUENTIAL_SCAN);
    close_last();
    REOPEN("attribute-normal", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_NORMAL);
    close_last();
    REOPEN("attribute-hidden", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_ATTRIBUTE_HIDDEN);
    close_last();
    REOPEN("flag-delete-on-close", h, GENERIC_READ | DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
           FILE_FLAG_DELETE_ON_CLOSE);
    close_last();
    obs_yn("reopen", "file-still-there-after-delete-on-close-reopen", GetFileAttributesW(p1_) != INVALID_FILE_ATTRIBUTES);
    REOPEN("flag-open-reparse-point", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_OPEN_REPARSE_POINT);
    close_last();
    REOPEN("flag-backup-semantics", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_BACKUP_SEMANTICS);
    close_last();
    REOPEN("security-flags", h, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION);
    close_last();
    // Renamed after the open: the reopen follows the file.
    path(p2_, L"r2.txt");
    HANDLE hd = CreateFileW(p1_, GENERIC_READ | DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                            OPEN_EXISTING, 0, 0);
    CloseHandle(h);
    obs_yn("reopen", "rename-while-open", MoveFileExW(p1_, p2_, 0) != 0);
    REOPEN("after-rename", hd, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0);
    if (last_ != INVALID_HANDLE_VALUE) {
        static WCHAR a[MAX_PATH + 16];
        GetFinalPathNameByHandleW(last_, a, MAX_PATH + 16, 0);
        obs_yn("reopen", "after-rename-final-path-is-new-name", ends_with_w(a, L"\\r2.txt"));
    }
    close_last();
    // Read-only original, write wanted.
    HANDLE ro = CreateFileW(p2_, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    REOPEN("write-from-read-only-original", ro, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    CloseHandle(ro);
    // Exclusive original.
    HANDLE ex = CreateFileW(p2_, GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0);
    REOPEN("from-exclusive-original", ex, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    CloseHandle(ex);
    CloseHandle(hd);
    DeleteFileW(p2_);
    // A directory.
    path(p3_, L"rdir");
    CreateDirectoryW(p3_, 0);
    HANDLE d = CreateFileW(p3_, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING,
                           FILE_FLAG_BACKUP_SEMANTICS, 0);
    REOPEN("directory", d, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    REOPEN("directory-backup-semantics", d, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_BACKUP_SEMANTICS);
    close_last();
    CloseHandle(d);
    RemoveDirectoryW(p3_);
    // A pipe, an event, bad handles.
    HANDLE pr = 0, pw = 0;
    CreatePipe(&pr, &pw, 0, 0);
    REOPEN("anonymous-pipe", pr, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    CloseHandle(pr);
    CloseHandle(pw);
    HANDLE ev = CreateEventW(0, 0, 0, 0);
    REOPEN("event", ev, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    close_last();
    CloseHandle(ev);
    REOPEN("invalid-handle-value", INVALID_HANDLE_VALUE, GENERIC_READ, FILE_SHARE_READ, 0);
    close_last();
    REOPEN("null-handle", (HANDLE)0, GENERIC_READ, FILE_SHARE_READ, 0);
    close_last();
    REOPEN("bad-handle", (HANDLE)(ULONG_PTR)0x1234, GENERIC_READ, FILE_SHARE_READ, 0);
    close_last();
}

// ------------------------------------------------------------ symlink

typedef BOOLEAN(WINAPI *symlink_fn)(LPCWSTR, LPCWSTR, DWORD);
static symlink_fn symlink_;
static WCHAR tgt_[MAX_PATH + 64], lnk_[MAX_PATH + 64];

static void reparse_view(const char *label, const WCHAR *link, const WCHAR *target, int relative) {
    DWORD a = GetFileAttributesW(link);
    head("symlink", label);
    out("attributes="), out(numx(a)), out("\n");
    HANDLE h = CreateFileW(link, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING,
                           FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, 0);
    if (h != INVALID_HANDLE_VALUE) {
        DWORD got = 0;
        zero(rb_, sizeof rb_);
        BOOL ok = DeviceIoControl(h, FSCTL_GET_REPARSE_POINT, 0, 0, rb_, sizeof rb_, &got, 0);
        DWORD tag = *(DWORD *)rb_;
        USHORT dlen = *(USHORT *)(rb_ + 4);
        USHORT so = *(USHORT *)(rb_ + 8), sl = *(USHORT *)(rb_ + 10), po = *(USHORT *)(rb_ + 12),
               pl = *(USHORT *)(rb_ + 14);
        DWORD flags = *(DWORD *)(rb_ + 16);
        const WCHAR *pb = (const WCHAR *)(rb_ + 20);
        head("symlink", label);
        out("reparse ok="), out(yn(ok)), out(" tag="), out(numx(tag)), out(" flags="), out(numx(flags));
        out(" data-length-is-12-plus-names="), out(yn(dlen == 12 + sl + pl));
        out(" returned-is-8-plus-data="), out(yn(got == 8u + dlen));
        out(" print-first="), out(yn(po < so)), out(" substitute-offset="), dec(so), out(" print-offset-is-after=");
        out(yn(po == so + sl || so == po + pl)), out(" nul-between="), out(yn(po == so + sl + 2 || so == po + pl + 2));
        // Names against the target as given.
        static WCHAR sn[MAX_PATH + 64], pn[MAX_PATH + 64];
        unsigned i;
        for (i = 0; i < sl / 2 && i < MAX_PATH + 60; i++)
            sn[i] = pb[so / 2 + i];
        sn[i] = 0;
        for (i = 0; i < pl / 2 && i < MAX_PATH + 60; i++)
            pn[i] = pb[po / 2 + i];
        pn[i] = 0;
        out(" print-is-target="), out(yn(weq(pn, target))), out(" substitute-is-target=");
        out(yn(weq(sn, target)));
        out(" substitute-is-nt-prefixed-target=");
        out(yn(sn[0] == '\\' && sn[1] == '?' && sn[2] == '?' && sn[3] == '\\' && weq(sn + 4, target)));
        out(" relative="), dec(relative), out("\n");
        CloseHandle(h);
    }
    WIN32_FIND_DATAW fd;
    HANDLE f = FindFirstFileW(link, &fd);
    if (f != INVALID_HANDLE_VALUE) {
        head("symlink", label);
        out("find attributes-same="), out(yn(fd.dwFileAttributes == a)), out(" reserved0="), out(numx(fd.dwReserved0));
        out(" size-zero="), out(yn(!fd.nFileSizeLow && !fd.nFileSizeHigh)), out("\n");
        FindClose(f);
    }
    HANDLE t = CreateFileW(link, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    head("symlink", label);
    out("open-through="), out(yn(t != INVALID_HANDLE_VALUE));
    if (t == INVALID_HANDLE_VALUE)
        out(" error="), dec(GetLastError());
    if (t != INVALID_HANDLE_VALUE) {
        static WCHAR fp[MAX_PATH + 16];
        GetFinalPathNameByHandleW(t, fp, MAX_PATH + 16, 0);
        out(" final-path-is-target-name="), out(yn(ends_with_w(fp, relative ? target : target + wlen(dir_))));
        BY_HANDLE_FILE_INFORMATION bi;
        if (GetFileInformationByHandle(t, &bi) && !(bi.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY))
            out(" reads=["), put_a(read_some(t, 6), 16), out("]");
        CloseHandle(t);
    }
    out("\n");
}

#define SL(label, link, target, flags)                                                                                 \
    do {                                                                                                               \
        SetLastError(12345);                                                                                           \
        BOOLEAN r_ = 0;                                                                                                \
        DWORD x_ = 0;                                                                                                  \
        __try {                                                                                                        \
            r_ = symlink_(link, target, flags);                                                                        \
        } __except (x_ = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                              \
        }                                                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        head("symlink", label);                                                                                        \
        if (x_)                                                                                                        \
            out("exception "), hex(x_);                                                                                \
        else                                                                                                           \
            dec(r_), out(" "), dec(r_ ? 0 : (long long)e_), out(" last-error-after-success="),                         \
                dec(r_ ? (long long)e_ : -1);                                                                          \
        out("\n");                                                                                                     \
        made_ = r_;                                                                                                    \
    } while (0)

static BOOLEAN made_;

static void privileges_line(const char *label) {
    HANDLE tok;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok))
        return;
    TOKEN_ELEVATION el;
    DWORD n = 0;
    zero(&el, sizeof el);
    GetTokenInformation(tok, TokenElevation, &el, sizeof el, &n);
    static unsigned char tp[8192];
    LUID luid;
    LookupPrivilegeValueW(0, L"SeCreateSymbolicLinkPrivilege", &luid);
    int held = 0, enabled = 0;
    if (GetTokenInformation(tok, TokenPrivileges, tp, sizeof tp, &n)) {
        TOKEN_PRIVILEGES *p = (TOKEN_PRIVILEGES *)tp;
        for (DWORD i = 0; i < p->PrivilegeCount; i++)
            if (p->Privileges[i].Luid.LowPart == luid.LowPart && p->Privileges[i].Luid.HighPart == luid.HighPart) {
                held = 1;
                enabled = (p->Privileges[i].Attributes & SE_PRIVILEGE_ENABLED) != 0;
            }
    }
    CloseHandle(tok);
    head("symlink", label);
    out("elevated="), out(yn(el.TokenIsElevated)), out(" privilege-held="), out(yn(held)), out(" privilege-enabled=");
    out(yn(enabled)), out("\n");
}

static void symlink(void) {
    symlink_ = OPT(symlink_fn, k32_, "CreateSymbolicLinkW");
    OPT(FARPROC, k32_, "CreateSymbolicLinkA");
    if (!symlink_)
        return;
    privileges_line("token");
    HKEY k = 0;
    DWORD dev = 0xffffffff, cb = sizeof dev;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock", 0, KEY_READ,
                      &k) == 0) {
        RegQueryValueExW(k, L"AllowDevelopmentWithoutDevLicense", 0, 0, (BYTE *)&dev, &cb);
        RegCloseKey(k);
    }
    obs("symlink", "developer-mode-value", (long long)(int)dev);
    path(tgt_, L"t.txt");
    write_file(tgt_, "target");
    path(p3_, L"tdir");
    CreateDirectoryW(p3_, 0);

    SL("file-absolute", path(lnk_, L"l1"), tgt_, 0);
    if (made_)
        reparse_view("file-absolute", lnk_, tgt_, 0);
    SL("existing-name", path(lnk_, L"l1"), tgt_, 0);
    SL("over-existing-file", tgt_, path(p2_, L"other"), 0);
    SL("file-relative", path(lnk_, L"l2"), L"t.txt", 0);
    if (made_)
        reparse_view("file-relative", lnk_, L"t.txt", 1);
    SL("file-relative-dot", path(lnk_, L"l2b"), L".\\t.txt", 0);
    if (made_)
        reparse_view("file-relative-dot", lnk_, L".\\t.txt", 1);
    SL("directory", path(lnk_, L"l3"), p3_, SYMBOLIC_LINK_FLAG_DIRECTORY);
    if (made_)
        reparse_view("directory", lnk_, p3_, 0);
    SL("directory-without-flag", path(lnk_, L"l4"), p3_, 0);
    if (made_)
        reparse_view("directory-without-flag", lnk_, p3_, 0);
    SL("file-with-directory-flag", path(lnk_, L"l4b"), tgt_, SYMBOLIC_LINK_FLAG_DIRECTORY);
    if (made_)
        reparse_view("file-with-directory-flag", lnk_, tgt_, 0);
    SL("missing-target", path(lnk_, L"l5"), path(p2_, L"none"), 0);
    if (made_)
        reparse_view("missing-target", lnk_, p2_, 0);
    SL("flag-allow-unprivileged", path(lnk_, L"l6"), tgt_, SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE);
    SL("flags-directory-allow-unprivileged", path(lnk_, L"l7"), p3_,
       SYMBOLIC_LINK_FLAG_DIRECTORY | SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE);
    SL("flag-4", path(lnk_, L"l8"), tgt_, 4);
    SL("flag-0x80000000", path(lnk_, L"l9"), tgt_, 0x80000000);
    SL("empty-target", path(lnk_, L"l10"), L"", 0);
    SL("missing-parent", path(lnk_, L"nodir\\l11"), tgt_, 0);
    SL("forward-slashes", path(lnk_, L"l12"), L"sub/t.txt", 0);
    if (made_)
        reparse_view("forward-slashes", lnk_, L"sub/t.txt", 1);
    SL("nt-path-target", path(lnk_, L"l13"), L"\\??\\C:\\Windows", SYMBOLIC_LINK_FLAG_DIRECTORY);
    if (made_)
        reparse_view("nt-path-target", lnk_, L"\\??\\C:\\Windows", 0);
    SL("null-target", path(lnk_, L"l14"), 0, 0);
    SL("null-link", 0, tgt_, 0);
    // Deleting links.
    path(lnk_, L"l1");
    obs_yn("symlink", "delete-file-link", DeleteFileW(lnk_) != 0);
    obs_yn("symlink", "target-kept", GetFileAttributesW(tgt_) != INVALID_FILE_ATTRIBUTES);
    path(lnk_, L"l3");
    SetLastError(12345);
    obs_yn("symlink", "delete-file-on-directory-link", DeleteFileW(lnk_) != 0);
    obs("symlink", "delete-file-on-directory-link-error", GetLastError());
    obs_yn("symlink", "remove-directory-link", RemoveDirectoryW(lnk_) != 0);
    obs_yn("symlink", "directory-target-kept", GetFileAttributesW(p3_) != INVALID_FILE_ATTRIBUTES);

    // Without the privilege.
    HANDLE tok;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &tok)) {
        TOKEN_PRIVILEGES tp;
        tp.PrivilegeCount = 1;
        LookupPrivilegeValueW(0, L"SeCreateSymbolicLinkPrivilege", &tp.Privileges[0].Luid);
        tp.Privileges[0].Attributes = SE_PRIVILEGE_REMOVED;
        SetLastError(12345);
        BOOL ok = AdjustTokenPrivileges(tok, FALSE, &tp, sizeof tp, 0, 0);
        obs2("symlink", "remove-privilege", ok, GetLastError());
        CloseHandle(tok);
    }
    privileges_line("token-after-removal");
    SL("unprivileged-file", path(lnk_, L"u1"), tgt_, 0);
    SL("unprivileged-file-allow-flag", path(lnk_, L"u2"), tgt_, SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE);
    SL("unprivileged-directory-allow-flag", path(lnk_, L"u3"), p3_,
       SYMBOLIC_LINK_FLAG_DIRECTORY | SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE);
    SL("unprivileged-existing-name", path(lnk_, L"l2"), tgt_, 0);
}

static void symlink_cleanup(void) {
    static const WCHAR *const names[] = {L"l1", L"l2", L"l2b", L"l4", L"l4b", L"l5", L"l6", L"l8", L"l9", L"l10", L"l12",
                                         L"l14", L"u1", L"u2", L"t.txt", L"other"};
    for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++)
        DeleteFileW(path(lnk_, names[i]));
    static const WCHAR *const dirs[] = {L"l3", L"l7", L"l13", L"u3", L"l4", L"tdir"};
    for (unsigned i = 0; i < sizeof dirs / sizeof dirs[0]; i++)
        RemoveDirectoryW(path(lnk_, dirs[i]));
}

// ------------------------------------------------------------ valloc2

typedef PVOID(WINAPI *va2_fn)(HANDLE, PVOID, SIZE_T, ULONG, ULONG, MEM_EXTENDED_PARAMETER *, ULONG);
typedef LONG(NTAPI *ntex_fn)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG, MEM_EXTENDED_PARAMETER *, ULONG);
static va2_fn va2_;

static MEM_EXTENDED_PARAMETER par_[3];
static MEM_ADDRESS_REQUIREMENTS req_[2];

static void set_req(unsigned i, ULONG_PTR lo, ULONG_PTR hi, SIZE_T align) {
    zero(&par_[i], sizeof par_[i]);
    zero(&req_[i], sizeof req_[i]);
    req_[i].LowestStartingAddress = (PVOID)lo;
    req_[i].HighestEndingAddress = (PVOID)hi;
    req_[i].Alignment = align;
    par_[i].Type = MemExtendedParameterAddressRequirements;
    par_[i].Pointer = &req_[i];
}

/// One VirtualAlloc2-shaped call: "<non-null> <error> <relations>".
static void va_line(va2_fn f, const char *fam_, const char *label, PVOID base, SIZE_T size, ULONG type, ULONG prot,
                    MEM_EXTENDED_PARAMETER *p, ULONG n, ULONG_PTR lo, ULONG_PTR hi, SIZE_T align, int keep) {
    SetLastError(12345);
    PVOID r = 0;
    DWORD x = 0;
    __try {
        r = f(GetCurrentProcess(), base, size, type, prot, p, n);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    head(fam_, label);
    if (x) {
        out("exception "), hex(x), out("\n");
        return;
    }
    out(yn(r != 0)), out(" "), dec(r ? 0 : (long long)e);
    if (r) {
        ULONG_PTR a = (ULONG_PTR)r;
        if (lo)
            out(" at-or-above-lowest="), out(yn(a >= lo));
        if (hi)
            out(" end-at-or-below-highest="), out(yn(a + size - 1 <= hi));
        if (align)
            out(" aligned="), out(yn(a % align == 0));
        if (base)
            out(" at-base="), out(yn(r == base));
        out(" 64k-aligned="), out(yn(a % 0x10000 == 0));
        MEMORY_BASIC_INFORMATION mbi;
        if (VirtualQuery(r, &mbi, sizeof mbi))
            out(" state="), out(numx(mbi.State)), out(" type="), out(numx(mbi.Type)), out(" protect="),
                out(numx(mbi.Protect));
        if (!keep)
            VirtualFree(r, 0, MEM_RELEASE);
    }
    out("\n");
}

static void valloc_cases(const char *fam_, va2_fn f) {
    const ULONG rc = MEM_RESERVE | MEM_COMMIT;
    va_line(f, fam_, "plain", 0, 0x10000, rc, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "size-1", 0, 1, rc, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "size-0", 0, 0, rc, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "reserve-only", 0, 0x10000, MEM_RESERVE, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "commit-only-no-base", 0, 0x10000, MEM_COMMIT, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "execute-readwrite", 0, 0x10000, rc, PAGE_EXECUTE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "execute-read", 0, 0x10000, rc, PAGE_EXECUTE_READ, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "protect-0", 0, 0x10000, rc, 0, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "params-count-1-null", 0, 0x10000, rc, PAGE_READWRITE, 0, 1, 0, 0, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    va_line(f, fam_, "highest-2g", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0x7fffffff, 0, 0);
    set_req(0, 0x100000000000ull, 0, 0);
    va_line(f, fam_, "lowest-16t", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0x100000000000ull, 0, 0, 0);
    set_req(0, 0x100000000000ull, 0x1000ffffffffull, 0);
    va_line(f, fam_, "window-16t-4g", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0x100000000000ull, 0x1000ffffffffull, 0, 0);
    set_req(0, 0, 0, 0x100000);
    va_line(f, fam_, "align-1m", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0x100000, 0);
    set_req(0, 0, 0, 0x40000000);
    va_line(f, fam_, "align-1g", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0x40000000, 0);
    set_req(0, 0, 0, 0x10000);
    va_line(f, fam_, "align-64k", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0x10000, 0);
    set_req(0, 0, 0, 0x1000);
    va_line(f, fam_, "align-4k", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0x1000, 0);
    set_req(0, 0, 0, 0x30000);
    va_line(f, fam_, "align-192k", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0x30000, 0);
    set_req(0, 0, 0x7ffff000, 0);
    va_line(f, fam_, "highest-not-ffff", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0x7ffff000, 0, 0);
    set_req(0, 0x12345000, 0, 0);
    va_line(f, fam_, "lowest-not-64k", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0x12345000, 0, 0, 0);
    set_req(0, 0x200000000ull, 0x1ffffffffull, 0);
    va_line(f, fam_, "lowest-above-highest", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    set_req(0, 0x100000000000ull, 0x10000000ffffull, 0);
    va_line(f, fam_, "window-64k-size-128k", 0, 0x20000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    va_line(f, fam_, "base-with-requirements", (PVOID)0x50000000, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    set_req(1, 0, 0x7fffffff, 0);
    va_line(f, fam_, "two-requirements", 0, 0x10000, rc, PAGE_READWRITE, par_, 2, 0, 0, 0, 0);
    zero(par_, sizeof par_);
    par_[0].Type = MemExtendedParameterNumaNode;
    par_[0].ULong = 0;
    va_line(f, fam_, "numa-node-0", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    par_[0].ULong = 63;
    va_line(f, fam_, "numa-node-63", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    par_[0].ULong64 = 0x8000000000000000ull;
    va_line(f, fam_, "numa-node-mandatory-0", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    zero(par_, sizeof par_);
    par_[0].Type = MemExtendedParameterInvalidType;
    va_line(f, fam_, "type-invalid-0", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    par_[0].Type = MemExtendedParameterMax;
    va_line(f, fam_, "type-max", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    par_[0].Type = 200;
    va_line(f, fam_, "type-200", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    zero(par_, sizeof par_);
    par_[0].Type = MemExtendedParameterAttributeFlags;
    par_[0].ULong64 = 0;
    va_line(f, fam_, "attribute-flags-0", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    par_[0].Type = MemExtendedParameterAddressRequirements;
    par_[0].Reserved = 1;
    par_[0].Pointer = &req_[0];
    set_req(0, 0, 0, 0);
    par_[0].Reserved = 1;
    va_line(f, fam_, "requirements-reserved-bits", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    set_req(0, 0, 0, 0);
    va_line(f, fam_, "requirements-all-zero", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);
    set_req(0, 0, 0, 0);
    par_[0].Pointer = 0;
    va_line(f, fam_, "requirements-null-pointer", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0, 0, 0);

    // Placeholders.
    va_line(f, fam_, "placeholder-readwrite", 0, 0x20000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_READWRITE, 0, 0, 0,
            0, 0, 0);
    va_line(f, fam_, "placeholder-without-reserve", 0, 0x20000, MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "placeholder-with-commit", 0, 0x20000, MEM_RESERVE | MEM_COMMIT | MEM_RESERVE_PLACEHOLDER,
            PAGE_NOACCESS, 0, 0, 0, 0, 0, 0);
    SetLastError(12345);
    char *p = (char *)f(GetCurrentProcess(), 0, 0x20000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, 0, 0);
    obs2(fam_, "placeholder", p != 0, p ? 0 : GetLastError());
    if (!p)
        return;
    MEMORY_BASIC_INFORMATION mbi;
    VirtualQuery(p, &mbi, sizeof mbi);
    head(fam_, "placeholder-query");
    out("state="), out(numx(mbi.State)), out(" type="), out(numx(mbi.Type)), out(" protect="), out(numx(mbi.Protect));
    out(" region-is-128k="), out(yn(mbi.RegionSize == 0x20000)), out("\n");
    va_line(f, fam_, "commit-in-placeholder", p, 0x10000, MEM_COMMIT, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, fam_, "replace-whole-128k-at-64k", p, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER,
            PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    SetLastError(12345);
    BOOL ok = VirtualFree(p, 0x10000, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER);
    obs2(fam_, "split", ok, ok ? 0 : GetLastError());
    va_line(f, fam_, "replace-first-half", p, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER,
            PAGE_READWRITE, 0, 0, 0, 0, 0, 1);
    p[0] = 1;
    VirtualQuery(p + 0x10000, &mbi, sizeof mbi);
    head(fam_, "second-half-query");
    out("state="), out(numx(mbi.State)), out(" type="), out(numx(mbi.Type)), out(" protect="), out(numx(mbi.Protect));
    out("\n");
    va_line(f, fam_, "replace-second-half-reserve-only", p + 0x10000, 0x10000, MEM_RESERVE | MEM_REPLACE_PLACEHOLDER,
            PAGE_READWRITE, 0, 0, 0, 0, 0, 1);
    SetLastError(12345);
    ok = VirtualFree(p, 0, MEM_RELEASE);
    obs2(fam_, "release-first", ok, ok ? 0 : GetLastError());
    SetLastError(12345);
    ok = VirtualFree(p + 0x10000, 0, MEM_RELEASE);
    obs2(fam_, "release-second", ok, ok ? 0 : GetLastError());
    // Coalescing two placeholders back.
    p = (char *)f(GetCurrentProcess(), 0, 0x20000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, 0, 0);
    if (p) {
        VirtualFree(p, 0x10000, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER);
        SetLastError(12345);
        ok = VirtualFree(p, 0x20000, MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS);
        obs2(fam_, "coalesce", ok, ok ? 0 : GetLastError());
        VirtualQuery(p, &mbi, sizeof mbi);
        obs_yn(fam_, "coalesced-region-is-128k", mbi.RegionSize == 0x20000);
        VirtualFree(p, 0, MEM_RELEASE);
    }
}

static void valloc2(void) {
    va2_ = OPT(va2_fn, k32_, "VirtualAlloc2");
    va2_fn kb = kb_ ? OPT(va2_fn, kb_, "VirtualAlloc2") : 0;
    if (va2_ && kb)
        obs_yn("valloc2", "kernel32-same-as-kernelbase", va2_ == kb);
    if (!va2_ && kb)
        va2_ = kb;
    if (!va2_)
        return;
    // NULL process: the current one.
    SetLastError(12345);
    PVOID r = va2_(0, 0, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, 0, 0);
    obs2("valloc2", "null-process", r != 0, r ? 0 : GetLastError());
    if (r)
        VirtualFree(r, 0, MEM_RELEASE);
    valloc_cases("valloc2", va2_);
}

static void fromapp(void) {
    va2_fn f = OPT(va2_fn, k32_, "VirtualAlloc2FromApp");
    va2_fn kb = kb_ ? OPT(va2_fn, kb_, "VirtualAlloc2FromApp") : 0;
    if (!f)
        f = kb;
    if (!f)
        return;
    const ULONG rc = MEM_RESERVE | MEM_COMMIT;
    va_line(f, "fromapp", "plain", 0, 0x10000, rc, PAGE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, "fromapp", "execute-readwrite", 0, 0x10000, rc, PAGE_EXECUTE_READWRITE, 0, 0, 0, 0, 0, 0);
    va_line(f, "fromapp", "execute-read", 0, 0x10000, rc, PAGE_EXECUTE_READ, 0, 0, 0, 0, 0, 0);
    va_line(f, "fromapp", "execute", 0, 0x10000, rc, PAGE_EXECUTE, 0, 0, 0, 0, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    va_line(f, "fromapp", "highest-2g", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0x7fffffff, 0, 0);
    typedef PVOID(WINAPI * vafa_fn)(PVOID, SIZE_T, ULONG, ULONG);
    vafa_fn v = OPT(vafa_fn, k32_, "VirtualAllocFromApp");
    if (!v && kb_)
        v = OPT(vafa_fn, kb_, "VirtualAllocFromApp");
    if (v) {
        SetLastError(12345);
        PVOID p = v(0, 0x10000, rc, PAGE_EXECUTE_READWRITE);
        obs2("fromapp", "virtual-alloc-from-app-execute-readwrite", p != 0, p ? 0 : GetLastError());
        if (p)
            VirtualFree(p, 0, MEM_RELEASE);
    }
}

// ------------------------------------------------------------ ntex

static ntex_fn ntex_;

static void nt_line(const char *label, PVOID base, SIZE_T size, ULONG type, ULONG prot, MEM_EXTENDED_PARAMETER *p,
                    ULONG n, int null_base, int null_size) {
    PVOID b = base;
    SIZE_T s = size;
    LONG st = 0;
    DWORD x = 0;
    __try {
        st = ntex_(GetCurrentProcess(), null_base ? 0 : &b, null_size ? 0 : &s, type, prot, p, n);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    head("ntex", label);
    if (x) {
        out("exception "), hex(x), out("\n");
        return;
    }
    hex((unsigned)st);
    if (st == 0) {
        out(" size-rounded-to-4k="), out(yn(s % 0x1000 == 0 && s >= size)), out(" size-out="), out(numx(s));
        out(" 64k-aligned="), out(yn((ULONG_PTR)b % 0x10000 == 0));
        if (base)
            out(" at-base-rounded-down="), out(yn((ULONG_PTR)b == ((ULONG_PTR)base & ~(ULONG_PTR)0xffff)));
        SIZE_T z = 0;
        typedef LONG(NTAPI * free_fn)(HANDLE, PVOID *, SIZE_T *, ULONG);
        free_fn fr = (free_fn)(void *)GetProcAddress(nt_, "NtFreeVirtualMemory");
        if (fr)
            fr(GetCurrentProcess(), &b, &z, MEM_RELEASE);
    }
    out("\n");
}

static void ntex(void) {
    ntex_ = OPT(ntex_fn, nt_, "NtAllocateVirtualMemoryEx");
    if (!ntex_)
        return;
    const ULONG rc = MEM_RESERVE | MEM_COMMIT;
    nt_line("plain", 0, 0x10000, rc, PAGE_READWRITE, 0, 0, 0, 0);
    nt_line("size-1", 0, 1, rc, PAGE_READWRITE, 0, 0, 0, 0);
    nt_line("size-0", 0, 0, rc, PAGE_READWRITE, 0, 0, 0, 0);
    nt_line("base-unaligned", (PVOID)0x50001234, 0x1000, rc, PAGE_READWRITE, 0, 0, 0, 0);
    nt_line("null-base-pointer", 0, 0x10000, rc, PAGE_READWRITE, 0, 0, 1, 0);
    nt_line("null-size-pointer", 0, 0x10000, rc, PAGE_READWRITE, 0, 0, 0, 1);
    nt_line("protect-0", 0, 0x10000, rc, 0, 0, 0, 0, 0);
    nt_line("type-0", 0, 0x10000, 0, PAGE_READWRITE, 0, 0, 0, 0);
    nt_line("params-count-1-null", 0, 0x10000, rc, PAGE_READWRITE, 0, 1, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    nt_line("highest-2g", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    set_req(0, 0, 0, 0x30000);
    nt_line("align-192k", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    set_req(0, 0, 0x7ffff000, 0);
    nt_line("highest-not-ffff", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    set_req(0, 0x12345000, 0, 0);
    nt_line("lowest-not-64k", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    set_req(0, 0x200000000ull, 0x1ffffffffull, 0);
    nt_line("lowest-above-highest", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    nt_line("base-with-requirements", (PVOID)0x50000000, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    set_req(0, 0, 0x7fffffff, 0);
    set_req(1, 0, 0x7fffffff, 0);
    nt_line("two-requirements", 0, 0x10000, rc, PAGE_READWRITE, par_, 2, 0, 0);
    zero(par_, sizeof par_);
    par_[0].Type = MemExtendedParameterNumaNode;
    par_[0].ULong = 63;
    nt_line("numa-node-63", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    zero(par_, sizeof par_);
    par_[0].Type = MemExtendedParameterInvalidType;
    nt_line("type-invalid-0", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    par_[0].Type = 200;
    nt_line("type-200", 0, 0x10000, rc, PAGE_READWRITE, par_, 1, 0, 0);
    zero(par_, sizeof par_);
    nt_line("placeholder", 0, 0x20000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, 0, 0, 0, 0);
    nt_line("placeholder-readwrite", 0, 0x20000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_READWRITE, 0, 0, 0, 0);
}

void entry(void) {
    k32_ = GetModuleHandleA("kernel32.dll");
    kb_ = GetModuleHandleA("kernelbase.dll");
    nt_ = GetModuleHandleA("ntdll.dll");
    own_dir(dir_, MAX_PATH);
    WCHAR *e = dir_ + wlen(dir_);
    wput(e, L"m11fm-");
    wnum(e + 6, GetCurrentProcessId());
    wput(dir_ + wlen(dir_), L"\\");
    obs_yn("probe", "work-directory", CreateDirectoryW(dir_, 0) != 0);
    if (!fam("reopen", reopen))
        goto end;
    if (!fam("valloc2", valloc2))
        goto end;
    if (!fam("fromapp", fromapp))
        goto end;
    if (!fam("ntex", ntex))
        goto end;
    // Last: it removes a privilege from this process's token.
    fam("symlink", symlink);
    symlink_cleanup();
end:
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(dir_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
