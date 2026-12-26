// level: crt
// link: ole32
//
// M11, D1319, self-checking: the system's monikers: names, comparison,
// composition, common prefixes and relative paths, streams, and binding
// through an object of the program's own.
#include "m11_b_p14.h"
#include "m11_b_p14_thing.h"

static IBindCtx *ctx;

/// The moniker's display name is `want`; the moniker is released.
static void named(const char *what, IMoniker *m, const WCHAR *want) {
    LPOLESTR s = NULL;
    if (!m) {
        check(what, want == NULL);
        return;
    }
    HRESULT r = IMoniker_GetDisplayName(m, ctx, NULL, &s);
    int ok = want && r == S_OK && !wcscmp(s, want);
    printf("%s: %s", what, ok ? "ok\n" : "FAIL ");
    if (!ok) printf("(%08lx %ls)\n", (unsigned long)r, s ? s : L"");
    fflush(stdout);
    fails += !ok;
    CoTaskMemFree(s);
    IMoniker_Release(m);
}

static IMoniker *file(const WCHAR *p) {
    IMoniker *m = NULL;
    CreateFileMoniker(p, &m);
    return m;
}
static IMoniker *item(const WCHAR *p) {
    IMoniker *m = NULL;
    CreateItemMoniker(L"!", p, &m);
    return m;
}
static IMoniker *anti(void) {
    IMoniker *m = NULL;
    CreateAntiMoniker(&m);
    return m;
}
/// `a` composed with `b`; both are released.
static IMoniker *plus(IMoniker *a, IMoniker *b) {
    IMoniker *m = (IMoniker *)-1;
    HRESULT r = IMoniker_ComposeWith(a, b, FALSE, &m);
    if (r != S_OK) m = NULL;
    IMoniker_Release(a);
    IMoniker_Release(b);
    return m;
}

static HRESULT only_simple(IMoniker *a, IMoniker *b) {
    IMoniker *m = NULL;
    HRESULT r = IMoniker_ComposeWith(a, b, TRUE, &m);
    if (m) IMoniker_Release(m);
    IMoniker_Release(a);
    IMoniker_Release(b);
    return r;
}

static void prefix(const char *what, IMoniker *a, IMoniker *b, HRESULT want, const WCHAR *name) {
    IMoniker *m = (IMoniker *)-1;
    result(what, IMoniker_CommonPrefixWith(a, b, &m), want);
    named("  prefix", m, name);
    IMoniker_Release(a);
    IMoniker_Release(b);
}
static void relative(const char *what, IMoniker *a, IMoniker *b, HRESULT want, const WCHAR *name) {
    IMoniker *m = (IMoniker *)-1;
    result(what, IMoniker_RelativePathTo(a, b, &m), want);
    named("  relative", m, name);
    IMoniker_Release(a);
    IMoniker_Release(b);
}

/// `m` is the same after a stream; it is released.
static void streamed(const char *what, IMoniker *m) {
    IStream *s;
    IMoniker *n = NULL;
    LARGE_INTEGER zero = {{0}};
    ULARGE_INTEGER size, end;
    IPersistStream *p = (IPersistStream *)m;
    printf("%s\n", what);
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    result("  save", OleSaveToStream(p, s), S_OK);
    IStream_Seek(s, zero, STREAM_SEEK_CUR, &end);
    result("  size", IMoniker_GetSizeMax(m, &size), S_OK);
    check("  size-enough", size.QuadPart + 16 >= end.QuadPart);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    result("  load", OleLoadFromStream(s, &IID_IMoniker, (void **)&n), S_OK);
    if (n) {
        DWORD a = 1, b = 2;
        result("  equal", IMoniker_IsEqual(m, n), S_OK);
        IMoniker_Hash(m, &a);
        IMoniker_Hash(n, &b);
        check("  hash", a == b);
        IMoniker_Release(n);
    }
    // One byte less is no moniker.
    if (end.QuadPart > 16) {
        end.QuadPart--;
        IStream_SetSize(s, end);
        IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
        n = (IMoniker *)-1;
        check("  cut", FAILED(OleLoadFromStream(s, &IID_IMoniker, (void **)&n)) && !n);
    }
    IStream_Release(s);
    IMoniker_Release(m);
}

