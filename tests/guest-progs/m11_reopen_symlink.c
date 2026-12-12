// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D833): ReOpenFile and CreateSymbolicLinkW/A, against what native
// run 48995863837 of m11_filemem_probe showed (its `reopen-*` and
// `symlink-*` lines):
//
//   reopen    a second open of the same file through its handle: its own
//             position, a new open's sharing checks (32), attribute and
//             SECURITY_* flags 87, a directory 5, an anonymous pipe 231,
//             an event, INVALID_HANDLE_VALUE or a bad handle 6, NULL 161,
//             a file renamed since its open 6
//   symlink   minwine's token is a standard user's, without
//             SeCreateSymbolicLinkPrivilege (D833): 1314 until developer
//             mode is on and SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE
//             is passed. Then file and directory links (0x420, 0x410, by
//             the flag), absolute (`\??\` substitute, flags 0) and
//             relative (flags 1, substitute = print = target) reparse data
//             with the print name first, FindFirstFile's dwReserved0, an
//             open through the link, 183, 4392, 3 and 87, DeleteFile and
//             RemoveDirectory of links.
//
// The program sets HKLM's AllowDevelopmentWithoutDevLicense to 1 in the
// prefix and puts back what was there. Self-checking (D49): "FAIL <what>"
// for each difference, the failure count as the exit code. It removes what
// it writes.

#include "k32.h"

#ifndef FSCTL_GET_REPARSE_POINT
#define FSCTL_GET_REPARSE_POINT 0x000900A8
#endif
#ifndef SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE
#define SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE 0x2
#endif

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

/// `label` holds when the call failed with `error`.
static void fails_with(const char *label, int ok, DWORD error) {
    DWORD e = GetLastError();
    verify(label, !ok && e == error);
    if (ok || e != error) {
        out("  got ");
        dec(ok);
        out(" ");
        dec(e);
        out("\n");
    }
}

static unsigned wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static WCHAR dir_[MAX_PATH], p1_[MAX_PATH + 32], p2_[MAX_PATH + 32], lnk_[MAX_PATH + 32], tgt_[MAX_PATH + 32],
    tdir_[MAX_PATH + 32];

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

static int write_file(const WCHAR *name, const char *text) {
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD n = 0, w = 0;
    while (text[n])
        n++;
    int ok = WriteFile(h, text, n, &w, 0) && w == n;
    CloseHandle(h);
    return ok;
}

/// The first `n` bytes read from `h` equal `want`.
static int reads(HANDLE h, const char *want, DWORD n) {
    char b[16];
    DWORD got = 0;
    if (!ReadFile(h, b, n, &got, 0) || got != n)
        return 0;
    for (DWORD i = 0; i < n; i++)
        if (b[i] != want[i])
            return 0;
    return 1;
}

// ------------------------------------------------------------ reopen

