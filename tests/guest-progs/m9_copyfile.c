// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 17 (D302): CopyFileExW, CopyFile2, MoveFileWithProgressW, the
// sparse-file control codes, DeviceIoControl and SetFileValidData,
// self-checking. Every check is a value native runs r1 and r2 of
// m9_copy_probe printed (docs/m9-evidence/task17-probe-r*-windows). It prints
// "FAIL <name> <got> <expected>" for each failed check, "observe <name>
// <value>" for each value D302 records as a difference or that depends on
// the host (compressed sizes, CopyFile2's message order), "<family>: ok|fail"
// and "m9 copyfile: pass|fail"; the exit code is the number of failures.
// File contents are checked by an independent read (FNV-1a of every byte).
// Families:
// - progress: the routine's calls for 0, 5, 1 MiB + 3 and 4 MiB + 1 bytes;
// - actions: cancel, stop, quiet, an unknown value, the cancel flag, and
//   what each leaves at the destination;
// - metadata: attributes, the write time, overwrite and argument errors;
// - sharing: holders of the source and the destination, self-copies;
// - copyfile2: messages, cancel, stop, quiet, the flag, bad parameters;
// - move: a rename calls no routine; across volumes when %TEMP% is on
//   another drive (natively);
// - sparse: the flag, zeroed and allocated ranges in 64 KiB units, errors,
//   opens that keep or clear it, copies of a sparse file;
// - ioctl: other control codes, DeviceIoControl's device types;
// - validdata: SetFileValidData without SeManageVolumePrivilege.

#include "k32.h"
#include <winioctl.h>

#define SHARE_RWD (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
#define MIB 1048576ULL
#define UNIT 65536LL

static WCHAR base_dir[MAX_PATH];
static WCHAR paths[4][MAX_PATH];
static unsigned char buf[65536];
static int failures;

typedef BOOL(WINAPI *hardlink_fn)(LPCWSTR, LPCWSTR, LPSECURITY_ATTRIBUTES);
typedef BOOL(WINAPI *valid_fn)(HANDLE, LONGLONG);

// ------------------------------------------------------------ output

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void fail(const char *what, long long got, long long want) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(got);
    out(" ");
    dec(want);
    out("\n");
    failures++;
}

static void expect(const char *what, long long got, long long want) {
    if (got != want)
        fail(what, got, want);
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static void family(const char *name, int before) {
    out(name);
    out(failures == before ? ": ok\n" : ": fail\n");
}

/// A BOOL call's outcome: 0, or its last error.
static long long outcome(BOOL ok) {
    return ok ? 0 : (long long)GetLastError();
}

// ------------------------------------------------------------ paths and data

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

static const WCHAR *at(int which, const WCHAR *rel) {
    WCHAR *d = wput(paths[which], base_dir);
    *d++ = L'\\';
    wput(d, rel);
    return paths[which];
}

static int exists(const WCHAR *p) {
    return GetFileAttributesW(p) != INVALID_FILE_ATTRIBUTES;
}

static unsigned char pattern(unsigned long long o) {
    return (unsigned char)((o * 131 + (o >> 13)) ^ 0x5a);
}

static unsigned long long fnv(unsigned long long h, unsigned char c) {
    return (h ^ c) * 0x100000001b3ULL;
}

/// Whether `p` reads as the pattern's first `n` bytes, with `[zfrom, zto)`
/// zero.
static int reads_as(const WCHAR *p, unsigned long long n, long long zfrom, long long zto) {
    HANDLE f = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    unsigned long long h = 0xcbf29ce484222325ULL, w = h;
    long long o = 0;
    for (;;) {
        DWORD k = 0;
        if (!ReadFile(f, buf, sizeof buf, &k, 0) || k == 0)
            break;
        for (DWORD i = 0; i < k; i++, o++) {
            h = fnv(h, buf[i]);
            w = fnv(w, (o >= zfrom && o < zto) ? 0 : pattern(o));
        }
    }
    CloseHandle(f);
    return (unsigned long long)o == n && h == w;
}

static int hash_ok(const WCHAR *p, unsigned long long n) {
    return reads_as(p, n, 0, 0);
}

static long long size_of(const WCHAR *p) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(p, GetFileExInfoStandard, &d))
        return -1;
    return ((long long)d.nFileSizeHigh << 32) | d.nFileSizeLow;
}

static void write_pattern(HANDLE f, unsigned long long n) {
    LARGE_INTEGER z;
    z.QuadPart = 0;
    SetFilePointerEx(f, z, 0, FILE_BEGIN);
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
    SetEndOfFile(f);
}

static int make_file(const WCHAR *p, unsigned long long n) {
    SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL);
    HANDLE f = CreateFileW(p, GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    write_pattern(f, n);
    CloseHandle(f);
    return 1;
}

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
    return n == 5 && b[0] == 'o' && b[4] == 'r';
}

static void remove_file(const WCHAR *p) {
    SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(p);
}

// ------------------------------------------------------------ progress routine

#define MAX_RECS 32

static struct {
    DWORD reason, stream;
    long long total, done, ssize, sdone, dsize;
    int same_thread, handles, data_ok;
} recs[MAX_RECS];
static int calls;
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
        recs[i].same_thread = GetCurrentThreadId() == main_tid;
        recs[i].handles = GetFileType(hs) == FILE_TYPE_DISK && GetFileType(hd) == FILE_TYPE_DISK;
        recs[i].data_ok = data == (LPVOID)&ctl;
    }
    if (ctl.cancel && ctl.cancel_at == i)
        *ctl.cancel = TRUE;
    if (ctl.action_at == i)
        return ctl.action;
    return PROGRESS_CONTINUE;
}

// ------------------------------------------------------------ progress

/// The calls of a copy of `n` bytes (r1): the stream switch, then one
/// chunk-finished call per MiB.
static void check_calls(unsigned long long n) {
    int want = 1 + (int)((n + MIB - 1) / MIB);
    expect("progress-calls", calls, want);
    for (int i = 0; i < calls && i < MAX_RECS; i++) {
        unsigned long long done = i == 0 ? 0 : (unsigned long long)i * MIB < n ? (unsigned long long)i * MIB : n;
        expect("progress-reason", recs[i].reason, i == 0 ? CALLBACK_STREAM_SWITCH : CALLBACK_CHUNK_FINISHED);
        expect("progress-stream", recs[i].stream, 1);
        expect("progress-total", recs[i].total, (long long)n);
        expect("progress-stream-size", recs[i].ssize, (long long)n);
        expect("progress-done", recs[i].done, (long long)done);
        expect("progress-stream-done", recs[i].sdone, (long long)done);
        expect("progress-dest-size", recs[i].dsize, (long long)n);
        expect("progress-thread", recs[i].same_thread, 1);
        expect("progress-handles", recs[i].handles, 1);
        expect("progress-data", recs[i].data_ok, 1);
    }
}

