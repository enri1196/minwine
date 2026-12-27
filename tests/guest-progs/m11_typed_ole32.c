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
static void (*connecting)(void);
static HRESULT WINAPI connects(IDataObject *d UNUSED, FORMATETC *f UNUSED, DWORD a UNUSED, IAdviseSink *s UNUSED, DWORD *id) {
    once(&connecting);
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
/// What a crash in the caller's buffer leaves. On Windows the stream is locked
/// for other threads then (native run D6).
static void stream_after_crash(int ours) {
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
    if (ours) expect("another-goes-on", another(stat_stream));
    expect("stream-ends", IStream_Release(stream) == 0);
    IStorage_Release(storage);
}
static void stream_bad_buffer(void) { stream_after_crash(0); }
static void stream_free_after(void) { stream_after_crash(1); }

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
    result("this-thread-after", inner_answer, S_OK);
    // On Windows it waits for ever (native runs D6 and D7).
    ours("another-goes-on", another(asks_storage));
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
/// ADVF_ONLYONCE: the connection ends after the sink was told. The notices that
/// its own code causes meanwhile it hears too (native run D6: 6 of 6).
static void only_once(void) {
    DWORD id = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("holder", CreateDataAdviseHolder(&holder), S_OK);
    result("advise", IDataAdviseHolder_Advise(holder, NULL, &text, ADVF_ONLYONCE | ADVF_NODATA, SINK, &id), S_OK);
    telling = sends_again;
    sends();
    observe("told", (unsigned long)told);
    expect("told-meanwhile", told == 6);
    sends();
    expect("not-told-again", told == 6);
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
    if (!IsEqualIID(iid, &IID_IUnknown)) {
        // The part asks while it is made.
        *out = NULL;
        return o->inner ? IUnknown_QueryInterface(o->inner, iid, out) : E_NOINTERFACE;
    }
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
static void asks_class(void) {
    CLSID c;
    IMarshal_GetUnmarshalClass(part_marshal, &IID_IUnknown, OUTER, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL, &c);
}
static void asks_size(void) {
    DWORD n;
    IMarshal_GetMarshalSizeMax(part_marshal, &IID_IUnknown, OUTER, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL, &n);
}
static void disconnects_it(void) { IMarshal_DisconnectObject(part_marshal, 0); }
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
    // Windows' free-threaded marshaler ends its object twice when it is
    // disconnected then (native run D7).
    (asks == disconnects_it ? ours : expect)("ends-once", outer.ends == 1);
    (asks == disconnects_it ? ours : expect)("no-reference-at-the-end", outer.adds == 0);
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
/// Whether each method of a marshaler takes a reference to the object it is a
/// part of, one after the other: the object's end may call each.
static void outer_of(HRESULT (*make)(void)) {
    static const struct {
        const char *name;
        void (*asks)(void);
    } methods[] = {{"class", asks_class}, {"size", asks_size}, {"disconnect", disconnects_it}};
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < 3; i++) {
        new_outer();
        result("marshaler", make(), S_OK);
        outer_ends(methods[i].name, &IID_IMarshal, (void **)&part_marshal, methods[i].asks);
    }
}
/// The methods with a stream.
static void marshals(HRESULT (*make)(void)) {
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateStreamOnHGlobal(NULL, TRUE, &part_stream);
    new_outer();
    result("marshaler", make(), S_OK);
    result("part", IUnknown_QueryInterface(outer.inner, &IID_IMarshal, (void **)&part_marshal), S_OK);
    for (int i = 0; i < 2; i++) {
        const LARGE_INTEGER start = {0};
        IStream_Seek(part_stream, start, STREAM_SEEK_SET, NULL);
        outer.adds = 0;
        HRESULT hr = IMarshal_MarshalInterface(part_marshal, part_stream, &IID_IUnknown, OUTER, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL);
        observe("marshal", (unsigned long)hr);
        observe("marshal-adds", (unsigned long)outer.adds);
        // The object's data begin after the head that CoMarshalInterface writes.
        IStream_Seek(part_stream, start, STREAM_SEEK_SET, NULL);
        outer.adds = 0;
        if (i) {
            hr = IMarshal_ReleaseMarshalData(part_marshal, part_stream);
            observe("release", (unsigned long)hr);
            observe("release-adds", (unsigned long)outer.adds);
        } else {
            hr = IMarshal_UnmarshalInterface(part_marshal, part_stream, &IID_IUnknown, (void **)&u);
            observe("unmarshal", (unsigned long)hr);
            observe("unmarshal-adds", (unsigned long)outer.adds);
        }
    }
}
static HRESULT make_ftm(void) { return CoCreateFreeThreadedMarshaler(OUTER, &outer.inner); }
static HRESULT make_standard(void) { return CoGetStdMarshalEx(OUTER, SMEXF_SERVER, &outer.inner); }
static void outer_of_ftm(void) { outer_of(make_ftm); }
static void outer_of_marshaler(void) { outer_of(make_standard); }
static void ftm_marshals(void) { marshals(make_ftm); }
static void marshaler_marshals(void) { marshals(make_standard); }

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
    // Windows keeps one (native runs D6 and D7).
    ours("target-given-back", target.count == 1);
    target.added = revokes;
    revoked = E_PENDING;
    registers();
    observe("revoke-in-addref", (unsigned long)revoked);
    observe("register-then", (unsigned long)registered);
    RevokeDragDrop(drops);
    observe("references-then", (unsigned long)target.count);
}
/// A window of another thread, with and without a target.
static void target_elsewhere(void) {
    OleInitialize(NULL);
    drops = window();
    revokes();
    result("revoke-none", revoked, DRAGDROP_E_NOTREGISTERED);
    another(revokes);
    result("revoke-none-elsewhere", revoked, DRAGDROP_E_NOTREGISTERED);
    another(registers);
    result("register-elsewhere", registered, S_OK);
    registers();
    result("register-then", registered, DRAGDROP_E_ALREADYREGISTERED);
    another(registers);
    result("register-again-elsewhere", registered, DRAGDROP_E_ALREADYREGISTERED);
    observe("references", (unsigned long)target.count);
}