static void kind(const char *what, IMoniker *m, DWORD sys, REFCLSID class) {
    DWORD k = 0;
    CLSID c;
    IEnumMoniker *e = (IEnumMoniker *)-1;
    result(what, IMoniker_IsSystemMoniker(m, &k), S_OK);
    check("  kind", k == sys);
    result("  class-id", IMoniker_GetClassID(m, &c), S_OK);
    check("  class", IsEqualCLSID(&c, class));
    result("  clean", IMoniker_IsDirty(m), S_FALSE);
    if (sys != MKSYS_GENERICCOMPOSITE && sys != MKSYS_POINTERMONIKER) {
        result("  enum", IMoniker_Enum(m, TRUE, &e), S_OK);
        check("  no-parts", !e);
    }
    IMoniker *r = NULL;
    result("  reduce", IMoniker_Reduce(m, ctx, MKRREDUCE_ALL, NULL, &r), MK_S_REDUCED_TO_SELF);
    check("  self", r == m);
    if (r) IMoniker_Release(r);
    IMoniker_Release(m);
}

DEFINE_GUID(class_file, 0x303, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_item, 0x304, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_anti, 0x305, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_pointer, 0x306, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_composite, 0x309, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_class, 0x31a, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_objref, 0x327, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);

static IMoniker *class_moniker(void) {
    IMoniker *m = NULL;
    CreateClassMoniker(&class_thing, &m);
    return m;
}
static IMoniker *three(void) { return plus(plus(file(L"c:\\files\\ledger.bin"), item(L"sheet")), item(L"row")); }

static void names(void) {
    named("file-name", file(L"C:\\Files\\Ledger.bin"), L"C:\\Files\\Ledger.bin");
    named("item-name", item(L"sheet"), L"!sheet");
    named("anti-name", anti(), L"\\..");
    named("class-name", class_moniker(), L"clsid:7B1F0C55-0014-4A6E-9C01-0123456789AB:");
    named("composite-name", three(), L"c:\\files\\ledger.bin!sheet!row");
    IMoniker *m;
    LPOLESTR s;
    Thing *t;
    result("pointer", CreatePointerMoniker((IUnknown *)&(t = new_thing())->file, &m), S_OK);
    IPersistFile_Release(&t->file);
    result("pointer-name", IMoniker_GetDisplayName(m, ctx, NULL, &s), E_NOTIMPL);
    IMoniker_Release(m);
    check("pointer-released", things == 0);
    m = (IMoniker *)-1;
    result("no-path", CreateFileMoniker(NULL, &m), E_INVALIDARG);
    check("no-path-null", !m);
    result("no-out", CreateFileMoniker(L"a", NULL), E_INVALIDARG);
    kind("is-file", file(L"a"), MKSYS_FILEMONIKER, &class_file);
    kind("is-item", item(L"a"), MKSYS_ITEMMONIKER, &class_item);
    kind("is-anti", anti(), MKSYS_ANTIMONIKER, &class_anti);
    CreatePointerMoniker(NULL, &m);
    kind("is-pointer", m, MKSYS_POINTERMONIKER, &class_pointer);
    kind("is-class", class_moniker(), MKSYS_CLASSMONIKER, &class_class);
    kind("is-composite", three(), MKSYS_GENERICCOMPOSITE, &class_composite);
}