static void progress_family(void) {
    static const unsigned long long sizes[] = {0, 5, MIB + 3, 4 * MIB + 1};
    const WCHAR *src = at(0, L"p.src");
    const WCHAR *dst = at(1, L"p.dst");
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        remove_file(dst);
        make_file(src, sizes[i]);
        reset_ctl();
        expect("progress-copy", outcome(CopyFileExW(src, dst, progress, &ctl, 0, 0)), 0);
        check_calls(sizes[i]);
        expect("progress-hash", hash_ok(dst, sizes[i]), 1);
    }
    // No routine, a FALSE flag.
    BOOL cancel = FALSE;
    make_file(src, 70000);
    expect("progress-noroutine", outcome(CopyFileExW(src, dst, 0, 0, &cancel, 0)), 0);
    expect("progress-noroutine-hash", hash_ok(dst, 70000), 1);
    expect("progress-copyfilew", outcome(CopyFileW(src, at(2, L"p2.dst"), FALSE)), 0);
    expect("progress-copyfilew-hash", hash_ok(at(2, L"p2.dst"), 70000), 1);
    remove_file(at(2, L"p2.dst"));
}

// ------------------------------------------------------------ actions

static const unsigned long long ACT = 4 * MIB + 1;

/// A copy of the action source with `ctl` set: its error, the calls, and
/// what is left at the destination.
static void act(const char *label, int old, BOOL *cancel, long long want_error, int want_calls, int want_exists,
                long long want_size) {
    const WCHAR *src = at(0, L"a.src");
    const WCHAR *dst = at(1, L"a.dst");
    remove_file(dst);
    if (old)
        make_old(dst);
    long long e = outcome(CopyFileExW(src, dst, progress, &ctl, cancel, 0));
    out("-- ");
    out(label);
    out("\n");
    expect("act-error", e, want_error);
    expect("act-calls", calls, want_calls);
    expect("act-exists", exists(dst), want_exists);
    if (want_exists)
        expect("act-size", size_of(dst), want_size);
    if (want_error == 0)
        expect("act-hash", hash_ok(dst, ACT), 1);
    expect("act-source-intact", hash_ok(src, ACT), 1);
}

static void actions_family(void) {
    make_file(at(0, L"a.src"), ACT);
    static const struct {
        const char *label;
        int at;
        DWORD action;
        int old;
        long long error;
        int calls, exists;
    } cases[] = {
        {"cancel-0", 0, PROGRESS_CANCEL, 0, 1235, 1, 0},
        {"cancel-1", 1, PROGRESS_CANCEL, 0, 1235, 2, 0},
        {"cancel-3", 3, PROGRESS_CANCEL, 0, 1235, 4, 0},
        {"cancel-1-old", 1, PROGRESS_CANCEL, 1, 1235, 2, 0},
        {"cancel-0-old", 0, PROGRESS_CANCEL, 1, 1235, 1, 0},
        {"stop-0", 0, PROGRESS_STOP, 0, 1235, 1, 1},
        {"stop-1", 1, PROGRESS_STOP, 0, 1235, 2, 0},
        {"stop-1-old", 1, PROGRESS_STOP, 1, 1235, 2, 0},
        {"quiet-0", 0, PROGRESS_QUIET, 0, 0, 1, 1},
        {"quiet-1", 1, PROGRESS_QUIET, 0, 0, 2, 1},
        {"unknown-1", 1, 7, 0, 0, 6, 1},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        reset_ctl();
        ctl.action_at = cases[i].at;
        ctl.action = cases[i].action;
        act(cases[i].label, cases[i].old, 0, cases[i].error, cases[i].calls, cases[i].exists, (long long)ACT);
    }
    BOOL cancel = TRUE;
    reset_ctl();
    act("flag-preset", 0, &cancel, 1235, 1, 0, 0);
    reset_ctl();
    act("flag-preset-old", 1, &cancel, 1235, 1, 0, 0);
    cancel = FALSE;
    reset_ctl();
    ctl.cancel = &cancel;
    ctl.cancel_at = 1;
    act("flag-at-1", 0, &cancel, 1235, 2, 0, 0);
    cancel = FALSE;
    reset_ctl();
    ctl.cancel = &cancel;
    ctl.cancel_at = 0;
    act("flag-at-0", 0, &cancel, 1235, 1, 0, 0);
    // COPY_FILE_RESTARTABLE: a stopped copy leaves nothing; the next copies
    // from the start.
    reset_ctl();
    ctl.action_at = 1;
    ctl.action = PROGRESS_STOP;
    expect("act-restart-stop", outcome(CopyFileExW(at(0, L"a.src"), at(1, L"a.dst"), progress, &ctl, 0,
                                                   COPY_FILE_RESTARTABLE)),
           1235);
    expect("act-restart-stop-exists", exists(at(1, L"a.dst")), 0);
    reset_ctl();
    expect("act-restart-again", outcome(CopyFileExW(at(0, L"a.src"), at(1, L"a.dst"), progress, &ctl, 0,
                                                    COPY_FILE_RESTARTABLE)),
           0);
    check_calls(ACT);
    expect("act-restart-hash", hash_ok(at(1, L"a.dst"), ACT), 1);
    remove_file(at(1, L"a.dst"));
}

// ------------------------------------------------------------ metadata

static unsigned long long ft(FILETIME t) {
    return ((unsigned long long)t.dwHighDateTime << 32) | t.dwLowDateTime;
}