// ------------------------------------------------------------ dragging from one window to another

/// A target whose memory is another's after its last Release: its methods say
/// so from then on.
static LONG used_after_end;
#define GONE { return InterlockedIncrement(&used_after_end), 0; }
static HRESULT STDMETHODCALLTYPE gone_qi(Obj *o UNUSED, REFIID iid UNUSED, void **out) { return *out = NULL, InterlockedIncrement(&used_after_end), E_NOINTERFACE; }
static ULONG STDMETHODCALLTYPE gone_count(Obj *o UNUSED) GONE
static HRESULT WINAPI gone_enters(IDropTarget *t UNUSED, IDataObject *d UNUSED, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) GONE
static HRESULT WINAPI gone_passes(IDropTarget *t UNUSED, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) GONE
static HRESULT WINAPI gone_leaves(IDropTarget *t UNUSED) GONE
static const IDropTargetVtbl gone_vtbl = {(void *)gone_qi, (void *)gone_count, (void *)gone_count, gone_enters, gone_passes, gone_leaves, gone_enters};
static ULONG STDMETHODCALLTYPE ending_release(Obj *o) {
    ULONG n = InterlockedDecrement(&o->count);
    if (!n) o->vtbl = &gone_vtbl;
    return n;
}
static HRESULT WINAPI tells_enter(IDropTarget *t, IDataObject *d, DWORD k, POINTL p, DWORD *e);
static HRESULT WINAPI tells_over(IDropTarget *t, DWORD k, POINTL p, DWORD *e);
static HRESULT WINAPI tells_leave(IDropTarget *t);
static HRESULT WINAPI tells_drop(IDropTarget *t, IDataObject *d, DWORD k, POINTL p, DWORD *e);
static const IDropTargetVtbl from_vtbl = {OBJ, tells_enter, tells_over, tells_leave, tells_drop};
static const IDropTargetVtbl to_vtbl = {.QueryInterface = (void *)obj_qi, .AddRef = (void *)obj_addref, .Release = (void *)ending_release,
                                        .DragEnter = tells_enter, .DragOver = tells_over, .DragLeave = tells_leave, .Drop = tells_drop};
/// Where the drag comes from, where it goes to, and another target for there.
static Obj from = {&from_vtbl, &IID_IDropTarget, 1, NULL, NULL, 0};
static Obj to = {&to_vtbl, &IID_IDropTarget, 1, NULL, NULL, 0}, to2 = {&to_vtbl, &IID_IDropTarget, 1, NULL, NULL, 0};
static void (*passing)(void), (*leaving)(void);
static const char *name_of(void *t) { return t == &from ? "from" : t == &to ? "to" : "to2"; }
/// What the targets heard once `from` was revoked, and whether any target
/// heard a drop, and `from` or `to2` its DragEnter.
static LONG from_gone, over_after, leave_after, drop_told, from_entered, to2_entered;
static HRESULT WINAPI tells_enter(IDropTarget *t, IDataObject *d UNUSED, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) {
    from_entered += t == (void *)&from, to2_entered += t == (void *)&to2;
    return printf("%s: enter\n", name_of(t)), S_OK;
}
static HRESULT WINAPI tells_drop(IDropTarget *t, IDataObject *d UNUSED, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) { return printf("%s: drop\n", name_of(t)), drop_told++, S_OK; }
static void *last_over;
static HRESULT WINAPI tells_over(IDropTarget *t, DWORD k UNUSED, POINTL p UNUSED, DWORD *e UNUSED) {
    if (last_over != t) printf("%s: over\n", name_of(t));
    last_over = t;
    over_after += t == (void *)&from && from_gone;
    if (t == (void *)&from) once(&passing);
    return S_OK;
}
static HRESULT WINAPI tells_leave(IDropTarget *t) {
    printf("%s: leave\n", name_of(t));
    leave_after += t == (void *)&from && from_gone;
    if (t == (void *)&from) once(&leaving);
    return S_OK;
}

