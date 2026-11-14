// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 17: an observation-only probe of CopyFileEx, CopyFile2,
// MoveFileWithProgress, the sparse-file control codes and SetFileValidData
// on native Windows. It makes no verdict and has no golden: every line is
// "observe <name> <value...>". For a call the value is its Win32 error (0
// for success) or its HRESULT; "exists" lines are 1 if GetFileAttributesW
// finds the name; "hash-ok" lines are 1 if the file's bytes are the ones
// written (FNV-1a over an independent read). Families:
// - volume: the work directory's file system, its flags and cluster size;
// - progress: CopyFileExW of files of several sizes with a progress routine
//   that records every call (reason, stream, totals, the destination's size
//   at that call, the thread, the two handles); COPY_FILE_NO_BUFFERING;
// - actions: PROGRESS_CANCEL, PROGRESS_STOP, PROGRESS_QUIET and an unknown
//   value returned at given calls; *pbCancel set before and during a copy;
//   what each leaves at the destination (absent, a new file, an older one);
//   COPY_FILE_RESTARTABLE;
// - metadata: attributes and the three times copied; overwriting read-only
//   and hidden destinations; COPY_FILE_FAIL_IF_EXISTS; argument errors;
// - sharing: the source or the destination held by another handle; a copy
//   of a file onto itself through aliases (the same name, another case, a
//   dot segment, a hard link);
// - copyfile2: CopyFile2's messages, COPYFILE2_PROGRESS_CANCEL, pfCancel,
//   a bad dwSize;
// - move: MoveFileWithProgressW within the directory and, when %TEMP% is on
//   another volume, across volumes (with and without MOVEFILE_COPY_ALLOWED,
//   cancelled);
// - sparse: FSCTL_SET_SPARSE, FSCTL_SET_ZERO_DATA and
//   FSCTL_QUERY_ALLOCATED_RANGES on sparse and ordinary files, their
//   argument and access errors, read-back of zeroed ranges, compressed
//   (allocated) sizes, a copy of a sparse file, other control codes;
// - validdata: SetFileValidData without and with SeManageVolumePrivilege.
// r2 (after native run 43651144200): the sparse family rewrites data through
// the same handle (r1 re-created the file, which cleared the attribute) and
// reports attributes, allocation and ranges after each step; more sharing
// holders.
// Every call is bounded; the probe exits 0.

#include "k32.h"
#include <winioctl.h>

#define SHARE_RWD (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)

static WCHAR base_dir[MAX_PATH];
static WCHAR paths[6][MAX_PATH];
static unsigned char buf[65536];

typedef BOOL(WINAPI *hardlink_fn)(LPCWSTR, LPCWSTR, LPSECURITY_ATTRIBUTES);
typedef BOOL(WINAPI *valid_fn)(HANDLE, LONGLONG);
typedef BOOL(WINAPI *open_token_fn)(HANDLE, DWORD, PHANDLE);
typedef BOOL(WINAPI *lookup_fn)(LPCWSTR, LPCWSTR, PLUID);
typedef BOOL(WINAPI *adjust_fn)(HANDLE, BOOL, PTOKEN_PRIVILEGES, DWORD, PTOKEN_PRIVILEGES, PDWORD);
static hardlink_fn CreateHardLinkW_;
static valid_fn SetFileValidData_;

// ------------------------------------------------------------ output

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

/// "observe <a>-<b> " (b may be empty): the start of a line.
static void head(const char *a, const char *b) {
    out("observe ");
    out(a);
    if (b && *b) {
        out("-");
        out(b);
    }
    out(" ");
}

static void obs(const char *a, const char *b, long long v) {
    head(a, b);
    dec(v);
    out("\n");
}

static void obs_hex(const char *a, const char *b, unsigned long long v) {
    head(a, b);
    hex(v);
    out("\n");
}

/// A BOOL call's outcome: 0, or its last error.
static long long outcome(BOOL ok) {
    return ok ? 0 : (long long)GetLastError();
}

// ------------------------------------------------------------ paths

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

/// `<base>\<rel>` in static buffer `which`.
static const WCHAR *at(int which, const WCHAR *rel) {
    WCHAR *d = wput(paths[which], base_dir);
    *d++ = L'\\';
    wput(d, rel);
    return paths[which];
}

static int exists(const WCHAR *p) {
    return GetFileAttributesW(p) != INVALID_FILE_ATTRIBUTES;
}

static void obs_exists(const char *a, const char *b, const WCHAR *p) {
    obs(a, b, exists(p));
}

// ------------------------------------------------------------ data

static unsigned char pattern(unsigned long long o) {
    return (unsigned char)((o * 131 + (o >> 13)) ^ 0x5a);
}

static unsigned long long fnv_step(unsigned long long h, unsigned char c) {
    return (h ^ c) * 0x100000001b3ULL;
}

static unsigned long long expected_hash(unsigned long long n) {
    unsigned long long h = 0xcbf29ce484222325ULL;
    for (unsigned long long o = 0; o < n; o++)
        h = fnv_step(h, pattern(o));
    return h;
}

/// The hash of the file at `p` (read through a fresh handle) and its size;
/// size -1 if it cannot be opened.
static unsigned long long file_hash(const WCHAR *p, long long *size) {
    unsigned long long h = 0xcbf29ce484222325ULL;
    *size = -1;
    HANDLE f = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    long long total = 0;
    for (;;) {
        DWORD n = 0;
        if (!ReadFile(f, buf, sizeof buf, &n, 0) || n == 0)
            break;
        for (DWORD i = 0; i < n; i++)
            h = fnv_step(h, buf[i]);
        total += n;
    }
    CloseHandle(f);
    *size = total;
    return h;
}

/// Whether `p` holds exactly the pattern's first `n` bytes.
static int hash_ok(const WCHAR *p, unsigned long long n) {
    long long size;
    unsigned long long h = file_hash(p, &size);
    return size == (long long)n && h == expected_hash(n);
}

static void obs_size(const char *a, const char *b, const WCHAR *p) {
    long long size;
    file_hash(p, &size);
    obs(a, b, size);
}

/// Write the pattern's first `n` bytes to `p` (replacing it).
static int make_file(const WCHAR *p, unsigned long long n) {
    SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL);
    HANDLE f = CreateFileW(p, GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    unsigned long long o = 0;
    while (o < n) {
        DWORD k = n - o > sizeof buf ? (DWORD)sizeof buf : (DWORD)(n - o);
        for (DWORD i = 0; i < k; i++)
            buf[i] = pattern(o + i);
        DWORD w = 0;
        if (!WriteFile(f, buf, k, &w, 0) || w != k)
            break;
        o += k;
    }
    CloseHandle(f);
    return o == n;
}

/// Five bytes "older" at `p`.
static void make_old(const WCHAR *p) {
    SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL);
    HANDLE f = CreateFileW(p, GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f != INVALID_HANDLE_VALUE) {
        DWORD w;
        WriteFile(f, "older", 5, &w, 0);
        CloseHandle(f);
    }
}

static int is_old(const WCHAR *p) {
    HANDLE f = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    char b[8];
    DWORD n = 0;
    ReadFile(f, b, sizeof b, &n, 0);
    CloseHandle(f);
    return n == 5 && b[0] == 'o' && b[1] == 'l' && b[2] == 'd' && b[3] == 'e' && b[4] == 'r';
}