static void set_times(const WCHAR *p) {
    HANDLE f = CreateFileW(p, FILE_WRITE_ATTRIBUTES, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    FILETIME c, a, w;
    unsigned long long cv = 126227808000000000ULL, wv = 126543168000000000ULL, av = 126858528000000000ULL;
    c.dwLowDateTime = (DWORD)cv, c.dwHighDateTime = (DWORD)(cv >> 32);
    w.dwLowDateTime = (DWORD)wv, w.dwHighDateTime = (DWORD)(wv >> 32);
    a.dwLowDateTime = (DWORD)av, a.dwHighDateTime = (DWORD)(av >> 32);
    SetFileTime(f, &c, &a, &w);
    CloseHandle(f);
}

static void metadata_family(void) {
    const WCHAR *src = at(0, L"m.src");
    const WCHAR *dst = at(1, L"m.dst");
    static const struct {
        const char *label;
        DWORD attrs, want;
    } kinds[] = {
        {"normal", FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_ARCHIVE},
        {"archive", FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_ARCHIVE},
        {"readonly", FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_ARCHIVE},
    };
    for (unsigned i = 0; i < sizeof kinds / sizeof kinds[0]; i++) {
        remove_file(dst);
        make_file(src, 1000);
        set_times(src);
        SetFileAttributesW(src, kinds[i].attrs);
        out("-- ");
        out(kinds[i].label);
        out("\n");
        expect("meta-copy", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)), 0);
        WIN32_FILE_ATTRIBUTE_DATA s, d;
        GetFileAttributesExW(src, GetFileExInfoStandard, &s);
        GetFileAttributesExW(dst, GetFileExInfoStandard, &d);
        expect("meta-attributes", d.dwFileAttributes, kinds[i].want);
        expect("meta-write-time-copied", ft(s.ftLastWriteTime) == ft(d.ftLastWriteTime), 1);
        expect("meta-creation-time-new", ft(d.ftCreationTime) > 132223104000000000ULL, 1);
        expect("meta-hash", hash_ok(dst, 1000), 1);
        SetFileAttributesW(src, FILE_ATTRIBUTE_NORMAL);
    }
    make_file(src, 1000);
    make_old(dst);
    SetFileAttributesW(dst, FILE_ATTRIBUTE_READONLY);
    expect("meta-over-readonly", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)), 5);
    expect("meta-over-readonly-old", is_old(dst), 1);
    make_old(dst);
    expect("meta-fail-if-exists", outcome(CopyFileExW(src, dst, 0, 0, 0, COPY_FILE_FAIL_IF_EXISTS)), 80);
    expect("meta-fail-if-exists-old", is_old(dst), 1);
    make_file(dst, 300000);
    expect("meta-over-longer", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)), 0);
    expect("meta-over-longer-hash", hash_ok(dst, 1000), 1);
    expect("meta-missing-src", outcome(CopyFileExW(at(2, L"none.src"), dst, 0, 0, 0, 0)), 2);
    CreateDirectoryW(at(2, L"m.dir"), 0);
    expect("meta-src-dir", outcome(CopyFileExW(at(2, L"m.dir"), dst, 0, 0, 0, 0)), 5);
    expect("meta-dst-dir", outcome(CopyFileExW(src, at(2, L"m.dir"), 0, 0, 0, 0)), 5);
    expect("meta-dst-parent-missing", outcome(CopyFileExW(src, at(2, L"none\\m.dst"), 0, 0, 0, 0)), 3);
    expect("meta-bad-flags", outcome(CopyFileExW(src, dst, 0, 0, 0, 0x80000000u)), 87);
    RemoveDirectoryW(at(2, L"m.dir"));
    remove_file(dst);
    remove_file(src);
}

// ------------------------------------------------------------ sharing

static void hold_and_copy(const char *label, int hold_dst, DWORD access, DWORD share, long long want) {
    const WCHAR *src = at(0, L"s.src");
    const WCHAR *dst = at(1, L"s.dst");
    make_file(src, 5000);
    make_old(dst);
    HANDLE h = CreateFileW(hold_dst ? dst : src, access, share, 0, OPEN_EXISTING, 0, 0);
    out("-- ");
    out(label);
    out("\n");
    expect("share-hold", h != INVALID_HANDLE_VALUE, 1);
    expect("share-copy", outcome(CopyFileExW(src, dst, 0, 0, 0, 0)), want);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    expect("share-destination", want == 0 ? hash_ok(dst, 5000) : is_old(dst), 1);
}

