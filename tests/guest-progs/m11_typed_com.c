// level: crt
// link: ole32 uuid
//
// M11, D1480: what the typing of combase's contexts and streams found. A filter
// that registers another one while it is registered, a stream copied into its
// own clone, and streams of one block that several threads use.
#include "m11_b_p14.h"

// ------------------------------------------------------------ a message filter that calls back

typedef struct {
    IMessageFilter f;
    LONG count;
    /// Run once, by the next AddRef.
    void (*then)(void);
} Filter;

static HRESULT STDMETHODCALLTYPE filter_qi(IMessageFilter *this, REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IMessageFilter)) {
        IMessageFilter_AddRef(this);
        *out = this;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE filter_addref(IMessageFilter *this) {
    Filter *f = (Filter *)this;
    ULONG n = InterlockedIncrement(&f->count);
    void (*then)(void) = f->then;
    f->then = NULL;
    if (then) then();
    return n;
}
static ULONG STDMETHODCALLTYPE filter_release(IMessageFilter *this) { return InterlockedDecrement(&((Filter *)this)->count); }
static DWORD STDMETHODCALLTYPE filter_in(IMessageFilter *this UNUSED, DWORD kind UNUSED, HTASK task UNUSED, DWORD passed UNUSED,
                                         LPINTERFACEINFO info UNUSED) {
    return SERVERCALL_ISHANDLED;
}
static DWORD STDMETHODCALLTYPE filter_retry(IMessageFilter *this UNUSED, HTASK task UNUSED, DWORD passed UNUSED, DWORD why UNUSED) {
    return (DWORD)-1;
}
static DWORD STDMETHODCALLTYPE filter_pending(IMessageFilter *this UNUSED, HTASK task UNUSED, DWORD passed UNUSED, DWORD kind UNUSED) {
    return PENDINGMSG_WAITDEFPROCESS;
}
static IMessageFilterVtbl filter_vtbl = {filter_qi, filter_addref, filter_release, filter_in, filter_retry, filter_pending};

static Filter first = {{&filter_vtbl}, 1, NULL}, second = {{&filter_vtbl}, 1, NULL};
static IMessageFilter *inner;

static void take_filter(void) { CoRegisterMessageFilter(NULL, &inner); }

/// Every reference COM took is given back once: by the inner call or the
/// outer one, but not by both.
static void filters(void) {
    IMessageFilter *outer = NULL, *last = NULL;
    result("filter", CoRegisterMessageFilter(&first.f, NULL), S_OK);
    check("filter-held", first.count == 2);
    second.then = take_filter;
    result("filter-again", CoRegisterMessageFilter(&second.f, &outer), S_OK);
    check("filter-once", (outer == &first.f) + (inner == &first.f) == 1);
    // The outer call has taken the first one before it asks the second for a
    // reference (native run D1).
    check("filter-outer", outer == &first.f && !inner);
    DROP(outer);
    DROP(inner);
    check("filter-first", first.count == 1);
    CoRegisterMessageFilter(NULL, &last);
    DROP(last);
    check("filter-second", second.count == 1);
}

// ------------------------------------------------------------ streams

static LARGE_INTEGER by(LONGLONG v) { return (LARGE_INTEGER){.QuadPart = v}; }

/// Longer than what a heap keeps in one piece with others.
#define BIG (3u << 20)

static BYTE sign(ULONG i) { return (BYTE)(i * 31 + (i >> 9)); }

/// Learn, IStream::CopyTo: "equivalent to reading cb bytes into memory [...]
/// and then immediately writing to the destination stream", which "can be a
/// clone of the source stream".
///
/// Windows itself crashes here (native run D1, 52144094260): it copies from where
/// the bytes were before the stream grew. So a native run leaves this out: it is
/// done when the program is given an argument, as the conformance case does.
static void copy_to_clone(void) {
    IStream *s = NULL, *c = NULL;
    BYTE *b = malloc(BIG);
    ULONG n = 0;
    for (ULONG i = 0; i < BIG; i++) b[i] = sign(i);
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    IStream_Write(s, b, BIG, NULL);
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    IStream_Clone(s, &c);
    IStream_Seek(c, by(0), STREAM_SEEK_END, NULL);
    ULARGE_INTEGER got = {0}, put = {0}, at = {0};
    result("copy", IStream_CopyTo(s, c, (ULARGE_INTEGER){.QuadPart = BIG}, &got, &put), S_OK);
    check("copy-count", got.QuadPart == BIG && put.QuadPart == BIG);
    IStream_Seek(s, by(0), STREAM_SEEK_CUR, &at);
    check("copy-from", at.QuadPart == BIG);
    IStream_Seek(c, by(0), STREAM_SEEK_CUR, &at);
    check("copy-to", at.QuadPart == 2ull * BIG);
    IStream_Seek(c, by(BIG), STREAM_SEEK_SET, NULL);
    memset(b, 0, BIG);
    IStream_Read(c, b, BIG, &n);
    ULONG bad = 0;
    for (ULONG i = 0; i < BIG; i++) bad += b[i] != sign(i);
    check("copy-bytes", n == BIG && !bad);
    IStream_Release(c);
    IStream_Release(s);
    free(b);
}

/// A stream copied to itself goes over the bytes twice, and each is written
/// where it came from (native run D1, 52144094260).
static void copy_to_itself(void) {
    IStream *s = NULL;
    char b[9] = "";
    ULARGE_INTEGER at = {0};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    IStream_Write(s, "pear", 4, NULL);
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    result("self", IStream_CopyTo(s, s, (ULARGE_INTEGER){.QuadPart = 4}, NULL, NULL), S_OK);
    IStream_Seek(s, by(0), STREAM_SEEK_CUR, &at);
    check("self-at", at.QuadPart == 8);
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    IStream_Read(s, b, 8, NULL);
    check("self-bytes", !strcmp(b, "pear"));
    IStream_Release(s);
}

static IStream *kept;
static void bad_read(void) { IStream_Read(kept, (void *)16, 4, NULL); }
static void bad_write(void) { IStream_Write(kept, (void *)16, 4, NULL); }
static void bad_long_read(void) { IStream_Read(kept, (void *)16, 4000, NULL); }

/// A crash in the caller's buffer that the program catches leaves the stream
/// with the caller's reference and no other, and where it was (D1481, native
/// run D1).
static void bad_buffers(void) {
    static const struct {
        const char *name;
        void (*run)(void);
    } bad[] = {{"bad-read", bad_read}, {"bad-write", bad_write}, {"bad-long-read", bad_long_read}};
    BYTE b[5000] = {0};
    CreateStreamOnHGlobal(NULL, TRUE, &kept);
    IStream_Write(kept, b, sizeof b, NULL);
    for (int i = 0; i < 3; i++) {
        const int was = fails;
        IStream_Seek(kept, by(8), STREAM_SEEK_SET, NULL);
        part(bad[i].name, bad[i].run);
        fails = was; // the crash is the program's own
        check(bad[i].name, refs(kept) == 1);
        ULARGE_INTEGER at = {0};
        IStream_Seek(kept, by(0), STREAM_SEEK_CUR, &at);
        check("bad-place", at.QuadPart == 8);
    }
    check("bad-gone", IStream_Release(kept) == 0);
}

#define WRITERS 4
#define PIECE 64
#define PIECES 4000

static HANDLE go;
static LONG short_writes;

static DWORD WINAPI writer(void *data) {
    IStream *s = data;
    BYTE piece[PIECE];
    WaitForSingleObject(go, INFINITE);
    for (int i = 0; i < PIECES; i++) {
        memset(piece, 0x5A, sizeof piece);
        ULONG n = 0;
        if (IStream_Write(s, piece, PIECE, &n) != S_OK || n != PIECE) InterlockedIncrement(&short_writes);
    }
    return 0;
}

static void run_writers(IStream *s[WRITERS]) {
    HANDLE t[WRITERS];
    go = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < WRITERS; i++) t[i] = CreateThread(NULL, 0, writer, s[i], 0, NULL);
    SetEvent(go);
    WaitForMultipleObjects(WRITERS, t, TRUE, INFINITE);
    for (int i = 0; i < WRITERS; i++) CloseHandle(t[i]);
    CloseHandle(go);
}

