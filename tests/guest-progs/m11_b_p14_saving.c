// level: crt
// link: ole32
//
// M11, D1318, self-checking: a program's compound file survives what goes
// wrong while it is saved: a byte array of the program's own that fails at
// any of its writes or is full, others who commit to the same file, a
// conversion or a replacement that is never committed.
//
// Native run r1 (51923981536) went as far as "priority" and was stopped after
// its time: a commit waits there for as long as a priority opening lasts, and
// this program made both on one thread (D1403). Native run r2 (52106714478,
// D1419) went to the end.
//
// The lines that say "minwine's own" fail there. Windows leaves a byte array
// in a state between two when a write fails, and changes the array before the
// commit of a conversion: a program cannot count on what minwine does, which
// keeps the old or the new state whole (D1318).
#include "m11_b_p14.h"

#define RW (STGM_READWRITE | STGM_SHARE_EXCLUSIVE)
#define RD (STGM_READ | STGM_SHARE_EXCLUSIVE)
#define NEW (RW | STGM_CREATE)
#define SHARED (STGM_READWRITE | STGM_TRANSACTED | STGM_SHARE_DENY_NONE)

/// A program's byte array: it can fail at one of its changes or from there
/// on, have no room, and claim a size it does not have.
typedef struct {
    ILockBytes i;
    LONG refs;
    BYTE *data;
    ULONGLONG size, room, claims;
    int changes, fails_at, fails_on;
} Array;
#define ARRAY(p) ((Array *)(p))

static HRESULT WINAPI a_query(ILockBytes *p, REFIID iid, void **out) {
    *out = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_ILockBytes) ? p : NULL;
    if (!*out)
        return E_NOINTERFACE;
    ILockBytes_AddRef(p);
    return S_OK;
}
static ULONG WINAPI a_add(ILockBytes *p) { return InterlockedIncrement(&ARRAY(p)->refs); }
static ULONG WINAPI a_release(ILockBytes *p) { return InterlockedDecrement(&ARRAY(p)->refs); }
static int fault(Array *a) {
    a->changes++;
    return a->fails_at && (a->changes == a->fails_at || (a->fails_on && a->changes > a->fails_at));
}
static HRESULT WINAPI a_read(ILockBytes *p, ULARGE_INTEGER at, void *to, ULONG n, ULONG *done) {
    Array *a = ARRAY(p);
    ULONGLONG left = at.QuadPart < a->size ? a->size - at.QuadPart : 0;
    ULONG some = left < n ? (ULONG)left : n;
    memcpy(to, a->data + (some ? at.QuadPart : 0), some);
    if (done)
        *done = some;
    return S_OK;
}
static HRESULT WINAPI a_write(ILockBytes *p, ULARGE_INTEGER at, const void *from, ULONG n, ULONG *done) {
    Array *a = ARRAY(p);
    HRESULT r = S_OK;
    if (done)
        *done = 0;
    if (fault(a))
        n /= 2, r = STG_E_WRITEFAULT; // Half of it is written.
    if (at.QuadPart + n > a->room)
        return STG_E_MEDIUMFULL;
    if (at.QuadPart + n > a->size) {
        memset(a->data + a->size, 0xcc, at.QuadPart + n - a->size);
        a->size = at.QuadPart + n;
    }
    memcpy(a->data + at.QuadPart, from, n);
    if (done)
        *done = n;
    return r;
}
static HRESULT WINAPI a_flush(ILockBytes *p) {
    (void)p;
    return S_OK;
}
static HRESULT WINAPI a_set_size(ILockBytes *p, ULARGE_INTEGER n) {
    Array *a = ARRAY(p);
    if (fault(a) || n.QuadPart > a->room)
        return STG_E_MEDIUMFULL;
    if (n.QuadPart > a->size)
        memset(a->data + a->size, 0xcc, n.QuadPart - a->size);
    a->size = n.QuadPart;
    return S_OK;
}
static HRESULT WINAPI a_lock(ILockBytes *p, ULARGE_INTEGER at, ULARGE_INTEGER n, DWORD type) {
    (void)p, (void)at, (void)n, (void)type;
    return STG_E_INVALIDFUNCTION;
}
static HRESULT WINAPI a_stat(ILockBytes *p, STATSTG *st, DWORD flags) {
    (void)flags;
    memset(st, 0, sizeof *st);
    st->type = STGTY_LOCKBYTES;
    st->cbSize.QuadPart = ARRAY(p)->claims ? ARRAY(p)->claims : ARRAY(p)->size;
    return S_OK;
}
static ILockBytesVtbl a_vtbl = {a_query, a_add, a_release, a_read, a_write, a_flush, a_set_size, a_lock, a_lock, a_stat};