static void sharing_family(void) {
    hold_and_copy("src-none", 0, GENERIC_READ, 0, 32);
    hold_and_copy("src-read", 0, GENERIC_READ, FILE_SHARE_READ, 0);
    hold_and_copy("src-write-share-read", 0, GENERIC_WRITE, FILE_SHARE_READ, 0);
    hold_and_copy("src-delete-share-rw", 0, DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    hold_and_copy("src-read-share-rd", 0, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, 0);
    hold_and_copy("dst-none", 1, GENERIC_READ, 0, 32);
    hold_and_copy("dst-read", 1, GENERIC_READ, FILE_SHARE_READ, 32);
    hold_and_copy("dst-rwd", 1, GENERIC_READ, SHARE_RWD, 0);
    hold_and_copy("dst-write-share-rwd", 1, GENERIC_WRITE, SHARE_RWD, 0);
    hold_and_copy("dst-delete-share-rwd", 1, DELETE, SHARE_RWD, 32);
    hold_and_copy("dst-read-share-rw", 1, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    hold_and_copy("dst-attr-only", 1, FILE_READ_ATTRIBUTES, 0, 0);
    const WCHAR *self = at(0, L"self.bin");
    make_file(self, 5000);
    expect("self-same", outcome(CopyFileExW(self, at(1, L"self.bin"), 0, 0, 0, 0)), 32);
    expect("self-case", outcome(CopyFileExW(self, at(1, L"SELF.BIN"), 0, 0, 0, 0)), 32);
    WCHAR *d = wput(paths[1], base_dir);
    wput(d, L"\\.\\self.bin");
    expect("self-dot", outcome(CopyFileExW(self, paths[1], 0, 0, 0, 0)), 32);
    expect("self-intact", hash_ok(self, 5000), 1);
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    hardlink_fn link = (hardlink_fn)GetProcAddress(k32, "CreateHardLinkW");
    if (link && link(at(2, L"self.lnk"), self, 0)) {
        expect("self-link", outcome(CopyFileExW(self, at(2, L"self.lnk"), 0, 0, 0, 0)), 32);
        expect("self-link-intact", hash_ok(self, 5000), 1);
        remove_file(at(2, L"self.lnk"));
    } else {
        observe("self-link-skipped", 1);
    }
    remove_file(self);
    remove_file(at(0, L"s.src"));
    remove_file(at(1, L"s.dst"));
}

// ------------------------------------------------------------ CopyFile2

#define MAX_MSGS 32

static struct {
    DWORD type;
    long long chunk, chunk_size, stream_size, total, done, stream_done;
} msgs[MAX_MSGS];
static int nmsgs, c2_at = -1, c2_flag_at = -1;
static COPYFILE2_MESSAGE_ACTION c2_action;
static BOOL *c2_flag;

static COPYFILE2_MESSAGE_ACTION CALLBACK routine2(const COPYFILE2_MESSAGE *m, PVOID ctx) {
    (void)ctx;
    int i = nmsgs++;
    if (i < MAX_MSGS) {
        zero(&msgs[i], sizeof msgs[i]);
        msgs[i].type = m->Type;
        if (m->Type == COPYFILE2_CALLBACK_CHUNK_STARTED) {
            msgs[i].chunk = m->Info.ChunkStarted.uliChunkNumber.QuadPart;
            msgs[i].chunk_size = m->Info.ChunkStarted.uliChunkSize.QuadPart;
            msgs[i].stream_size = m->Info.ChunkStarted.uliStreamSize.QuadPart;
            msgs[i].total = m->Info.ChunkStarted.uliTotalFileSize.QuadPart;
        } else if (m->Type == COPYFILE2_CALLBACK_CHUNK_FINISHED) {
            msgs[i].chunk = m->Info.ChunkFinished.uliChunkNumber.QuadPart;
            msgs[i].chunk_size = m->Info.ChunkFinished.uliChunkSize.QuadPart;
            msgs[i].stream_size = m->Info.ChunkFinished.uliStreamSize.QuadPart;
            msgs[i].stream_done = m->Info.ChunkFinished.uliStreamBytesTransferred.QuadPart;
            msgs[i].total = m->Info.ChunkFinished.uliTotalFileSize.QuadPart;
            msgs[i].done = m->Info.ChunkFinished.uliTotalBytesTransferred.QuadPart;
        } else if (m->Type == COPYFILE2_CALLBACK_STREAM_STARTED) {
            msgs[i].stream_size = m->Info.StreamStarted.uliStreamSize.QuadPart;
            msgs[i].total = m->Info.StreamStarted.uliTotalFileSize.QuadPart;
        } else if (m->Type == COPYFILE2_CALLBACK_STREAM_FINISHED) {
            msgs[i].stream_size = m->Info.StreamFinished.uliStreamSize.QuadPart;
            msgs[i].stream_done = m->Info.StreamFinished.uliStreamBytesTransferred.QuadPart;
            msgs[i].total = m->Info.StreamFinished.uliTotalFileSize.QuadPart;
            msgs[i].done = m->Info.StreamFinished.uliTotalBytesTransferred.QuadPart;
        }
    }
    if (c2_flag && c2_flag_at == i)
        *c2_flag = TRUE;
    return c2_at == i ? c2_action : COPYFILE2_PROGRESS_CONTINUE;
}

static HRESULT copy2(unsigned long long n, int act_at, COPYFILE2_MESSAGE_ACTION action, BOOL *flag, int flag_at,
                     DWORD size) {
    make_file(at(0, L"c2.src"), n);
    remove_file(at(1, L"c2.dst"));
    COPYFILE2_EXTENDED_PARAMETERS ex;
    zero(&ex, sizeof ex);
    ex.dwSize = size;
    ex.pfCancel = flag;
    ex.pProgressRoutine = routine2;
    nmsgs = 0;
    c2_at = act_at;
    c2_action = action;
    c2_flag = flag;
    c2_flag_at = flag_at;
    HRESULT hr = CopyFile2(at(0, L"c2.src"), at(1, L"c2.dst"), &ex);
    c2_flag = 0;
    c2_at = -1;
    return hr;
}

/// Every chunk is started before it finishes, the values of each are right
/// and the stream messages come first and last (the order between chunks
/// is D302's recorded difference).
static void check_messages(unsigned long long n) {
    int chunks = (int)((n + MIB - 1) / MIB);
    expect("c2-messages", nmsgs, 2 + 2 * chunks);
    expect("c2-first", msgs[0].type, COPYFILE2_CALLBACK_STREAM_STARTED);
    expect("c2-first-size", msgs[0].stream_size, (long long)n);
    expect("c2-last", msgs[nmsgs - 1].type, COPYFILE2_CALLBACK_STREAM_FINISHED);
    expect("c2-last-done", msgs[nmsgs - 1].done, (long long)n);
    for (int c = 0; c < chunks; c++) {
        int started = -1, finished = -1;
        for (int i = 0; i < nmsgs && i < MAX_MSGS; i++) {
            if (msgs[i].chunk != c)
                continue;
            if (msgs[i].type == COPYFILE2_CALLBACK_CHUNK_STARTED)
                started = i;
            if (msgs[i].type == COPYFILE2_CALLBACK_CHUNK_FINISHED)
                finished = i;
        }
        expect("c2-chunk-started-first", started >= 0 && started < finished, 1);
        if (started < 0 || finished < 0)
            continue;
        expect("c2-chunk-started-size", msgs[started].chunk_size, n < MIB ? (long long)n : (long long)MIB);
        unsigned long long end = (unsigned long long)(c + 1) * MIB < n ? (unsigned long long)(c + 1) * MIB : n;
        expect("c2-chunk-finished-size", msgs[finished].chunk_size, (long long)(end - (unsigned long long)c * MIB));
        expect("c2-chunk-finished-done", msgs[finished].done, (long long)end);
        expect("c2-chunk-finished-total", msgs[finished].total, (long long)n);
    }
}

static void copyfile2_family(void) {
    DWORD sz = sizeof(COPYFILE2_EXTENDED_PARAMETERS);
    const WCHAR *dst = at(1, L"c2.dst");
    expect("c2-5", copy2(5, -1, 0, 0, -1, sz), 0);
    check_messages(5);
    expect("c2-5-hash", hash_ok(dst, 5), 1);
    expect("c2-4m1", copy2(4 * MIB + 1, -1, 0, 0, -1, sz), 0);
    check_messages(4 * MIB + 1);
    expect("c2-4m1-hash", hash_ok(dst, 4 * MIB + 1), 1);
    expect("c2-cancel-1", copy2(4 * MIB + 1, 1, COPYFILE2_PROGRESS_CANCEL, 0, -1, sz), (long long)(LONG)0x800704d3);
    expect("c2-cancel-1-error", GetLastError(), 1235);
    expect("c2-cancel-1-messages", nmsgs, 3);
    expect("c2-cancel-1-finished", msgs[2].type, COPYFILE2_CALLBACK_STREAM_FINISHED);
    expect("c2-cancel-1-finished-done", msgs[2].done, 0);
    expect("c2-cancel-1-exists", exists(dst), 0);
    make_old(dst);
    {
        // A destination that existed is deleted too.
        COPYFILE2_EXTENDED_PARAMETERS ex;
        zero(&ex, sizeof ex);
        ex.dwSize = sz;
        ex.pProgressRoutine = routine2;
        nmsgs = 0;
        c2_at = 1;
        c2_action = COPYFILE2_PROGRESS_CANCEL;
        expect("c2-cancel-old", CopyFile2(at(0, L"c2.src"), dst, &ex), (long long)(LONG)0x800704d3);
        c2_at = -1;
        expect("c2-cancel-old-exists", exists(dst), 0);
    }
    expect("c2-stop-3", copy2(4 * MIB + 1, 3, COPYFILE2_PROGRESS_STOP, 0, -1, sz), (long long)(LONG)0x800704d3);
    expect("c2-stop-3-messages", nmsgs, 5);
    expect("c2-stop-3-exists", exists(dst), 0);
    expect("c2-quiet-1", copy2(4 * MIB + 1, 1, COPYFILE2_PROGRESS_QUIET, 0, -1, sz), 0);
    expect("c2-quiet-1-messages", nmsgs, 2);
    expect("c2-quiet-1-hash", hash_ok(dst, 4 * MIB + 1), 1);
    BOOL flag = FALSE;
    expect("c2-flag-at-2", copy2(4 * MIB + 1, -1, 0, &flag, 2, sz), (long long)(LONG)0x800704d3);
    expect("c2-flag-at-2-messages", nmsgs, 4);
    expect("c2-flag-at-2-exists", exists(dst), 0);
    flag = TRUE;
    expect("c2-flag-preset", copy2(4 * MIB + 1, -1, 0, &flag, -1, sz), (long long)(LONG)0x800704d3);
    expect("c2-flag-preset-messages", nmsgs, 2);
    expect("c2-flag-preset-first", msgs[0].type, COPYFILE2_CALLBACK_STREAM_STARTED);
    expect("c2-flag-preset-last", msgs[1].type, COPYFILE2_CALLBACK_STREAM_FINISHED);
    expect("c2-bad-size", copy2(5, -1, 0, 0, -1, 4), (long long)(LONG)0x80070057);
    expect("c2-bad-size-messages", nmsgs, 0);
    expect("c2-bad-size-exists", exists(dst), 0);
    expect("c2-null", CopyFile2(at(0, L"c2.src"), dst, 0), 0);
    COPYFILE2_EXTENDED_PARAMETERS ex;
    zero(&ex, sizeof ex);
    ex.dwSize = sz;
    ex.dwCopyFlags = COPY_FILE_FAIL_IF_EXISTS;
    expect("c2-fail-if-exists", CopyFile2(at(0, L"c2.src"), dst, &ex), (long long)(LONG)0x80070050);
    expect("c2-missing", CopyFile2(at(2, L"none.src"), dst, 0), (long long)(LONG)0x80070002);
    remove_file(at(0, L"c2.src"));
    remove_file(dst);
}

// ------------------------------------------------------------ move

static void move_family(void) {
    const WCHAR *a = at(0, L"mv.a");
    const WCHAR *b = at(1, L"mv.b");
    make_file(a, 300000);
    remove_file(b);
    reset_ctl();
    expect("mv-rename", outcome(MoveFileWithProgressW(a, b, progress, &ctl, 0)), 0);
    expect("mv-rename-calls", calls, 0);
    expect("mv-rename-hash", hash_ok(b, 300000), 1);
    make_file(a, 300000);
    expect("mv-collide", outcome(MoveFileWithProgressW(a, b, progress, &ctl, 0)), 183);
    reset_ctl();
    expect("mv-replace", outcome(MoveFileWithProgressW(a, b, progress, &ctl, MOVEFILE_REPLACE_EXISTING)), 0);
    expect("mv-replace-calls", calls, 0);
    remove_file(b);
    WCHAR temp[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    int cross = n > 2 && temp[1] == L':' && (temp[0] | 0x20) != (base_dir[0] | 0x20);
    observe("mv-cross-volume", cross);
    if (!cross)
        return;
    WCHAR *d = temp + n;
    if (d[-1] != L'\\')
        *d++ = L'\\';
    d = wput(d, L"m9cf-");
    wnum(d, GetCurrentProcessId());
    remove_file(temp);
    make_file(a, ACT);
    expect("mv-cross-nocopy", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, 0)), 17);
    reset_ctl();
    expect("mv-cross", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, MOVEFILE_COPY_ALLOWED)), 0);
    check_calls(ACT);
    expect("mv-cross-source-gone", exists(a), 0);
    expect("mv-cross-hash", hash_ok(temp, ACT), 1);
    remove_file(temp);
    make_file(a, ACT);
    reset_ctl();
    ctl.action_at = 1;
    ctl.action = PROGRESS_CANCEL;
    expect("mv-cross-cancel", outcome(MoveFileWithProgressW(a, temp, progress, &ctl, MOVEFILE_COPY_ALLOWED)), 1235);
    expect("mv-cross-cancel-source", hash_ok(a, ACT), 1);
    expect("mv-cross-cancel-exists", exists(temp), 0);
    remove_file(temp);
    remove_file(a);
}

