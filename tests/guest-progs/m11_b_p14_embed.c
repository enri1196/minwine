// level: crt
// link: ole32 user32 gdi32 uuid
//
// M11, `m11_b_p14_embed` (P14, D1319): the default handler, objects made
// new, from files and from data, static pictures, and loading and saving
// them. Self-checking: each value is Microsoft Learn's or the SDK headers',
// or a rule the decision marks as inferred, checked as minwine's own.
//
// Native run r1 (51923981536, D1403) confirms the handler and that a class
// nobody registered is refused. It ended in `creating`: OleCreate refused the
// class, which had a key and no server or handler in it, and the program went
// on without an object. Native run r2 (52106714478, D1419) confirms the rest,
// but for the lines marked "minwine's own": Windows makes a package of a file
// whose class has no server (it has a packager), and ended the program at the
// static picture that it does not make, so what follows that is not
// confirmed, and neither is what comes of a data object that lists its
// formats itself.
#include "m11_b_p14_source.h"
#include "m11_b_p14_thing.h"

// `CLSID_StaticDib`, which the headers do not have.
DEFINE_GUID(class_dib, 0x316, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);

#define SOURCE_KEY L"CLSID\\{7B1F0C55-0014-4A6E-9C02-0123456789AB}"
#define THING_KEY L"CLSID\\{7B1F0C55-0014-4A6E-9C01-0123456789AB}"

static void put(const WCHAR *key, const WCHAR *value) {
    WCHAR path[200] = L"Software\\Classes\\";
    HKEY k;
    wcscat(path, key);
    if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, 0, KEY_WRITE, NULL, &k, NULL))
        return;
    RegSetValueExW(k, NULL, 0, REG_SZ, (const BYTE *)value, (DWORD)(2 * wcslen(value) + 2));
    RegCloseKey(k);
}
static void drop_key(const WCHAR *key) {
    WCHAR path[200] = L"Software\\Classes\\";
    wcscat(path, key);
    RegDeleteTreeW(HKEY_CURRENT_USER, path);
    // `OleSetAutoConvert` may have made it for the machine.
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, path);
    // The other width's program had it in a view of its own.
    HKEY k;
    static const REGSAM views[2] = {KEY_WOW64_64KEY, KEY_WOW64_32KEY};
    for (int i = 0; i < 2; i++) {
        if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\CLSID", 0, KEY_ALL_ACCESS | views[i], &k)) continue;
        if (!_wcsnicmp(key, L"CLSID\\", 6)) RegDeleteTreeW(k, key + 6);
        RegCloseKey(k);
    }
}

/// The class of the object in `s`.
static CLSID class_in(IStorage *s) {
    CLSID c = zero_guid;
    ReadClassStg(s, &c);
    return c;
}

static int bitmap_in(IOleObject *o) {
    IDataObject *d = NULL;
    IOleObject_QueryInterface(o, &IID_IDataObject, (void **)&d);
    int c = d ? colour_in(d) : -2;
    if (d)
        DROP(d);
    return c;
}

/// Put a picture in the object's cache.
static HRESULT paint(IOleObject *o, BYTE colour) {
    IOleCache *c = NULL;
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    Picture p = picture_of(colour);
    STGMEDIUM m = {TYMED_HGLOBAL, {.hGlobal = block_of(&p, sizeof p)}, NULL};
    HRESULT hr = IOleObject_QueryInterface(o, &IID_IOleCache, (void **)&c);
    if (SUCCEEDED(hr)) {
        IOleCache_Cache(c, &f, 0, NULL);
        hr = IOleCache_SetData(c, &f, &m, TRUE);
        DROP(c);
    }
    return hr;
}