static void composing(void) {
    named("file+file", plus(file(L"c:\\files"), file(L"old\\a.bin")), L"c:\\files\\old\\a.bin");
    named("file+up", plus(file(L"c:\\files\\new"), file(L"..\\old")), L"c:\\files\\old");
    IMoniker *a = file(L"c:\\a"), *b = file(L"d:\\b"), *m = (IMoniker *)-1;
    result("two-absolute", IMoniker_ComposeWith(a, b, FALSE, &m), MK_E_SYNTAX);
    check("two-absolute-null", !m);
    result("generic-absolute", CreateGenericComposite(a, b, &m), MK_E_SYNTAX);
    IMoniker_Release(b);
    result("first-only", CreateGenericComposite(a, NULL, &m), S_OK);
    check("first-itself", m == a);
    IMoniker_Release(m);
    result("neither", CreateGenericComposite(NULL, NULL, &m), S_OK);
    check("nothing", !m);
    IMoniker_Release(a);
    named("file+anti", plus(file(L"c:\\a"), anti()), NULL);
    named("item+anti", plus(item(L"a"), anti()), NULL);
    named("anti+item", plus(anti(), item(L"a")), L"\\..!a");
    named("anti+anti", plus(anti(), anti()), L"\\..\\..");
    named("composite+anti", plus(three(), anti()), L"c:\\files\\ledger.bin!sheet");
    named("composite+inverse", plus(three(), plus(plus(anti(), anti()), item(L"sum"))), L"c:\\files\\ledger.bin!sum");
    named("file+anti+file", plus(file(L"c:\\a"), plus(anti(), file(L"b"))), L"b");
    result("simple-file", only_simple(file(L"a"), file(L"b")), S_OK);
    result("simple-item", only_simple(item(L"a"), item(L"b")), MK_E_NEEDGENERIC);
    result("simple-anti", only_simple(anti(), item(L"b")), MK_E_NEEDGENERIC);
    result("simple-composite", only_simple(three(), item(L"b")), MK_E_NEEDGENERIC);
    result("simple-removed", only_simple(item(L"a"), anti()), S_OK);

    m = three();
    IEnumMoniker *e;
    IMoniker *part[4] = {0};
    ULONG got = 9;
    result("enum", IMoniker_Enum(m, TRUE, &e), S_OK);
    result("enum-next", IEnumMoniker_Next(e, 4, part, &got), S_FALSE);
    check("enum-count", got == 3);
    named("part-0", part[0], L"c:\\files\\ledger.bin");
    named("part-1", part[1], L"!sheet");
    named("part-2", part[2], L"!row");
    IEnumMoniker_Release(e);
    result("enum-back", IMoniker_Enum(m, FALSE, &e), S_OK);
    result("back-next", IEnumMoniker_Next(e, 1, part, NULL), S_OK);
    named("last-first", part[0], L"!row");
    IEnumMoniker_Release(e);
    result("inverse", IMoniker_Inverse(m, &a), S_OK);
    named("inverse-name", a, L"\\..\\..\\..");
    IMoniker_Release(m);
    m = anti();
    a = (IMoniker *)-1;
    result("no-inverse", IMoniker_Inverse(m, &a), MK_E_NOINVERSE);
    check("no-inverse-null", !a);
    IMoniker_Release(m);
}

static HRESULT equal(IMoniker *a, IMoniker *b) {
    DWORD h = 0, i = 1;
    HRESULT r = IMoniker_IsEqual(a, b);
    IMoniker_Hash(a, &h);
    IMoniker_Hash(b, &i);
    if (r == S_OK && h != i) r = E_FAIL;
    IMoniker_Release(a);
    IMoniker_Release(b);
    return r;
}

static void comparing(void) {
    result("equal-file", equal(file(L"C:\\Files\\A"), file(L"c:\\files\\a")), S_OK);
    result("unequal-file", equal(file(L"a"), file(L"b")), S_FALSE);
    result("equal-item", equal(item(L"Sheet"), item(L"sheet")), S_OK);
    result("file-and-item", equal(file(L"a"), item(L"a")), S_FALSE);
    result("equal-composite", equal(three(), three()), S_OK);
    result("equal-class", equal(class_moniker(), class_moniker()), S_OK);
    result("equal-anti", equal(anti(), anti()), S_OK);

    prefix("prefix-files", file(L"c:\\a\\b\\c.txt"), file(L"c:\\a\\d\\e.txt"), S_OK, L"c:\\a");
    prefix("prefix-same", file(L"c:\\a"), file(L"C:\\A"), MK_S_US, L"c:\\a");
    prefix("prefix-me", file(L"c:\\a"), file(L"c:\\a\\b"), MK_S_ME, L"c:\\a");
    prefix("prefix-him", file(L"c:\\a\\b"), file(L"c:\\a"), MK_S_HIM, L"c:\\a");
    prefix("prefix-none", file(L"c:\\a"), file(L"d:\\a"), MK_E_NOPREFIX, NULL);
    prefix("prefix-share", file(L"\\\\srv\\one\\a"), file(L"\\\\srv\\two\\a"), MK_E_NOPREFIX, NULL);
    prefix("prefix-composite", three(), plus(plus(file(L"c:\\files\\ledger.bin"), item(L"sheet")), item(L"cell")), S_OK,
           L"c:\\files\\ledger.bin!sheet");
    prefix("prefix-of-composite", file(L"c:\\files\\ledger.bin"), three(), MK_S_ME, L"c:\\files\\ledger.bin");
    prefix("prefix-items", item(L"a"), item(L"b"), MK_E_NOPREFIX, NULL);
    prefix("prefix-anti", anti(), anti(), MK_S_US, L"\\..");

    relative("relative-files", file(L"c:\\work\\docs\\report.doc"), file(L"c:\\work\\art\\picture.bmp"), S_OK,
             L"..\\..\\art\\picture.bmp");
    relative("relative-drives", file(L"c:\\a"), file(L"d:\\b"), MK_S_HIM, L"d:\\b");
    relative("relative-items", item(L"a"), item(L"b"), MK_E_NOTBINDABLE, NULL);
    relative("relative-anti", anti(), item(L"b"), MK_S_HIM, L"!b");
    relative("relative-composite", three(), plus(plus(file(L"c:\\files\\ledger.bin"), item(L"sheet")), item(L"cell")),
             S_OK, L"\\..!cell");
    // What it gives leads from the one to the other.
    IMoniker *a = three(), *b = plus(file(L"c:\\files\\old\\b.bin"), item(L"x")), *r = NULL;
    result("relative-to-other-file", IMoniker_RelativePathTo(a, b, &r), S_OK);
    if (r) named("relative-composed", plus(a, r), L"c:\\files\\old\\b.bin!x");
    IMoniker_Release(b);
    a = file(L"c:\\a");
    b = file(L"c:\\b");
    result("reserved", MonikerRelativePathTo(a, b, &r, FALSE), E_INVALIDARG);
    result("function-relative", MonikerRelativePathTo(a, b, &r, TRUE), S_OK);
    named("function-relative-name", r, L"..\\b");
    result("function-prefix", MonikerCommonPrefixWith(a, b, &r), S_OK);
    named("function-prefix-name", r, L"c:");
    IMoniker_Release(a);
    IMoniker_Release(b);
}