static void remove_file(const WCHAR *p) {
    SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(p);
}

// ------------------------------------------------------------ progress routine

#define MAX_RECS 64

static struct {
    DWORD reason, stream;
    long long total, done, ssize, sdone, dsize, dpos;
    int same_thread, src_disk, dst_disk, data_ok;
} recs[MAX_RECS];
static int calls;

/// What the routine does: return `action` at call `action_at`; set
/// `*cancel` at call `cancel_at`.
static struct {
    int action_at;
    DWORD action;
    int cancel_at;
    BOOL *cancel;
} ctl;
static DWORD main_tid;

static void reset_ctl(void) {
    ctl.action_at = -1;
    ctl.action = PROGRESS_CONTINUE;
    ctl.cancel_at = -1;
    ctl.cancel = 0;
    calls = 0;
}

static DWORD CALLBACK progress(LARGE_INTEGER total, LARGE_INTEGER done, LARGE_INTEGER ssize, LARGE_INTEGER sdone,
                               DWORD stream, DWORD reason, HANDLE hs, HANDLE hd, LPVOID data) {
    int i = calls++;
    if (i < MAX_RECS) {
        recs[i].reason = reason;
        recs[i].stream = stream;
        recs[i].total = total.QuadPart;
        recs[i].done = done.QuadPart;
        recs[i].ssize = ssize.QuadPart;
        recs[i].sdone = sdone.QuadPart;
        LARGE_INTEGER s;
        recs[i].dsize = GetFileSizeEx(hd, &s) ? s.QuadPart : -1;
        LARGE_INTEGER zero_move, pos;
        zero_move.QuadPart = 0;
        recs[i].dpos = SetFilePointerEx(hd, zero_move, &pos, FILE_CURRENT) ? pos.QuadPart : -1;
        recs[i].same_thread = GetCurrentThreadId() == main_tid;
        recs[i].src_disk = GetFileType(hs) == FILE_TYPE_DISK;
        recs[i].dst_disk = GetFileType(hd) == FILE_TYPE_DISK;
        recs[i].data_ok = data == (LPVOID)&ctl;
    }
    if (ctl.cancel && ctl.cancel_at == i)
        *ctl.cancel = TRUE;
    if (ctl.action_at == i)
        return ctl.action;
    return PROGRESS_CONTINUE;
}

static void print_recs(const char *label) {
    obs("calls", label, calls);
    int n = calls < MAX_RECS ? calls : MAX_RECS;
    for (int i = 0; i < n; i++) {
        out("observe cb-");
        out(label);
        out("-");
        dec(i);
        out(" reason=");
        dec(recs[i].reason);
        out(" stream=");
        dec(recs[i].stream);
        out(" total=");
        dec(recs[i].total);
        out(" done=");
        dec(recs[i].done);
        out(" ssize=");
        dec(recs[i].ssize);
        out(" sdone=");
        dec(recs[i].sdone);
        out(" dsize=");
        dec(recs[i].dsize);
        out(" dpos=");
        dec(recs[i].dpos);
        out(" thread=");
        dec(recs[i].same_thread);
        out(" src=");
        dec(recs[i].src_disk);
        out(" dst=");
        dec(recs[i].dst_disk);
        out(" data=");
        dec(recs[i].data_ok);
        out("\n");
    }
}

// ------------------------------------------------------------ volume

static void volume_family(void) {
    WCHAR root[8];
    root[0] = base_dir[0];
    root[1] = L':';
    root[2] = L'\\';
    root[3] = 0;
    WCHAR fs[32];
    DWORD serial = 0, maxlen = 0, flags = 0;
    if (GetVolumeInformationW(root, 0, 0, &serial, &maxlen, &flags, fs, 32)) {
        out("observe volume-fs ");
        char a[32];
        int i = 0;
        for (; fs[i] && i < 31; i++)
            a[i] = (char)fs[i];
        a[i] = 0;
        out(a);
        out("\n");
        obs_hex("volume", "flags", flags);
        obs("volume", "sparse-flag", (flags & FILE_SUPPORTS_SPARSE_FILES) != 0);
        obs("volume", "refcount-flag", (flags & FILE_SUPPORTS_BLOCK_REFCOUNTING) != 0);
    } else {
        obs("volume", "info", (long long)GetLastError());
    }
    DWORD spc = 0, bps = 0, fc = 0, tc = 0;
    if (GetDiskFreeSpaceW(root, &spc, &bps, &fc, &tc))
        obs("volume", "cluster", (long long)spc * bps);
}

// ------------------------------------------------------------ progress

static void copy_sized(const char *label, unsigned long long n, DWORD flags) {
    const WCHAR *src = at(0, L"p.src");
    const WCHAR *dst = at(1, L"p.dst");
    remove_file(dst);
    if (!make_file(src, n)) {
        obs("make", label, (long long)GetLastError());
        return;
    }
    reset_ctl();
    BOOL ok = CopyFileExW(src, dst, progress, &ctl, 0, flags);
    obs("copy", label, outcome(ok));
    print_recs(label);
    obs("hash-ok", label, hash_ok(dst, n));
}

static void progress_family(void) {
    copy_sized("0", 0, 0);
    copy_sized("5", 5, 0);
    copy_sized("64k", 65536, 0);
    copy_sized("64k1", 65537, 0);
    copy_sized("1m3", 1048579, 0);
    copy_sized("4m1", 4194305, 0);
    copy_sized("17m9", 17 * 1048576 + 9, 0);
    copy_sized("4m1-nobuf", 4194305, COPY_FILE_NO_BUFFERING);
    // No routine, a FALSE cancel flag.
    const WCHAR *src = at(0, L"p.src");
    const WCHAR *dst = at(1, L"p.dst");
    make_file(src, 70000);
    BOOL cancel = FALSE;
    obs("copy", "noroutine", outcome(CopyFileExW(src, dst, 0, 0, &cancel, 0)));
    obs("hash-ok", "noroutine", hash_ok(dst, 70000));
}

// ------------------------------------------------------------ actions

static const unsigned long long ACT_SIZE = 17 * 1048576 + 9;

/// One copy of the big source to `a.dst` with `ctl` already set; `old`
/// puts an older destination there first.
static void act(const char *label, int old, BOOL *cancel, DWORD flags) {
    const WCHAR *src = at(0, L"a.src");
    const WCHAR *dst = at(1, L"a.dst");
    remove_file(dst);
    if (old)
        make_old(dst);
    BOOL ok = CopyFileExW(src, dst, progress, &ctl, cancel, flags);
    obs("act", label, outcome(ok));
    obs("act-calls", label, calls);
    if (calls > 0 && calls <= MAX_RECS) {
        out("observe act-last-");
        out(label);
        out(" reason=");
        dec(recs[calls - 1].reason);
        out(" done=");
        dec(recs[calls - 1].done);
        out("\n");
    }
    obs_exists("act-exists", label, dst);
    obs_size("act-size", label, dst);
    obs("act-old", label, is_old(dst));
    obs("act-hash-ok", label, hash_ok(dst, ACT_SIZE));
    obs("act-src-ok", label, hash_ok(src, ACT_SIZE));
}