/// The outer object of an aggregated handler.
typedef struct {
    IUnknown unk;
    LONG refs;
    IUnknown *inner;
} outer_t;
static HRESULT WINAPI outer_qi(IUnknown *u, REFIID iid, void **out) {
    outer_t *o = (outer_t *)u;
    if (!IsEqualIID(iid, &IID_IUnknown))
        return IUnknown_QueryInterface(o->inner, iid, out);
    o->refs++;
    return *out = u, S_OK;
}
static ULONG WINAPI outer_add(IUnknown *u) { return ++((outer_t *)u)->refs; }
static ULONG WINAPI outer_release(IUnknown *u) { return --((outer_t *)u)->refs; }
static IUnknownVtbl outer_vt = {outer_qi, outer_add, outer_release};

static void handler(void) {
    IOleObject *o = NULL;
    IRunnableObject *run = NULL;
    IOleClientSite *back = NULL;
    IMoniker *m = NULL, *named = NULL;
    IEnumOLEVERB *verbs = NULL;
    IDataObject *d = NULL;
    LPOLESTR text = NULL;
    site_t site = new_site();
    ear_t e = new_ear();
    CLSID c;
    DWORD status = 0, n = 0;
    IStorage *server = memory_storage();
    IOleObject *made = NULL;
    SIZEL size = {5, 5};
    RECT r = {0, 0, 4, 4};
    CreateItemMoniker(L"!", L"document", &named);
    site.moniker = named;
    result("handler", OleCreateDefaultHandler(&class_source, NULL, &IID_IOleObject, (void **)&o), S_OK);
    result("handler interface", OleCreateDefaultHandler(&class_source, NULL, &IID_IStream, (void **)&run), E_NOINTERFACE);
    check("handler stops", !OleIsRunning(o) && !OleIsRunning(NULL));
    result("run without server", OleRun((IUnknown *)o), REGDB_E_CLASSNOTREG);
    result("verb without server", IOleObject_DoVerb(o, OLEIVERB_PRIMARY, NULL, &site.site, 0, NULL, &r), REGDB_E_CLASSNOTREG);
    result("update without server", IOleObject_Update(o), REGDB_E_CLASSNOTREG);
    result("size without server", IOleObject_SetExtent(o, DVASPECT_CONTENT, &size), OLE_E_NOTRUNNING);
    LOGPALETTE one = {0x300, 1, {{1, 2, 3, 0}}};
    result("no colours", IOleObject_SetColorScheme(o, NULL), E_INVALIDARG);
    result("colours without server (inferred)", IOleObject_SetColorScheme(o, &one), OLE_E_NOTRUNNING);
    result("data without server", IOleObject_InitFromData(o, NULL, FALSE, 0), OLE_E_NOTRUNNING);
    result("clipboard without server", IOleObject_GetClipboardData(o, 0, &d), OLE_E_NOTRUNNING);
    result("no size", IOleObject_GetExtent(o, DVASPECT_CONTENT, &size), OLE_E_BLANK);
    result("close", IOleObject_Close(o, OLECLOSE_NOSAVE), S_OK);
    IOleObject_QueryInterface(o, &IID_IRunnableObject, (void **)&run);
    result("running class", IRunnableObject_GetRunningClass(run, &c), S_OK);
    check("running class is its own", IsEqualCLSID(&c, &class_source));
    DROP(run);
    result("lock what stops", OleLockRunning((IUnknown *)o, TRUE, FALSE), S_OK);
    result("contained", OleSetContainedObject((IUnknown *)o, TRUE), S_OK);
    result("visible", OleNoteObjectVisible((IUnknown *)o, TRUE), E_UNEXPECTED);
    result("hidden", OleNoteObjectVisible((IUnknown *)o, FALSE), E_UNEXPECTED);
    result("moniker without a site", IOleObject_GetMoniker(o, OLEGETMONIKER_ONLYIFTHERE, OLEWHICHMK_CONTAINER, &m), E_FAIL);

    result("site", IOleObject_SetClientSite(o, &site.site), S_OK);
    result("site back", IOleObject_GetClientSite(o, &back), S_OK);
    check("site is ours", back == &site.site && site.refs == 3);
    DROP(back);
    result("names", IOleObject_SetHostNames(o, L"P14", L"document"), S_OK);
    result("moniker by the site", IOleObject_GetMoniker(o, OLEGETMONIKER_ONLYIFTHERE, OLEWHICHMK_CONTAINER, &m), S_OK);
    check("the document's", m == named);
    DROP(m);
    result("sink", IOleObject_Advise(o, &e.sink, &n), S_OK);
    result("whole moniker", IOleObject_SetMoniker(o, OLEWHICHMK_OBJFULL, named), S_OK);
    check("sink not told of the name", !e.renames);
    result("unsink", IOleObject_Unadvise(o, n), S_OK);

    // The registry's answers.
    result("class", IOleObject_GetUserClassID(o, &c), S_OK);
    check("class is its own", IsEqualCLSID(&c, &class_source));
    result("unknown type", IOleObject_GetUserType(o, USERCLASSTYPE_FULL, &text), S_OK);
    // Not Learn's "Unknown Object".
    check("unknown type's name", text && !wcscmp(text, L"Unknown"));
    CoTaskMemFree(text);
    result("unknown verbs", IOleObject_EnumVerbs(o, &verbs), REGDB_E_CLASSNOTREG);
    result("unknown status", IOleObject_GetMiscStatus(o, DVASPECT_CONTENT, &status), REGDB_E_CLASSNOTREG);
    put(SOURCE_KEY, L"P14 source");
    put(SOURCE_KEY L"\\Verb\\0", L"&Edit,0,2");
    put(SOURCE_KEY L"\\MiscStatus", L"32");
    put(SOURCE_KEY L"\\DataFormats\\GetSet\\0", L"8,1,1,1");
    IOleObject_GetUserType(o, USERCLASSTYPE_FULL, &text);
    check("type", text && !wcscmp(text, L"P14 source"));
    CoTaskMemFree(text);
    OLEVERB v;
    result("verbs", IOleObject_EnumVerbs(o, &verbs), S_OK);
    check("verb", IEnumOLEVERB_Next(verbs, 1, &v, NULL) == S_OK && !wcscmp(v.lpszVerbName, L"&Edit"));
    CoTaskMemFree(v.lpszVerbName);
    DROP(verbs);
    IOleObject_GetMiscStatus(o, DVASPECT_CONTENT, &status);
    check("status", status == OLEMISC_CANLINKBYOLE1);

    result("a key is no server", OleCreate(&class_source, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, server, (void **)&made), REGDB_E_CLASSNOTREG);
    DROP(server);
    // The default handler, by its name: Learn's value for a class without one
    // of its own.
    put(SOURCE_KEY L"\\InprocHandler32", L"ole32.dll");

    // Its data: what is cached, and no more.
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    IEnumFORMATETC *l = NULL;
    IOleObject_QueryInterface(o, &IID_IDataObject, (void **)&d);
    STGMEDIUM med;
    result("no data", IDataObject_GetData(d, &f, &med), OLE_E_NOTRUNNING);
    result("no query", IDataObject_QueryGetData(d, &f), OLE_E_NOTRUNNING);
    result("no setting", IDataObject_SetData(d, &f, &med, FALSE), OLE_E_NOTRUNNING);
    result("formats", IDataObject_EnumFormatEtc(d, DATADIR_GET, &l), S_OK);
    check("format", IEnumFORMATETC_Next(l, 1, &f, NULL) == S_OK && f.cfFormat == CF_DIB);
    DROP(l);
    f = etc(CF_DIB, TYMED_HGLOBAL);
    result("data sink", IDataObject_DAdvise(d, &f, ADVF_PRIMEFIRST, &e.sink, &n), S_OK);
    check("data sink waits", n && e.changes == 0);
    result("data unsink", IDataObject_DUnadvise(d, n), S_OK);
    result("data unsink again", IDataObject_DUnadvise(d, n), OLE_E_NOCONNECTION);
    DROP(d);
    result("paint", paint(o, 60), S_OK);
    check("painted", bitmap_in(o) == 60);
    result("size of the picture", IOleObject_GetExtent(o, DVASPECT_CONTENT, &size), S_OK);
    check("size of the picture is not nothing", size.cx > 0 && size.cy > 0);
    check("handler gone", IOleObject_Release(o) == 0 && site.refs == 1 && e.refs == 1);

    outer_t out = {{&outer_vt}, 1, NULL};
    IViewObject *view = NULL;
    result("part of another by an interface", OleCreateDefaultHandler(&class_source, &out.unk, &IID_IOleObject, (void **)&o), E_INVALIDARG);
    result("part of another", OleCreateDefaultHandler(&class_source, &out.unk, &IID_IUnknown, (void **)&out.inner), S_OK);
    result("part's object", IUnknown_QueryInterface(&out.unk, &IID_IOleObject, (void **)&o), S_OK);
    result("part's view", IOleObject_QueryInterface(o, &IID_IViewObject, (void **)&view), S_OK);
    check("references are the outer's", out.refs == 3);
    IUnknown *id = NULL;
    IViewObject_QueryInterface(view, &IID_IUnknown, (void **)&id);
    check("identity is the outer's", id == &out.unk);
    DROP(id);
    DROP(view);
    DROP(o);
    check("part gone", out.refs == 1 && IUnknown_Release(out.inner) == 0);
    DROP(named);
}