#define ROOM 0x40000
static BYTE rooms[3][ROOM];

static Array array(int i) {
    Array a = {{&a_vtbl}, 1, rooms[i], 0, ROOM, 0, 0, 0, 0};
    return a;
}
static Array copy_of(const Array *from, int i) {
    Array a = array(i);
    memcpy(a.data, from->data, from->size);
    a.size = from->size;
    return a;
}

static char big[2][9000];

static HRESULT put(IStorage *s, const WCHAR *name, const void *data, ULONG n) {
    IStream *t = NULL;
    HRESULT r = IStorage_CreateStream(s, name, NEW, 0, 0, &t);
    if (SUCCEEDED(r)) {
        r = IStream_Write(t, data, n, NULL);
        DROP(t);
    }
    return r;
}

static int holds(IStorage *s, const WCHAR *name, const void *data, ULONG n) {
    static char buf[10000];
    IStream *t = NULL;
    ULONG got = 0;
    if (FAILED(IStorage_OpenStream(s, name, NULL, RD, 0, &t)))
        return 0;
    IStream_Read(t, buf, sizeof buf, &got);
    DROP(t);
    return got == n && memcmp(buf, data, n) == 0;
}

static int elements(IStorage *s) {
    IEnumSTATSTG *e = NULL;
    STATSTG st;
    int n = 0;
    if (FAILED(IStorage_EnumElements(s, 0, NULL, 0, &e)))
        return -1;
    while (IEnumSTATSTG_Next(e, 1, &st, NULL) == S_OK)
        CoTaskMemFree(st.pwcsName), n++;
    DROP(e);
    return n;
}

static int is_old(IStorage *s) {
    return elements(s) == 3 && holds(s, L"Report", big[0], sizeof big[0]) && holds(s, L"Note", "old note", 8) &&
           holds(s, L"Gone", "gone", 4);
}
static int is_new(IStorage *s) {
    return elements(s) == 3 && holds(s, L"Report", big[1], sizeof big[1]) && holds(s, L"Note", "the new note", 12) &&
           holds(s, L"Added", "added", 5);
}
static int make_old(IStorage *s) {
    return put(s, L"Report", big[0], sizeof big[0]) == S_OK && put(s, L"Note", "old note", 8) == S_OK &&
           put(s, L"Gone", "gone", 4) == S_OK;
}
static int change(IStorage *s) {
    return put(s, L"Report", big[1], sizeof big[1]) == S_OK && put(s, L"Note", "the new note", 12) == S_OK &&
           put(s, L"Added", "added", 5) == S_OK && IStorage_DestroyElement(s, L"Gone") == S_OK;
}

/// Whether the bytes, as another program would find them now, are the old
/// state (1), the new one (2) or neither (0).
static int state_of(const Array *a) {
    Array now = copy_of(a, 2);
    IStorage *s = NULL;
    int r;
    if (FAILED(StgOpenStorageOnILockBytes(&now.i, NULL, RD, NULL, 0, &s)))
        return 0;
    r = is_old(s) ? 1 : is_new(s) ? 2 : 0;
    DROP(s);
    return r;
}