// ------------------------------------------------------------ sparse

static FILE_ALLOCATED_RANGE_BUFFER rbuf[8];
static int nranges;

static long long query(HANDLE h, long long off, long long len, DWORD out_len, DWORD *ret) {
    FILE_ALLOCATED_RANGE_BUFFER in;
    in.FileOffset.QuadPart = off;
    in.Length.QuadPart = len;
    zero(rbuf, sizeof rbuf);
    *ret = 0xdead;
    long long e = outcome(DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, rbuf, out_len, ret, 0));
    nranges = *ret == 0xdead ? 0 : (int)(*ret / sizeof rbuf[0]);
    return e;
}

/// The ranges of [0, len) must be exactly `want` (pairs of offset, length).
static void ranges(const char *what, HANDLE h, long long len, const long long *want, int n) {
    DWORD ret;
    expect(what, query(h, 0, len, sizeof rbuf, &ret), 0);
    expect("ranges-count", nranges, n);
    for (int i = 0; i < n && i < nranges; i++) {
        expect("range-offset", rbuf[i].FileOffset.QuadPart, want[2 * i]);
        expect("range-length", rbuf[i].Length.QuadPart, want[2 * i + 1]);
    }
}

static long long zero_data(HANDLE h, long long from, long long beyond, DWORD in_len) {
    FILE_ZERO_DATA_INFORMATION z;
    z.FileOffset.QuadPart = from;
    z.BeyondFinalZero.QuadPart = beyond;
    DWORD ret = 0xdead;
    long long e = outcome(DeviceIoControl(h, FSCTL_SET_ZERO_DATA, &z, in_len, 0, 0, &ret, 0));
    if (e == 0)
        expect("zero-returned", ret, 0);
    return e;
}

static void compressed(const char *what, const WCHAR *p) {
    DWORD high = 0;
    DWORD low = GetCompressedFileSizeW(p, &high);
    observe(what, ((long long)high << 32) | low);
}

