// level: crt
// link: ole32 oleaut32 user32 uuid
//
// M11, D1482: what the typing of ole32 found. Each part runs in a process of
// its own, which has twenty seconds (m11_typed.h).
//
// The rules are COM's: a method that ends, also by a crash in the program's
// own buffer that the program catches, holds nothing up; the program's code,
// its AddRef included, may call back and may wait for another thread; what is
// shared by two threads is changed whole.
#include "m11_typed.h"

// ------------------------------------------------------------ an object of any interface

/// Its vtable's first three methods are `obj_*`, the others its part's.
typedef struct {
    const void *vtbl;
    const IID *iid;
    LONG count;
    void (*added)(void), (*released)(void);
    int asked;
} Obj;

static HRESULT STDMETHODCALLTYPE obj_qi(Obj *o, REFIID iid, void **out) {
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, o->iid)) return E_NOINTERFACE;
    InterlockedIncrement(&o->count);
    *out = o;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE obj_addref(Obj *o) {
    ULONG n = InterlockedIncrement(&o->count);
    once(&o->added);
    return n;
}
static ULONG STDMETHODCALLTYPE obj_release(Obj *o) {
    ULONG n = InterlockedDecrement(&o->count);
    once(&o->released);
    return n;
}
#define OBJ .QueryInterface = (void *)obj_qi, .AddRef = (void *)obj_addref, .Release = (void *)obj_release

static LONG told;
static void (*telling)(void);
static void WINAPI hears(IAdviseSink *s UNUSED, FORMATETC *f UNUSED, STGMEDIUM *m UNUSED) {
    InterlockedIncrement(&told);
    once(&telling);
}
static void WINAPI hears_view(IAdviseSink *s UNUSED, DWORD a UNUSED, LONG i UNUSED) { InterlockedIncrement(&told); }
static void WINAPI hears_name(IAdviseSink *s UNUSED, IMoniker *m UNUSED) {}
static void WINAPI hears_more(IAdviseSink *s UNUSED) {}
static const IAdviseSinkVtbl sink_vtbl = {OBJ, hears, hears_view, hears_name, hears_more, hears_more};
static Obj sink = {&sink_vtbl, &IID_IAdviseSink, 1, NULL, NULL, 0};
#define SINK ((IAdviseSink *)&sink)

static HRESULT WINAPI site_no(IOleClientSite *s UNUSED) { return E_NOTIMPL; }
static HRESULT WINAPI site_moniker(IOleClientSite *s UNUSED, DWORD a UNUSED, DWORD w UNUSED, IMoniker **m) { return *m = NULL, E_FAIL; }
static HRESULT WINAPI site_container(IOleClientSite *s UNUSED, IOleContainer **c) { return *c = NULL, E_NOINTERFACE; }
static HRESULT WINAPI site_window(IOleClientSite *s UNUSED, BOOL b UNUSED) { return S_OK; }
static const IOleClientSiteVtbl site_vtbl = {OBJ, site_no, site_moniker, site_container, site_no, site_window, site_no};
static Obj site = {&site_vtbl, &IID_IOleClientSite, 1, NULL, NULL, 0};

static HRESULT WINAPI enters(IDropTarget *t UNUSED, IDataObject *d UNUSED, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) { return S_OK; }
static HRESULT WINAPI passes(IDropTarget *t UNUSED, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) { return S_OK; }
static HRESULT WINAPI leaves(IDropTarget *t UNUSED) { return S_OK; }
static const IDropTargetVtbl target_vtbl = {OBJ, enters, passes, leaves, enters};
static Obj target = {&target_vtbl, &IID_IDropTarget, 1, NULL, NULL, 0};

static const IUnknownVtbl plain_vtbl = {OBJ};
static Obj plain = {&plain_vtbl, &IID_IUnknown, 1, NULL, NULL, 0};
#define PLAIN ((IUnknown *)&plain)