/// The bytes that are there of those the writers wrote.
static ULONG written(IStream *s, ULONG size) {
    BYTE *b = calloc(size, 1);
    ULONG n = 0, good = 0;
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    IStream_Read(s, b, size, &n);
    for (ULONG i = 0; i < n; i++) good += b[i] == 0x5A;
    free(b);
    return good;
}

/// Clones have a position each and one block, which every one of them makes
/// longer: no write is lost.
static void clones(void) {
    IStream *s[WRITERS];
    const ULONG each = PIECE * PIECES;
    CreateStreamOnHGlobal(NULL, TRUE, &s[0]);
    for (int i = 1; i < WRITERS; i++) IStream_Clone(s[0], &s[i]);
    for (int i = 0; i < WRITERS; i++) IStream_Seek(s[i], by((LONGLONG)i * each), STREAM_SEEK_SET, NULL);
    run_writers(s);
    STATSTG st;
    IStream_Stat(s[0], &st, STATFLAG_NONAME);
    check("clones-writes", !short_writes);
    check("clones-size", st.cbSize.QuadPart == (ULONGLONG)WRITERS * each);
    check("clones-bytes", written(s[0], WRITERS * each) == WRITERS * each);
    for (int i = 0; i < WRITERS; i++) IStream_Release(s[i]);
}

/// One stream has one position: writes of several threads follow each other.
static void one_stream(void) {
    IStream *s[WRITERS];
    const ULONG all = WRITERS * PIECE * PIECES;
    CreateStreamOnHGlobal(NULL, TRUE, &s[0]);
    for (int i = 1; i < WRITERS; i++) s[i] = s[0];
    run_writers(s);
    STATSTG st;
    IStream_Stat(s[0], &st, STATFLAG_NONAME);
    check("shared-writes", !short_writes);
    check("shared-size", st.cbSize.QuadPart == all);
    check("shared-bytes", written(s[0], all) == all);
    IStream_Release(s[0]);
}

int main(int argc, char **argv UNUSED) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    part("filters", filters);
    if (argc > 1) part("copy", copy_to_clone);
    part("self", copy_to_itself);
    bad_buffers();
    part("clones", clones);
    part("one-stream", one_stream);
    CoUninitialize();
    return finish();
}