static void actions_family(void) {
    make_file(at(0, L"a.src"), ACT_SIZE);
    static const struct {
        const char *label;
        int at;
        DWORD action;
        int old;
    } cases[] = {
        {"cancel-0", 0, PROGRESS_CANCEL, 0},     {"cancel-1", 1, PROGRESS_CANCEL, 0},
        {"cancel-3", 3, PROGRESS_CANCEL, 0},     {"cancel-1-old", 1, PROGRESS_CANCEL, 1},
        {"cancel-0-old", 0, PROGRESS_CANCEL, 1}, {"stop-0", 0, PROGRESS_STOP, 0},
        {"stop-1", 1, PROGRESS_STOP, 0},         {"stop-3", 3, PROGRESS_STOP, 0},
        {"stop-1-old", 1, PROGRESS_STOP, 1},     {"quiet-0", 0, PROGRESS_QUIET, 0},
        {"quiet-1", 1, PROGRESS_QUIET, 0},       {"unknown-1", 1, 7, 0},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        reset_ctl();
        ctl.action_at = cases[i].at;
        ctl.action = cases[i].action;
        act(cases[i].label, cases[i].old, 0, 0);
    }
    BOOL cancel = TRUE;
    reset_ctl();
    act("flag-preset", 0, &cancel, 0);
    reset_ctl();
    act("flag-preset-old", 1, &cancel, 0);
    cancel = FALSE;
    reset_ctl();
    ctl.cancel = &cancel;
    ctl.cancel_at = 1;
    act("flag-at-1", 0, &cancel, 0);
    cancel = FALSE;
    reset_ctl();
    ctl.cancel = &cancel;
    ctl.cancel_at = 0;
    act("flag-at-0", 0, &cancel, 0);
    // Restartable: stopped at the second call, then the same copy again.
    reset_ctl();
    ctl.action_at = 1;
    ctl.action = PROGRESS_STOP;
    act("restart-stop", 0, 0, COPY_FILE_RESTARTABLE);
    reset_ctl();
    BOOL ok = CopyFileExW(at(0, L"a.src"), at(1, L"a.dst"), progress, &ctl, 0, COPY_FILE_RESTARTABLE);
    obs("act", "restart-again", outcome(ok));
    print_recs("restart-again");
    obs("act-hash-ok", "restart-again", hash_ok(at(1, L"a.dst"), ACT_SIZE));
    remove_file(at(1, L"a.dst"));
}

// ------------------------------------------------------------ metadata