/// The list of the one format below, always from the start.
static HRESULT WINAPI one_next(Obj *e, ULONG n, FORMATETC *f, ULONG *got) {
    ULONG k = n && !e->asked++;
    if (k) *f = (FORMATETC){CF_TEXT, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
    if (got) *got = k;
    return k == n ? S_OK : S_FALSE;
}
static HRESULT WINAPI one_skip(Obj *e, ULONG n UNUSED) { return e->asked = 1, S_FALSE; }
static HRESULT WINAPI one_reset(Obj *e) { return e->asked = 0, S_OK; }
static HRESULT WINAPI one_clone(Obj *e UNUSED, void **out) { return *out = NULL, E_NOTIMPL; }
static const IEnumFORMATETCVtbl one_vtbl = {OBJ, (void *)one_next, (void *)one_skip, (void *)one_reset, (void *)one_clone};
static Obj one_format = {&one_vtbl, &IID_IEnumFORMATETC, 1, NULL, NULL, 0};

/// The IDataObject of a program: it says to have a text, and counts its
/// connections.
static LONG connected, ended;
static HRESULT WINAPI no_get(IDataObject *d UNUSED, FORMATETC *f UNUSED, STGMEDIUM *m UNUSED) { return DV_E_FORMATETC; }
static HRESULT WINAPI has_text(IDataObject *d UNUSED, FORMATETC *f) { return f->cfFormat == CF_TEXT ? S_OK : DV_E_FORMATETC; }
static HRESULT WINAPI no_same(IDataObject *d UNUSED, FORMATETC *f UNUSED, FORMATETC *o UNUSED) { return E_NOTIMPL; }
static HRESULT WINAPI no_set(IDataObject *d UNUSED, FORMATETC *f UNUSED, STGMEDIUM *m UNUSED, BOOL r UNUSED) { return E_NOTIMPL; }
static HRESULT WINAPI lists_text(IDataObject *d UNUSED, DWORD way, IEnumFORMATETC **e) {
    *e = NULL;
    if (way != DATADIR_GET) return E_NOTIMPL;
    one_format.asked = 0;
    one_format.count++;
    return *e = (IEnumFORMATETC *)&one_format, S_OK;
}
static HRESULT WINAPI connects(IDataObject *d UNUSED, FORMATETC *f UNUSED, DWORD a UNUSED, IAdviseSink *s UNUSED, DWORD *id) {
    *id = (DWORD)InterlockedIncrement(&connected);
    return S_OK;
}
static HRESULT WINAPI disconnects(IDataObject *d UNUSED, DWORD id UNUSED) { return InterlockedIncrement(&ended), S_OK; }
static HRESULT WINAPI no_list(IDataObject *d UNUSED, IEnumSTATDATA **e) { return *e = NULL, E_NOTIMPL; }
static const IDataObjectVtbl data_vtbl = {OBJ, no_get, no_get, has_text, no_same, no_set, lists_text, connects, disconnects, no_list};
static Obj data = {&data_vtbl, &IID_IDataObject, 1, NULL, NULL, 0}, data2 = {&data_vtbl, &IID_IDataObject, 1, NULL, NULL, 0};

// ------------------------------------------------------------ what the parts share

DEFINE_GUID(CLSID_Mine, 0x5a1c0de2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);

/// `f` crashes in a buffer of the program's, and the program goes on.
static void caught(const char *what, void (*f)(void)) {
    const int before = fails;
    part(what, f);
    const int crashed = fails == before + 1;
    fails = before;
    expect("it-crashed", crashed);
}

static void (*elsewhere)(void);
static DWORD WINAPI elsewhere_main(void *unused UNUSED) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    elsewhere();
    return 0;
}
/// Another thread does `f`, and is done soon.
static int another(void (*f)(void)) {
    elsewhere = f;
    return WaitForSingleObject(start(elsewhere_main, NULL), 4000) == WAIT_OBJECT_0;
}
static int other_ended;
static void (*other_does)(void);
/// A hook: another thread calls the same object while the program's AddRef
/// waits for it.
static void waits_for_another(void) { other_ended = another(other_does); }
/// `call` runs the program's AddRef on `o` once, which waits for a thread that
/// does `f`.
static void addref_waits(const char *what, Obj *o, void (*f)(void), void (*call)(void)) {
    other_does = f, other_ended = -1;
    o->added = waits_for_another;
    call();
    if (o->added) {
        // Nothing to wait for.
        o->added = NULL;
        printf("%s: no AddRef\n", what);
        return;
    }
    expect(what, other_ended == 1);
}

static IStorage *new_storage(void) {
    ILockBytes *b = NULL;
    IStorage *s = NULL;
    CreateILockBytesOnHGlobal(NULL, TRUE, &b);
    StgCreateDocfileOnILockBytes(b, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &s);
    DROP(b);
    return s;
}
#define ALL_MODES (STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE)

// ------------------------------------------------------------ bytes in a global block

static ILockBytes *bytes;
#define AT(n) ((ULARGE_INTEGER){.QuadPart = (n)})
static void bad_read(void) { ILockBytes_ReadAt(bytes, AT(0), (void *)16, 8, NULL); }
static void bad_write(void) { ILockBytes_WriteAt(bytes, AT(0), (void *)16, 8, NULL); }
static HRESULT bytes_answer;
static void reads_bytes(void) {
    char b[8];
    ULONG n = 0;
    bytes_answer = ILockBytes_ReadAt(bytes, AT(0), b, 8, &n);
}
static void bytes_bad_buffer(void) {
    HGLOBAL h = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("create", CreateILockBytesOnHGlobal(NULL, TRUE, &bytes), S_OK);
    result("write", ILockBytes_WriteAt(bytes, AT(0), "12345678", 8, NULL), S_OK);
    void (*bad[])(void) = {bad_read, bad_write};
    for (int i = 0; i < 2; i++) {
        caught(i ? "bad-write" : "bad-read", bad[i]);
        reads_bytes();
        result("this-thread-reads", bytes_answer, S_OK);
        expect("another-reads", another(reads_bytes));
    }
    GetHGlobalFromILockBytes(bytes, &h);
    observe("block-locks", GlobalFlags(h) & GMEM_LOCKCOUNT);
    DROP(bytes);
}

static void reads_far(void) {
    char b[16];
    ULONG n = 99;
    HRESULT hr = ILockBytes_ReadAt(bytes, AT(3 << 20), b, 16, &n);
    observe("far-read", (unsigned long)hr);
    observe("far-read-bytes", n);
}
/// The program makes its own block smaller. What is read then is the block's.
static void bytes_smaller_block(void) {
    STATSTG st;
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, 4 << 20);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("create", CreateILockBytesOnHGlobal(h, FALSE, &bytes), S_OK);
    h = GlobalReAlloc(h, 8, GMEM_MOVEABLE);
    HGLOBAL now = NULL;
    GetHGlobalFromILockBytes(bytes, &now);
    if (now != h) return (void)puts("the block moved");
    ILockBytes_Stat(bytes, &st, STATFLAG_NONAME);
    observe("size", st.cbSize.LowPart);
    part("read-past-the-block", reads_far);
}