static int sparse_case(const char *label, const WCHAR *p, HANDLE h, long long from, long long to, const long long *want,
                       int n) {
    write_pattern(h, MIB);
    out("-- ");
    out(label);
    out("\n");
    expect("sparse-zero", zero_data(h, from, to, sizeof(FILE_ZERO_DATA_INFORMATION)), 0);
    expect("sparse-attr", GetFileAttributesW(p), FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_SPARSE_FILE);
    ranges("sparse-ranges", h, MIB, want, n);
    expect("sparse-reads", reads_as(p, MIB, from, to), 1);
    compressed("sparse-compressed", p);
    return 0;
}

static void sparse_family(void) {
    const WCHAR *p = at(0, L"sp.bin");
    remove_file(p);
    make_file(p, MIB);
    HANDLE h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    static const long long whole[] = {0, (long long)MIB};
    // An ordinary file: zeros written, one range.
    expect("plain-zero", zero_data(h, UNIT, 2 * UNIT, sizeof(FILE_ZERO_DATA_INFORMATION)), 0);
    expect("plain-reads", reads_as(p, MIB, UNIT, 2 * UNIT), 1);
    ranges("plain-ranges", h, MIB, whole, 1);
    static const long long sub[] = {200000, 500000};
    {
        DWORD ret;
        expect("plain-sub", query(h, 200000, 500000, sizeof rbuf, &ret), 0);
        expect("plain-sub-count", nranges, 1);
        expect("plain-sub-offset", rbuf[0].FileOffset.QuadPart, sub[0]);
        expect("plain-sub-length", rbuf[0].Length.QuadPart, sub[1]);
    }
    // The flag.
    DWORD ret = 0xdead;
    long long e = outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0));
    expect("sparse-set", e, 0);
    if (e != 0) {
        observe("sparse-unsupported", e);
        CloseHandle(h);
        return;
    }
    expect("sparse-set-returned", ret, 0);
    expect("sparse-set-attr", GetFileAttributesW(p), FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_SPARSE_FILE);
    BY_HANDLE_FILE_INFORMATION bi;
    GetFileInformationByHandle(h, &bi);
    expect("sparse-set-attr-handle", bi.dwFileAttributes, FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_SPARSE_FILE);
    expect("sparse-set-again", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0)), 0);
    ranges("sparse-full", h, MIB, whole, 1);
    // Zeroing: only whole units are freed (r2).
    static const long long r64k[] = {0, UNIT, 2 * UNIT, (long long)MIB - 2 * UNIT};
    sparse_case("64k", p, h, UNIT, 2 * UNIT, r64k, 2);
    sparse_case("4k", p, h, 4096, 8192, whole, 1);
    sparse_case("small", p, h, 100, 5000, whole, 1);
    sparse_case("straddle", p, h, UNIT + 100, 3 * UNIT - 100, whole, 1);
    static const long long rbig[] = {0, 5 * UNIT, 13 * UNIT, 3 * UNIT};
    sparse_case("big", p, h, 300000, 900000, rbig, 2);
    sparse_case("whole", p, h, 0, (long long)MIB, 0, 0);
    static const long long rtail[] = {0, (long long)MIB - UNIT};
    sparse_case("tail", p, h, (long long)MIB - UNIT, (long long)MIB, rtail, 1);
    // Two holes, and the queries' slicing.
    write_pattern(h, MIB);
    zero_data(h, 2 * UNIT, 4 * UNIT, sizeof(FILE_ZERO_DATA_INFORMATION));
    zero_data(h, 8 * UNIT, 12 * UNIT, sizeof(FILE_ZERO_DATA_INFORMATION));
    static const long long rtwo[] = {0, 2 * UNIT, 4 * UNIT, 4 * UNIT, 12 * UNIT, 4 * UNIT};
    ranges("two-holes", h, MIB, rtwo, 3);
    expect("in-hole", query(h, 140000, 100000, sizeof rbuf, &ret), 0);
    expect("in-hole-count", nranges, 0);
    expect("from-hole", query(h, 140000, 600000, sizeof rbuf, &ret), 0);
    expect("from-hole-count", nranges, 1);
    expect("from-hole-offset", rbuf[0].FileOffset.QuadPart, 4 * UNIT);
    expect("from-hole-length", rbuf[0].Length.QuadPart, 4 * UNIT);
    expect("unaligned", query(h, 1000, 3000, sizeof rbuf, &ret), 0);
    expect("unaligned-range", rbuf[0].FileOffset.QuadPart == 1000 && rbuf[0].Length.QuadPart == 3000, 1);
    expect("one-slot", query(h, 0, MIB, sizeof rbuf[0], &ret), 234);
    expect("one-slot-returned", ret, 16);
    expect("one-slot-range", rbuf[0].FileOffset.QuadPart == 0 && rbuf[0].Length.QuadPart == 2 * UNIT, 1);
    expect("odd-out", query(h, 0, MIB, sizeof rbuf[0] + 8, &ret), 234);
    expect("odd-out-returned", ret, 16);
    expect("short-out", query(h, 0, MIB, 8, &ret), 122);
    expect("short-out-returned", ret, 0xdead);
    expect("past-end", query(h, 4 * MIB, MIB, sizeof rbuf, &ret), 0);
    expect("past-end-count", nranges, 0);
    expect("zero-len", query(h, 0, 0, sizeof rbuf, &ret), 0);
    expect("neg-off", query(h, -1, MIB, sizeof rbuf, &ret), 87);
    expect("neg-len", query(h, 0, -1, sizeof rbuf, &ret), 87);
    expect("huge-len", query(h, 0, 0x7fffffffffffffffLL, sizeof rbuf, &ret), 0);
    expect("huge-len-count", nranges, 3);
    expect("overflow", query(h, 0x7fffffffffff0000LL, 0x100000, sizeof rbuf, &ret), 87);
    {
        FILE_ALLOCATED_RANGE_BUFFER in;
        in.FileOffset.QuadPart = 0;
        in.Length.QuadPart = MIB;
        expect("short-in", outcome(DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, 8, rbuf, sizeof rbuf, &ret, 0)),
               87);
    }
    // A write into a hole allocates its unit.
    {
        LARGE_INTEGER pos;
        pos.QuadPart = 600000;
        SetFilePointerEx(h, pos, 0, FILE_BEGIN);
        DWORD w;
        WriteFile(h, "data", 4, &w, 0);
        static const long long rw[] = {0, 2 * UNIT, 4 * UNIT, 4 * UNIT, 9 * UNIT, UNIT, 12 * UNIT, 4 * UNIT};
        ranges("written-in-hole", h, MIB, rw, 4);
    }
    // Zero-data errors and limits.
    expect("zero-reversed", zero_data(h, 5000, 100, sizeof(FILE_ZERO_DATA_INFORMATION)), 87);
    expect("zero-negative", zero_data(h, -5, 100, sizeof(FILE_ZERO_DATA_INFORMATION)), 87);
    expect("zero-empty", zero_data(h, 100, 100, sizeof(FILE_ZERO_DATA_INFORMATION)), 0);
    expect("zero-short-in", zero_data(h, 100, 200, 8), 87);
    write_pattern(h, MIB);
    expect("zero-past-end", zero_data(h, 2 * MIB, 3 * MIB, sizeof(FILE_ZERO_DATA_INFORMATION)), 0);
    ranges("past-end-ranges", h, MIB, whole, 1);
    expect("zero-over-end", zero_data(h, MIB / 2, 2 * MIB, sizeof(FILE_ZERO_DATA_INFORMATION)), 0);
    expect("zero-over-end-size", size_of(p), (long long)MIB);
    static const long long rhalf[] = {0, (long long)MIB / 2};
    ranges("over-end-ranges", h, MIB, rhalf, 1);
    // Extending allocates nothing and reads zeros.
    write_pattern(h, MIB);
    LARGE_INTEGER big;
    big.QuadPart = 64 * MIB;
    SetFilePointerEx(h, big, 0, FILE_BEGIN);
    expect("extend", outcome(SetEndOfFile(h)), 0);
    ranges("extended", h, 64 * MIB, whole, 1);
    {
        LARGE_INTEGER pos;
        pos.QuadPart = 32 * MIB;
        SetFilePointerEx(h, pos, 0, FILE_BEGIN);
        DWORD k = 0;
        ReadFile(h, buf, 4096, &k, 0);
        int zeros = k == 4096;
        for (DWORD i = 0; i < k; i++)
            zeros &= buf[i] == 0;
        expect("extend-zeros", zeros, 1);
    }
    // A copy of a sparse file with holes is not sparse.
    write_pattern(h, MIB);
    zero_data(h, 2 * UNIT, 8 * UNIT, sizeof(FILE_ZERO_DATA_INFORMATION));
    const WCHAR *cp = at(1, L"sp.copy");
    remove_file(cp);
    expect("copy", outcome(CopyFileExW(p, cp, 0, 0, 0, 0)), 0);
    expect("copy-attr", GetFileAttributesW(cp), FILE_ATTRIBUTE_ARCHIVE);
    expect("copy-reads", reads_as(cp, MIB, 2 * UNIT, 8 * UNIT), 1);
    {
        HANDLE c = CreateFileW(cp, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
        ranges("copy-ranges", c, MIB, whole, 1);
        CloseHandle(c);
    }
    remove_file(cp);
    expect("copy2", CopyFile2(p, cp, 0), 0);
    expect("copy2-attr", GetFileAttributesW(cp), FILE_ATTRIBUTE_ARCHIVE);
    remove_file(cp);
    // Clearing the flag on a file with holes.
    FILE_SET_SPARSE_BUFFER sb;
    sb.SetSparse = FALSE;
    expect("clear", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, &sb, sizeof sb, 0, 0, &ret, 0)), 0);
    expect("clear-attr", GetFileAttributesW(p), FILE_ATTRIBUTE_ARCHIVE);
    ranges("cleared", h, MIB, whole, 1);
    expect("cleared-reads", reads_as(p, MIB, 2 * UNIT, 8 * UNIT), 1);
    sb.SetSparse = TRUE;
    expect("set-true", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, &sb, sizeof sb, 0, 0, &ret, 0)), 0);
    expect("set-zero-in", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, &sb, 0, 0, 0, &ret, 0)), 0);
    expect("set-with-out", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, &sb, sizeof sb, buf, 16, &ret, 0)), 0);
    CloseHandle(h);
    // Opens: CREATE_ALWAYS clears the flag, the others keep it; so does a
    // rename and SetFileAttributesW.
    static const struct {
        const char *label;
        DWORD disposition;
        DWORD kept;
    } opens[] = {{"keep-open-existing", OPEN_EXISTING, 1},
                 {"keep-truncate", TRUNCATE_EXISTING, 1},
                 {"keep-open-always", OPEN_ALWAYS, 1},
                 {"clear-create-always", CREATE_ALWAYS, 0}};
    for (unsigned i = 0; i < sizeof opens / sizeof opens[0]; i++) {
        h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
        DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
        CloseHandle(h);
        h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, opens[i].disposition, 0, 0);
        expect(opens[i].label, (GetFileAttributesW(p) & FILE_ATTRIBUTE_SPARSE_FILE) != 0, opens[i].kept);
        CloseHandle(h);
    }
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    CloseHandle(h);
    expect("set-attributes-normal", outcome(SetFileAttributesW(p, FILE_ATTRIBUTE_NORMAL)), 0);
    expect("set-attributes-keeps", (GetFileAttributesW(p) & FILE_ATTRIBUTE_SPARSE_FILE) != 0, 1);
    expect("rename", outcome(MoveFileExW(p, at(2, L"sp.moved"), 0)), 0);
    expect("rename-keeps", (GetFileAttributesW(at(2, L"sp.moved")) & FILE_ATTRIBUTE_SPARSE_FILE) != 0, 1);
    MoveFileExW(at(2, L"sp.moved"), p, 0);
    {
        WIN32_FIND_DATAW fd;
        HANDLE fh = FindFirstFileW(p, &fd);
        expect("find-attr", fh != INVALID_HANDLE_VALUE ? (long long)(fd.dwFileAttributes & FILE_ATTRIBUTE_SPARSE_FILE) : -1,
               FILE_ATTRIBUTE_SPARSE_FILE);
        if (fh != INVALID_HANDLE_VALUE)
            FindClose(fh);
    }
    // A new empty sparse file grown to 10 MiB: nothing allocated, then one
    // byte's unit.
    remove_file(p);
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, CREATE_NEW, 0, 0);
    DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0);
    {
        LARGE_INTEGER pos;
        pos.QuadPart = 10 * MIB;
        SetFilePointerEx(h, pos, 0, FILE_BEGIN);
        SetEndOfFile(h);
        ranges("new-empty", h, 10 * MIB, 0, 0);
        pos.QuadPart = 5 * MIB + 1000;
        SetFilePointerEx(h, pos, 0, FILE_BEGIN);
        DWORD w;
        WriteFile(h, "x", 1, &w, 0);
        static const long long one[] = {5 * (long long)MIB, UNIT};
        ranges("new-one-byte", h, 10 * MIB, one, 1);
        compressed("new-one-byte-compressed", p);
    }
    CloseHandle(h);
    // Access.
    h = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    expect("set-readonly-handle", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0)), 5);
    expect("zero-readonly-handle", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION)), 5);
    expect("ranges-readonly-handle", query(h, 0, MIB, sizeof rbuf, &ret), 0);
    CloseHandle(h);
    h = CreateFileW(p, FILE_WRITE_ATTRIBUTES, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    expect("set-attr-handle", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0)), 0);
    expect("zero-attr-handle", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION)), 5);
    expect("ranges-attr-handle", query(h, 0, MIB, sizeof rbuf, &ret), 5);
    CloseHandle(h);
    h = CreateFileW(p, FILE_WRITE_DATA, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    expect("set-data-handle", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0)), 0);
    expect("zero-data-handle", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION)), 0);
    CloseHandle(h);
    CreateDirectoryW(at(2, L"sp.dir"), 0);
    h = CreateFileW(at(2, L"sp.dir"), GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS, 0);
    expect("set-dir", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0)), 87);
    expect("zero-dir", zero_data(h, 0, 4096, sizeof(FILE_ZERO_DATA_INFORMATION)), 87);
    expect("ranges-dir", query(h, 0, MIB, sizeof rbuf, &ret), 87);
    CloseHandle(h);
    RemoveDirectoryW(at(2, L"sp.dir"));
    // An overlapped handle completes at once.
    h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("set-overlapped", outcome(DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, &ov)), 0);
    DWORD got = 0xdead;
    expect("set-overlapped-result", outcome(GetOverlappedResult(h, &ov, &got, TRUE)), 0);
    expect("set-overlapped-bytes", got, 0);
    {
        FILE_ALLOCATED_RANGE_BUFFER in;
        in.FileOffset.QuadPart = 0;
        in.Length.QuadPart = 10 * MIB;
        ResetEvent(ov.hEvent);
        expect("ranges-overlapped",
               outcome(DeviceIoControl(h, FSCTL_QUERY_ALLOCATED_RANGES, &in, sizeof in, rbuf, sizeof rbuf, &ret, &ov)), 0);
        expect("ranges-overlapped-returned", ret, 32);
        expect("ranges-overlapped-signalled", WaitForSingleObject(ov.hEvent, 0), WAIT_OBJECT_0);
        got = 0xdead;
        expect("ranges-overlapped-result", outcome(GetOverlappedResult(h, &ov, &got, TRUE)), 0);
        expect("ranges-overlapped-bytes", got, 32);
    }
    CloseHandle(ov.hEvent);
    CloseHandle(h);
    remove_file(p);
}