static void reopen(void) {
    const DWORD rw = FILE_SHARE_READ | FILE_SHARE_WRITE;
    path(p1_, L"rs_reopen.txt");
    verify("reopen-setup", write_file(p1_, "0123456789"));
    HANDLE h = CreateFileW(p1_, GENERIC_READ | GENERIC_WRITE, rw, 0, OPEN_EXISTING, 0, 0);
    verify("reopen-original-opened", h != INVALID_HANDLE_VALUE);
    verify("reopen-original-reads", reads(h, "01234", 5));

    SetLastError(12345);
    HANDLE r = ReOpenFile(h, GENERIC_READ, rw, 0);
    verify("reopen-read-share-rw", r != INVALID_HANDLE_VALUE && r != h);
    verify("reopen-reads-from-0", reads(r, "01", 2));
    LARGE_INTEGER zero = {0}, at;
    verify("reopen-original-position-kept", SetFilePointerEx(h, zero, &at, FILE_CURRENT) && at.QuadPart == 5);
    DWORD w = 0;
    SetLastError(12345);
    fails_with("reopen-read-only-write-is-5", WriteFile(r, "x", 1, &w, 0), ERROR_ACCESS_DENIED);
    CloseHandle(r);

    HANDLE wr = ReOpenFile(h, GENERIC_WRITE, rw, 0);
    verify("reopen-write-share-rw", wr != INVALID_HANDLE_VALUE);
    verify("reopen-write", WriteFile(wr, "AB", 2, &w, 0) && w == 2);
    CloseHandle(wr);
    SetFilePointerEx(h, zero, 0, FILE_BEGIN);
    verify("reopen-write-visible-through-original", reads(h, "AB23", 4));

    SetLastError(12345);
    fails_with("reopen-share-none-is-32", ReOpenFile(h, GENERIC_READ, 0, 0) != INVALID_HANDLE_VALUE,
               ERROR_SHARING_VIOLATION);
    fails_with("reopen-share-read-only-is-32", ReOpenFile(h, GENERIC_READ, FILE_SHARE_READ, 0) != INVALID_HANDLE_VALUE,
               ERROR_SHARING_VIOLATION);
    fails_with("reopen-delete-access-is-32", ReOpenFile(h, DELETE, rw, 0) != INVALID_HANDLE_VALUE,
               ERROR_SHARING_VIOLATION);
    fails_with("reopen-attribute-normal-is-87",
               ReOpenFile(h, GENERIC_READ, rw, FILE_ATTRIBUTE_NORMAL) != INVALID_HANDLE_VALUE, ERROR_INVALID_PARAMETER);
    fails_with("reopen-attribute-hidden-is-87",
               ReOpenFile(h, GENERIC_READ, rw, FILE_ATTRIBUTE_HIDDEN) != INVALID_HANDLE_VALUE, ERROR_INVALID_PARAMETER);
    fails_with("reopen-security-flags-are-87",
               ReOpenFile(h, GENERIC_READ, rw, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_PARAMETER);
    HANDLE a0 = ReOpenFile(h, 0, rw, 0);
    verify("reopen-access-0", a0 != INVALID_HANDLE_VALUE);
    CloseHandle(a0);
    HANDLE ov = ReOpenFile(h, GENERIC_READ, rw, FILE_FLAG_OVERLAPPED | FILE_FLAG_SEQUENTIAL_SCAN);
    verify("reopen-flag-overlapped-sequential", ov != INVALID_HANDLE_VALUE);
    CloseHandle(ov);
    HANDLE bs = ReOpenFile(h, GENERIC_READ, rw, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    verify("reopen-flag-backup-open-reparse-point", bs != INVALID_HANDLE_VALUE);
    CloseHandle(bs);
    CloseHandle(h);

    // An exclusive original refuses any reopen (32).
    HANDLE x = CreateFileW(p1_, GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0);
    fails_with("reopen-from-exclusive-original-is-32",
               ReOpenFile(x, GENERIC_READ, rw | FILE_SHARE_DELETE, 0) != INVALID_HANDLE_VALUE, ERROR_SHARING_VIOLATION);
    CloseHandle(x);

    // Renamed after the open: 6.
    path(p2_, L"rs_reopen2.txt");
    HANDLE hd = CreateFileW(p1_, GENERIC_READ | DELETE, rw | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0);
    verify("reopen-rename-while-open", MoveFileExW(p1_, p2_, 0) != 0);
    fails_with("reopen-after-rename-is-6",
               ReOpenFile(hd, GENERIC_READ, rw | FILE_SHARE_DELETE, 0) != INVALID_HANDLE_VALUE, ERROR_INVALID_HANDLE);
    CloseHandle(hd);
    DeleteFileW(p2_);

    // Not a file.
    HANDLE d = CreateFileW(dir_, GENERIC_READ, rw | FILE_SHARE_DELETE, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    fails_with("reopen-directory-is-5", ReOpenFile(d, GENERIC_READ, rw, 0) != INVALID_HANDLE_VALUE, ERROR_ACCESS_DENIED);
    fails_with("reopen-directory-backup-semantics-is-5",
               ReOpenFile(d, GENERIC_READ, rw, FILE_FLAG_BACKUP_SEMANTICS) != INVALID_HANDLE_VALUE, ERROR_ACCESS_DENIED);
    CloseHandle(d);
    HANDLE pr, pw;
    if (CreatePipe(&pr, &pw, 0, 0)) {
        fails_with("reopen-anonymous-pipe-is-231", ReOpenFile(pr, GENERIC_READ, rw, 0) != INVALID_HANDLE_VALUE,
                   ERROR_PIPE_BUSY);
        CloseHandle(pr);
        CloseHandle(pw);
    } else {
        verify("reopen-pipe-created", 0);
    }
    HANDLE ev = CreateEventW(0, 0, 0, 0);
    fails_with("reopen-event-is-6", ReOpenFile(ev, GENERIC_READ, rw, 0) != INVALID_HANDLE_VALUE, ERROR_INVALID_HANDLE);
    CloseHandle(ev);
    fails_with("reopen-invalid-handle-value-is-6",
               ReOpenFile(INVALID_HANDLE_VALUE, GENERIC_READ, rw, 0) != INVALID_HANDLE_VALUE, ERROR_INVALID_HANDLE);
    fails_with("reopen-null-handle-is-161", ReOpenFile(0, GENERIC_READ, rw, 0) != INVALID_HANDLE_VALUE,
               ERROR_BAD_PATHNAME);
    fails_with("reopen-bad-handle-is-6", ReOpenFile((HANDLE)0x1234, GENERIC_READ, rw, 0) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_HANDLE);
}

// ------------------------------------------------------------ symlink

static unsigned char rb_[16 * 1024];

/// The reparse data of `link` as run 48995863837 showed it: the symlink
/// tag, `flags`, the lengths adding up, the print name first and equal to
/// `target`, the substitute right after it, `\??\`-prefixed for an
/// absolute target (`relative` 0) or the target itself.
static void reparse_view(const char *label, const WCHAR *link, const WCHAR *target, DWORD flags, DWORD attributes) {
    char l[96];
    unsigned n = 0;
    for (; label[n] && n < 60; n++)
        l[n] = label[n];
    const char *suffix[] = {"-attributes", "-reparse", "-find"};
    for (int k = 0; k < 3; k++) {
        unsigned m = n, i = 0;
        for (; suffix[k][i]; i++)
            l[m + i] = suffix[k][i];
        l[m + i] = 0;
        if (k == 0) {
            DWORD a = GetFileAttributesW(link);
            verify(l, a == attributes);
        } else if (k == 1) {
            HANDLE h = CreateFileW(link, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING,
                                   FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, 0);
            DWORD got = 0;
            BOOL ok = h != INVALID_HANDLE_VALUE &&
                      DeviceIoControl(h, FSCTL_GET_REPARSE_POINT, 0, 0, rb_, sizeof rb_, &got, 0);
            if (h != INVALID_HANDLE_VALUE)
                CloseHandle(h);
            DWORD tag = *(DWORD *)rb_;
            USHORT dlen = *(USHORT *)(rb_ + 4);
            USHORT so = *(USHORT *)(rb_ + 8), sl = *(USHORT *)(rb_ + 10), po = *(USHORT *)(rb_ + 12),
                   pl = *(USHORT *)(rb_ + 14);
            DWORD f = *(DWORD *)(rb_ + 16);
            const WCHAR *names = (const WCHAR *)(rb_ + 20);
            int print_ok = pl == 2 * wlen(target) && po == 0;
            for (unsigned i = 0; print_ok && i < pl / 2; i++)
                print_ok = names[i] == target[i];
            int sub_ok;
            if (flags) {
                sub_ok = sl == pl;
                for (unsigned i = 0; sub_ok && i < sl / 2; i++)
                    sub_ok = names[so / 2 + i] == target[i];
            } else {
                static const WCHAR prefix[] = L"\\??\\";
                sub_ok = sl == pl + 8;
                for (unsigned i = 0; sub_ok && i < 4; i++)
                    sub_ok = names[so / 2 + i] == prefix[i];
                for (unsigned i = 0; sub_ok && i < pl / 2; i++)
                    sub_ok = names[so / 2 + 4 + i] == target[i];
            }
            int ok_all = ok && tag == IO_REPARSE_TAG_SYMLINK && f == flags && dlen == 12 + sl + pl && got == 8u + dlen &&
                         so == po + pl && print_ok && sub_ok;
            verify(l, ok_all);
            if (!ok_all) {
                out("  ok="), dec(ok), out(" tag="), hex(tag), out(" flags="), hex(f), out(" so="), dec(so);
                out(" sl="), dec(sl), out(" po="), dec(po), out(" pl="), dec(pl), out(" got="), dec(got);
                out(" print="), dec(print_ok), out(" substitute="), dec(sub_ok), out("\n");
            }
        } else {
            WIN32_FIND_DATAW fd;
            HANDLE f = FindFirstFileW(link, &fd);
            verify(l, f != INVALID_HANDLE_VALUE && fd.dwFileAttributes == attributes &&
                          fd.dwReserved0 == IO_REPARSE_TAG_SYMLINK && !fd.nFileSizeLow && !fd.nFileSizeHigh);
            if (f != INVALID_HANDLE_VALUE)
                FindClose(f);
        }
    }
}

static BOOLEAN made_;

static void link_(const char *label, const WCHAR *link, const WCHAR *target, DWORD flags) {
    SetLastError(12345);
    made_ = CreateSymbolicLinkW(link, target, flags);
    DWORD e = GetLastError();
    verify(label, made_ && e == 0);
    if (!made_ || e)
        out("  got "), dec(made_), out(" "), dec(e), out("\n");
}

/// An open through `link` with backup semantics: `error` 0 for a success
/// whose first bytes are `text` (NULL: a directory).
static void through(const char *label, const WCHAR *link, const char *text, DWORD error) {
    SetLastError(12345);
    HANDLE t = CreateFileW(link, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    if (error) {
        fails_with(label, t != INVALID_HANDLE_VALUE, error);
    } else {
        verify(label, t != INVALID_HANDLE_VALUE && (!text || reads(t, text, 6)));
    }
    if (t != INVALID_HANDLE_VALUE)
        CloseHandle(t);
}

static const WCHAR UNLOCK[] = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock";
static const WCHAR DEV[] = L"AllowDevelopmentWithoutDevLicense";

static void symlink(void) {
    const DWORD allow = SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE;
    path(tgt_, L"rs_t.txt");
    verify("symlink-setup-target", write_file(tgt_, "target"));
    path(tdir_, L"rs_tdir");
    verify("symlink-setup-directory", CreateDirectoryW(tdir_, 0));

    // The token: no SeCreateSymbolicLinkPrivilege (D833).
    SetLastError(12345);
    fails_with("symlink-unprivileged-is-1314", CreateSymbolicLinkW(path(lnk_, L"rs_u1"), tgt_, 0),
               ERROR_PRIVILEGE_NOT_HELD);

    // Developer mode on in the prefix, for the allow flag.
    HKEY k = 0;
    DWORD old = 0, cb = sizeof old, type = 0;
    LONG had = -1;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, UNLOCK, 0, 0, 0, KEY_QUERY_VALUE | KEY_SET_VALUE, 0, &k, 0) == 0) {
        had = RegQueryValueExW(k, DEV, 0, &type, (BYTE *)&old, &cb);
        DWORD off = 0;
        RegSetValueExW(k, DEV, 0, REG_DWORD, (const BYTE *)&off, sizeof off);
        SetLastError(12345);
        fails_with("symlink-allow-flag-without-developer-mode-is-1314",
                   CreateSymbolicLinkW(path(lnk_, L"rs_u1"), tgt_, allow), ERROR_PRIVILEGE_NOT_HELD);
        DWORD on = 1;
        verify("symlink-developer-mode-set",
               RegSetValueExW(k, DEV, 0, REG_DWORD, (const BYTE *)&on, sizeof on) == ERROR_SUCCESS);
    } else {
        verify("symlink-developer-mode-key", 0);
    }
    SetLastError(12345);
    fails_with("symlink-developer-mode-without-allow-flag-is-1314", CreateSymbolicLinkW(path(lnk_, L"rs_u1"), tgt_, 0),
               ERROR_PRIVILEGE_NOT_HELD);
    SetLastError(12345);
    fails_with("symlink-existing-name-unprivileged-is-1314", CreateSymbolicLinkW(tgt_, tgt_, 0),
               ERROR_PRIVILEGE_NOT_HELD);

    link_("symlink-file-absolute", path(lnk_, L"rs_l1"), tgt_, allow);
    reparse_view("symlink-file-absolute", lnk_, tgt_, 0, 0x420);
    through("symlink-file-absolute-open-through", lnk_, "target", 0);
    SetLastError(12345);
    fails_with("symlink-existing-name-is-183", CreateSymbolicLinkW(lnk_, tgt_, allow), ERROR_ALREADY_EXISTS);
    fails_with("symlink-over-existing-file-is-183", CreateSymbolicLinkW(tgt_, lnk_, allow), ERROR_ALREADY_EXISTS);

    link_("symlink-file-relative", path(lnk_, L"rs_l2"), L"rs_t.txt", allow);
    reparse_view("symlink-file-relative", lnk_, L"rs_t.txt", 1, 0x420);
    through("symlink-file-relative-open-through", lnk_, "target", 0);
    link_("symlink-file-relative-dot", path(lnk_, L"rs_l2b"), L".\\rs_t.txt", allow);
    reparse_view("symlink-file-relative-dot", lnk_, L".\\rs_t.txt", 1, 0x420);
    through("symlink-file-relative-dot-open-through", lnk_, "target", 0);

    link_("symlink-directory", path(lnk_, L"rs_l3"), tdir_, SYMBOLIC_LINK_FLAG_DIRECTORY | allow);
    reparse_view("symlink-directory", lnk_, tdir_, 0, 0x410);
    through("symlink-directory-open-through", lnk_, 0, 0);
    link_("symlink-directory-without-flag", path(lnk_, L"rs_l4"), tdir_, allow);
    reparse_view("symlink-directory-without-flag", lnk_, tdir_, 0, 0x420);
    link_("symlink-file-with-directory-flag", path(lnk_, L"rs_l4b"), tgt_, SYMBOLIC_LINK_FLAG_DIRECTORY | allow);
    reparse_view("symlink-file-with-directory-flag", lnk_, tgt_, 0, 0x410);
    through("symlink-file-with-directory-flag-open-through-is-267", lnk_, 0, ERROR_DIRECTORY);
    link_("symlink-missing-target", path(lnk_, L"rs_l5"), path(p2_, L"rs_none"), allow);
    reparse_view("symlink-missing-target", lnk_, p2_, 0, 0x420);
    through("symlink-missing-target-open-through-is-2", lnk_, 0, ERROR_FILE_NOT_FOUND);
    link_("symlink-flag-4", path(lnk_, L"rs_l8"), tgt_, allow | 4);
    link_("symlink-flag-0x80000000", path(lnk_, L"rs_l9"), tgt_, allow | 0x80000000);
    link_("symlink-forward-slashes", path(lnk_, L"rs_l12"), L"sub/rs_t.txt", allow);
    reparse_view("symlink-forward-slashes", lnk_, L"sub/rs_t.txt", 1, 0x420);

    SetLastError(12345);
    fails_with("symlink-empty-target-is-4392", CreateSymbolicLinkW(path(lnk_, L"rs_l10"), L"", allow),
               ERROR_INVALID_REPARSE_DATA);
    verify("symlink-empty-target-left-nothing", GetFileAttributesW(lnk_) == INVALID_FILE_ATTRIBUTES);
    fails_with("symlink-missing-parent-is-3", CreateSymbolicLinkW(path(lnk_, L"rs_nodir\\l11"), tgt_, allow),
               ERROR_PATH_NOT_FOUND);
    fails_with("symlink-null-target-is-87", CreateSymbolicLinkW(path(lnk_, L"rs_l14"), 0, allow),
               ERROR_INVALID_PARAMETER);
    fails_with("symlink-null-link-is-87", CreateSymbolicLinkW(0, tgt_, allow), ERROR_INVALID_PARAMETER);

    // The A form.
    SetLastError(12345);
    BOOLEAN a = CreateSymbolicLinkA("rs_la", "rs_t.txt", allow);
    verify("symlink-a-relative", a && GetLastError() == 0);
    path(lnk_, L"rs_la");
    reparse_view("symlink-a-relative", lnk_, L"rs_t.txt", 1, 0x420);

    // Deleting links.
    verify("symlink-delete-file-link", DeleteFileW(path(lnk_, L"rs_l1")) != 0);
    verify("symlink-target-kept", GetFileAttributesW(tgt_) != INVALID_FILE_ATTRIBUTES);
    SetLastError(12345);
    fails_with("symlink-delete-file-on-directory-link-is-5", DeleteFileW(path(lnk_, L"rs_l3")), ERROR_ACCESS_DENIED);
    verify("symlink-remove-directory-link", RemoveDirectoryW(lnk_) != 0);
    verify("symlink-directory-target-kept", GetFileAttributesW(tdir_) != INVALID_FILE_ATTRIBUTES);

    // What was there before.
    if (k) {
        if (had == ERROR_SUCCESS)
            RegSetValueExW(k, DEV, 0, type, (const BYTE *)&old, cb);
        else
            RegDeleteValueW(k, DEV);
        RegCloseKey(k);
    }
    static const WCHAR *const files[] = {L"rs_l2", L"rs_l2b", L"rs_l4", L"rs_l5", L"rs_l8",
                                         L"rs_l9", L"rs_l12", L"rs_la", L"rs_t.txt"};
    for (unsigned i = 0; i < sizeof files / sizeof files[0]; i++)
        DeleteFileW(path(lnk_, files[i]));
    static const WCHAR *const dirs[] = {L"rs_l4b", L"rs_tdir"};
    for (unsigned i = 0; i < sizeof dirs / sizeof dirs[0]; i++)
        RemoveDirectoryW(path(lnk_, dirs[i]));
    // rs_l4 is a file link to a directory, rs_l4b a directory link to a
    // file: whichever call removes each, nothing is left.
    RemoveDirectoryW(path(lnk_, L"rs_l4"));
    DeleteFileW(path(lnk_, L"rs_l4b"));
}

void entry(void) {
    GetCurrentDirectoryW(MAX_PATH, dir_);
    unsigned n = wlen(dir_);
    if (n && dir_[n - 1] == '\\')
        dir_[n - 1] = 0;
    reopen();
    symlink();
    out(failures ? "done with failures\n" : "done\n");
    ExitProcess(failures);
}