// ------------------------------------------------------------ streams of a compound file

static IStorage *storage;
static IStream *stream;
static LONG twice, short_reads;
enum { WORDS = 20000 };
static LONG seen[WORDS];
static void reads_words(int r UNUSED) {
    DWORD w;
    ULONG n;
    while (IStream_Read(stream, &w, 4, &n) == S_OK && n == 4)
        if (w < WORDS) InterlockedIncrement(&seen[w]);
}
static void to_start(int r UNUSED) {
    memset((void *)seen, 0, sizeof seen);
    IStream_Seek(stream, (LARGE_INTEGER){0}, STREAM_SEEK_SET, NULL);
}
static void counts_words(int r UNUSED) {
    for (int i = 0; i < WORDS; i++) twice += seen[i] > 1, short_reads += !seen[i];
}
/// Two threads read one stream: each gets what the other did not.
static void two_read(void) {
    DWORD *all = malloc(4 * WORDS);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    storage = new_storage();
    result("stream", IStorage_CreateStream(storage, L"s", ALL_MODES, 0, 0, &stream), S_OK);
    for (DWORD i = 0; i < WORDS; i++) all[i] = i;
    IStream_Write(stream, all, 4 * WORDS, NULL);
    together(5, reads_words, reads_words, to_start, counts_words);
    expect("nothing-read-twice", !twice);
    expect("everything-read", !short_reads);
    DROP(stream);
    DROP(storage);
}
static void writes_words(int r) {
    for (DWORD i = 0; i < 2000; i++) {
        DWORD w = i | (DWORD)r << 16;
        IStream_Write(stream, &w, 4, NULL);
    }
}
static LONG lost;
static void size_right(int r UNUSED) {
    STATSTG st;
    IStream_Stat(stream, &st, STATFLAG_NONAME);
    lost += st.cbSize.QuadPart != 16000;
}
static void empty_it(int r UNUSED) {
    IStream_SetSize(stream, AT(0));
    IStream_Seek(stream, (LARGE_INTEGER){0}, STREAM_SEEK_SET, NULL);
}
static void two_write(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    storage = new_storage();
    result("stream", IStorage_CreateStream(storage, L"s", ALL_MODES, 0, 0, &stream), S_OK);
    together(5, writes_words, writes_words, empty_it, size_right);
    expect("nothing-written-over", !lost);
    DROP(stream);
    DROP(storage);
}

static void stream_bad_read(void) { IStream_Read(stream, (void *)16, 8, NULL); }
static void stream_bad_write(void) { IStream_Write(stream, (void *)16, 8, NULL); }
static ULONG place(void) {
    ULARGE_INTEGER at = AT(99);
    IStream_Seek(stream, (LARGE_INTEGER){0}, STREAM_SEEK_CUR, &at);
    return at.LowPart;
}
static void stat_stream(void) {
    STATSTG st;
    IStream_Stat(stream, &st, STATFLAG_NONAME);
}
/// What a crash in the caller's buffer leaves.
static void stream_bad_buffer(void) {
    STATSTG st;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    storage = new_storage();
    result("stream", IStorage_CreateStream(storage, L"s", ALL_MODES, 0, 0, &stream), S_OK);
    IStream_Write(stream, "0123456789", 10, NULL);
    IStream_Seek(stream, (LARGE_INTEGER){.QuadPart = 2}, STREAM_SEEK_SET, NULL);
    caught("bad-read", stream_bad_read);
    observe("place-after-read", place());
    caught("bad-write", stream_bad_write);
    observe("place-after-write", place());
    IStream_Stat(stream, &st, STATFLAG_NONAME);
    observe("size-after-write", st.cbSize.LowPart);
    expect("another-goes-on", another(stat_stream));
    expect("stream-ends", IStream_Release(stream) == 0);
    IStorage_Release(storage);
}

// ------------------------------------------------------------ elements

enum { STAYING = 12 };
static LONG odd_lists;
static void changes_elements(int r UNUSED) {
    IStream *t = NULL;
    for (int i = 0; i < 200; i++) {
        WCHAR name[] = {L'a' + i % 24, L'x', 0};
        if (IStorage_CreateStream(storage, name, ALL_MODES, 0, 0, &t) == S_OK) DROP(t);
        IStorage_DestroyElement(storage, name);
    }
}
static void lists_elements(int r UNUSED) {
    for (int i = 0; i < 200; i++) {
        IEnumSTATSTG *e = NULL;
        STATSTG st;
        int count[STAYING] = {0};
        if (IStorage_EnumElements(storage, 0, NULL, 0, &e) != S_OK) continue;
        while (IEnumSTATSTG_Next(e, 1, &st, NULL) == S_OK) {
            if (st.pwcsName[1] == L'F') count[st.pwcsName[0] - L'a']++;
            CoTaskMemFree(st.pwcsName);
        }
        DROP(e);
        for (int k = 0; k < STAYING; k++) odd_lists += count[k] != 1;
    }
}
/// A list of a storage's elements has each of those that stay once, whatever
/// another thread adds and destroys meanwhile.
static void list_meanwhile(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    storage = new_storage();
    for (int i = 0; i < STAYING; i++) {
        WCHAR name[] = {L'a' + i, L'F', 0};
        IStorage_CreateStream(storage, name, ALL_MODES, 0, 0, &stream);
        DROP(stream);
    }
    together(5, changes_elements, lists_elements, NULL, NULL);
    expect("each-once", !odd_lists);
    DROP(storage);
}