static void streams(void) {
    streamed("stream-file", file(L"c:\\files\\ledger.bin"));
    streamed("stream-up", file(L"..\\..\\ledger \x416.bin"));
    streamed("stream-item", item(L"sheet \xe9"));
    streamed("stream-anti", anti());
    streamed("stream-class", class_moniker());
    streamed("stream-composite", three());
    IMoniker *m;
    IStream *s;
    CreatePointerMoniker(NULL, &m);
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    check("pointer-not-saved", FAILED(OleSaveToStream((IPersistStream *)m, s)));
    IMoniker_Release(m);
    result("save-nothing", OleSaveToStream(NULL, s), OLE_E_BLANK);
    IStream_Release(s);
    // A null class is nothing.
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    WriteClassStm(s, &zero_guid);
    LARGE_INTEGER zero = {{0}};
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    m = (IMoniker *)-1;
    result("null-class", OleLoadFromStream(s, &IID_IMoniker, (void **)&m), S_OK);
    check("null-class-null", !m);
    IStream_Release(s);
    // The class objects, though no registry has them.
    result("create-instance", CoCreateInstance(&class_file, NULL, CLSCTX_INPROC_SERVER, &IID_IMoniker, (void **)&m), S_OK);
    named("empty-file", m, L"");
    IClassFactory *f;
    result("class-object", CoGetClassObject(&class_item, CLSCTX_INPROC_SERVER, NULL, &IID_IClassFactory, (void **)&f), S_OK);
    result("no-aggregation", IClassFactory_CreateInstance(f, (IUnknown *)f, &IID_IUnknown, (void **)&m), CLASS_E_NOAGGREGATION);
    IClassFactory_Release(f);
}

static void rot_data(void) {
    BYTE a[512], b[512];
    ULONG n = 0, m = 0;
    IMoniker *x = file(L"c:\\Files\\a.txt"), *y = file(L"C:\\files\\A.TXT");
    IROTData *d;
    result("rot-data", IMoniker_QueryInterface(x, &IID_IROTData, (void **)&d), S_OK);
    result("comparison", IROTData_GetComparisonData(d, a, sizeof a, &n), S_OK);
    result("no-room", IROTData_GetComparisonData(d, a, 4, &m), E_OUTOFMEMORY);
    IROTData_Release(d);
    IMoniker_QueryInterface(y, &IID_IROTData, (void **)&d);
    IROTData_GetComparisonData(d, b, sizeof b, &m);
    check("same-data", n == m && n > 16 && !memcmp(a, b, n));
    IROTData_Release(d);
    IMoniker_Release(x);
    IMoniker_Release(y);
}