static HWND from_window, to_window;
/// How long the first target is waited for, in milliseconds.
static int patience = 1500;
/// Called when the first target has heard some turns: the pointer comes to the
/// other window, which is behind it.
static void (*later)(void);
/// The source's answer when the first target has heard some turns.
static HRESULT answer_then = S_OK;
static void hides_from(void) { printf("the other window\n"), ShowWindow(from_window, SW_HIDE); }
static HRESULT WINAPI goes_over(IDropSource *s UNUSED, BOOL escape UNUSED, DWORD keys UNUSED) {
    // Windows asks the source more often than it tells a target: what
    // happens next goes by the clock.
    static DWORD began, step, seen;
    const DWORD now = GetTickCount();
    if (!began) began = now;
    PostMessageW(from_window, WM_MOUSEMOVE, MK_LBUTTON, 0);
    if (!seen && (last_over || now - began > (DWORD)patience)) seen = now;
    if (!seen || now - seen < 600 * (step + 1)) return S_OK;
    if (++step == 1) {
        once(&later);
        return answer_then;
    }
    if (step == 2) hides_from();
    return step > 3 ? DRAGDROP_S_CANCEL : S_OK;
}
static const IDropSourceVtbl goes_vtbl = {OBJ, goes_over, cursor};
static Obj goes = {&goes_vtbl, &IID_IDropSource, 1, NULL, NULL, 0};
static HWND over_pointer(POINT at) {
    return CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, L"typed ole32", L"", WS_POPUP | WS_VISIBLE, at.x - 20, at.y - 20, 40, 40, NULL, NULL, NULL, NULL);
}
/// Two windows, one behind the other, where they are the ones under the
/// pointer: another program's window may be over them at a place.
static int two_windows(void) {
    for (int y = 700; y > 20; y -= 60)
        for (int x = 40; x < 1000; x += 60) {
            POINT at;
            SetCursorPos(x, y);
            GetCursorPos(&at);
            to_window = over_pointer(at);
            const int under = WindowFromPoint(at) == to_window;
            from_window = over_pointer(at);
            if (under && WindowFromPoint(at) == from_window) return 1;
            DestroyWindow(from_window);
            DestroyWindow(to_window);
        }
    return 0;
}
/// A drag from one window to another. The program's code runs in the first
/// one's DragLeave or DragOver.
static void drags_over(void (*over)(void), void (*leave)(void)) {
    DWORD effect = 0;
    OleInitialize(NULL);
    DestroyWindow(window());
    expect("under-the-pointer", two_windows());
    if (patience > 1000) result("register-from", RegisterDragDrop(from_window, (IDropTarget *)&from), S_OK);
    result("register-to", RegisterDragDrop(to_window, (IDropTarget *)&to), S_OK);
    // The window has the only reference.
    to.count = 1;
    passing = over, leaving = leave;
    PostMessageW(from_window, WM_MOUSEMOVE, MK_LBUTTON, 0);
    result("drag", DoDragDrop((IDataObject *)&data, (IDropSource *)&goes, DROPEFFECT_COPY, &effect), answer_then == S_OK ? DRAGDROP_S_CANCEL : answer_then);
    observe("effect", effect);
    observe("to-references", (unsigned long)to.count);
    expect("not-used-after-its-end", !used_after_end);
}
static void revokes_to(void) { result("revoke", RevokeDragDrop(to_window), S_OK); }
static void replaces_to(void) {
    revokes_to();
    result("register-another", RegisterDragDrop(to_window, (IDropTarget *)&to2), S_OK);
}
static void revokes_from(void) { result("revoke", RevokeDragDrop(from_window), S_OK), from_gone = 1; }
static void drag_revokes_next(void) { drags_over(NULL, revokes_to); }
static void drag_replaces_next(void) { drags_over(NULL, replaces_to); }
/// A window's target is looked for when the pointer comes to it. One that was
/// revoked meanwhile hears its DragLeave at the end of the drag only.
static void then_hears(int leaves) {
    observe("over-after", (unsigned long)over_after);
    expect("leaves", leave_after == leaves);
    expect("no-drop", !drop_told);
    expect("no-enter", !to2_entered);
}
static void drag_revokes_itself(void) { drags_over(revokes_from, NULL), then_hears(0); }
static void replaces_from(void) {
    revokes_from();
    result("register-another", RegisterDragDrop(from_window, (IDropTarget *)&to2), S_OK);
}
static void drag_replaces_itself(void) { drags_over(replaces_from, NULL), then_hears(0); }
/// The source drops where the target has just revoked itself.
static void drops_on_revoked(void) {
    later = revokes_from, answer_then = DRAGDROP_S_DROP;
    drags_over(NULL, NULL);
    then_hears(1);
}
static void drops_on_another(void) {
    later = replaces_from, answer_then = DRAGDROP_S_DROP;
    drags_over(NULL, NULL);
    then_hears(1);
}
static void cancels_on_revoked(void) {
    later = revokes_from, answer_then = DRAGDROP_S_CANCEL;
    drags_over(NULL, NULL);
    then_hears(1);
}
/// The window under the pointer gets a target while the pointer is over it.
static void registers_late(void) { result("register-late", RegisterDragDrop(from_window, (IDropTarget *)&from), S_OK); }
static void drag_registers_late(void) {
    later = registers_late, patience = 300;
    drags_over(NULL, NULL);
    expect("no-enter", !from_entered);
}