// ------------------------------------------------------------ a storage in the program's bytes

/// The program's ILockBytes: those of a global block, with a hook.
typedef struct {
    Obj o;
    ILockBytes *in;
    void (*reads)(void), (*writes)(void);
} Mine;
static HRESULT WINAPI mine_read(Mine *m, ULARGE_INTEGER at, void *p, ULONG n, ULONG *got) {
    once(&m->reads);
    return ILockBytes_ReadAt(m->in, at, p, n, got);
}
static HRESULT WINAPI mine_write(Mine *m, ULARGE_INTEGER at, const void *p, ULONG n, ULONG *put) {
    once(&m->writes);
    return ILockBytes_WriteAt(m->in, at, p, n, put);
}
static HRESULT WINAPI mine_flush(Mine *m) { return ILockBytes_Flush(m->in); }
static HRESULT WINAPI mine_size(Mine *m, ULARGE_INTEGER n) { return ILockBytes_SetSize(m->in, n); }
static HRESULT WINAPI mine_lock(Mine *m, ULARGE_INTEGER a, ULARGE_INTEGER n, DWORD k) { return ILockBytes_LockRegion(m->in, a, n, k); }
static HRESULT WINAPI mine_unlock(Mine *m, ULARGE_INTEGER a, ULARGE_INTEGER n, DWORD k) { return ILockBytes_UnlockRegion(m->in, a, n, k); }
static HRESULT WINAPI mine_stat(Mine *m, STATSTG *s, DWORD f) { return ILockBytes_Stat(m->in, s, f); }
static const ILockBytesVtbl mine_vtbl = {OBJ, (void *)mine_read, (void *)mine_write, (void *)mine_flush, (void *)mine_size,
                                         (void *)mine_lock, (void *)mine_unlock, (void *)mine_stat};
static Mine mine = {{&mine_vtbl, &IID_ILockBytes, 1, NULL, NULL, 0}, NULL, NULL, NULL};

static HRESULT inner_answer = E_PENDING;
static void asks_storage(void) {
    STATSTG st;
    inner_answer = IStorage_Stat(storage, &st, STATFLAG_NONAME);
}
static void fails_to_read(void) { *(volatile int *)16 = 1; }
static char big[70000];
static void reads_big(void) {
    IStream_Seek(stream, (LARGE_INTEGER){0}, STREAM_SEEK_SET, NULL);
    IStream_Read(stream, big, sizeof big, NULL);
}
/// The program's bytes ask the storage in them, and crash.
static void program_bytes(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateILockBytesOnHGlobal(NULL, TRUE, &mine.in);
    result("create", StgCreateDocfileOnILockBytes((ILockBytes *)&mine, ALL_MODES, 0, &storage), S_OK);
    result("stream", IStorage_CreateStream(storage, L"s", ALL_MODES, 0, 0, &stream), S_OK);
    result("write", IStream_Write(stream, big, sizeof big, NULL), S_OK);
    mine.reads = asks_storage;
    reads_big();
    observe("storage-asked-by-its-bytes", (unsigned long)inner_answer);
    mine.reads = fails_to_read;
    caught("bytes-crash", reads_big);
    inner_answer = E_PENDING;
    asks_storage();
    observe("this-thread-after", (unsigned long)inner_answer);
    observe("another-after", (unsigned long)another(asks_storage));
}

// ------------------------------------------------------------ properties

static IPropertyStorage *props;
static LONG wrong_props;
static void writes_named(int k, int r) {
    WCHAR name[] = {L'A' + k, L'0' + r % 10, L'0' + r / 10 % 10, 0};
    PROPSPEC spec = {.ulKind = PRSPEC_LPWSTR, .lpwstr = name};
    PROPVARIANT v = {.vt = VT_I4, .lVal = k * 1000 + r};
    if (IPropertyStorage_WriteMultiple(props, 1, &spec, &v, 2) != S_OK) InterlockedIncrement(&wrong_props);
}
static void writes_a(int r) { writes_named(0, r); }
static void writes_b(int r) { writes_named(1, r); }
static void both_there(int r) {
    for (int k = 0; k < 2; k++) {
        WCHAR name[] = {L'A' + k, L'0' + r % 10, L'0' + r / 10 % 10, 0};
        PROPSPEC spec = {.ulKind = PRSPEC_LPWSTR, .lpwstr = name};
        PROPVARIANT v = {.vt = VT_EMPTY};
        HRESULT hr = IPropertyStorage_ReadMultiple(props, 1, &spec, &v);
        wrong_props += hr != S_OK || v.vt != VT_I4 || v.lVal != k * 1000 + r;
    }
}
static const FMTID FMTID_Mine = {0x5a1c0de3, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};
static void open_props(DWORD flags) {
    IPropertySetStorage *sets = NULL;
    storage = new_storage();
    IStorage_QueryInterface(storage, &IID_IPropertySetStorage, (void **)&sets);
    result("set", IPropertySetStorage_Create(sets, &FMTID_Mine, NULL, flags, ALL_MODES, &props), S_OK);
    DROP(sets);
}
/// Two threads give two new properties a name: they are two properties.
static void two_name(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    open_props(PROPSETFLAG_DEFAULT);
    together(100, writes_a, writes_b, NULL, both_there);
    expect("both-properties", !wrong_props);
    DROP(props);
    DROP(storage);
}

