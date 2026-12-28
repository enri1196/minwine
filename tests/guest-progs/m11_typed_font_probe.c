// level: crt
// link: ole32 oleaut32 gdi32 user32 advapi32 uuid
//
// M11, D1491, observation only: what the standard font of oleaut32 does that
// Microsoft does not document: what a program that listens sees and may do
// meanwhile, when it is dirty, which values it takes and what its handles
// outlive. The checks of m11_b_p15_font_own.c, of which native run r2 showed
// none, run here part by part. It prints names, numbers and answers.
#include "m11_typed.h"
#include <ocidl.h>
#include <oleauto.h>
#include <olectl.h>
DEFINE_GUID(CLSID_StdFont, 0x0be35203, 0x8f91, 0x11ce, 0x9d, 0xe3, 0x00, 0xaa, 0x00, 0x4b, 0xb8, 0x51);
#undef GUID_NULL
#define GUID_NULL zero_guid
#define check own_check
#define finish own_finish
#define main own_main
#include "m11_b_p15_font_own.c"
#undef check
#undef finish
#undef main

static void meant(void (*f)(void)) {
    part("(a crash is meant here)", f);
    fails = 0;
}
static IFont *font;
static IPersistStream *saver;
static void a_font(void) {
    font = make(L"Arial", 120000);
    IFont_QueryInterface(font, &IID_IPersistStream, (void **)&saver);
}
static void looks(const char *what, IFont *f) {
    BSTR name = NULL;
    CY size = {{0}};
    SHORT weight = -9, charset = -9;
    BOOL b[4] = {9, 9, 9, 9};
    IFont_get_Name(f, &name), IFont_get_Size(f, &size), IFont_get_Weight(f, &weight), IFont_get_Charset(f, &charset);
    IFont_get_Bold(f, &b[0]), IFont_get_Italic(f, &b[1]), IFont_get_Underline(f, &b[2]), IFont_get_Strikethrough(f, &b[3]);
    printf("  %s: %u '%ls' size %ld weight %d charset %d bold %d italic %d underline %d strike %d, height %ld, %s\n", what,
           name ? SysStringLen(name) : 0, name ? name : L"(NULL)", (long)size.int64, weight, charset, b[0], b[1], b[2], b[3], height(f),
           saver ? IPersistStream_IsDirty(saver) == S_OK ? "dirty" : "clean" : "");
    SysFreeString(name);
    fflush(stdout);
}

// ------------------------------------------------------------ who listens