// ------------------------------------------------------------ a frame's menu

static LONG heard;
static LRESULT CALLBACK counts(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_APP) return InterlockedIncrement(&heard);
    return DefWindowProcW(w, m, wp, lp);
}
static HWND frame_window;
static volatile LONG menu_done;
static HRESULT menu_set = E_PENDING, menu_unset = E_PENDING;
static LONG menu_rounds, menu_changed;
static DWORD WINAPI sets_menu(void *unused UNUSED) {
    OLEMENUGROUPWIDTHS widths = {{1, 1, 1, 1, 1, 1}};
    OleInitialize(NULL);
    HMENU menu = CreateMenu();
    HOLEMENU h = OleCreateMenuDescriptor(menu, &widths);
    while (!menu_done) {
        menu_set = OleSetMenuDescriptor(h, frame_window, frame_window, NULL, NULL);
        menu_changed += GetWindowLongPtrW(frame_window, GWLP_WNDPROC) != (LONG_PTR)counts;
        menu_unset = OleSetMenuDescriptor(NULL, frame_window, NULL, NULL, NULL);
        menu_rounds++;
    }
    return 0;
}
static void sets_number(void) {
    SetLastError(0);
    SetWindowLongPtrW(frame_window, GWLP_USERDATA, 7);
    observe("other-thread-sets", GetLastError());
}
/// Another thread gives the frame a descriptor and takes it away. The window's
/// own procedure hears every message all the same.
static void menu_meanwhile(void) {
    WNDCLASSW c = {.lpfnWndProc = counts, .lpszClassName = L"typed frame"};
    LONG sent = 0;
    OleInitialize(NULL);
    RegisterClassW(&c);
    frame_window = CreateWindowExW(0, c.lpszClassName, L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    HANDLE t = start(sets_menu, NULL);
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end;)
        for (int i = 0; i < 100; i++) SendMessageW(frame_window, WM_APP, 0, 0), sent++;
    menu_done = 1;
    expect("ended", WaitForSingleObject(t, 4000) == WAIT_OBJECT_0);
    observe("set", (unsigned long)menu_set);
    observe("unset", (unsigned long)menu_unset);
    // What minwine refuses another thread (user32's, not ole32's).
    another(sets_number);
    observe("number", (unsigned long)GetWindowLongPtrW(frame_window, GWLP_USERDATA));
    observe("rounds", (unsigned long)menu_rounds);
    observe("changed", (unsigned long)menu_changed);
    observe("sent", (unsigned long)sent);
    ours("every-message-heard", heard == sent);
    ours("procedure-is-back", GetWindowLongPtrW(frame_window, GWLP_WNDPROC) == (LONG_PTR)counts);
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
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateBindCtx(0, &context);
    IBindCtx_RegisterObjectParam(context, (WCHAR *)L"key", PLAIN);
    caught("bad-param", bad_param);
    observe("context", IBindCtx_Release(context));
    observe("param", (unsigned long)plain.count);
    CreateDataCache(NULL, &CLSID_Mine, &IID_IOleCache, (void **)&cache);
    caught("bad-cache", bad_cache);
    expect("cache-ends", IOleCache_Release(cache) == 0);
}
/// Windows' holder keeps a reference, and its cache crashes in the Release
/// after a bad sink (native run D6).
static void holder_after_a_crash(void) {
    DWORD id;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateDataAdviseHolder(&holder);
    IDataAdviseHolder_Advise(holder, NULL, &text, 0, SINK, &id);
    caught("bad-advise", bad_advise);
    caught("bad-list", bad_list);
    expect("holder-ends", IDataAdviseHolder_Release(holder) == 0);
    expect("sink-given-back", sink.count == 1);
    CreateDataCache(NULL, &CLSID_Mine, &IID_IViewObject, (void **)&view);
    caught("bad-view", bad_view);
    expect("view-ends", IViewObject_Release(view) == 0);
}

// ------------------------------------------------------------ what a crash leaves in memory