/// Two items whose delimiter and name make the same text are not the same
/// moniker, and the table must not take the one for the other.
static void item_data(void) {
    BYTE a[128] = {0}, b[128] = {0};
    ULONG n = 0, m = 0;
    IMoniker *x = NULL, *y = NULL;
    IROTData *d;
    CreateItemMoniker(L"!", L"ab", &x);
    CreateItemMoniker(L"!a", L"b", &y);
    IMoniker_QueryInterface(x, &IID_IROTData, (void **)&d);
    result("item-data", IROTData_GetComparisonData(d, a, sizeof a, &n), S_OK);
    IROTData_Release(d);
    IMoniker_QueryInterface(y, &IID_IROTData, (void **)&d);
    result("item-data-other", IROTData_GetComparisonData(d, b, sizeof b, &m), S_OK);
    IROTData_Release(d);
    check("item-data-differs", n != m || memcmp(a, b, n));
    IMoniker_Release(x);
    IMoniker_Release(y);
}

/// An anti-moniker of `count` in a stream.
static HRESULT load_anti(DWORD count) {
    IStream *s;
    IMoniker *m = NULL;
    LARGE_INTEGER zero = {{0}};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    WriteClassStm(s, &class_anti);
    IStream_Write(s, &count, sizeof count, NULL);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    HRESULT r = OleLoadFromStream(s, &IID_IMoniker, (void **)&m);
    if (m) IMoniker_Release(m);
    IStream_Release(s);
    return r;
}

// A moniker that is no system's: `Reduce` notes the name of what is to its
// left, and everything else is refused.
typedef struct {
    IMoniker m;
    LONG refs;
    int asked;
    WCHAR left[2][80];
} Noter;
#define NOTER(p) CONTAINING_RECORD(p, Noter, m)
static HRESULT WINAPI n_query(IMoniker *p, REFIID iid, void **o) {
    *o = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IMoniker)) return E_NOINTERFACE;
    NOTER(p)->refs++;
    return *o = p, S_OK;
}
static ULONG WINAPI n_add(IMoniker *p) { return (ULONG)++NOTER(p)->refs; }
static ULONG WINAPI n_release(IMoniker *p) { return (ULONG)--NOTER(p)->refs; }
static HRESULT WINAPI n_system(IMoniker *p, DWORD *kind) { return (void)p, *kind = MKSYS_NONE, S_FALSE; }
static HRESULT WINAPI n_compose(IMoniker *p, IMoniker *r, BOOL only, IMoniker **o) {
    *o = NULL;
    return only ? MK_E_NEEDGENERIC : CreateGenericComposite(p, r, o);
}
static HRESULT WINAPI n_name(IMoniker *p, IBindCtx *b, IMoniker *left, LPOLESTR *o) {
    (void)p, (void)b, (void)left;
    *o = CoTaskMemAlloc(4);
    return wcscpy(*o, L"~"), S_OK;
}
static HRESULT WINAPI n_reduce(IMoniker *p, IBindCtx *b, DWORD how, IMoniker **left, IMoniker **o) {
    Noter *n = NOTER(p);
    LPOLESTR s = NULL;
    (void)how;
    if (n->asked < 2 && left && *left && IMoniker_GetDisplayName(*left, b, NULL, &s) == S_OK)
        lstrcpynW(n->left[n->asked], s, 80);
    CoTaskMemFree(s);
    n->asked++;
    n_add(p);
    return *o = p, MK_S_REDUCED_TO_SELF;
}

static void reducing(void) {
    IMonikerVtbl vt;
    memset(&vt, 0, sizeof vt);
    vt.QueryInterface = n_query, vt.AddRef = n_add, vt.Release = n_release;
    vt.Reduce = n_reduce, vt.ComposeWith = n_compose, vt.GetDisplayName = n_name, vt.IsSystemMoniker = n_system;
    Noter n = {{&vt}, 1, 0, {{0}}};
    IMoniker *all = NULL, *half = NULL, *r = NULL;
    n_add(&n.m), n_add(&n.m);
    half = plus(file(L"c:\\a"), &n.m);
    half = plus(half, item(L"x"));
    all = plus(half, &n.m);
    result("reduce-twice", IMoniker_Reduce(all, ctx, MKRREDUCE_ALL, NULL, &r), MK_S_REDUCED_TO_SELF);
    check("reduce-left-first", n.asked == 2 && !wcscmp(n.left[0], L"c:\\a"));
    check("reduce-left-again", !wcscmp(n.left[1], L"c:\\a~!x"));
    if (r) IMoniker_Release(r);
    IMoniker_Release(all);
    check("reduce-released", n.refs == 1);
}