static void set_times(const WCHAR *p) {
    HANDLE f = CreateFileW(p, FILE_WRITE_ATTRIBUTES, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return;
    FILETIME c, a, w;
    unsigned long long cv = 126227808000000000ULL; // 2001-01-01
    unsigned long long wv = 126543168000000000ULL; // 2002-01-01
    unsigned long long av = 126858528000000000ULL; // 2003-01-01
    c.dwLowDateTime = (DWORD)cv, c.dwHighDateTime = (DWORD)(cv >> 32);
    w.dwLowDateTime = (DWORD)wv, w.dwHighDateTime = (DWORD)(wv >> 32);
    a.dwLowDateTime = (DWORD)av, a.dwHighDateTime = (DWORD)(av >> 32);
    SetFileTime(f, &c, &a, &w);
    CloseHandle(f);
}

static unsigned long long ft(FILETIME t) {
    return ((unsigned long long)t.dwHighDateTime << 32) | t.dwLowDateTime;
}

/// The destination's attributes and which of its times equal the source's.
static void obs_meta(const char *label, const WCHAR *src, const WCHAR *dst) {
    WIN32_FILE_ATTRIBUTE_DATA s, d;
    if (!GetFileAttributesExW(src, GetFileExInfoStandard, &s) ||
        !GetFileAttributesExW(dst, GetFileExInfoStandard, &d)) {
        obs("meta", label, (long long)GetLastError());
        return;
    }
    obs_hex("meta-src-attr", label, s.dwFileAttributes);
    obs_hex("meta-dst-attr", label, d.dwFileAttributes);
    obs("meta-creation-same", label, ft(s.ftCreationTime) == ft(d.ftCreationTime));
    obs("meta-write-same", label, ft(s.ftLastWriteTime) == ft(d.ftLastWriteTime));
    obs("meta-access-same", label, ft(s.ftLastAccessTime) == ft(d.ftLastAccessTime));
    // After 2020-01-01: a time the copy made rather than one it copied.
    obs("meta-creation-recent", label, ft(d.ftCreationTime) > 132223104000000000ULL);
}

static void metadata_family(void) {
    const WCHAR *src = at(0, L"m.src");
    const WCHAR *dst = at(1, L"m.dst");
    static const struct {
        const char *label;
        DWORD attrs;
    } kinds[] = {
        {"normal", FILE_ATTRIBUTE_NORMAL},
        {"archive", FILE_ATTRIBUTE_ARCHIVE},
        {"readonly", FILE_ATTRIBUTE_READONLY},
        {"hidden-system", FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_ARCHIVE},
        {"temporary", FILE_ATTRIBUTE_TEMPORARY},
        {"not-indexed", FILE_ATTRIBUTE_NOT_CONTENT_INDEXED},
    };
    for (unsigned i = 0; i < sizeof kinds / sizeof kinds[0]; i++) {
        remove_file(dst);
        make_file(src, 1000);
        set_times(src);
        SetFileAttributesW(src, kinds[i].attrs);
        obs("meta-copy", kinds[i].label, outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
        obs_meta(kinds[i].label, src, dst);
        SetFileAttributesW(src, FILE_ATTRIBUTE_NORMAL);
    }
    // Overwrites.
    make_file(src, 1000);
    make_old(dst);
    SetFileAttributesW(dst, FILE_ATTRIBUTE_READONLY);
    obs("meta-over-readonly", "", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
    obs("meta-over-readonly-old", "", is_old(dst));
    make_old(dst);
    SetFileAttributesW(dst, FILE_ATTRIBUTE_HIDDEN);
    obs("meta-over-hidden", "", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
    obs("meta-over-hidden-old", "", is_old(dst));
    SetFileAttributesW(src, FILE_ATTRIBUTE_HIDDEN);
    make_old(dst);
    SetFileAttributesW(dst, FILE_ATTRIBUTE_HIDDEN);
    obs("meta-hidden-over-hidden", "", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
    SetFileAttributesW(src, FILE_ATTRIBUTE_NORMAL);
    make_old(dst);
    obs("meta-fail-if-exists", "", outcome(CopyFileExW(src, dst, 0, 0, 0, COPY_FILE_FAIL_IF_EXISTS)));
    obs("meta-fail-if-exists-old", "", is_old(dst));
    // A longer destination is cut to the source's size.
    make_file(dst, 300000);
    obs("meta-over-longer", "", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
    obs("meta-over-longer-ok", "", hash_ok(dst, 1000));
    // Argument errors.
    obs("meta-missing-src", "", outcome(CopyFileExW(at(2, L"none.src"), dst, 0, 0, 0, 0)));
    CreateDirectoryW(at(2, L"m.dir"), 0);
    obs("meta-src-dir", "", outcome(CopyFileExW(at(2, L"m.dir"), dst, 0, 0, 0, 0)));
    obs("meta-dst-dir", "", outcome(CopyFileExW(src, at(2, L"m.dir"), 0, 0, 0, 0)));
    obs("meta-dst-parent-missing", "", outcome(CopyFileExW(src, at(2, L"none\\m.dst"), 0, 0, 0, 0)));
    obs("meta-bad-flags", "", outcome(CopyFileExW(src, dst, 0, 0, 0, 0x80000000u)));
    obs("meta-empty-dst", "", outcome(CopyFileExW(src, L"", 0, 0, 0, 0)));
    RemoveDirectoryW(at(2, L"m.dir"));
    remove_file(dst);
}

// ------------------------------------------------------------ sharing

static void hold_and_copy(const char *label, int hold_dst, DWORD access, DWORD share) {
    const WCHAR *src = at(0, L"s.src");
    const WCHAR *dst = at(1, L"s.dst");
    make_file(src, 5000);
    make_old(dst);
    HANDLE h = CreateFileW(hold_dst ? dst : src, access, share, 0, OPEN_EXISTING, 0, 0);
    obs("share-hold", label, h == INVALID_HANDLE_VALUE ? (long long)GetLastError() : 0);
    obs("share-copy", label, outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    obs("share-dst-old", label, is_old(dst));
    obs("share-dst-new", label, hash_ok(dst, 5000));
}

static void self_copy(const char *label, const WCHAR *src, const WCHAR *dst) {
    make_file(src, 5000);
    obs("self", label, outcome(CopyFileExW(src, dst, 0, 0, 0, 0)));
    obs("self-src-ok", label, hash_ok(src, 5000));
}

static void sharing_family(void) {
    hold_and_copy("src-none", 0, GENERIC_READ, 0);
    hold_and_copy("src-read", 0, GENERIC_READ, FILE_SHARE_READ);
    hold_and_copy("src-write-share-read", 0, GENERIC_WRITE, FILE_SHARE_READ);
    hold_and_copy("src-read-share-rw", 0, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE);
    hold_and_copy("dst-none", 1, GENERIC_READ, 0);
    hold_and_copy("dst-read", 1, GENERIC_READ, FILE_SHARE_READ);
    hold_and_copy("dst-rwd", 1, GENERIC_READ, SHARE_RWD);
    hold_and_copy("dst-attr-only", 1, FILE_READ_ATTRIBUTES, 0);
    // Which share modes the copy's own opens grant (r2).
    hold_and_copy("src-delete-share-rw", 0, DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE);
    hold_and_copy("src-read-share-rd", 0, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE);
    hold_and_copy("dst-write-share-rwd", 1, GENERIC_WRITE, SHARE_RWD);
    hold_and_copy("dst-delete-share-rwd", 1, DELETE, SHARE_RWD);
    hold_and_copy("dst-read-share-rw", 1, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE);
    // Self-copies.
    self_copy("same", at(0, L"self.bin"), at(1, L"self.bin"));
    self_copy("case", at(0, L"self.bin"), at(1, L"SELF.BIN"));
    WCHAR *d = wput(paths[1], base_dir);
    wput(d, L"\\.\\self.bin");
    self_copy("dot", at(0, L"self.bin"), paths[1]);
    if (CreateHardLinkW_) {
        remove_file(at(2, L"self.lnk"));
        make_file(at(0, L"self.bin"), 5000);
        obs("self-link-made", "", outcome(CreateHardLinkW_(at(2, L"self.lnk"), at(0, L"self.bin"), 0)));
        self_copy("link", at(0, L"self.bin"), at(2, L"self.lnk"));
        remove_file(at(2, L"self.lnk"));
    }
    remove_file(at(0, L"self.bin"));
    remove_file(at(0, L"s.src"));
    remove_file(at(1, L"s.dst"));
}

// ------------------------------------------------------------ CopyFile2

#define MAX_MSGS 64

static struct {
    DWORD type;
    long long chunk, chunk_size, stream_size, total_size, done, stream_done;
    DWORD stream, flags;
} msgs[MAX_MSGS];
static int nmsgs;
static int c2_cancel_at = -1;
static COPYFILE2_MESSAGE_ACTION c2_action;
static BOOL *c2_flag;
static int c2_flag_at = -1;

static COPYFILE2_MESSAGE_ACTION CALLBACK copy2_routine(const COPYFILE2_MESSAGE *m, PVOID ctx) {
    (void)ctx;
    int i = nmsgs++;
    if (i < MAX_MSGS) {
        zero(&msgs[i], sizeof msgs[i]);
        msgs[i].type = m->Type;
        switch (m->Type) {
        case COPYFILE2_CALLBACK_CHUNK_STARTED:
            msgs[i].stream = m->Info.ChunkStarted.dwStreamNumber;
            msgs[i].chunk = m->Info.ChunkStarted.uliChunkNumber.QuadPart;
            msgs[i].chunk_size = m->Info.ChunkStarted.uliChunkSize.QuadPart;
            msgs[i].stream_size = m->Info.ChunkStarted.uliStreamSize.QuadPart;
            msgs[i].total_size = m->Info.ChunkStarted.uliTotalFileSize.QuadPart;
            break;
        case COPYFILE2_CALLBACK_CHUNK_FINISHED:
            msgs[i].stream = m->Info.ChunkFinished.dwStreamNumber;
            msgs[i].flags = m->Info.ChunkFinished.dwFlags;
            msgs[i].chunk = m->Info.ChunkFinished.uliChunkNumber.QuadPart;
            msgs[i].chunk_size = m->Info.ChunkFinished.uliChunkSize.QuadPart;
            msgs[i].stream_size = m->Info.ChunkFinished.uliStreamSize.QuadPart;
            msgs[i].stream_done = m->Info.ChunkFinished.uliStreamBytesTransferred.QuadPart;
            msgs[i].total_size = m->Info.ChunkFinished.uliTotalFileSize.QuadPart;
            msgs[i].done = m->Info.ChunkFinished.uliTotalBytesTransferred.QuadPart;
            break;
        case COPYFILE2_CALLBACK_STREAM_STARTED:
            msgs[i].stream = m->Info.StreamStarted.dwStreamNumber;
            msgs[i].stream_size = m->Info.StreamStarted.uliStreamSize.QuadPart;
            msgs[i].total_size = m->Info.StreamStarted.uliTotalFileSize.QuadPart;
            break;
        case COPYFILE2_CALLBACK_STREAM_FINISHED:
            msgs[i].stream = m->Info.StreamFinished.dwStreamNumber;
            msgs[i].stream_size = m->Info.StreamFinished.uliStreamSize.QuadPart;
            msgs[i].stream_done = m->Info.StreamFinished.uliStreamBytesTransferred.QuadPart;
            msgs[i].total_size = m->Info.StreamFinished.uliTotalFileSize.QuadPart;
            msgs[i].done = m->Info.StreamFinished.uliTotalBytesTransferred.QuadPart;
            break;
        case COPYFILE2_CALLBACK_ERROR:
            msgs[i].stream = m->Info.Error.dwStreamNumber;
            msgs[i].flags = (DWORD)m->Info.Error.hrFailure;
            msgs[i].chunk = m->Info.Error.CopyPhase;
            msgs[i].done = m->Info.Error.uliTotalBytesTransferred.QuadPart;
            break;
        default:
            break;
        }
    }
    if (c2_flag && c2_flag_at == i)
        *c2_flag = TRUE;
    if (c2_cancel_at == i)
        return c2_action;
    return COPYFILE2_PROGRESS_CONTINUE;
}

static void print_msgs(const char *label) {
    obs("c2-msgs", label, nmsgs);
    int n = nmsgs < MAX_MSGS ? nmsgs : MAX_MSGS;
    for (int i = 0; i < n; i++) {
        out("observe c2-");
        out(label);
        out("-");
        dec(i);
        out(" type=");
        dec(msgs[i].type);
        out(" stream=");
        dec(msgs[i].stream);
        out(" chunk=");
        dec(msgs[i].chunk);
        out(" chunk-size=");
        dec(msgs[i].chunk_size);
        out(" stream-size=");
        dec(msgs[i].stream_size);
        out(" stream-done=");
        dec(msgs[i].stream_done);
        out(" total=");
        dec(msgs[i].total_size);
        out(" done=");
        dec(msgs[i].done);
        out(" flags=");
        hex(msgs[i].flags);
        out("\n");
    }
}

static void copy2(const char *label, unsigned long long n, int cancel_at, COPYFILE2_MESSAGE_ACTION action,
                  BOOL *flag, int flag_at, DWORD size_field, int old) {
    const WCHAR *src = at(0, L"c2.src");
    const WCHAR *dst = at(1, L"c2.dst");
    make_file(src, n);
    remove_file(dst);
    if (old)
        make_old(dst);
    COPYFILE2_EXTENDED_PARAMETERS ex;
    zero(&ex, sizeof ex);
    ex.dwSize = size_field;
    ex.pfCancel = flag;
    ex.pProgressRoutine = copy2_routine;
    nmsgs = 0;
    c2_cancel_at = cancel_at;
    c2_action = action;
    c2_flag = flag;
    c2_flag_at = flag_at;
    HRESULT hr = CopyFile2(src, dst, &ex);
    obs_hex("c2", label, (unsigned long)hr);
    out("observe c2-error-");
    out(label);
    out(" ");
    dec(GetLastError());
    out("\n");
    print_msgs(label);
    obs_exists("c2-exists", label, dst);
    obs("c2-old", label, is_old(dst));
    obs("c2-hash-ok", label, hash_ok(dst, n));
    c2_flag = 0;
    c2_cancel_at = -1;
}

static void copyfile2_family(void) {
    DWORD sz = sizeof(COPYFILE2_EXTENDED_PARAMETERS);
    copy2("5", 5, -1, 0, 0, -1, sz, 0);
    copy2("4m1", 4194305, -1, 0, 0, -1, sz, 0);
    copy2("cancel-1", 4194305, 1, COPYFILE2_PROGRESS_CANCEL, 0, -1, sz, 0);
    copy2("cancel-3", 4194305, 3, COPYFILE2_PROGRESS_CANCEL, 0, -1, sz, 0);
    copy2("cancel-1-old", 4194305, 1, COPYFILE2_PROGRESS_CANCEL, 0, -1, sz, 1);
    copy2("stop-3", 4194305, 3, COPYFILE2_PROGRESS_STOP, 0, -1, sz, 0);
    copy2("quiet-1", 4194305, 1, COPYFILE2_PROGRESS_QUIET, 0, -1, sz, 0);
    BOOL flag = FALSE;
    copy2("flag-at-2", 4194305, -1, 0, &flag, 2, sz, 0);
    flag = TRUE;
    copy2("flag-preset", 4194305, -1, 0, &flag, -1, sz, 0);
    copy2("bad-size", 5, -1, 0, 0, -1, 4, 0);
    // No parameters at all; fail if exists through the flags.
    make_file(at(0, L"c2.src"), 5);
    remove_file(at(1, L"c2.dst"));
    obs_hex("c2", "null-ex", (unsigned long)CopyFile2(at(0, L"c2.src"), at(1, L"c2.dst"), 0));
    COPYFILE2_EXTENDED_PARAMETERS ex;
    zero(&ex, sizeof ex);
    ex.dwSize = sz;
    ex.dwCopyFlags = COPY_FILE_FAIL_IF_EXISTS;
    obs_hex("c2", "fail-if-exists", (unsigned long)CopyFile2(at(0, L"c2.src"), at(1, L"c2.dst"), &ex));
    obs_hex("c2", "missing-src", (unsigned long)CopyFile2(at(2, L"none.src"), at(1, L"c2.dst"), 0));
    remove_file(at(0, L"c2.src"));
    remove_file(at(1, L"c2.dst"));
}

// ------------------------------------------------------------ move

static void move_family(void) {
    const WCHAR *a = at(0, L"mv.a");
    const WCHAR *b = at(1, L"mv.b");
    make_file(a, 300000);
    remove_file(b);
    reset_ctl();
    obs("mv-rename", "", outcome(MoveFileWithProgressW(a, b, progress, &ctl, 0)));
    obs("mv-rename-calls", "", calls);
    obs("mv-rename-ok", "", hash_ok(b, 300000));
    // Over an existing name, with and without REPLACE_EXISTING.
    make_file(a, 300000);
    obs("mv-collide", "", outcome(MoveFileWithProgressW(a, b, progress, &ctl, 0)));
    reset_ctl();
    obs("mv-replace", "", outcome(MoveFileWithProgressW(a, b, progress, &ctl, MOVEFILE_REPLACE_EXISTING)));
    obs("mv-replace-calls", "", calls);
    remove_file(b);
    // Across volumes, when %TEMP% is on another drive.
    WCHAR temp[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    int cross = n > 2 && temp[1] == L':' && (temp[0] | 0x20) != (base_dir[0] | 0x20);
    obs("mv-cross-volume", "", cross);
    if (!cross)
        return;
    WCHAR *d = temp + n;
    if (d[-1] != L'\\')
        *d++ = L'\\';
    d = wput(d, L"m9cp-");
    wnum(d, GetCurrentProcessId());
    remove_file(temp);
    make_file(a, ACT_SIZE);
    obs("mv-cross-nocopy", "", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, 0)));
    reset_ctl();
    obs("mv-cross", "", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, MOVEFILE_COPY_ALLOWED)));
    print_recs("mv-cross");
    obs_exists("mv-cross-src-exists", "", a);
    obs("mv-cross-dst-ok", "", hash_ok(temp, ACT_SIZE));
    remove_file(temp);
    make_file(a, ACT_SIZE);
    reset_ctl();
    ctl.action_at = 1;
    ctl.action = PROGRESS_CANCEL;
    obs("mv-cross-cancel", "", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, MOVEFILE_COPY_ALLOWED)));
    obs("mv-cross-cancel-calls", "", calls);
    obs("mv-cross-cancel-src-ok", "", hash_ok(a, ACT_SIZE));
    obs_exists("mv-cross-cancel-dst-exists", "", temp);
    make_file(a, ACT_SIZE);
    reset_ctl();
    ctl.action_at = 1;
    ctl.action = PROGRESS_STOP;
    obs("mv-cross-stop", "", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, MOVEFILE_COPY_ALLOWED)));
    obs("mv-cross-stop-src-ok", "", hash_ok(a, ACT_SIZE));
    obs_exists("mv-cross-stop-dst-exists", "", temp);
    remove_file(temp);
    remove_file(a);
}