/// How many bytes the process has from its heaps.
static size_t taken_bytes(void) {
    HANDLE heaps[64];
    size_t all = 0;
    DWORD n = GetProcessHeaps(64, heaps);
    for (DWORD i = 0; i < n && i < 64; i++) {
        PROCESS_HEAP_ENTRY e = {0};
        HeapLock(heaps[i]);
        while (HeapWalk(heaps[i], &e))
            if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) all += e.cbData;
        HeapUnlock(heaps[i]);
    }
    return all;
}
enum { LONG_TEXT = 60000 };
static WCHAR long_text[LONG_TEXT + 1];
/// A text without an end: the page after it cannot be read.
static WCHAR *endless;
static void bad_item(void);
static void keeps_nothing(const char *what, void (*f)(void)) {
    printf("- %s\n", what);
    caught(what, f);
    const size_t before = taken_bytes();
    for (int i = 0; i < 4; i++) caught(what, f);
    const size_t after = taken_bytes();
    // CreateItemMoniker keeps the first text on Windows (native run D7).
    (f == bad_item ? ours : expect)("nothing-kept", after < before + sizeof long_text);
}
static void bad_item(void) { CreateItemMoniker(long_text, (WCHAR *)16, &item); }
static void bad_end(void) { CreateItemMoniker(L"!", endless, &item); }
static void bad_object(void) { IBindCtx_RegisterObjectParam(context, long_text, (IUnknown *)16); }
static void bad_specs(void) {
    PROPSPEC specs[2] = {{.ulKind = PRSPEC_LPWSTR, .lpwstr = long_text}, {.ulKind = PRSPEC_LPWSTR, .lpwstr = (WCHAR *)16}};
    PROPVARIANT v[2];
    IPropertyStorage_ReadMultiple(props, 2, specs, v);
}
static void bad_names(void) {
    PROPID ids[2] = {5, 6};
    LPOLESTR names[2] = {long_text, (WCHAR *)16};
    IPropertyStorage_WritePropertyNames(props, 2, ids, names);
}
static void bad_file(void) { OleMetafilePictFromIconAndLabel(LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION), long_text, (WCHAR *)16, 0); }
static void new_item(void) {
    if (item) DROP(item);
    item = NULL;
    CreateItemMoniker(L"!", long_text, &item);
}
static void bad_class_id(void) {
    new_item();
    IMoniker_GetClassID(item, (CLSID *)16);
}
static void bad_kind(void) {
    new_item();
    IMoniker_IsSystemMoniker(item, (DWORD *)16);
}
/// Of two texts the second is bad, or one has no end: what was copied by then is
/// given back.
static void bad_texts(void) {
    DWORD old;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < LONG_TEXT; i++) long_text[i] = L'a' + i % 26;
    endless = VirtualAlloc(NULL, 0x21000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (int i = 0; i < 0x20000 / 2; i++) endless[i] = L'b';
    VirtualProtect((char *)endless + 0x20000, 0x1000, PAGE_NOACCESS, &old);
    CreateBindCtx(0, &context);
    open_props(PROPSETFLAG_DEFAULT);
    keeps_nothing("item", bad_item);
    keeps_nothing("no-end", bad_end);
    keeps_nothing("object-param", bad_object);
    keeps_nothing("specs", bad_specs);
    keeps_nothing("names", bad_names);
    keeps_nothing("label", bad_file);
    keeps_nothing("class-id", bad_class_id);
    keeps_nothing("system-moniker", bad_kind);
}

/// A list whose caller has a bad array goes on where it was.
static IEnumSTATSTG *list;
static void bad_array(void) {
    ULONG got;
    IEnumSTATSTG_Next(list, 2, (STATSTG *)16, &got);
}
static void list_bad_array(void) {
    STATSTG st = {0};
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    storage = new_storage();
    for (int i = 0; i < 3; i++) {
        WCHAR name[] = {L'a' + i, 0};
        IStorage_CreateStream(storage, name, ALL_MODES, 0, 0, &stream);
        DROP(stream);
    }
    result("list", IStorage_EnumElements(storage, 0, NULL, 0, &list), S_OK);
    caught("bad-array", bad_array);
    result("next", IEnumSTATSTG_Next(list, 1, &st, NULL), S_OK);
    observe("goes-on-with", st.pwcsName ? st.pwcsName[0] : 0);
}

// ------------------------------------------------------------ a property set in the program's stream

/// The program's IStream: one in memory, with a hook.
typedef struct {
    Obj o;
    IStream *in;
    void (*writes)(void);
} Flow;
static HRESULT WINAPI flow_read(Flow *f, void *p, ULONG n, ULONG *got) { return IStream_Read(f->in, p, n, got); }
static HRESULT WINAPI flow_write(Flow *f, const void *p, ULONG n, ULONG *put) {
    once(&f->writes);
    return IStream_Write(f->in, p, n, put);
}
static HRESULT WINAPI flow_seek(Flow *f, LARGE_INTEGER d, DWORD from, ULARGE_INTEGER *at) { return IStream_Seek(f->in, d, from, at); }
static HRESULT WINAPI flow_size(Flow *f, ULARGE_INTEGER n) { return IStream_SetSize(f->in, n); }
static HRESULT WINAPI flow_copy(Flow *f, IStream *to, ULARGE_INTEGER n, ULARGE_INTEGER *r, ULARGE_INTEGER *w) { return IStream_CopyTo(f->in, to, n, r, w); }
static HRESULT WINAPI flow_commit(Flow *f, DWORD flags) { return IStream_Commit(f->in, flags); }
static HRESULT WINAPI flow_revert(Flow *f) { return IStream_Revert(f->in); }
static HRESULT WINAPI flow_lock(Flow *f UNUSED, ULARGE_INTEGER a UNUSED, ULARGE_INTEGER n UNUSED, DWORD k UNUSED) { return S_OK; }
static HRESULT WINAPI flow_stat(Flow *f, STATSTG *st, DWORD flag) { return IStream_Stat(f->in, st, flag); }
static HRESULT WINAPI flow_clone(Flow *f, IStream **out) { return IStream_Clone(f->in, out); }
static const IStreamVtbl flow_vtbl = {OBJ, (void *)flow_read, (void *)flow_write, (void *)flow_seek, (void *)flow_size, (void *)flow_copy,
                                      (void *)flow_commit, (void *)flow_revert, (void *)flow_lock, (void *)flow_lock,
                                      (void *)flow_stat, (void *)flow_clone};