/// A sink whose code takes the program's last reference to the object that
/// tells it something, and takes the sink's connection away.
typedef struct {
    IAdviseSink sink;
    LONG refs;
    IOleObject *object;
    DWORD number;
    int told;
} Ender;
static HRESULT WINAPI ender_qi(IAdviseSink *i, REFIID iid, void **out) {
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IAdviseSink))
        return *out = NULL, E_NOINTERFACE;
    ((Ender *)i)->refs++;
    return *out = i, S_OK;
}
static ULONG WINAPI ender_add(IAdviseSink *i) { return (ULONG)++((Ender *)i)->refs; }
static ULONG WINAPI ender_release(IAdviseSink *i) { return (ULONG)--((Ender *)i)->refs; }
static void ender_end(IAdviseSink *i) {
    Ender *e = (Ender *)i;
    IOleObject *o = e->object;
    e->told++;
    e->object = NULL;
    if (o) {
        IOleObject_Unadvise(o, e->number);
        DROP(o);
    }
}
static void WINAPI ender_rename(IAdviseSink *i, IMoniker *m) { ender_end(i); }
static void WINAPI ender_view(IAdviseSink *i, DWORD a, LONG x) { ender_end(i); }
static void WINAPI ender_plain(IAdviseSink *i) {}
static void WINAPI ender_data(IAdviseSink *i, FORMATETC *f, STGMEDIUM *m) {}
static IAdviseSinkVtbl ender_vt = {ender_qi, ender_add, ender_release, ender_data, ender_view, ender_rename, ender_plain, ender_plain};