static void binding(void) {
    IUnknown *u = NULL;
    IMoniker *m, *left;
    Thing *t = new_thing();
    result("pointer-to-thing", CreatePointerMoniker((IUnknown *)&t->file, &left), S_OK);
    result("bind-pointer", BindMoniker(left, 0, &IID_IOleItemContainer, (void **)&u), S_OK);
    check("bound-thing", (void *)u == (void *)&t->items);
    IUnknown_Release(u);
    result("bind-option", BindMoniker(left, 1, &IID_IUnknown, (void **)&u), E_INVALIDARG);
    check("bind-option-null", !u);

    m = item(L"self");
    result("lone-item", BindMoniker(m, 0, &IID_IUnknown, (void **)&u), E_INVALIDARG);
    result("lone-storage", IMoniker_BindToStorage(m, ctx, NULL, &IID_IStorage, (void **)&u), E_INVALIDARG);
    result("item-with-left", IMoniker_BindToObject(m, ctx, left, &IID_IPersistFile, (void **)&u), S_OK);
    check("item-object", (void *)u == (void *)&t->file);
    check("item-name", !wcscmp(t->asked, L"self"));
    IUnknown_Release(u);
    result("item-running", IMoniker_IsRunning(m, ctx, left, NULL), S_OK);
    m = plus(left, m);
    result("bind-composite", BindMoniker(m, 0, &IID_IPersistFile, (void **)&u), S_OK);
    IUnknown_Release(u);
    IMoniker_Release(m);

    CreatePointerMoniker((IUnknown *)&t->file, &left);
    m = plus(left, item(L"missing"));
    result("missing-item", BindMoniker(m, 0, &IID_IUnknown, (void **)&u), MK_E_NOOBJECT);
    check("missing-null", !u);
    IMoniker_Release(m);

    // The rest of a name is the object's to parse.
    ULONG eaten = 9;
    CreatePointerMoniker((IUnknown *)&t->file, &left);
    result("parse", IMoniker_ParseDisplayName(left, ctx, NULL, (LPOLESTR)L"!abc", &eaten, &m), S_OK);
    check("parse-eaten", eaten == 4);
    named("parse-name", m, L"!abc");
    IMoniker_Release(left);
    m = anti();
    result("bind-anti", BindMoniker(m, 0, &IID_IUnknown, (void **)&u), E_NOTIMPL);
    IMoniker_Release(m);

    // An OBJREF moniker finds the object while it lives.
    result("objref", CreateObjrefMoniker((IUnknown *)&t->file, &m), S_OK);
    result("bind-objref", BindMoniker(m, 0, &IID_IPersistFile, (void **)&u), S_OK);
    check("objref-object", (void *)u == (void *)&t->file);
    IUnknown_Release(u);
    result("objref-running", IMoniker_IsRunning(m, ctx, NULL, NULL), S_OK);
    LPOLESTR s = NULL;
    result("objref-name", IMoniker_GetDisplayName(m, ctx, NULL, &s), S_OK);
    check("objref-prefix", s && !_wcsnicmp(s, L"objref:", 7));
    result("objref-get", CoGetObject(s, NULL, &IID_IPersistFile, (void **)&u), S_OK);
    check("objref-got", (void *)u == (void *)&t->file);
    IUnknown_Release(u);
    CoTaskMemFree(s);
    IMoniker_AddRef(m);
    kind("is-objref", m, MKSYS_OBJREFMONIKER, &class_objref);
    CoDisconnectObject((IUnknown *)&t->file, 0);
    result("objref-gone", BindMoniker(m, 0, &IID_IUnknown, (void **)&u), E_UNEXPECTED);
    result("objref-stopped", IMoniker_IsRunning(m, ctx, NULL, NULL), S_FALSE);
    IMoniker_Release(m);
    IPersistFile_Release(&t->file);
    check("things-released", things == 0);
}

int main(void) {
    CoInitialize(NULL);
    result("bind-ctx", CreateBindCtx(0, &ctx), S_OK);
    names();
    composing();
    comparing();
    streams();
    rot_data();
    item_data();
    result("anti-most", load_anti(1048576), S_OK);
    check("anti-too-many", FAILED(load_anti(1048577)) && FAILED(load_anti(0xffffffff)));
    reducing();
    binding();
    IBindCtx_Release(ctx);
    CoUninitialize();
    return finish();
}