static Flow flow = {{&flow_vtbl, &IID_IStream, 1, NULL, NULL, 0}, NULL, NULL};

static HRESULT write_number(PROPID id) {
    PROPSPEC spec = {.ulKind = PRSPEC_PROPID, .propid = id};
    PROPVARIANT v = {.vt = VT_I4, .lVal = (LONG)id};
    return IPropertyStorage_WriteMultiple(props, 1, &spec, &v, 0);
}
static HRESULT read_number(PROPID id) {
    PROPSPEC spec = {.ulKind = PRSPEC_PROPID, .propid = id};
    PROPVARIANT v = {.vt = VT_EMPTY};
    HRESULT hr = IPropertyStorage_ReadMultiple(props, 1, &spec, &v);
    return hr != S_OK || v.vt == VT_I4 ? hr : E_UNEXPECTED;
}
static HRESULT read_then, write_then = E_PENDING;
static void asks_set(void) {
    read_then = read_number(5);
    write_then = write_number(6);
}
static void writes_seven(void) { write_then = write_number(7); }
static void writes_eight(void) { write_then = write_number(8); }
/// The program's stream asks the set that is written to it, and crashes.
static void program_stream(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CreateStreamOnHGlobal(NULL, TRUE, &flow.in);
    result("set", StgCreatePropStg((IUnknown *)&flow, &FMTID_Mine, NULL, PROPSETFLAG_UNBUFFERED, 0, &props), S_OK);
    result("write", write_number(5), S_OK);
    flow.writes = asks_set;
    // Windows takes what its stream writes meanwhile, and the set is damaged:
    // STG_E_INVALIDHEADER (native run D7).
    ours("write-again", write_number(5) == S_OK);
    observe("asked", flow.writes == NULL);
    observe("read-by-its-stream", (unsigned long)read_then);
    observe("write-by-its-stream", (unsigned long)write_then);
    observe("written-by-its-stream", (unsigned long)read_number(6));
    flow.writes = fails_to_read;
    caught("stream-crash", writes_seven);
    write_then = E_PENDING;
    writes_eight();
    result("this-thread-after", write_then, S_OK);
    // On Windows it waits for ever (native run D7).
    ours("another-goes-on", another(writes_eight) && write_then == S_OK);
}

// ------------------------------------------------------------ a cache in the program's storage

/// The program's IStorage: a compound file, with a hook.
typedef struct {
    Obj o;
    IStorage *in;
    void (*opens)(void);
} Files;
static HRESULT WINAPI files_new_stream(Files *f, const WCHAR *n, DWORD m, DWORD a, DWORD b, IStream **s) {
    once(&f->opens);
    return IStorage_CreateStream(f->in, n, m, a, b, s);
}
static HRESULT WINAPI files_stream(Files *f, const WCHAR *n, void *a, DWORD m, DWORD b, IStream **s) {
    once(&f->opens);
    return IStorage_OpenStream(f->in, n, a, m, b, s);
}
static HRESULT WINAPI files_new_storage(Files *f, const WCHAR *n, DWORD m, DWORD a, DWORD b, IStorage **s) { return IStorage_CreateStorage(f->in, n, m, a, b, s); }
static HRESULT WINAPI files_storage(Files *f, const WCHAR *n, IStorage *p, DWORD m, SNB x, DWORD b, IStorage **s) { return IStorage_OpenStorage(f->in, n, p, m, x, b, s); }
static HRESULT WINAPI files_copy(Files *f, DWORD n, const IID *i, SNB x, IStorage *to) { return IStorage_CopyTo(f->in, n, i, x, to); }
static HRESULT WINAPI files_move(Files *f, const WCHAR *n, IStorage *to, const WCHAR *w, DWORD k) { return IStorage_MoveElementTo(f->in, n, to, w, k); }
static HRESULT WINAPI files_commit(Files *f, DWORD k) { return IStorage_Commit(f->in, k); }
static HRESULT WINAPI files_revert(Files *f) { return IStorage_Revert(f->in); }
static HRESULT WINAPI files_list(Files *f, DWORD a, void *b, DWORD c, IEnumSTATSTG **e) { return IStorage_EnumElements(f->in, a, b, c, e); }
static HRESULT WINAPI files_destroy(Files *f, const WCHAR *n) { return IStorage_DestroyElement(f->in, n); }
static HRESULT WINAPI files_rename(Files *f, const WCHAR *n, const WCHAR *w) { return IStorage_RenameElement(f->in, n, w); }
static HRESULT WINAPI files_times(Files *f, const WCHAR *n, const FILETIME *c, const FILETIME *a, const FILETIME *m) { return IStorage_SetElementTimes(f->in, n, c, a, m); }
static HRESULT WINAPI files_class(Files *f, const CLSID *c) { return IStorage_SetClass(f->in, c); }
static HRESULT WINAPI files_bits(Files *f, DWORD a, DWORD b) { return IStorage_SetStateBits(f->in, a, b); }
static HRESULT WINAPI files_stat(Files *f, STATSTG *st, DWORD k) { return IStorage_Stat(f->in, st, k); }
static const IStorageVtbl files_vtbl = {
    OBJ, (void *)files_new_stream, (void *)files_stream, (void *)files_new_storage, (void *)files_storage, (void *)files_copy,
    (void *)files_move, (void *)files_commit, (void *)files_revert, (void *)files_list, (void *)files_destroy,
    (void *)files_rename, (void *)files_times, (void *)files_class, (void *)files_bits, (void *)files_stat};