/// An object that goes while one of its own methods calls the program: the
/// view's sink, called by the cache inside the handler.
static void ending(void) {
    Ender e = {{&ender_vt}, 1, NULL, 0, 0};
    IOleCache *c = NULL;
    IViewObject *v = NULL;
    IOleObject *o = NULL;
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    Picture p = picture_of(5);
    STGMEDIUM s = {TYMED_HGLOBAL, {.hGlobal = block_of(&p, sizeof p)}, NULL};
    OleCreateDefaultHandler(&class_source, NULL, &IID_IOleObject, (void **)&o);
    IOleObject_QueryInterface(o, &IID_IOleCache, (void **)&c);
    IOleObject_QueryInterface(o, &IID_IViewObject, (void **)&v);
    IViewObject_SetAdvise(v, DVASPECT_CONTENT, 0, &e.sink);
    DROP(v);
    IOleCache_Cache(c, &f, 0, NULL);
    // One reference is the cache interface's, which the sink gives back.
    DROP(o);
    IOleCache_QueryInterface(c, &IID_IOleObject, (void **)&e.object);
    // The object stays, through the sink's reference: `last` is no more than its address.
    IOleCache *last = c;
    DROP(c);
    result("painted for the last time", IOleCache_SetData(last, &f, &s, FALSE), S_OK);
    check("the view's sink ended it", e.told == 1 && !e.object && e.refs == 1);
    ReleaseStgMedium(&s);
}