// ------------------------------------------------------------ sparse

static long long compressed(const WCHAR *p) {
    DWORD high = 0;
    DWORD low = GetCompressedFileSizeW(p, &high);
    if (low == INVALID_FILE_SIZE && GetLastError() != NO_ERROR)
        return -(long long)GetLastError();
    return ((long long)high << 32) | low;
}

static void obs_ioctl(const char *a, const char *b, BOOL ok, DWORD returned) {
    head(a, b);
    dec(outcome(ok));
    out(" returned=");
    dec(returned);
    out("\n");
}

static FILE_ALLOCATED_RANGE_BUFFER ranges[16];

static void query_ranges(const char *label, HANDLE h, long long off, long long len, DWORD out_len) {
    FILE_ALLOCATED_RANGE_BUFFER in;
    in.FileOffset.QuadPart = off;
    in.Length.QuadPart = len;
    zero(ranges, sizeof ranges);
    DWORD ret = 0xdead;
    BOOL ok = DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, ranges, out_len, &ret, 0);
    obs_ioctl("ranges", label, ok, ret);
    DWORD n = ret == 0xdead ? 0 : ret / sizeof ranges[0];
    for (DWORD i = 0; i < n && i < 16; i++) {
        out("observe ranges-");
        out(label);
        out("-");
        dec(i);
        out(" ");
        dec(ranges[i].FileOffset.QuadPart);
        out(" ");
        dec(ranges[i].Length.QuadPart);
        out("\n");
    }
}