static Files files = {{&files_vtbl, &IID_IStorage, 1, NULL, NULL, 0}, NULL, NULL};
#define FILES ((IStorage *)&files)

static HGLOBAL letter_block(char c) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4);
    *(char *)GlobalLock(h) = c;
    GlobalUnlock(h);
    return h;
}
static HRESULT set_letter(char c) {
    STGMEDIUM m = {.tymed = TYMED_HGLOBAL, .hGlobal = letter_block(c)};
    return IOleCache_SetData(cache, &text, &m, TRUE);
}
static char get_letter(void) {
    IDataObject *d = NULL;
    STGMEDIUM m = {0};
    char c = '?';
    IOleCache_QueryInterface(cache, &IID_IDataObject, (void **)&d);
    if (d && IDataObject_GetData(d, &text, &m) == S_OK && m.tymed == TYMED_HGLOBAL) {
        c = *(char *)GlobalLock(m.hGlobal);
        GlobalUnlock(m.hGlobal);
        ReleaseStgMedium(&m);
    }
    DROP(d);
    return c;
}
static void sets_b(void) { inner_answer = set_letter('b'); }
static IPersistStorage *persist;
static void new_cache(void) {
    result("cache", CreateDataCache(NULL, &CLSID_Mine, &IID_IOleCache, (void **)&cache), S_OK);
    IOleCache_QueryInterface(cache, &IID_IPersistStorage, (void **)&persist);
}
/// The storage a cache is saved in gives it newer data meanwhile: those are not
/// in the storage, and are still to be saved.
static void cache_saved_meanwhile(void) {
    DWORD id = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    files.in = new_storage();
    new_cache();
    result("init", IPersistStorage_InitNew(persist, FILES), S_OK);
    IOleCache_Cache(cache, &text, 0, &id);
    result("set", set_letter('a'), S_OK);
    files.opens = sets_b;
    result("save", IPersistStorage_Save(persist, FILES, TRUE), S_OK);
    observe("set-meanwhile", (unsigned long)inner_answer);
    result("completed", IPersistStorage_SaveCompleted(persist, NULL), S_OK);
    observe("letter", (unsigned long)get_letter());
    observe("dirty", (unsigned long)IPersistStorage_IsDirty(persist));
    // Windows forgets that they are (native run D7).
    ours("newer-to-be-saved", get_letter() != 'b' || IPersistStorage_IsDirty(persist) == S_OK);
    result("save-again", IPersistStorage_Save(persist, FILES, TRUE), S_OK);
    observe("dirty-then", (unsigned long)IPersistStorage_IsDirty(persist));
    IPersistStorage_SaveCompleted(persist, NULL);
    DROP(persist);
    DROP(cache);
    new_cache();
    result("load", IPersistStorage_Load(persist, FILES), S_OK);
    observe("letter-saved", (unsigned long)get_letter());
}
/// Data that were discarded are read again, and newer ones come meanwhile.
static void cache_read_meanwhile(void) {
    IOleCache2 *two = NULL;
    DWORD id = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    files.in = new_storage();
    new_cache();
    result("init", IPersistStorage_InitNew(persist, FILES), S_OK);
    IOleCache_Cache(cache, &text, 0, &id);
    result("set", set_letter('a'), S_OK);
    result("save", IPersistStorage_Save(persist, FILES, TRUE), S_OK);
    result("completed", IPersistStorage_SaveCompleted(persist, NULL), S_OK);
    IOleCache_QueryInterface(cache, &IID_IOleCache2, (void **)&two);
    result("discard", IOleCache2_DiscardCache(two, DISCARDCACHE_NOSAVE), S_OK);
    inner_answer = E_PENDING;
    files.opens = sets_b;
    observe("letter-read", (unsigned long)get_letter());
    observe("set-meanwhile", (unsigned long)inner_answer);
    expect("newer-stays", inner_answer != S_OK || get_letter() == 'b');
}

// ------------------------------------------------------------ a source that is let go while it is bound