/// New objects of a class nobody registered: refused, and the storage stays
/// as it was.
static void unregistered(void) {
    IOleObject *o = (IOleObject *)-1;
    IStorage *s = memory_storage();
    CLSID c;
    result("create of an unregistered class", OleCreate(&class_source, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, s, (void **)&o), REGDB_E_CLASSNOTREG);
    check("no object of it", !o);
    result("drawn, of an unregistered class", OleCreate(&class_source, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), REGDB_E_CLASSNOTREG);
    result("create for two of an unregistered class", OleCreateEx(&class_source, &IID_IOleObject, 0, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, s, (void **)&o), REGDB_E_CLASSNOTREG);
    c = class_in(s);
    IEnumSTATSTG *l = NULL;
    STATSTG st;
    IStorage_EnumElements(s, 0, NULL, 0, &l);
    check("its storage is empty", IsEqualCLSID(&c, &zero_guid) && IEnumSTATSTG_Next(l, 1, &st, NULL) == S_FALSE);
    DROP(l);
    DROP(s);
}

/// New objects, saved and loaded.
static void creating(void) {
    IOleObject *o = NULL;
    IPersistStorage *p = NULL;
    IStorage *s = memory_storage(), *t = memory_storage();
    site_t site = new_site();
    ear_t e = new_ear();
    CLSID c;
    LPOLESTR name = NULL;
    DWORD advf[2] = {ADVF_NODATA, 0}, numbers[2] = {0, 0};
    FORMATETC f[2] = {etc(CF_DIB, TYMED_HGLOBAL), etc(cf_text, TYMED_HGLOBAL)};
    result("create without storage", OleCreate(&class_source, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, NULL, (void **)&o), E_INVALIDARG);
    result("create without format", OleCreate(&class_source, &IID_IOleObject, OLERENDER_FORMAT, NULL, NULL, s, (void **)&o), E_INVALIDARG);
    result("create", OleCreate(&class_source, &IID_IOleObject, OLERENDER_NONE, NULL, &site.site, s, (void **)&o), S_OK);
    c = class_in(s);
    check("create notes the class", IsEqualCLSID(&c, &class_source) && site.refs == 2);
    result("create does not note the type", ReadFmtUserTypeStg(s, NULL, &name), STG_E_FILENOTFOUND);
    result("fill it", paint(o, 70), S_OK);
    put_stream(s, L"native", "what it holds", 14);
    IOleObject_QueryInterface(o, &IID_IPersistStorage, (void **)&p);
    result("save", OleSave(p, t, FALSE), S_OK);
    result("save completed", IPersistStorage_SaveCompleted(p, t), S_OK);
    c = class_in(t);
    check("save copies all", IsEqualCLSID(&c, &class_source) && stream_size(t, L"native") == 14 &&
                                 stream_size(t, L"\1Ole") >= 20 && stream_size(t, L"\2OlePres000") > 76);
    result("save clean", IPersistStorage_IsDirty(p), S_FALSE);
    paint(o, 71);
    IStorage *copy = memory_storage();
    result("save a copy", OleSave(p, copy, FALSE), S_OK);
    result("a copy completed", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    // Unlike the cache by itself.
    result("a copy leaves it clean", IPersistStorage_IsDirty(p), S_FALSE);
    result("completed without a save", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    DROP(copy);
    paint(o, 70);
    result("save again", OleSave(p, t, TRUE), S_OK);
    result("hands off", IPersistStorage_HandsOffStorage(p), S_OK);
    result("a save after it", IPersistStorage_Save(p, t, TRUE), E_INVALIDARG);
    result("completed without a storage", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    DROP(p);
    check("created gone", IOleObject_Release(o) == 0 && site.refs == 1);
    result("load", OleLoad(t, &IID_IOleObject, &site.site, (void **)&o), S_OK);
    check("load has the picture", bitmap_in(o) == 70 && site.refs == 2);
    DROP(o);

    IStorage *u = memory_storage();
    // What is to be cached is asked of the server, which must run.
    result("create for a sink", OleCreateEx(&class_source, &IID_IOleObject, 0, OLERENDER_FORMAT, 2, advf, f, &e.sink, numbers, NULL, u, (void **)&o), REGDB_E_CLASSNOTREG);
    check("no object without a server", !o);
    check("sinks let go", e.refs == 1);
    DROP(u);
    u = memory_storage();
    result("numbers without a sink", OleCreateEx(&class_source, &IID_IOleObject, 0, OLERENDER_FORMAT, 2, advf, f, NULL, numbers, NULL, u, (void **)&o), REGDB_E_CLASSNOTREG);
    result("left running", OleCreateEx(&class_source, &IID_IOleObject, OLECREATE_LEAVERUNNING, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, u, (void **)&o), S_OK);
    if (o) DROP(o);
    DROP(u);

    // A class that became another.
    result("no conversion", OleDoAutoConvert(t, &c), REGDB_E_KEYMISSING);
    check("no conversion's class", IsEqualCLSID(&c, &class_source));
    put(THING_KEY, L"P14 thing");
    result("ask for conversion", OleSetAutoConvert(&class_source, &class_thing), S_OK);
    result("conversion", OleDoAutoConvert(t, &c), S_OK);
    check("conversion's class", IsEqualCLSID(&c, &class_thing));
    c = class_in(t);
    check("conversion is noted", IsEqualCLSID(&c, &class_thing) && GetConvertStg(t) == S_OK);
    OleSetAutoConvert(&class_source, &zero_guid);
    DROP(s);
    DROP(t);
}

/// `OleCreateFromFile` and `OleCreateFromData`.
static void from(void) {
    IOleObject *o = NULL;
    IPersistFile *pf = NULL;
    IStorage *s = memory_storage(), *file = NULL;
    Source d;
    CLSID c;
    DWORD number;
    const WCHAR *none = temp_name(L"p14-none.p14thing"), *doc = temp_name(L"p14-doc.xyz"), *plain = temp_name(L"p14-plain.p14thing"), *odd = temp_name(L"p14-odd.p14none");
    result("from no file", OleCreateFromFile(&zero_guid, none, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, s, (void **)&o), STG_E_FILENOTFOUND);
    StgCreateDocfile(doc, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &file);
    WriteClassStg(file, &class_source);
    put_stream(file, L"native", "of the file", 12);
    DROP(file);
    result("from a document", OleCreateFromFile(&zero_guid, doc, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), S_OK);
    c = class_in(s);
    check("document's contents (minwine's own)", IsEqualCLSID(&c, &class_source) && stream_size(s, L"native") == 12);
    DROP(o);
    DROP(s);
    s = memory_storage();
    result("from a document for two", OleCreateFromFileEx(&zero_guid, doc, &IID_IOleObject, 0, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, s, (void **)&o), S_OK);
    check("document's contents again (minwine's own)", stream_size(s, L"native") == 12);
    DROP(o);
    DROP(s);

    FILE *fp = _wfopen(plain, L"wb");
    fputs("no compound file", fp);
    fclose(fp);
    fp = _wfopen(odd, L"wb");
    fputs("no class either", fp);
    fclose(fp);
    s = memory_storage();
    result("from a file without a class (minwine's own)", OleCreateFromFile(&zero_guid, odd, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, s, (void **)&o), OLE_E_CANT_BINDTOSOURCE);
    put(L".p14thing", L"P14.Thing");
    put(L"P14.Thing\\CLSID", L"{7B1F0C55-0014-4A6E-9C01-0123456789AB}");
    result("register", CoRegisterClassObject(&class_thing, (IUnknown *)&thing_factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &number), S_OK);
    result("from a server's file", OleCreateFromFile(&zero_guid, plain, &IID_IPersistFile, OLERENDER_NONE, NULL, NULL, s, (void **)&pf), S_OK);
    c = class_in(s);
    int is_ours = things == 1;
    check("server's object is loaded (minwine's own)", IsEqualCLSID(&c, &class_thing) && is_ours &&
                                           IsEqualCLSID(&CONTAINING_RECORD(pf, Thing, file)->storage_class, &class_thing));
    result("server's object runs", OleIsRunning((IOleObject *)pf), TRUE);
    result("no view to draw (minwine's own)", OleDraw((IUnknown *)pf, DVASPECT_CONTENT, NULL, NULL), DV_E_NOIVIEWOBJECT);
    DROP(pf);
    check("server's object gone", things == 0);
    CoRevokeClassObject(number);
    DROP(s);

    // Data whose formats are the class's in the registry: a CF_DIB, whatever
    // it gives.
    source_start(&d, 0, 50);
    s = memory_storage();
    result("the registry has a picture", OleQueryCreateFromData(&d.data), OLE_S_STATIC);
    result("made of nothing", OleCreateFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), OLE_E_STATIC);
    d.offers = DIB | EMBEDDED;
    result("the registry has no object", OleQueryCreateFromData(&d.data), OLE_S_STATIC);
    result("the registry has no link", OleQueryLinkFromData(&d.data), S_FALSE);
    result("no object is made", OleCreateFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), OLE_E_STATIC);
    d.offers = NAMED;
    d.file = doc;
    result("the registry has no file", OleQueryCreateFromData(&d.data), OLE_S_STATIC);
    result("nor one to link", OleQueryLinkFromData(&d.data), S_FALSE);
    result("no file is made", OleCreateFromDataEx(&d.data, &IID_IOleObject, 0, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, s, (void **)&o), OLE_E_STATIC);
    DROP(s);

    // Data that lists its formats: the clipboard's (Learn's; no run has shown
    // these).
    d.offers = 0;
    d.lists = 1;
    result("nothing to make", OleQueryCreateFromData(&d.data), S_FALSE);
    s = memory_storage();
    result("from nothing", OleCreateFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), DV_E_FORMATETC);
    d.offers = DIB;
    result("a picture to make", OleQueryCreateFromData(&d.data), OLE_S_STATIC);
    result("from a picture", OleCreateFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), OLE_E_STATIC);
    d.offers = DIB | EMBEDDED;
    result("an object to make", OleQueryCreateFromData(&d.data), S_OK);
    result("no link to make", OleQueryLinkFromData(&d.data), S_FALSE);
    result("from an object", OleCreateFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), S_OK);
    c = class_in(s);
    check("object's contents", IsEqualCLSID(&c, &class_source) && stream_size(s, L"native") == 14 && bitmap_in(o) == 50);
    DROP(o);
    DROP(s);
    d.offers = NAMED;
    d.file = doc;
    s = memory_storage();
    result("a file to make", OleQueryCreateFromData(&d.data), S_OK);
    result("a file to link", OleQueryLinkFromData(&d.data), S_OK);
    result("from a named file", OleCreateFromDataEx(&d.data, &IID_IOleObject, 0, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, s, (void **)&o), S_OK);
    check("named file's contents", stream_size(s, L"native") == 12);
    DROP(o);
    DROP(s);
    check("data let go", d.refs == 1);
    source_end(&d);
    DeleteFileW(doc);
    DeleteFileW(plain);
    DeleteFileW(odd);
}