static BOOL zero_data(HANDLE h, long long from, long long beyond, DWORD in_len, DWORD *ret) {
    FILE_ZERO_DATA_INFORMATION z;
    z.FileOffset.QuadPart = from;
    z.BeyondFinalZero.QuadPart = beyond;
    *ret = 0xdead;
    return DeviceIoControl(h, FSCTL_SET_ZERO_DATA, &z, in_len, 0, 0, ret, 0);
}

/// Whether [from, to) of `p` reads as zeros and the rest as the pattern
/// (for a file whose first `n` bytes were the pattern).
static int zeros_where(const WCHAR *p, unsigned long long n, long long from, long long to) {
    HANDLE f = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return -1;
    long long o = 0;
    int ok = 1;
    for (;;) {
        DWORD k = 0;
        if (!ReadFile(f, buf, sizeof buf, &k, 0) || k == 0)
            break;
        for (DWORD i = 0; i < k; i++, o++) {
            unsigned char want = (o >= from && o < to) || (unsigned long long)o >= n ? 0 : pattern(o);
            if (buf[i] != want)
                ok = 0;
        }
    }
    CloseHandle(f);
    return ok;
}

/// Rewrite the pattern's first `n` bytes through `h` and set the end of
/// file there: the file object, and its sparse attribute, stay (r2; r1's
/// CREATE_ALWAYS rewrite cleared the attribute).
static void refill(HANDLE h, unsigned long long n) {
    LARGE_INTEGER z;
    z.QuadPart = 0;
    SetFilePointerEx(h, z, 0, FILE_BEGIN);
    unsigned long long o = 0;
    while (o < n) {
        DWORD k = n - o > sizeof buf ? (DWORD)sizeof buf : (DWORD)(n - o);
        for (DWORD i = 0; i < k; i++)
            buf[i] = pattern(o + i);
        DWORD w = 0;
        if (!WriteFile(h, buf, k, &w, 0) || w != k)
            break;
        o += k;
    }
    SetEndOfFile(h);
}

/// Attributes, allocated size and ranges of `p` through `h`.
static void state(const char *label, const WCHAR *p, HANDLE h, unsigned long long n) {
    obs_hex("sp-attr", label, GetFileAttributesW(p));
    obs("sp-compressed", label, compressed(p));
    query_ranges(label, h, 0, (long long)n, sizeof ranges);
}