static void unbinds(void) { IOleLink_UnbindSource(link_); }
/// The source has its link unbound while the cache connects with it: every
/// connection ends, and nothing keeps the source.
static void link_unbinds(void) {
    DWORD cookie, id = 0;
    IMoniker *whole = NULL;
    IUnknown *source = NULL;
    OleInitialize(NULL);
    GetRunningObjectTable(0, &running);
    result("moniker", CreateFileMoniker(temp_name(L"minwine typed source"), &whole), S_OK);
    result("running", IRunningObjectTable_Register(running, 0, (IUnknown *)&data, whole, &cookie), S_OK);
    result("link", OleCreateLink(whole, &IID_IOleLink, OLERENDER_NONE, NULL, NULL, new_storage(), (void **)&link_), S_OK);
    IOleLink_QueryInterface(link_, &IID_IOleCache, (void **)&cache);
    observe("cache", (unsigned long)IOleCache_Cache(cache, &text, 0, &id));
    IOleLink_UnbindSource(link_);
    connected = ended = 0;
    connecting = unbinds;
    binds();
    observe("bind", (unsigned long)got_answer);
    observe("connected", (unsigned long)connected);
    observe("ended", (unsigned long)ended);
    observe("bound", (unsigned long)IOleLink_GetBoundSource(link_, &source));
    const int is_bound = source != NULL;
    DROP(source);
    // Windows leaves the connection (native run D7).
    ours("no-connection-left", is_bound || connected == ended);
    IOleLink_UnbindSource(link_);
    ours("every-connection-ended", connected == ended);
    IRunningObjectTable_Revoke(running, cookie);
    expect("source-given-back", data.count == 1);
}

// ------------------------------------------------------------ the clipboard flushed

static void (*giving)(void);
static HRESULT WINAPI gives_text(IDataObject *d UNUSED, FORMATETC *f, STGMEDIUM *m) {
    if (f->cfFormat != CF_TEXT) return DV_E_FORMATETC;
    once(&giving);
    *m = (STGMEDIUM){.tymed = TYMED_HGLOBAL, .hGlobal = letter_block('x')};
    return S_OK;
}
static const IDataObjectVtbl gives_vtbl = {OBJ, gives_text, no_get, has_text, no_same, no_set, lists_text, connects, disconnects, no_list};
static Obj given = {&gives_vtbl, &IID_IDataObject, 1, NULL, NULL, 0};
static void sets_another(void) { inner_answer = OleSetClipboard((IDataObject *)&data2); }
/// The object that is flushed sets another one: that one stays.
static void flush_meanwhile(void) {
    OleInitialize(NULL);
    result("set", OleSetClipboard((IDataObject *)&given), S_OK);
    giving = sets_another;
    observe("flush", (unsigned long)OleFlushClipboard());
    observe("set-meanwhile", (unsigned long)inner_answer);
    observe("other-is-current", (unsigned long)OleIsCurrentClipboard((IDataObject *)&data2));
    // On Windows it is gone (native run D7).
    ours("other-stays", inner_answer != S_OK || OleIsCurrentClipboard((IDataObject *)&data2) == S_OK);
    OleSetClipboard(NULL);
    expect("given-back", given.count == 1 && data2.count == 1);
}

// ------------------------------------------------------------ the parts

static const Part parts[] = {
    {"bytes-bad-buffer", bytes_bad_buffer, 0},
    {"bytes-smaller-block", bytes_smaller_block, 1},
    {"two-read", two_read, 0},
    {"two-write", two_write, 0},
    {"stream-bad-buffer", stream_bad_buffer, 0},
    {"stream-free-after", stream_free_after, 1},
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
    {"marshaler-marshals", marshaler_marshals, 0},
    {"medium-again", medium_again, 0},
    {"priority", priority, 0},
    {"drag", drag, 0},
    {"target-waits", target_waits, 0},
    {"target-elsewhere", target_elsewhere, 0},
    {"drag-revokes-next", drag_revokes_next, 0},
    {"drag-replaces-next", drag_replaces_next, 0},
    {"drag-revokes-itself", drag_revokes_itself, 0},
    {"drag-replaces-itself", drag_replaces_itself, 0},
    {"drops-on-revoked", drops_on_revoked, 0},
    {"drops-on-another", drops_on_another, 0},
    {"cancels-on-revoked", cancels_on_revoked, 0},
    {"drag-registers-late", drag_registers_late, 0},
    {"menu-meanwhile", menu_meanwhile, 0},
    {"clipboard-waits", clipboard_waits, 0},
    {"link-crash", link_crash, 0},
    {"after-a-crash", after_a_crash, 0},
    {"holder-after-a-crash", holder_after_a_crash, 1},
    {"bad-texts", bad_texts, 0},
    {"list-bad-array", list_bad_array, 0},
    {"program-stream", program_stream, 0},
    {"cache-saved-meanwhile", cache_saved_meanwhile, 0},
    {"cache-read-meanwhile", cache_read_meanwhile, 0},
    {"link-unbinds", link_unbinds, 0},
    {"flush-meanwhile", flush_meanwhile, 0},
};

int main(int argc, char **argv) { return run_parts(parts, sizeof parts / sizeof *parts, argc, argv); }