typedef struct {
    const void *vtbl;
    const char *name;
    LONG refs;
    void (*then)(void);
} Sink;
static int quiet;
static HRESULT STDMETHODCALLTYPE sink_qi(Sink *s, REFIID iid, void **out) {
    const int events = IsEqualIID(iid, &IID_IFontEventsDisp) || IsEqualIID(iid, &IID_IDispatch);
    const int ok = IsEqualIID(iid, &IID_IUnknown) || (*s->name == 'e' ? events : IsEqualIID(iid, &IID_IPropertyNotifySink));
    *out = ok ? s : NULL;
    if (ok) InterlockedIncrement(&s->refs);
    return ok ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE sink_addref(Sink *s) { return InterlockedIncrement(&s->refs); }
static ULONG STDMETHODCALLTYPE sink_release(Sink *s) { return InterlockedDecrement(&s->refs); }
static void hears(Sink *s, const char *what, LONG id, const WCHAR *text) {
    if (quiet) return;
    printf("  %s %s %ld %ls\n", s->name, what, id, text);
    if (saver) printf("    %s then\n", IPersistStream_IsDirty(saver) == S_OK ? "dirty" : "clean");
    fflush(stdout);
    void (*f)(void) = s->then;
    s->then = NULL;
    if (f) f();
}
static HRESULT STDMETHODCALLTYPE sink_changed(Sink *s, DISPID id) { return hears(s, "changed", id, L""), S_OK; }
static HRESULT STDMETHODCALLTYPE sink_edit(Sink *s, DISPID id) { return hears(s, "asked", id, L""), S_FALSE; }
static const void *const notify_vtbl[] = {sink_qi, sink_addref, sink_release, sink_changed, sink_edit};
static HRESULT STDMETHODCALLTYPE sink_no(void) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE sink_invoke(Sink *s, DISPID id, REFIID iid UNUSED, LCID lcid, WORD flags, DISPPARAMS *p, VARIANT *r,
                                             EXCEPINFO *e, UINT *wrong) {
    hears(s, "event", id, p->cArgs && p->rgvarg->vt == VT_BSTR && p->rgvarg->bstrVal ? p->rgvarg->bstrVal : L"(none)");
    if (!quiet) printf("    lcid %lx flags %d result %d exception %d wrong %d\n", (unsigned long)lcid, flags, !!r, !!e, !!wrong);
    return S_OK;
}
static const void *const event_vtbl[] = {sink_qi, sink_addref, sink_release, sink_no, sink_no, sink_no, sink_invoke};
static Sink n1 = {notify_vtbl, "notify-1", 1, NULL}, n2 = {notify_vtbl, "notify-2", 1, NULL}, e1 = {event_vtbl, "event-1", 1, NULL};
static IConnectionPoint *point_of(REFIID iid) {
    IConnectionPointContainer *c = NULL;
    IConnectionPoint *p = NULL;
    IFont_QueryInterface(font, &IID_IConnectionPointContainer, (void **)&c);
    IConnectionPointContainer_FindConnectionPoint(c, iid, &p);
    IConnectionPointContainer_Release(c);
    return p;
}
static IConnectionPoint *notify, *events;
static DWORD c1, c2, c3;
static void listens(void) {
    notify = point_of(&IID_IPropertyNotifySink), events = point_of(&IID_IFontEventsDisp);
    IConnectionPoint_Advise(notify, (IUnknown *)&n1, &c1);
    IConnectionPoint_Advise(events, (IUnknown *)&e1, &c3);
    IConnectionPoint_Advise(notify, (IUnknown *)&n2, &c2);
}
static const BYTE file_abcd[] = {1, 0xCC, 0, 0x02, 0xBC, 0x02, 0xF8, 0x24, 1, 0, 4, 'A', 'b', 'c', 'd'};

static void order(void) {
    a_font(), listens();
    puts("a new name"), IFont_put_Name(font, (BSTR)L"Courier New");
    puts("the same name"), IFont_put_Name(font, (BSTR)L"Courier New");
    puts("the same flag"), IFont_put_Italic(font, FALSE);
    puts("a weight that is the same in the end"), IFont_put_Weight(font, 401);
    puts("a size of the same pixels"), IFont_put_Size(font, (CY){.int64 = 120001});
    puts("a wrong charset"), printf("  %08lx\n", (unsigned long)IFont_put_Charset(font, 300));
    puts("a ratio"), IFont_SetRatio(font, 1440, 2540);
    puts("a load"), printf("  %08lx\n", (unsigned long)load(saver, file_abcd, sizeof file_abcd));
    looks("after", font);
    puts("a load that fails"), printf("  %08lx\n", (unsigned long)load(saver, file_abcd, 12));
    looks("after", font);
}
static void puts_bold(void) { puts("    (puts bold)"), IFont_put_Bold(font, TRUE), puts("    (did)"); }
static void leaves(void) {
    printf("    (the second leaves: %08lx)\n", (unsigned long)IConnectionPoint_Unadvise(notify, c2));
}
static void joins(void) {
    DWORD c = 0;
    HRESULT hr = IConnectionPoint_Advise(notify, (IUnknown *)&n2, &c);
    printf("    (another joins: %08lx)\n", (unsigned long)hr);
}
static void meanwhile(void) {
    a_font(), listens();
    n1.then = puts_bold;
    puts("one that changes it meanwhile"), IFont_put_Italic(font, TRUE);
    n1.then = leaves;
    puts("one that sends the second away"), IFont_put_Italic(font, FALSE);
    n1.then = joins;
    puts("one that lets it in again"), IFont_put_Italic(font, TRUE);
    n1.then = puts_bold;
    puts("a load, and one that changes it meanwhile"), load(saver, file_abcd, sizeof file_abcd);
    looks("after", font);
}
static void lets_go(void) {
    IPersistStream_Release(saver), saver = NULL;
    printf("    (the font has %lu references left)\n", (unsigned long)IFont_Release(font));
}
static void last_reference(void) {
    a_font(), listens();
    IConnectionPoint_Release(notify), IConnectionPoint_Release(events);
    n1.then = lets_go;
    puts("one that lets the font go"), IFont_put_Italic(font, TRUE);
    printf("references: %ld %ld %ld\n", n1.refs, n2.refs, e1.refs);
}

// ------------------------------------------------------------ dirty

/// A stream that takes `room` bytes, and says no then.
static LONG room;
static void (*writing)(void);
static HRESULT STDMETHODCALLTYPE st_qi(void *s, REFIID iid UNUSED, void **out) { return *out = s, S_OK; }
static ULONG STDMETHODCALLTYPE st_refs(void *s UNUSED) { return 2; }
static HRESULT STDMETHODCALLTYPE st_write(void *s UNUSED, const void *b UNUSED, ULONG n, ULONG *done) {
    printf("  write of %lu\n", n);
    once(&writing);
    if (room < (LONG)n) return STG_E_MEDIUMFULL;
    room -= (LONG)n;
    if (done) *done = n;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE st_no(void) { return puts("  another call"), E_NOTIMPL; }
static const void *const st_vtbl[] = {st_qi, st_refs, st_refs, st_no, st_write, st_no, st_no, st_no, st_no, st_no, st_no, st_no, st_no, st_no};
static const void *full = st_vtbl;
static void says_dirty(const char *what) { printf("%s: %s\n", what, IPersistStream_IsDirty(saver) == S_OK ? "dirty" : "clean"); }
static void saves(LONG n, BOOL clears) {
    room = n;
    HRESULT hr = IPersistStream_Save(saver, (IStream *)&full, clears);
    printf("save into %ld, clears %d: %08lx\n", n, clears, (unsigned long)hr);
    says_dirty("  after it");
}
static void puts_italic(void) { IFont_put_Italic(font, TRUE); }
static void dirty(void) {
    HFONT h;
    a_font();
    says_dirty("new");
    saves(100, FALSE), saves(4, TRUE), saves(100, TRUE);
    IFont_get_hFont(font, &h), says_dirty("a handle");
    IFont_SetRatio(font, 1440, 2540), says_dirty("a ratio");
    IFont_put_Italic(font, FALSE), says_dirty("the same flag");
    saves(100, TRUE);
    IFont_put_Charset(font, 300), says_dirty("a charset that is refused");
    IFont_put_Bold(font, TRUE), says_dirty("a new flag");
    writing = puts_italic;
    saves(100, TRUE);
    IFont *g = NULL;
    IPersistStream *q = NULL;
    IFont_Clone(font, &g);
    IFont_QueryInterface(g, &IID_IPersistStream, (void **)&q);
    printf("a clone: %s\n", IPersistStream_IsDirty(q) == S_OK ? "dirty" : "clean");
}

// ------------------------------------------------------------ values

static void creates(const char *what, const WCHAR *name, LONGLONG size, SHORT weight, SHORT charset) {
    FONTDESC d = {sizeof d, (LPOLESTR)name, {{0}}, weight, charset, FALSE, FALSE, FALSE};
    IFont *f = NULL;
    d.cySize.int64 = size;
    HRESULT hr = OleCreateFontIndirect(&d, &IID_IFont, (void **)&f);
    printf("%s: %08lx\n", what, (unsigned long)hr);
    if (f) looks("it", f), IFont_Release(f);
}
static void create_plain(void) { creates("plain", L"Arial", 120000, 400, 0); }
static void create_no_name(void) { creates("no name", NULL, 120000, 400, 0); }
static void create_empty(void) { creates("an empty name", L"", 120000, 400, 0); }
static void create_long(void) { creates("a long name", L"A name of more than the thirty-one characters that fit", 120000, 400, 0); }
static void create_sizes(void) {
    creates("size 0", L"Arial", 0, 400, 0), creates("size -12", L"Arial", -120000, 400, 0), creates("size 1", L"Arial", 1, 400, 0);
    creates("size 1000", L"Arial", 10000000, 400, 0), creates("a size beyond a long", L"Arial", 1ll << 40, 400, 0);
}
static void create_weights(void) {
    static const SHORT w[] = {-1, 0, 1, 500, 549, 550, 551, 600, 699, 1000, 0x7FFF};
    for (int i = 0; i < 11; i++) creates("a weight", L"Arial", 120000, w[i], 0);
}
static void create_charsets(void) {
    static const SHORT w[] = {-1, 1, 2, 255, 256, 300};
    for (int i = 0; i < 6; i++) creates("a charset", L"Arial", 120000, 400, w[i]);
}
static void create_none(void) {
    IFont *f = NULL;
    printf("no description: %08lx\n", (unsigned long)OleCreateFontIndirect(NULL, &IID_IFont, (void **)&f));
    if (f) looks("it", f);
}
static void create_class(void) {
    IFont *f = NULL;
    printf("the class: %08lx\n", (unsigned long)CoCreateInstance(&CLSID_StdFont, NULL, CLSCTX_INPROC_SERVER, &IID_IFont, (void **)&f));
    if (f) looks("it", f);
}
static void create_size_field(void) {
    FONTDESC d = {4, (LPOLESTR)L"Arial", {{120000}}, 400, 0, FALSE, FALSE, FALSE};
    IFont *f = NULL;
    printf("another cbSizeofstruct: %08lx\n", (unsigned long)OleCreateFontIndirect(&d, &IID_IFont, (void **)&f));
}
static void put_weights(void) {
    static const SHORT w[] = {-1, 0, 1, 500, 549, 550, 551, 600, 699, 1000, 0x7FFF};
    a_font();
    for (int i = 0; i < 11; i++) {
        SHORT got = 0;
        IFont_put_Weight(font, 400);
        HRESULT hr = IFont_put_Weight(font, w[i]);
        IFont_get_Weight(font, &got);
        HFONT h = NULL;
        LOGFONTW l;
        IFont_get_hFont(font, &h), GetObjectW(h, sizeof l, &l);
        printf("weight %d: %08lx, %d, the handle's %ld\n", w[i], (unsigned long)hr, got, l.lfWeight);
    }
}
static void put_charsets(void) {
    static const SHORT w[] = {-1, 1, 2, 255, 256, 300, 0x7FFF};
    a_font();
    for (int i = 0; i < 7; i++) {
        SHORT got = 0;
        IFont_put_Charset(font, 0);
        HRESULT hr = IFont_put_Charset(font, w[i]);
        IFont_get_Charset(font, &got);
        printf("charset %d: %08lx, %d\n", w[i], (unsigned long)hr, got);
    }
}
static void put_sizes(void) {
    static const LONGLONG w[] = {1, 0, -120000, 5000, 7499, 7501, 82500, 10000000, 1ll << 33, 1ll << 40, 0x7FFFFFFFFFFFFFFF};
    a_font();
    for (int i = 0; i < 11; i++) {
        CY got = {{0}}, s = {{0}};
        s.int64 = w[i];
        HRESULT hr = IFont_put_Size(font, s);
        IFont_get_Size(font, &got);
        printf("size %lld: %08lx, %lld, height %ld\n", w[i], (unsigned long)hr, got.int64, height(font));
        fflush(stdout);
    }
}
static void put_names(void) {
    static const WCHAR *const w[] = {L"", L" ", L"arial", L"ARIAL", L"No Font Has This Name", L"A name of more than the thirty-one characters that fit", L"@Arial"};
    a_font();
    for (int i = 0; i < 7; i++) {
        HRESULT hr = IFont_put_Name(font, (BSTR)w[i]);
        printf("name %d: %08lx\n", i, (unsigned long)hr);
        looks("it", font);
    }
    BSTR nul = SysAllocStringLen(L"Arial\0Bold", 10);
    printf("a NUL inside: %08lx\n", (unsigned long)IFont_put_Name(font, nul));
    looks("it", font);
}
static void put_no_name(void) { a_font(), printf("no name: %08lx\n", (unsigned long)IFont_put_Name(font, NULL)), looks("it", font); }
static void equal(void) {
    IFont *f = make(L"Arial", 120000), *g = make(L"ARIAL", 120000), *h = make(L"No Font Has This Name", 120000), *i = make(L"no font has this name", 120000);
    printf("equal in capitals: %08lx %08lx\n", (unsigned long)IFont_IsEqual(f, g), (unsigned long)IFont_IsEqual(h, i));
    IFont_SetRatio(g, 1440, 2540);
    printf("with another ratio: %08lx\n", (unsigned long)IFont_IsEqual(f, g));
    HFONT a = NULL, b = NULL;
    IFont_get_hFont(f, &a), IFont_get_hFont(h, &b);
    printf("the handles of the two names: %s\n", a == b ? "one" : "two");
    IFont_SetRatio(g, 96, 2540), IFont_get_hFont(g, &b);
    printf("the handles in capitals: %s\n", a == b ? "one" : "two");
}

// ------------------------------------------------------------ handles

static const char *lives(HFONT h) { return GetObjectType(h) == OBJ_FONT ? "lives" : "is gone"; }
static void outlives(void) {
    IFont *f = make(L"Arial", 130000);
    HFONT a = NULL, b = NULL;
    IFont_get_hFont(f, &a);
    IFont_put_Italic(f, TRUE);
    printf("after a change the old handle %s\n", lives(a));
    IFont_get_hFont(f, &b), IFont_Release(f);
    printf("after the last font its handle %s\n", lives(b));
    f = make(L"Arial", 130000);
    HFONT c = NULL;
    IFont_get_hFont(f, &c);
    printf("the first look again: %s\n", c == a ? "the same handle" : "another");
    HFONT all[200];
    for (int i = 0; i < 200; i++) {
        IFont *g = make(L"Arial", 140000 + 7500 * i);
        IFont_get_hFont(g, &all[i]), IFont_Release(g);
    }
    int n = 0;
    for (int i = 0; i < 200; i++) n += GetObjectType(all[i]) == OBJ_FONT;
    printf("of 200 handles whose fonts are gone %d live\n", n);
    HFONT mine = CreateFontW(-11, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"Arial");
    printf("a handle of the program's: hold %08lx, let go %08lx %08lx, it %s\n", (unsigned long)IFont_AddRefHfont(f, mine),
           (unsigned long)IFont_ReleaseHfont(f, mine), (unsigned long)IFont_ReleaseHfont(f, mine), lives(mine));
    printf("no handle: hold %08lx, let go %08lx\n", (unsigned long)IFont_AddRefHfont(f, NULL), (unsigned long)IFont_ReleaseHfont(f, NULL));
    printf("its own: let go %08lx", (unsigned long)IFont_ReleaseHfont(f, c));
    printf(" %08lx, it %s\n", (unsigned long)IFont_ReleaseHfont(f, c), lives(c));
}
static LONG bad;
static void changes_size(int r) {
    if (IFont_put_Size(font, (CY){.int64 = 90000 + 7500 * (r % 40)}) != S_OK) InterlockedIncrement(&bad);
}
static void uses_handle(int r UNUSED) {
    HFONT h = NULL;
    TEXTMETRICOLE m;
    if (IFont_get_hFont(font, &h) != S_OK || !h) InterlockedIncrement(&bad);
    if (IFont_QueryTextMetrics(font, &m) != S_OK) InterlockedIncrement(&bad);
}
static void changes_name(int r) {
    if (IFont_put_Name(font, (BSTR)(r & 1 ? L"Arial" : L"Courier New, the longer one")) != S_OK) InterlockedIncrement(&bad);
}
static void reads_name(int r UNUSED) {
    BSTR b = NULL;
    IFont *g = NULL;
    if (IFont_get_Name(font, &b) != S_OK || !b || (wcscmp(b, L"Arial") && wcscmp(b, L"Courier New, the longer one"))) InterlockedIncrement(&bad);
    SysFreeString(b);
    if (IFont_Clone(font, &g) != S_OK) InterlockedIncrement(&bad);
    if (g) IFont_Release(g);
}
static void race_size(void) { a_font(), together(3000, changes_size, uses_handle, NULL, NULL), printf("size and handle: %ld wrong\n", bad); }
static void race_name(void) {
    a_font(), IFont_put_Name(font, (BSTR)L"Arial"), together(3000, changes_name, reads_name, NULL, NULL), printf("name: %ld wrong\n", bad);
}
static TEXTMETRICOLE *nowhere = (TEXTMETRICOLE *)16;
static void measures(void) { printf("metrics to nowhere: %08lx\n", (unsigned long)IFont_QueryTextMetrics(font, nowhere)); }
static void metrics_nowhere(void) {
    TEXTMETRICOLE m;
    a_font();
    const DWORD before = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
    for (int i = 0; i < 20; i++) meant(measures);
    printf("GDI objects left: %ld\n", (long)(GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) - before));
    printf("metrics after it: %08lx\n", (unsigned long)IFont_QueryTextMetrics(font, &m));
}

// ------------------------------------------------------------ streams and points

static void loads_bytes(const char *what, const void *b, ULONG n) {
    printf("%s: %08lx\n", what, (unsigned long)load(saver, b, n));
    looks("it", font);
}
static void stream_values(void) {
    BYTE b[sizeof file_abcd + 4];
    a_font();
#define WITH(what, ...) memcpy(b, file_abcd, sizeof file_abcd), __VA_ARGS__, loads_bytes(what, b, sizeof file_abcd)
    WITH("as it is", (void)0);
    WITH("version 0", b[0] = 0);
    WITH("version 2", b[0] = 2);
    WITH("every flag", b[3] = 0xFF);
    WITH("the flag of bold alone", (b[3] = 1, b[4] = 0x90, b[5] = 1));
    WITH("charset 0x1CC", b[2] = 1);
    WITH("weight 100", (b[4] = 100, b[5] = 0));
    WITH("weight 550", (b[4] = 0x26, b[5] = 2));
    WITH("weight 551", (b[4] = 0x27, b[5] = 2));
    WITH("weight -1", (b[4] = 0xFF, b[5] = 0xFF));
    WITH("size 0", (b[6] = b[7] = b[8] = b[9] = 0));
    WITH("size of the highest bit", b[9] = 0x80);
    WITH("no name", b[10] = 0);
    WITH("a name of a NUL", b[12] = 0);
    WITH("a longer name than there is", b[10] = 9);
}
static void save_values(void) {
    IStream *s = NULL;
    BYTE b[400];
    static WCHAR name[301];
    ULONG n = 0;
    ULARGE_INTEGER most;
    LARGE_INTEGER zero = {{0}};
    a_font();
    for (int i = 0; i < 300; i++) name[i] = L'a' + i % 26;
    for (int k = 0; k < 3; k++) {
        static const WCHAR *const names[] = {L"", L"\x0416\x4e2d", name};
        IFont_put_Name(font, (BSTR)names[k]);
        CreateStreamOnHGlobal(NULL, TRUE, &s);
        HRESULT hr = IPersistStream_Save(saver, s, TRUE), max = IPersistStream_GetSizeMax(saver, &most);
        IStream_Seek(s, zero, STREAM_SEEK_SET, NULL), IStream_Read(s, b, sizeof b, &n);
        printf("name %d: %08lx, %lu bytes, length %d, first %02x; most %08lx %ld\n", k, (unsigned long)hr, n, b[10], b[11], (unsigned long)max,
               (long)most.QuadPart);
        IStream_Release(s);
    }
}
static void points(void) {
    IConnectionPointContainer *c = NULL;
    IEnumConnectionPoints *all = NULL;
    IEnumConnections *list = NULL;
    IConnectionPoint *p[4] = {0};
    CONNECTDATA d[6];
    ULONG n = 0;
    DWORD cookie[4] = {9, 9, 9, 9};
    a_font();
    IFont_QueryInterface(font, &IID_IConnectionPointContainer, (void **)&c);
    IConnectionPointContainer_EnumConnectionPoints(c, &all);
    printf("all points: %08lx", (unsigned long)IEnumConnectionPoints_Next(all, 4, p, &n));
    for (ULONG i = 0; i < n; i++) {
        IID iid;
        IConnectionPoint_GetConnectionInterface(p[i], &iid);
        printf(" %s", IsEqualIID(&iid, &IID_IPropertyNotifySink) ? "notify" : IsEqualIID(&iid, &IID_IFontEventsDisp) ? "events" : "another");
    }
    notify = point_of(&IID_IPropertyNotifySink);
    printf(", one point %d\n", notify == p[0] || notify == p[1]);
    for (int i = 0; i < 3; i++) {
        HRESULT hr = IConnectionPoint_Advise(notify, (IUnknown *)(i == 1 ? &n2 : &n1), &cookie[i]);
        printf("advise %d: %08lx cookie %lx\n", i, (unsigned long)hr, cookie[i]);
    }
    printf("a sink of another kind: %08lx", (unsigned long)IConnectionPoint_Advise(notify, (IUnknown *)&e1, &cookie[3]));
    printf(" cookie %lx\n", cookie[3]);
    printf("none: %08lx, no cookie's place: %08lx\n", (unsigned long)IConnectionPoint_Advise(notify, NULL, &cookie[3]),
           (unsigned long)IConnectionPoint_Advise(notify, (IUnknown *)&n1, NULL));
    IConnectionPoint_EnumConnections(notify, &list);
    printf("unadvise: %08lx", (unsigned long)IConnectionPoint_Unadvise(notify, cookie[1]));
    printf(" twice %08lx, 0 %08lx\n", (unsigned long)IConnectionPoint_Unadvise(notify, cookie[1]), (unsigned long)IConnectionPoint_Unadvise(notify, 0));
    n = 0;
    printf("the list made before: %08lx", (unsigned long)IEnumConnections_Next(list, 6, d, &n));
    for (ULONG i = 0; i < n; i++) printf(" %s/%lx", d[i].pUnk == (IUnknown *)&n1 ? "first" : "second", d[i].dwCookie);
    HRESULT hr = IConnectionPoint_Advise(notify, (IUnknown *)&n2, &cookie[1]);
    printf("\nadvise again: %08lx cookie %lx\n", (unsigned long)hr, cookie[1]);
}
static void points_none(void) {
    a_font(), listens();
    printf("no list's place: %08lx\n", (unsigned long)IConnectionPoint_EnumConnections(notify, NULL));
    printf("no interface's place: %08lx\n", (unsigned long)IConnectionPoint_GetConnectionInterface(notify, NULL));
    printf("no container's place: %08lx\n", (unsigned long)IConnectionPoint_GetConnectionPointContainer(notify, NULL));
}
static void point_alone(void) {
    a_font(), listens();
    IPersistStream_Release(saver), saver = NULL;
    IUnknown *c = (IUnknown *)-1;
    printf("the font's last: %lu\n", (unsigned long)IFont_Release(font));
    printf("listeners' references %ld %ld %ld\n", n1.refs, n2.refs, e1.refs);
    HRESULT hr = IConnectionPoint_GetConnectionPointContainer(notify, (IConnectionPointContainer **)&c);
    printf("the container of a point: %08lx %s\n", (unsigned long)hr, c ? "there" : "NULL");
}
static void members(void) {
    IFontDisp *d = NULL;
    ITypeInfo *t = NULL;
    UINT n = 9;
    static WCHAR *two[] = {(WCHAR *)L"Name", (WCHAR *)L"Size"}, *odd[] = {(WCHAR *)L"Nam\x0259"};
    DISPID id[2] = {77, 77};
    a_font();
    IFont_QueryInterface(font, &IID_IFontDisp, (void **)&d);
    printf("type infos: %08lx %u\n", (unsigned long)IFontDisp_GetTypeInfoCount(d, &n), n);
    printf("type info: %08lx %s\n", (unsigned long)IFontDisp_GetTypeInfo(d, 0, 0x409, &t), t ? "there" : "NULL");
    printf("another: %08lx\n", (unsigned long)IFontDisp_GetTypeInfo(d, 1, 0x409, &t));
    printf("two names: %08lx", (unsigned long)IFontDisp_GetIDsOfNames(d, &IID_NULL, two, 2, 0x409, id));
    printf(" %ld %ld\n", id[0], id[1]);
    printf("no such: %08lx %ld\n", (unsigned long)IFontDisp_GetIDsOfNames(d, &IID_NULL, odd, 1, 0x409, id), id[0]);
    printf("no names: %08lx\n", (unsigned long)IFontDisp_GetIDsOfNames(d, &IID_NULL, two, 0, 0x409, id));
    static const struct { const char *what; WORD flags; int named; int args; VARTYPE t; } puts_[] = {
        {"put without a name", DISPATCH_PROPERTYPUT, 0, 1, VT_BOOL}, {"put by reference", DISPATCH_PROPERTYPUTREF, 1, 1, VT_BOOL},
        {"put and get", DISPATCH_PROPERTYPUT | DISPATCH_PROPERTYGET, 1, 1, VT_BOOL}, {"put of nothing", DISPATCH_PROPERTYPUT, 0, 0, VT_BOOL},
        {"put of two", DISPATCH_PROPERTYPUT, 1, 2, VT_BOOL}, {"put of a number", DISPATCH_PROPERTYPUT, 1, 1, VT_I4},
        {"put of NULL", DISPATCH_PROPERTYPUT, 1, 1, VT_NULL}, {"get with an argument", DISPATCH_PROPERTYGET, 0, 1, VT_BOOL},
        {"get as a method", DISPATCH_METHOD, 0, 0, VT_BOOL}, {"get or method", DISPATCH_METHOD | DISPATCH_PROPERTYGET, 0, 0, VT_BOOL},
        {"nothing asked", 0, 0, 0, VT_BOOL}};
    for (int i = 0; i < 11; i++) {
        VARIANT a[2], r;
        DISPID name = DISPID_PROPERTYPUT;
        UINT wrong = 99;
        EXCEPINFO e;
        memset(&e, 0, sizeof e);
        VariantInit(&r), VariantInit(&a[0]), VariantInit(&a[1]);
        a[0].vt = a[1].vt = puts_[i].t, a[0].lVal = a[1].lVal = -1;
        DISPPARAMS p = {a, puts_[i].named ? &name : NULL, puts_[i].args, puts_[i].named};
        IFont_put_Italic(font, FALSE);
        HRESULT hr = IFontDisp_Invoke(d, DISPID_FONT_ITALIC, &IID_NULL, 0x409, puts_[i].flags, &p, &r, &e, &wrong);
        BOOL b = 9;
        IFont_get_Italic(font, &b);
        printf("%s: %08lx, wrong %u, code %08lx, italic %d, result %x\n", puts_[i].what, (unsigned long)hr, wrong, (unsigned long)e.scode, b, r.vt);
        fflush(stdout);
    }
}

static const Part parts[] = {
    {"own-creating", creating, 0}, {"own-errors", errors, 0}, {"own-sizes", sizes, 0}, {"own-properties", properties, 0},
    {"own-contexts", contexts, 0}, {"own-handles", handles, 0}, {"own-streams", streams, 0}, {"own-dispatch", dispatch, 0},
    {"own-classes", classes, 0}, {"order", order, 0}, {"meanwhile", meanwhile, 0}, {"last-reference", last_reference, 0}, {"dirty", dirty, 0},
    {"create-plain", create_plain, 0}, {"create-no-name", create_no_name, 0}, {"create-empty", create_empty, 0}, {"create-long", create_long, 0},
    {"create-sizes", create_sizes, 0}, {"create-weights", create_weights, 0}, {"create-charsets", create_charsets, 0},
    {"create-none", create_none, 0}, {"create-class", create_class, 0}, {"create-size-field", create_size_field, 0},
    {"put-weights", put_weights, 0}, {"put-charsets", put_charsets, 0}, {"put-sizes", put_sizes, 0}, {"put-names", put_names, 0},
    {"put-no-name", put_no_name, 0}, {"equal", equal, 0}, {"outlives", outlives, 0}, {"race-size", race_size, 0}, {"race-name", race_name, 0},
    {"metrics-nowhere", metrics_nowhere, 0}, {"stream-values", stream_values, 0}, {"save-values", save_values, 0}, {"points", points, 0},
    {"points-none", points_none, 0}, {"point-alone", point_alone, 0}, {"members", members, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