/// A commit that fails at each of its changes to the array in turn.
static void failing(const Array *old, DWORD mode, int on, const char *what) {
    int k, wrong = 0, failed = 0, retried = 0, reverted = 0;
    HRESULT r = E_FAIL;
    char line[80];
    for (k = 1; k < 200 && r != S_OK; k++) {
        Array a = copy_of(old, 1);
        IStorage *s = NULL;
        if (FAILED(StgOpenStorageOnILockBytes(&a.i, NULL, mode, NULL, 0, &s)) || !change(s)) {
            wrong++;
            break;
        }
        // What is not committed has not touched the array.
        wrong += a.changes != 0;
        a.fails_at = k, a.fails_on = on;
        r = IStorage_Commit(s, STGC_DEFAULT);
        if (r != S_OK) {
            failed++;
            wrong += state_of(&a) != 1;
            wrong += !is_new(s);
            a.fails_at = 0;
            if (k & 1) {
                retried += IStorage_Commit(s, STGC_DEFAULT) == S_OK && state_of(&a) == 2;
            } else {
                reverted += IStorage_Revert(s) == S_OK && is_old(s) && state_of(&a) == 1;
            }
        } else {
            wrong += state_of(&a) != 2;
        }
        DROP(s);
        wrong += a.refs != 1;
    }
    snprintf(line, sizeof line, "%s: whole old or new state (minwine's own)", what);
    check(line, !wrong && r == S_OK && failed > 3);
    snprintf(line, sizeof line, "%s: goes on afterwards (minwine's own)", what);
    check(line, retried + reverted == failed);
}

static void byte_arrays(void) {
    Array old = array(0), a;
    IStorage *s = NULL;
    HRESULT r = E_FAIL;
    ULONGLONG room;
    int wrong = 0, refused = 0;
    result("make", StgCreateDocfileOnILockBytes(&old.i, NEW, 0, &s), S_OK);
    check("fill", make_old(s));
    DROP(s);
    check("made", state_of(&old) == 1);
    failing(&old, RW | STGM_TRANSACTED, 0, "one failure");
    failing(&old, RW | STGM_TRANSACTED, 1, "all fail from there");
    failing(&old, SHARED, 0, "shared, one failure");

    // No room: whatever there is, the old state stays until all of it fits.
    for (room = old.size; room < ROOM && r != S_OK; room += 512) {
        a = copy_of(&old, 1);
        a.room = room;
        StgOpenStorageOnILockBytes(&a.i, NULL, RW | STGM_TRANSACTED, NULL, 0, &s);
        change(s);
        r = IStorage_Commit(s, STGC_DEFAULT);
        if (r == S_OK) {
            wrong += state_of(&a) != 2;
        } else {
            refused++;
            wrong += r != STG_E_MEDIUMFULL || state_of(&a) != 1;
        }
        DROP(s);
    }
    check("full: old state kept", !wrong && r == S_OK && refused > 3);

    // A conversion needs room for a second copy, and says so before it changes
    // anything. Windows does this one in the 8000 bytes.
    a = array(1);
    memset(a.data, 'x', 6000);
    a.size = 6000, a.room = 8000;
    s = NULL;
    result("convert-full (minwine's own)", StgCreateDocfileOnILockBytes(&a.i, RW | STGM_CONVERT, 0, &s), STG_E_MEDIUMFULL);
    check("convert-full-kept (minwine's own)", a.data[0] == 'x' && !memcmp(a.data, a.data + 1, 5999) && !s);
    a.size = 6000, a.room = ROOM;
    result("convert-transacted", StgCreateDocfileOnILockBytes(&a.i, RW | STGM_CONVERT | STGM_TRANSACTED, 0, &s), STG_S_CONVERTED);
    check("not-yet-converted (minwine's own)", a.data[0] == 'x' && a.size == 6000 && !memcmp(a.data, a.data + 1, 5999));
    DROP(s);
    check("never-converted (minwine's own)", a.data[0] == 'x' && a.size == 6000 && !memcmp(a.data, a.data + 1, 5999));

    // A size nobody has.
    a = copy_of(&old, 1);
    a.claims = 0x7000000000ULL;
    r = StgOpenStorageOnILockBytes(&a.i, NULL, SHARED, NULL, 0, &s);
    check("claimed-size", FAILED(r) || is_old(s));
    if (SUCCEEDED(r))
        DROP(s);
    a = array(1);
    memset(a.data, 'x', 600);
    a.size = 600, a.claims = 0x7000000000ULL;
    result("claimed-size-of-another", StgOpenStorageOnILockBytes(&a.i, NULL, SHARED, NULL, 0, &s), STG_E_FILEALREADYEXISTS);
}