// ------------------------------------------------------------ other codes

static void ioctl_family(void) {
    const WCHAR *p = at(0, L"io.bin");
    make_file(p, 4096);
    HANDLE h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    static unsigned char o[512];
    DWORD ret = 0xdead;
    expect("get-reparse", outcome(DeviceIoControl(h, FSCTL_GET_REPARSE_POINT, 0, 0, o, sizeof o, &ret, 0)), 4390);
    expect("get-reparse-returned", ret, 0xdead);
    o[0] = o[1] = 0x55;
    expect("get-compression", outcome(DeviceIoControl(h, FSCTL_GET_COMPRESSION, 0, 0, o, sizeof o, &ret, 0)), 0);
    expect("get-compression-returned", ret, 2);
    expect("get-compression-value", o[0] | o[1] << 8, COMPRESSION_FORMAT_NONE);
    ret = 0xdead;
    expect("duplicate-extents",
           outcome(DeviceIoControl(h, FSCTL_DUPLICATE_EXTENTS_TO_FILE, 0, 0, o, sizeof o, &ret, 0)), 1);
    expect("private-function",
           outcome(DeviceIoControl(h, CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 0xF00, METHOD_BUFFERED, FILE_ANY_ACCESS), 0, 0, o,
                                   sizeof o, &ret, 0)),
           1);
    expect("disk-geometry", outcome(DeviceIoControl(h, IOCTL_DISK_GET_DRIVE_GEOMETRY, 0, 0, o, sizeof o, &ret, 0)), 87);
    expect("storage-number", outcome(DeviceIoControl(h, IOCTL_STORAGE_GET_DEVICE_NUMBER, 0, 0, o, sizeof o, &ret, 0)),
           87);
    expect("code-zero", outcome(DeviceIoControl(h, 0, 0, 0, o, sizeof o, &ret, 0)), 87);
    expect("bad-handle", outcome(DeviceIoControl((HANDLE)(ULONG_PTR)0x123454, FSCTL_SET_SPARSE, 0, 0, 0, 0, &ret, 0)), 6);
    expect("returned-untouched", ret, 0xdead);
    CloseHandle(h);
    remove_file(p);
}