/// Pictures that are objects.
static void pictures(void) {
    IOleObject *o = NULL;
    IPersistStorage *p = NULL;
    IDataObject *data = NULL;
    IStorage *s = memory_storage(), *t = memory_storage();
    Source d;
    CLSID c;
    DWORD status = 0;
    RECT r = {0, 0, 4, 4};
    source_start(&d, METAFILE, 20);
    result("static of a metafile", OleCreateStaticFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), DV_E_FORMATETC);
    // The first that it says to have counts, and is not given.
    d.offers = DIB | METAFILE;
    result("static of the first format", OleCreateStaticFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), DV_E_FORMATETC);
    // Not confirmed from here on.
    d.offers = DIB;
    result("static", OleCreateStaticFromData(&d.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), S_OK);
    result("static class", IOleObject_GetUserClassID(o, &c), S_OK);
    check("static class is the bitmap's", IsEqualCLSID(&c, &class_dib));
    result("static status", IOleObject_GetMiscStatus(o, DVASPECT_CONTENT, &status), S_OK);
    check("static status bits", status == (OLEMISC_STATIC | OLEMISC_CANTLINKINSIDE));
    result("static verb", IOleObject_DoVerb(o, 0, NULL, NULL, 0, NULL, &r), OLE_E_STATIC);
    check("static picture", bitmap_in(o) == 20);
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 4, 4, 1, 32, BI_RGB}};
    DWORD *bits = NULL;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, b);
    result("draw", OleDraw((IUnknown *)o, DVASPECT_CONTENT, dc, &r), S_OK);
    check("drawn", (bits[5] & 0xFFFFFF) == 0x141414);
    result("draw an icon", OleDraw((IUnknown *)o, DVASPECT_ICON, dc, &r), OLE_E_BLANK);
    SelectObject(dc, old);
    DeleteObject(b);
    DeleteDC(dc);
    IOleObject_QueryInterface(o, &IID_IPersistStorage, (void **)&p);
    result("static save", OleSave(p, t, FALSE), S_OK);
    // A file's header of 14 bytes, and the picture.
    check("static contents", stream_size(t, L"CONTENTS") == 14 + (int)sizeof(Picture) && stream_size(t, L"\2OlePres000") == -1);
    DROP(p);
    DROP(o);
    result("static load", OleLoad(t, &IID_IDataObject, NULL, (void **)&data), S_OK);
    check("static loaded", colour_in(data) == 20);
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    STGMEDIUM m = {TYMED_HGLOBAL, {.hGlobal = NULL}, NULL};
    result("static stays", IDataObject_SetData(data, &f, &m, FALSE), OLE_E_STATIC);
    DROP(data);
    put_stream(t, L"CONTENTS", "BMx", 3);
    // Damaged contents are seen when they are asked for (as run r2 has it of
    // other damaged contents, in m11_b_p14_metafile).
    result("damaged static", OleLoad(t, &IID_IDataObject, NULL, (void **)&data), S_OK);
    check("it has no data", data && FAILED(IDataObject_GetData(data, &f, &m)));
    DROP(data);
    DROP(s);
    s = memory_storage();
    d.offers = PIXELS;
    result("static of a bitmap", OleCreateStaticFromData(&d.data, &IID_IDataObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&data), S_OK);
    result("static of a bitmap is a picture", IDataObject_QueryGetData(data, &f), S_OK);
    DROP(data);
    DROP(s);
    DROP(t);
    source_end(&d);
}

int main(void) {
    OleInitialize(NULL);
    source_formats();
    drop_key(SOURCE_KEY);
    drop_key(THING_KEY);
    part("unregistered", unregistered);
    part("handler", handler);
    part("ending", ending);
    part("creating", creating);
    part("from", from);
    part("pictures", pictures);
    drop_key(SOURCE_KEY);
    drop_key(THING_KEY);
    drop_key(L".p14thing");
    drop_key(L"P14.Thing");
    OleUninitialize();
    return finish();
}