static void zero_case(const char *label, const WCHAR *p, HANDLE h, unsigned long long n, long long from, long long to) {
    refill(h, n);
    DWORD ret;
    BOOL ok = zero_data(h, from, to, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    obs_ioctl("sp-zero", label, ok, ret);
    state(label, p, h, n);
    obs("sp-reads", label, zeros_where(p, n, from, to));
}

static void sparse_family(void) {
    const WCHAR *p = at(0, L"sp.bin");
    const unsigned long long n = 1048576;
    remove_file(p);
    make_file(p, n);
    HANDLE h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    state("plain", p, h, n);
    // Zeroing an ordinary file.
    zero_case("plain-64k", p, h, n, 65536, 131072);
    // FSCTL_SET_SPARSE without an input buffer.
    DWORD ret = 0xdead;
    BOOL ok = DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    obs_ioctl("sp-set", "", ok, ret);
    BY_HANDLE_FILE_INFORMATION bi;
    if (GetFileInformationByHandle(h, &bi))
        obs_hex("sp-attr-handle", "", bi.dwFileAttributes);
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    obs_ioctl("sp-set-again", "", ok, ret);
    state("sparse-full", p, h, n);
    // Zero ranges of a sparse file (each on freshly written data): aligned
    // to 64 KiB, inside one 64 KiB unit, across units without covering one,
    // large and unaligned, the whole file, the last bytes.
    zero_case("64k", p, h, n, 65536, 131072);
    zero_case("4k", p, h, n, 4096, 8192);
    zero_case("small", p, h, n, 100, 5000);
    zero_case("straddle", p, h, n, 65536 + 100, 3 * 65536 - 100);
    zero_case("big", p, h, n, 300000, 900000);
    zero_case("whole", p, h, n, 0, (long long)n);
    zero_case("tail", p, h, n, (long long)n - 65536, (long long)n);
    // Two holes, then the queries' slicing.
    refill(h, n);
    zero_data(h, 131072, 262144, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    zero_data(h, 524288, 786432, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    state("two-holes", p, h, n);
    query_ranges("in-hole", h, 140000, 100000, sizeof ranges);
    query_ranges("from-hole", h, 140000, 600000, sizeof ranges);
    query_ranges("unaligned", h, 1000, 3000, sizeof ranges);
    query_ranges("one-slot", h, 0, n, sizeof ranges[0]);
    query_ranges("two-slots", h, 0, n, 2 * sizeof ranges[0]);
    query_ranges("short-out", h, 0, n, 8);
    query_ranges("odd-out", h, 0, n, sizeof ranges[0] + 8);
    query_ranges("past-end", h, 4 * n, n, sizeof ranges);
    query_ranges("zero-len", h, 0, 0, sizeof ranges);
    query_ranges("neg-off", h, -1, n, sizeof ranges);
    query_ranges("neg-len", h, 0, -1, sizeof ranges);
    query_ranges("huge-len", h, 0, 0x7fffffffffffffffLL, sizeof ranges);
    query_ranges("overflow", h, 0x7fffffffffff0000LL, 0x100000, sizeof ranges);
    {
        DWORD r2 = 0xdead;
        FILE_ALLOCATED_RANGE_BUFFER in;
        in.FileOffset.QuadPart = 0;
        in.Length.QuadPart = n;
        ok = DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, 8, ranges, sizeof ranges, &r2, 0);
        obs_ioctl("ranges-short-in", "", ok, r2);
        r2 = 0xdead;
        ok = DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in + 8, ranges, sizeof ranges, &r2, 0);
        obs_ioctl("ranges-long-in", "", ok, r2);
    }
    // Writing into a hole allocates again.
    {
        LARGE_INTEGER at_;
        at_.QuadPart = 600000;
        SetFilePointerEx(h, at_, 0, FILE_BEGIN);
        DWORD w;
        WriteFile(h, "data", 4, &w, 0);
        state("written-in-hole", p, h, n);
    }
    // Zero-data argument errors.
    ok = zero_data(h, 5000, 100, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    obs_ioctl("sp-zero-reversed", "", ok, ret);
    ok = zero_data(h, -5, 100, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    obs_ioctl("sp-zero-negative", "", ok, ret);
    ok = zero_data(h, 100, 100, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    obs_ioctl("sp-zero-empty", "", ok, ret);
    ok = zero_data(h, 100, 200, 8, &ret);
    obs_ioctl("sp-zero-short-in", "", ok, ret);
    ok = zero_data(h, 100, 200, sizeof(FILE_ZERO_DATA_INFORMATION) + 8, &ret);
    obs_ioctl("sp-zero-long-in", "", ok, ret);
    refill(h, n);
    ok = zero_data(h, 2 * n, 3 * n, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    obs_ioctl("sp-zero-past-end", "", ok, ret);
    state("past-end", p, h, n);
    ok = zero_data(h, n / 2, 2 * n, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    obs_ioctl("sp-zero-over-end", "", ok, ret);
    LARGE_INTEGER size_after;
    GetFileSizeEx(h, &size_after);
    obs("sp-zero-over-end-size", "", size_after.QuadPart);
    state("over-end", p, h, n);
    // Extending a sparse file, and reading the new part.
    refill(h, n);
    LARGE_INTEGER big;
    big.QuadPart = 64 * (long long)n;
    SetFilePointerEx(h, big, 0, FILE_BEGIN);
    obs("sp-extend", "", outcome(SetEndOfFile(h)));
    state("extended", p, h, (unsigned long long)big.QuadPart);
    obs("sp-extend-reads", "", zeros_where(p, n, (long long)n, big.QuadPart));
    // Writing far past the end of a sparse file.
    refill(h, n);
    {
        LARGE_INTEGER past;
        past.QuadPart = 16 * (long long)n;
        SetFilePointerEx(h, past, 0, FILE_BEGIN);
        DWORD w;
        WriteFile(h, "far", 3, &w, 0);
        state("written-far", p, h, 16 * n + 3);
    }
    // Copies of a sparse file with holes: CopyFileExW and CopyFile2.
    refill(h, n);
    zero_data(h, 131072, 524288, sizeof(FILE_ZERO_DATA_INFORMATION), &ret);
    const WCHAR *cp = at(1, L"sp.copy");
    remove_file(cp);
    reset_ctl();
    obs("sp-copy", "", outcome(CopyFileExW(p, cp, progress, &ctl, 0, 0)));
    print_recs("sp-copy");
    HANDLE c = CreateFileW(cp, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    state("copy", cp, c, n);
    CloseHandle(c);
    obs("sp-copy-reads", "", zeros_where(cp, n, 131072, 524288));
    remove_file(cp);
    obs_hex("sp-copy2", "", (unsigned long)CopyFile2(p, cp, 0));
    c = CreateFileW(cp, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    state("copy2", cp, c, n);
    CloseHandle(c);
    remove_file(cp);
    // Clearing the flag on a file with holes.
    FILE_SET_SPARSE_BUFFER clear;
    clear.SetSparse = FALSE;
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, &clear, sizeof clear, 0, 0, &ret, 0);
    obs_ioctl("sp-clear", "", ok, ret);
    state("cleared", p, h, n);
    obs("sp-cleared-reads", "", zeros_where(p, n, 131072, 524288));
    FILE_SET_SPARSE_BUFFER set;
    set.SetSparse = TRUE;
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, &set, sizeof set, 0, 0, &ret, 0);
    obs_ioctl("sp-set-true", "", ok, ret);
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, &set, 0, 0, 0, &ret, 0);
    obs_ioctl("sp-set-zero-in", "", ok, ret);
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, &set, 1, 0, 0, &ret, 0);
    obs_ioctl("sp-set-one-byte-in", "", ok, ret);
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, &set, sizeof set, buf, 16, &ret, 0);
    obs_ioctl("sp-set-with-out", "", ok, ret);
    CloseHandle(h);
    // Which opens keep the attribute: OPEN_EXISTING, TRUNCATE_EXISTING,
    // CREATE_ALWAYS, a rename, SetFileAttributesW(NORMAL).
    static const struct {
        const char *label;
        DWORD disposition;
    } opens[] = {
        {"keep-open-existing", OPEN_EXISTING},
        {"keep-truncate", TRUNCATE_EXISTING},
        {"keep-open-always", OPEN_ALWAYS},
        {"keep-create-always", CREATE_ALWAYS},
    };
    for (unsigned i = 0; i < sizeof opens / sizeof opens[0]; i++) {
        h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
        DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
        CloseHandle(h);
        h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, opens[i].disposition, 0, 0);
        obs_hex("sp-attr", opens[i].label, GetFileAttributesW(p));
        CloseHandle(h);
    }
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    CloseHandle(h);
    obs("sp-set-attributes-normal", "", outcome(SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL)));
    obs_hex("sp-attr", "after-set-attributes", GetFileAttributesW(p));
    obs("sp-set-attributes-sparse", "", outcome(SetFileAttributesW(p, FILE_ATTRIBUTE_SPARSE_FILE)));
    obs_hex("sp-attr", "after-set-attributes-sparse", GetFileAttributesW(p));
    obs("sp-rename", "", outcome(MoveFileExW(p, at(2, L"sp.moved"), 0)));
    obs_hex("sp-attr", "after-rename", GetFileAttributesW(at(2, L"sp.moved")));
    MoveFileExW(at(2, L"sp.moved"), p, 0);
    {
        WIN32_FIND_DATAW fd;
        HANDLE fh = FindFirstFileW(p, &fd);
        obs_hex("sp-attr", "find", fh == INVALID_HANDLE_VALUE ? 0 : fd.dwFileAttributes);
        if (fh != INVALID_HANDLE_VALUE)
            FindClose(fh);
    }
    // A new sparse file created empty: its allocation as it grows.
    remove_file(p);
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, CREATE_NEW, 0, 0);
    DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    {
        LARGE_INTEGER e;
        e.QuadPart = 10 * (long long)n;
        SetFilePointerEx(h, e, 0, FILE_BEGIN);
        SetEndOfFile(h);
        state("new-empty-10m", p, h, 10 * n);
        e.QuadPart = 5 * (long long)n + 1000;
        SetFilePointerEx(h, e, 0, FILE_BEGIN);
        DWORD w;
        WriteFile(h, "x", 1, &w, 0);
        state("new-one-byte", p, h, 10 * n);
    }
    CloseHandle(h);
    // Access: read-only handle, attributes-only handle, a directory.
    h = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    ret = 0xdead;
    obs_ioctl("sp-set-readonly-handle", "", DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0), ret);
    obs_ioctl("sp-zero-readonly-handle", "",
              zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION), &ret), ret);
    query_ranges("readonly-handle", h, 0, n, sizeof ranges);
    CloseHandle(h);
    h = CreateFileW(p, FILE_WRITE_ATTRIBUTES, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    ret = 0xdead;
    obs_ioctl("sp-set-attr-handle", "", DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0), ret);
    obs_ioctl("sp-zero-attr-handle", "", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION), &ret), ret);
    query_ranges("attr-handle", h, 0, n, sizeof ranges);
    CloseHandle(h);
    h = CreateFileW(p, FILE_WRITE_DATA, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    ret = 0xdead;
    obs_ioctl("sp-set-data-handle", "", DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0), ret);
    obs_ioctl("sp-zero-data-handle", "", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION), &ret), ret);
    CloseHandle(h);
    h = CreateFileW(p, FILE_READ_DATA, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    query_ranges("read-data-handle", h, 0, n, sizeof ranges);
    CloseHandle(h);
    CreateDirectoryW(at(2, L"sp.dir"), 0);
    h = CreateFileW(at(2, L"sp.dir"), GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS, 0);
    ret = 0xdead;
    obs_ioctl("sp-set-dir", "", DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0), ret);
    obs_ioctl("sp-zero-dir", "", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION), &ret), ret);
    query_ranges("dir", h, 0, n, sizeof ranges);
    CloseHandle(h);
    RemoveDirectoryW(at(2, L"sp.dir"));
    // An overlapped handle.
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ret = 0xdead;
    ok = DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, &ov);
    obs_ioctl("sp-set-overlapped", "", ok, ret);
    DWORD got = 0xdead;
    obs("sp-set-overlapped-result", "", outcome(GetOverlappedResult(h, &ov, &got, TRUE)));
    obs("sp-set-overlapped-bytes", "", got);
    {
        FILE_ALLOCATED_RANGE_BUFFER in;
        in.FileOffset.QuadPart = 0;
        in.Length.QuadPart = 10 * n;
        zero(&ov, sizeof ov);
        ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
        ret = 0xdead;
        ok = DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, ranges, sizeof ranges, &ret, &ov);
        obs_ioctl("ranges-overlapped", "", ok, ret);
        got = 0xdead;
        obs("ranges-overlapped-result", "", outcome(GetOverlappedResult(h, &ov, &got, TRUE)));
        obs("ranges-overlapped-bytes", "", got);
        CloseHandle(ov.hEvent);
    }
    CloseHandle(h);
    // Other control codes on a file, and a bad handle.
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    static const struct {
        const char *label;
        DWORD code;
    } others[] = {
        {"get-reparse", FSCTL_GET_REPARSE_POINT},
        {"duplicate-extents", FSCTL_DUPLICATE_EXTENTS_TO_FILE},
        {"get-compression", FSCTL_GET_COMPRESSION},
        {"get-ntfs-volume-data", FSCTL_GET_NTFS_VOLUME_DATA},
        {"get-object-id", FSCTL_GET_OBJECT_ID},
        {"get-retrieval-pointers", FSCTL_GET_RETRIEVAL_POINTERS},
        {"is-volume-dirty", FSCTL_IS_VOLUME_DIRTY},
        {"disk-geometry", IOCTL_DISK_GET_DRIVE_GEOMETRY},
        {"storage-device-number", IOCTL_STORAGE_GET_DEVICE_NUMBER},
        {"code-zero", 0},
        {"private-fs-function", CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 0xF00, METHOD_BUFFERED, FILE_ANY_ACCESS)},
    };
    for (unsigned i = 0; i < sizeof others / sizeof others[0]; i++) {
        static unsigned char o[512];
        ret = 0xdead;
        ok = DeviceIoControl(h, others[i].code, 0, 0, o, sizeof o, &ret, 0);
        obs_ioctl("ioctl", others[i].label, ok, ret);
    }
    CloseHandle(h);
    ret = 0xdead;
    obs_ioctl("ioctl", "bad-handle", DeviceIoControl((HANDLE)(ULONG_PTR)0x123454, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0),
              ret);
    remove_file(p);
}