static void validdata_family(void) {
    valid_fn set_valid = (valid_fn)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "SetFileValidData");
    expect("vd-export", set_valid != 0, 1);
    if (!set_valid)
        return;
    const WCHAR *p = at(0, L"vd.bin");
    HANDLE h = CreateFileW(p, GENERIC_READ | GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, 0, 0);
    LARGE_INTEGER end;
    end.QuadPart = MIB;
    SetFilePointerEx(h, end, 0, FILE_BEGIN);
    SetEndOfFile(h);
    expect("vd-unprivileged", outcome(set_valid(h, 524288)), 1314);
    expect("vd-bad-handle", outcome(set_valid((HANDLE)(ULONG_PTR)0x123454, 4096)), 6);
    CloseHandle(h);
    h = CreateFileW(p, GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, 0, 0);
    expect("vd-readonly-handle", outcome(set_valid(h, 4096)), 5);
    CloseHandle(h);
    remove_file(p);
}

// ------------------------------------------------------------ main

void entry(void) {
    main_tid = GetCurrentThreadId();
    WCHAR here[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, here);
    WCHAR *d = wput(base_dir, here);
    if (d > base_dir && d[-1] == L'\\')
        d--;
    d = wput(d, L"\\m9cf-");
    wnum(d, GetCurrentProcessId());
    CreateDirectoryW(base_dir, 0);
    int before = failures;
    progress_family();
    family("progress", before);
    before = failures;
    actions_family();
    family("actions", before);
    before = failures;
    metadata_family();
    family("metadata", before);
    before = failures;
    sharing_family();
    family("sharing", before);
    before = failures;
    copyfile2_family();
    family("copyfile2", before);
    before = failures;
    move_family();
    family("move", before);
    before = failures;
    sparse_family();
    family("sparse", before);
    before = failures;
    ioctl_family();
    family("ioctl", before);
    before = failures;
    validdata_family();
    family("validdata", before);
    remove_file(at(0, L"p.src"));
    remove_file(at(1, L"p.dst"));
    remove_file(at(0, L"a.src"));
    RemoveDirectoryW(base_dir);
    out(failures ? "m9 copyfile: fail\n" : "m9 copyfile: pass\n");
    ExitProcess((UINT)failures);
}