// ------------------------------------------------------------ who hears

static IDataAdviseHolder *holder;
static FORMATETC text = {CF_TEXT, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
static void sends(void) { IDataAdviseHolder_SendOnDataChange(holder, (IDataObject *)&data, 0, 0); }
static void sends_again(void) {
    if (told < 5) telling = sends_again;
    sends();
}
/// ADVF_ONLYONCE: one notice, also when the sink's code causes the next.
static void only_once(void) {
    DWORD id = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("holder", CreateDataAdviseHolder(&holder), S_OK);
    result("advise", IDataAdviseHolder_Advise(holder, NULL, &text, ADVF_ONLYONCE | ADVF_NODATA, SINK, &id), S_OK);
    telling = sends_again;
    sends();
    observe("told", (unsigned long)told);
    expect("told-once", told == 1);
    sends();
    expect("not-told-again", told == 1);
    expect("sink-given-back", sink.count == 1);
    DROP(holder);
}

static void lists_sinks(void) {
    IEnumSTATDATA *e = NULL;
    IDataAdviseHolder_EnumAdvise(holder, &e);
    DROP(e);
}
static IOleAdviseHolder *ole_holder;
static void unadvises(void) { IOleAdviseHolder_Unadvise(ole_holder, 77); }
static void says_saved(void) { IOleAdviseHolder_SendOnSave(ole_holder); }
static void holders_wait(void) {
    DWORD id;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateDataAdviseHolder(&holder);
    IDataAdviseHolder_Advise(holder, NULL, &text, ADVF_NODATA, SINK, &id);
    addref_waits("data-list", &sink, lists_sinks, lists_sinks);
    addref_waits("data-changed", &sink, lists_sinks, sends);
    CreateOleAdviseHolder(&ole_holder);
    IOleAdviseHolder_Advise(ole_holder, SINK, &id);
    addref_waits("saved", &sink, unadvises, says_saved);
    DROP(holder);
    DROP(ole_holder);
    expect("sink-given-back", sink.count == 1);
}

// ------------------------------------------------------------ contexts and running objects

static IBindCtx *context;
static IRunningObjectTable *running;
static IMoniker *item;
static HRESULT got_answer;
static void gets_param(void) {
    IUnknown *u = NULL;
    got_answer = IBindCtx_GetObjectParam(context, (WCHAR *)L"key", &u);
    DROP(u);
}
static void gets_running(void) {
    IUnknown *u = NULL;
    got_answer = IRunningObjectTable_GetObject(running, item, &u);
    DROP(u);
}
static void is_running(void) { IRunningObjectTable_IsRunning(running, item); }
static void tables_wait(void) {
    DWORD cookie;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateBindCtx(0, &context);
    IBindCtx_RegisterObjectParam(context, (WCHAR *)L"key", PLAIN);
    addref_waits("object-param", &plain, gets_param, gets_param);
    result("object-param-got", got_answer, S_OK);
    GetRunningObjectTable(0, &running);
    CreateItemMoniker(L"!", L"minwine typed ole32", &item);
    result("register", IRunningObjectTable_Register(running, 0, PLAIN, item, &cookie), S_OK);
    addref_waits("running-object", &plain, is_running, gets_running);
    result("running-object-got", got_answer, S_OK);
    IRunningObjectTable_Revoke(running, cookie);
    DROP(context);
    expect("object-given-back", plain.count == 1);
}

// ------------------------------------------------------------ embedded objects and the cache

static IOleObject *embedded;
static void gets_site(void) {
    IOleClientSite *s = NULL;
    inner_answer = IOleObject_GetClientSite(embedded, &s);
    DROP(s);
}
static void sets_site(void) { IOleObject_SetClientSite(embedded, (IOleClientSite *)&site); }
static HRESULT nested_answer = E_PENDING;
static void asks_site(void) {
    IOleClientSite *s = NULL;
    nested_answer = IOleObject_GetClientSite(embedded, &s);
    DROP(s);
}
static void site_waits(void) {
    OleInitialize(NULL);
    result("handler", OleCreateDefaultHandler(&CLSID_Mine, NULL, &IID_IOleObject, (void **)&embedded), S_OK);
    addref_waits("set-site", &site, gets_site, sets_site);
    addref_waits("get-site", &site, gets_site, gets_site);
    // In the same thread the object answers too.
    site.added = asks_site;
    gets_site();
    result("site-asked-by-its-addref", nested_answer, S_OK);
    IOleObject_SetClientSite(embedded, NULL);
    DROP(embedded);
    expect("site-given-back", site.count == 1);
}

static IViewObject *view;
static void gets_view_sink(void) {
    IAdviseSink *s = NULL;
    IViewObject_GetAdvise(view, NULL, NULL, &s);
    DROP(s);
}
static void cache_waits(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("cache", CreateDataCache(NULL, &CLSID_Mine, &IID_IViewObject, (void **)&view), S_OK);
    result("set-advise", IViewObject_SetAdvise(view, DVASPECT_CONTENT, 0, SINK), S_OK);
    addref_waits("view-sink", &sink, gets_view_sink, gets_view_sink);
    IViewObject_SetAdvise(view, DVASPECT_CONTENT, 0, NULL);
    DROP(view);
    expect("sink-given-back", sink.count == 1);
}

static IOleCache *cache;
/// What OnRun does with the running object: whether it takes a reference, and
/// what becomes of the first object when there is another.
static void cache_on_run(void) {
    IOleCacheControl *control = NULL;
    DWORD id = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("cache", CreateDataCache(NULL, &CLSID_Mine, &IID_IOleCache, (void **)&cache), S_OK);
    IOleCache_Cache(cache, &text, 0, &id);
    result("control", IOleCache_QueryInterface(cache, &IID_IOleCacheControl, (void **)&control), S_OK);
    result("run", IOleCacheControl_OnRun(control, (IDataObject *)&data), S_OK);
    observe("references", (unsigned long)data.count);
    observe("connected", (unsigned long)connected);
    HRESULT hr = IOleCacheControl_OnRun(control, (IDataObject *)&data2);
    observe("run-another", (unsigned long)hr);
    observe("first-references", (unsigned long)data.count);
    observe("second-references", (unsigned long)data2.count);
    observe("connected-then", (unsigned long)connected);
    observe("ended-then", (unsigned long)ended);
    hr = IOleCacheControl_OnStop(control);
    observe("stop", (unsigned long)hr);
    observe("ended", (unsigned long)ended);
    DROP(control);
    DROP(cache);
    expect("references-given-back", data.count == 1 && data2.count == 1);
}

// ------------------------------------------------------------ an outer object that ends

/// The object that has the inner one as a part. Its end calls the inner one
/// once more, as a class may that lets go of something then.
typedef struct {
    const IUnknownVtbl *vtbl;
    LONG count;
    int ends, adds;
    IUnknown *inner;
    void (*last)(void);
} Outer;
static Outer outer;
static HRESULT STDMETHODCALLTYPE outer_qi(Outer *o, REFIID iid, void **out) {
    if (!IsEqualIID(iid, &IID_IUnknown)) return IUnknown_QueryInterface(o->inner, iid, out);
    o->adds++;
    InterlockedIncrement(&o->count);
    *out = o;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE outer_addref(Outer *o) {
    o->adds++;
    return InterlockedIncrement(&o->count);
}
static ULONG STDMETHODCALLTYPE outer_release(Outer *o) {
    ULONG n = InterlockedDecrement(&o->count);
    // Without a guard: a method that takes a reference and gives it back
    // begins the end again.
    if (!n && ++o->ends == 1) o->last();
    return n;
}
static const IUnknownVtbl outer_vtbl = {(void *)outer_qi, (void *)outer_addref, (void *)outer_release};
#define OUTER ((IUnknown *)&outer)

static IOleCache *part_cache;
static IMarshal *part_marshal;
static IStream *part_stream;
static void asks_cache(void) {
    IEnumSTATDATA *e = NULL;
    DWORD id;
    IOleCache_EnumCache(part_cache, &e);
    DROP(e);
    IOleCache_Cache(part_cache, &text, 0, &id);
    IOleCache_Uncache(part_cache, id);
}
static void asks_marshal(void) {
    CLSID c;
    DWORD n;
    IMarshal_GetUnmarshalClass(part_marshal, &IID_IUnknown, OUTER, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL, &c);
    IMarshal_GetMarshalSizeMax(part_marshal, &IID_IUnknown, OUTER, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL, &n);
    IMarshal_DisconnectObject(part_marshal, 0);
}
static void outer_ends(const char *what, REFIID iid, void **of, void (*asks)(void)) {
    printf("- %s\n", what);
    outer.adds = 0;
    result("part", IUnknown_QueryInterface(outer.inner, iid, of), S_OK);
    observe("query-adds", (unsigned long)outer.adds);
    outer.adds = 0;
    asks();
    observe("methods-add", (unsigned long)outer.adds);
    outer.adds = 0, outer.ends = 0, outer.last = asks;
    // The part's reference is the outer object's.
    outer_release(&outer);
    outer_release(&outer);
    observe("count", (unsigned long)outer.count);
    observe("ends", (unsigned long)outer.ends);
    observe("added-by-the-end", (unsigned long)outer.adds);
    expect("one-end", outer.ends == 1);
    outer.count = 1000;
    DROP(outer.inner);
}
static void new_outer(void) { outer = (Outer){&outer_vtbl, 1, 0, 0, NULL, NULL}; }
static void outer_of_cache(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    new_outer();
    result("cache", CreateDataCache(OUTER, &CLSID_Mine, &IID_IUnknown, (void **)&outer.inner), S_OK);
    outer_ends("cache", &IID_IOleCache, (void **)&part_cache, asks_cache);
}
static void outer_of_ftm(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    new_outer();
    result("ftm", CoCreateFreeThreadedMarshaler(OUTER, &outer.inner), S_OK);
    outer_ends("ftm", &IID_IMarshal, (void **)&part_marshal, asks_marshal);
}
static void outer_of_marshaler(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    new_outer();
    result("marshaler", CoGetStdMarshalEx(OUTER, SMEXF_SERVER, &outer.inner), S_OK);
    outer_ends("marshaler", &IID_IMarshal, (void **)&part_marshal, asks_marshal);
}
static void ftm_marshals(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateStreamOnHGlobal(NULL, TRUE, &part_stream);
    new_outer();
    result("ftm", CoCreateFreeThreadedMarshaler(OUTER, &outer.inner), S_OK);
    result("part", IUnknown_QueryInterface(outer.inner, &IID_IMarshal, (void **)&part_marshal), S_OK);
    outer.adds = 0;
    IMarshal_MarshalInterface(part_marshal, part_stream, &IID_IUnknown, OUTER, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL);
    observe("marshal-adds", (unsigned long)outer.adds);
}

// ------------------------------------------------------------ the medium

static STGMEDIUM medium;
static DWORD tymed_then = 99;
static void releases_again(void) {
    tymed_then = medium.tymed;
    ReleaseStgMedium(&medium);
}
/// The Release of the medium's object looks at the medium, and releases it.
static void medium_again(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    plain.count = 5;
    plain.released = releases_again;
    medium = (STGMEDIUM){.tymed = TYMED_ISTREAM, .pstm = (IStream *)PLAIN};
    ReleaseStgMedium(&medium);
    observe("stream-tymed", tymed_then);
    observe("stream-releases", (unsigned long)(5 - plain.count));
    plain.count = 5;
    plain.released = releases_again;
    medium = (STGMEDIUM){.tymed = TYMED_HGLOBAL, .hGlobal = NULL, .pUnkForRelease = PLAIN};
    ReleaseStgMedium(&medium);
    observe("owner-tymed", tymed_then);
    observe("owner-releases", (unsigned long)(5 - plain.count));
    observe("owner-kept", medium.pUnkForRelease != NULL);
}

// ------------------------------------------------------------ files

/// The priority storage of an opening that fails.
static void priority(void) {
    IStorage *first = NULL, *other = NULL, *out = NULL;
    const WCHAR *name = temp_name(L"minwine typed ole32.stg");
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("create", StgCreateDocfile(name, ALL_MODES, 0, &first), S_OK);
    DROP(first);
    result("priority", StgOpenStorage(name, NULL, STGM_READ | STGM_PRIORITY, NULL, 0, &first), S_OK);
    // One that reads is in the way of one that wants the file alone.
    result("reader", StgOpenStorage(name, NULL, STGM_TRANSACTED | STGM_READ | STGM_SHARE_DENY_NONE, NULL, 0, &other), S_OK);
    IStorage_AddRef(first);
    HRESULT hr = StgOpenStorage(NULL, first, STGM_READWRITE | STGM_SHARE_EXCLUSIVE, NULL, 0, &out);
    observe("open", (unsigned long)hr);
    observe("references", refs(first));
    DROP(out);
    hr = StgOpenStorage(NULL, first, STGM_READWRITE | STGM_SHARE_DENY_READ | STGM_PRIORITY, NULL, 0, &out);
    observe("bad-mode", (unsigned long)hr);
    observe("bad-mode-references", refs(first));
}

// ------------------------------------------------------------ dragging

static LONG while_dragged[2];
static HRESULT WINAPI stops(IDropSource *s, BOOL escape, DWORD keys);
static HRESULT WINAPI cursor(IDropSource *s UNUSED, DWORD effect UNUSED) { return DRAGDROP_S_USEDEFAULTCURSORS; }
static const IDropSourceVtbl drags_vtbl = {OBJ, stops, cursor};
static Obj drags = {&drags_vtbl, &IID_IDropSource, 1, NULL, NULL, 0};
static HRESULT WINAPI stops(IDropSource *s UNUSED, BOOL escape UNUSED, DWORD keys UNUSED) {
    while_dragged[0] = data.count, while_dragged[1] = drags.count;
    return DRAGDROP_S_CANCEL;
}
static HWND window(void) {
    WNDCLASSW c = {.lpfnWndProc = DefWindowProcW, .lpszClassName = L"typed ole32"};
    RegisterClassW(&c);
    return CreateWindowExW(0, c.lpszClassName, L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
}
static HWND drops;
static void drag(void) {
    DWORD effect = 0;
    OleInitialize(NULL);
    drops = window();
    PostMessageW(drops, WM_MOUSEMOVE, MK_LBUTTON, 0);
    observe("drag", (unsigned long)DoDragDrop((IDataObject *)&data, (IDropSource *)&drags, DROPEFFECT_COPY, &effect));
    observe("data-references", (unsigned long)while_dragged[0]);
    observe("source-references", (unsigned long)while_dragged[1]);
    expect("given-back", data.count == 1 && drags.count == 1);
}

static HRESULT revoked = E_PENDING;
static void revokes(void) { revoked = RevokeDragDrop(drops); }
static HRESULT registered;
static void registers(void) { registered = RegisterDragDrop(drops, (IDropTarget *)&target); }
static void target_waits(void) {
    OleInitialize(NULL);
    drops = window();
    addref_waits("register", &target, revokes, registers);
    result("registered", registered, S_OK);
    observe("revoke-elsewhere", (unsigned long)revoked);
    // In the same thread.
    RevokeDragDrop(drops);
    target.added = revokes;
    revoked = E_PENDING;
    registers();
    observe("revoke-in-addref", (unsigned long)revoked);
    observe("register-then", (unsigned long)registered);
    RevokeDragDrop(drops);
    expect("target-given-back", target.count == 1);
}

// ------------------------------------------------------------ the clipboard

static void is_current(void) { got_answer = OleIsCurrentClipboard((IDataObject *)&data); }
static void clipboard_waits(void) {
    OleInitialize(NULL);
    result("set", OleSetClipboard((IDataObject *)&data), S_OK);
    is_current();
    result("current", got_answer, S_OK);
    addref_waits("is-current", &data, is_current, is_current);
    OleSetClipboard(NULL);
    expect("data-given-back", data.count == 1);
}

// ------------------------------------------------------------ a link

static int is_broken;
static HRESULT STDMETHODCALLTYPE broken_qi(Obj *o, REFIID iid, void **out) {
    if (is_broken) *(volatile int *)16 = 1;
    return obj_qi(o, iid, out);
}
static const IUnknownVtbl broken_vtbl = {(void *)broken_qi, (void *)obj_addref, (void *)obj_release};
static Obj broken = {&broken_vtbl, &IID_IUnknown, 1, NULL, NULL, 0};
static IOleLink *link_;
static void binds(void) { got_answer = IOleLink_BindToSource(link_, 0, NULL); }
/// A source that crashes while the link is bound: the next time is a new one.
static void link_crash(void) {
    DWORD cookie;
    IMoniker *whole = NULL;
    OleInitialize(NULL);
    GetRunningObjectTable(0, &running);
    result("moniker", CreateFileMoniker(temp_name(L"minwine typed source"), &whole), S_OK);
    result("running", IRunningObjectTable_Register(running, 0, (IUnknown *)&broken, whole, &cookie), S_OK);
    result("link", OleCreateLink(whole, &IID_IOleLink, OLERENDER_NONE, NULL, NULL, new_storage(), (void **)&link_), S_OK);
    IOleLink_UnbindSource(link_);
    is_broken = 1;
    caught("source-crashes", binds);
    is_broken = 0;
    binds();
    observe("bind-again", (unsigned long)got_answer);
    IOleLink_UnbindSource(link_);
}

// ------------------------------------------------------------ after a crash

static void bad_list(void) { IDataAdviseHolder_EnumAdvise(holder, (IEnumSTATDATA **)16); }
static void bad_advise(void) {
    DWORD id;
    IDataAdviseHolder_Advise(holder, NULL, (FORMATETC *)16, 0, SINK, &id);
}
static void bad_param(void) { IBindCtx_GetObjectParam(context, (WCHAR *)L"key", (IUnknown **)16); }
static void bad_cache(void) { IOleCache_EnumCache(cache, (IEnumSTATDATA **)16); }
static void bad_view(void) { IViewObject_SetAdvise(view, DVASPECT_CONTENT, 0, (IAdviseSink *)16); }
/// A crash in a pointer of the program's costs no reference: the last Release
/// ends the object, and gives back what it had.
static void after_a_crash(void) {
    DWORD id;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateDataAdviseHolder(&holder);
    IDataAdviseHolder_Advise(holder, NULL, &text, 0, SINK, &id);
    caught("bad-advise", bad_advise);
    caught("bad-list", bad_list);
    expect("holder-ends", IDataAdviseHolder_Release(holder) == 0);
    expect("sink-given-back", sink.count == 1);
    CreateBindCtx(0, &context);
    IBindCtx_RegisterObjectParam(context, (WCHAR *)L"key", PLAIN);
    caught("bad-param", bad_param);
    observe("context", IBindCtx_Release(context));
    observe("param", (unsigned long)plain.count);
    CreateDataCache(NULL, &CLSID_Mine, &IID_IOleCache, (void **)&cache);
    caught("bad-cache", bad_cache);
    expect("cache-ends", IOleCache_Release(cache) == 0);
    CreateDataCache(NULL, &CLSID_Mine, &IID_IViewObject, (void **)&view);
    caught("bad-view", bad_view);
    expect("view-ends", IViewObject_Release(view) == 0);
}

// ------------------------------------------------------------ the parts

static const Part parts[] = {
    {"bytes-bad-buffer", bytes_bad_buffer, 0},
    {"bytes-smaller-block", bytes_smaller_block, 0},
    {"two-read", two_read, 0},
    {"two-write", two_write, 0},
    {"stream-bad-buffer", stream_bad_buffer, 0},
    {"list-meanwhile", list_meanwhile, 0},
    {"program-bytes", program_bytes, 0},
    {"two-name", two_name, 0},
    {"only-once", only_once, 0},
    {"holders-wait", holders_wait, 0},
    {"tables-wait", tables_wait, 0},
    {"site-waits", site_waits, 0},
    {"cache-waits", cache_waits, 0},
    {"cache-on-run", cache_on_run, 0},
    {"outer-of-cache", outer_of_cache, 0},
    {"outer-of-ftm", outer_of_ftm, 0},
    {"outer-of-marshaler", outer_of_marshaler, 0},
    {"ftm-marshals", ftm_marshals, 0},
    {"medium-again", medium_again, 0},
    {"priority", priority, 0},
    {"drag", drag, 0},
    {"target-waits", target_waits, 0},
    {"clipboard-waits", clipboard_waits, 0},
    {"link-crash", link_crash, 0},
    {"after-a-crash", after_a_crash, 0},
};

int main(int argc, char **argv) { return run_parts(parts, sizeof parts / sizeof *parts, argc, argv); }