// ------------------------------------------------------------ valid data

static void enable_manage_volume(void) {
    HMODULE adv = LoadLibraryW(L"advapi32.dll");
    if (!adv) {
        obs("vd-advapi32", "", (long long)GetLastError());
        return;
    }
    open_token_fn open_token = (open_token_fn)GetProcAddress(adv, "OpenProcessToken");
    lookup_fn lookup = (lookup_fn)GetProcAddress(adv, "LookupPrivilegeValueW");
    adjust_fn adjust = (adjust_fn)GetProcAddress(adv, "AdjustTokenPrivileges");
    if (!open_token || !lookup || !adjust) {
        obs("vd-advapi32-functions", "", 0);
        return;
    }
    HANDLE token;
    if (!open_token(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token)) {
        obs("vd-open-token", "", (long long)GetLastError());
        return;
    }
    TOKEN_PRIVILEGES tp;
    tp.PrivilegeCount = 1;
    tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    if (!lookup(0, L"SeManageVolumePrivilege", &tp.Privileges[0].Luid)) {
        obs("vd-lookup", "", (long long)GetLastError());
        CloseHandle(token);
        return;
    }
    SetLastError(0);
    BOOL ok = adjust(token, FALSE, &tp, sizeof tp, 0, 0);
    obs("vd-adjust", "", ok ? (long long)GetLastError() : -(long long)GetLastError());
    CloseHandle(token);
}

static void validdata_family(void) {
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    SetFileValidData_ = (valid_fn)GetProcAddress(k32, "SetFileValidData");
    obs("vd-export", "", SetFileValidData_ != 0);
    if (!SetFileValidData_)
        return;
    const WCHAR *p = at(0, L"vd.bin");
    remove_file(p);
    HANDLE h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, 0, 0);
    LARGE_INTEGER end;
    end.QuadPart = 1048576;
    SetFilePointerEx(h, end, 0, FILE_BEGIN);
    SetEndOfFile(h);
    obs("vd-unprivileged", "", outcome(SetFileValidData_(h, 524288)));
    obs("vd-bad-handle", "", outcome(SetFileValidData_((HANDLE)(ULONG_PTR)0x123454, 4096)));
    enable_manage_volume();
    obs("vd-privileged", "", outcome(SetFileValidData_(h, 524288)));
    obs("vd-lower", "", outcome(SetFileValidData_(h, 4096)));
    obs("vd-same", "", outcome(SetFileValidData_(h, 524288)));
    obs("vd-past-end", "", outcome(SetFileValidData_(h, 2 * 1048576)));
    obs("vd-negative", "", outcome(SetFileValidData_(h, -1)));
    obs("vd-to-end", "", outcome(SetFileValidData_(h, 1048576)));
    CloseHandle(h);
    h = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    obs("vd-readonly-handle", "", outcome(SetFileValidData_(h, 4096)));
    CloseHandle(h);
    // A sparse file.
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, 0, 0);
    DWORD ret;
    DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    SetFilePointerEx(h, end, 0, FILE_BEGIN);
    SetEndOfFile(h);
    obs("vd-sparse", "", outcome(SetFileValidData_(h, 524288)));
    CloseHandle(h);
    remove_file(p);
}

// ------------------------------------------------------------ main

void entry(void) {
    main_tid = GetCurrentThreadId();
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    if (k32)
        CreateHardLinkW_ = (hardlink_fn)GetProcAddress(k32, "CreateHardLinkW");
    WCHAR here[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, here);
    WCHAR *d = wput(base_dir, here);
    if (d > base_dir && d[-1] == L'\\')
        d--;
    d = wput(d, L"\\m9cp-");
    wnum(d, GetCurrentProcessId());
    CreateDirectoryW(base_dir, 0);
    volume_family();
    progress_family();
    actions_family();
    metadata_family();
    sharing_family();
    copyfile2_family();
    move_family();
    sparse_family();
    validdata_family();
    remove_file(at(0, L"p.src"));
    remove_file(at(1, L"p.dst"));
    remove_file(at(0, L"a.src"));
    remove_file(at(0, L"m.src"));
    RemoveDirectoryW(base_dir);
    out("m9 copy probe: done\n");
    ExitProcess(0);
}