/// A commit on a thread of its own, which has its own time.
typedef struct {
    IStorage *s;
    HANDLE begun;
    HRESULT r;
} Commit;
static DWORD WINAPI commit(void *p) {
    Commit *c = p;
    SetEvent(c->begun);
    c->r = IStorage_Commit(c->s, STGC_DEFAULT);
    return 0;
}

static void others(void) {
    const WCHAR *path = temp_name(L"mw-p14-others.tmp");
    IStorage *s = NULL, *t = NULL, *u = NULL;
    StgCreateDocfile(path, NEW, 0, &s);
    make_old(s);
    DROP(s);
    result("open-first", StgOpenStorage(path, NULL, SHARED, NULL, 0, &s), S_OK);
    result("open-second", StgOpenStorage(path, NULL, SHARED, NULL, 0, &t), S_OK);
    put(s, L"First", "1", 1);
    put(t, L"Second", "2", 1);
    result("first-commits", IStorage_Commit(s, STGC_ONLYIFCURRENT), S_OK);
    // The same number of commits as the first has made: still another state.
    result("second-commits-over-it", IStorage_Commit(t, STGC_DEFAULT), S_OK);
    put(s, L"Third", "3", 1);
    result("first-not-current", IStorage_Commit(s, STGC_ONLYIFCURRENT), STG_E_NOTCURRENT);
    check("nothing-lost", holds(s, L"First", "1", 1) && holds(s, L"Third", "3", 1));
    result("reads-the-last", StgOpenStorage(path, NULL, STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_NONE, NULL, 0, &u), S_OK);
    check("second-kept", holds(u, L"Second", "2", 1) && elements(u) == 4 && holds(u, L"Report", big[0], sizeof big[0]));
    result("first-writes-anyway", IStorage_Commit(s, STGC_DEFAULT), S_OK);
    check("snapshot", holds(u, L"Second", "2", 1) && elements(u) == 4 && holds(u, L"Report", big[0], sizeof big[0]));
    DROP(u);
    DROP(t);
    DROP(s);
    result("reopen", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    check("first-kept", holds(s, L"First", "1", 1) && holds(s, L"Third", "3", 1) && elements(s) == 5);
    DROP(s);

    // Nobody commits while a priority opening lasts: a commit waits for its end.
    result("shared", StgOpenStorage(path, NULL, SHARED, NULL, 0, &s), S_OK);
    result("priority", StgOpenStorage(path, NULL, STGM_READ | STGM_SHARE_DENY_NONE | STGM_PRIORITY, NULL, 0, &t), S_OK);
    put(s, L"Fourth", "4", 1);
    {
        Commit c = {s, CreateEventW(NULL, TRUE, FALSE, NULL), E_PENDING};
        // The storage is this apartment's, whose thread only waits meanwhile.
        HANDLE h = CreateThread(NULL, 0, commit, &c, 0, NULL);
        WaitForSingleObject(c.begun, 10000);
        check("commit-waits", WaitForSingleObject(h, 500) == WAIT_TIMEOUT);
        check("read-under-priority", holds(t, L"First", "1", 1));
        DROP(t);
        check("commit-goes-on", WaitForSingleObject(h, 20000) == WAIT_OBJECT_0);
        result("commit-under-priority", c.r, S_OK);
        CloseHandle(h);
        CloseHandle(c.begun);
    }
    DROP(s);
    result("reopen-after-priority", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    check("fourth-kept", holds(s, L"Fourth", "4", 1));
    DROP(s);
    // One that writes and those that read beside it.
    result("direct-swmr", StgOpenStorage(path, NULL, STGM_READWRITE | STGM_SHARE_DENY_WRITE | STGM_DIRECT_SWMR, NULL, 0, &s), S_OK);
    result("its-reader", StgOpenStorage(path, NULL, STGM_READ | STGM_SHARE_DENY_NONE | STGM_DIRECT_SWMR, NULL, 0, &t), S_OK);
    check("reader-holds", holds(t, L"Fourth", "4", 1));
    DROP(t);
    DROP(s);
    check("delete", DeleteFileW(path));
}

static ULONG text_of(const WCHAR *path, char *to, ULONG n) {
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD got = 0;
    ReadFile(h, to, n, &got, NULL);
    CloseHandle(h);
    return got;
}

static void files(void) {
    const WCHAR *path = temp_name(L"mw-p14-saving.tmp"), *other = temp_name(L"mw-p14-saving2.tmp");
    IStorage *s = NULL, *a = NULL;
    IRootStorage *r = NULL;
    HANDLE h;
    DWORD n;
    char buf[64];
    IID no_storages = IID_IStorage;
    // Made in a transaction and never committed: there, and empty.
    result("new-transacted", StgCreateDocfile(path, NEW | STGM_TRANSACTED, 0, &s), S_OK);
    put(s, L"Draft", "d", 1);
    DROP(s);
    result("is-storage", StgIsStorageFile(path), S_OK);
    result("open-empty", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    check("empty", elements(s) == 0);
    DROP(s);

    // A conversion takes place with the commit.
    h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, "a letter", 8, &n, NULL);
    CloseHandle(h);
    result("convert", StgCreateDocfile(path, RW | STGM_CONVERT | STGM_TRANSACTED, 0, &s), STG_S_CONVERTED);
    check("contents", holds(s, L"CONTENTS", "a letter", 8));
    DROP(s);
    check("letter-kept", text_of(path, buf, sizeof buf) == 8 && !memcmp(buf, "a letter", 8));
    result("convert-again", StgCreateDocfile(path, RW | STGM_CONVERT | STGM_TRANSACTED, 0, &s), STG_S_CONVERTED);
    result("convert-commit", IStorage_Commit(s, STGC_DEFAULT), S_OK);
    DROP(s);
    result("open-converted", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    check("converted", holds(s, L"CONTENTS", "a letter", 8) && elements(s) == 1);
    DROP(s);

    // Into a storage of its own: not without the storages either.
    StgCreateDocfile(path, NEW, 0, &s);
    make_old(s);
    IStorage_CreateStorage(s, L"Own", RW, 0, 0, &a);
    result("copy-into-own", IStorage_CopyTo(s, 0, NULL, NULL, a), STG_E_ACCESSDENIED);
    result("copy-streams-into-own", IStorage_CopyTo(s, 1, &no_storages, NULL, a), STG_E_ACCESSDENIED);
    check("nothing copied", !elements(a));
    DROP(a);

    // A direct storage goes to another file; the first one stays as it is.
    result("root-storage", IStorage_QueryInterface(s, &IID_IRootStorage, (void **)&r), S_OK);
    result("switch-to-existing", IRootStorage_SwitchToFile(r, (LPOLESTR)path), STG_E_FILEALREADYEXISTS);
    result("switch", IRootStorage_SwitchToFile(r, (LPOLESTR)other), S_OK);
    check("change", IStorage_DestroyElement(s, L"Own") == S_OK && change(s));
    DROP(r);
    DROP(s);
    result("open-first-file", StgOpenStorage(path, NULL, RD, NULL, 0, &s), S_OK);
    check("first-file", elements(s) == 4 && holds(s, L"Report", big[0], sizeof big[0]) && holds(s, L"Note", "old note", 8));
    DROP(s);
    result("open-second-file", StgOpenStorage(other, NULL, RD, NULL, 0, &s), S_OK);
    check("second-file", is_new(s));
    DROP(s);
    check("delete-files", DeleteFileW(path) && DeleteFileW(other));
}

int main(void) {
    int i;
    for (i = 0; i < (int)sizeof big[0]; i++)
        big[0][i] = (char)(i * 7 + i / 256), big[1][i] = (char)(i * 13 + i / 64 + 5);
    CoInitialize(NULL);
    part("byte arrays", byte_arrays);
    part("others", others);
    part("files", files);
    CoUninitialize();
    return finish();
}
