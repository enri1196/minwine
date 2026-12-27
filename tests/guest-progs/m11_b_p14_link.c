// level: crt
// link: ole32 user32 gdi32 uuid
//
// M11, `m11_b_p14_link` (P14, D1319): linked objects, whose source is a
// running object of this program. Self-checking: each value is Microsoft
// Learn's or the SDK headers', or a rule the decision marks as inferred,
// checked as minwine's own.
//
// Native run r1 (51923981536, D1403) confirms the first part up to loading
// the link; it ended at IOleLink::SetSourceMoniker with a NULL for the class,
// which is a REFCLSID and Windows does not survive. The runner's temporary
// directory had a short name, so no name of a file is confirmed. A name that
// is given to a link while its source runs binds it. Native run r2
// (52106714478, D1419) had the long names and confirms the rest, but for the
// lines marked "minwine's own": Windows makes something that is no link of a
// file whose class nobody registered (it has a packager), so nothing that
// follows it in `creating` is confirmed.
#include "m11_b_p14_source.h"

// `CLSID_StdOleLink`, which the headers do not have.
DEFINE_GUID(class_link, 0x300, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);

/// The names of the document the links are in and of the source beside it.
static WCHAR doc_name[MAX_PATH], source_name[MAX_PATH], other_name[MAX_PATH];
static IMoniker *doc, *near_source;
static IRunningObjectTable *rot;

static DWORD announce(IUnknown *o, IMoniker *m) {
    DWORD n = 0;
    IRunningObjectTable_Register(rot, ROTFLAGS_REGISTRATIONKEEPSALIVE, o, m, &n);
    return n;
}

static int named(IOleLink *l, const WCHAR *want) {
    LPOLESTR s = NULL;
    if (!l) return 0;
    HRESULT hr = IOleLink_GetSourceDisplayName(l, &s);
    int same = SUCCEEDED(hr) && !lstrcmpiW(s, want);
    CoTaskMemFree(s);
    return same;
}

static int picture(IOleLink *l) {
    IDataObject *d = NULL;
    if (!l) return -2;
    IOleLink_QueryInterface(l, &IID_IDataObject, (void **)&d);
    int c = colour_in(d);
    DROP(d);
    return c;
}

static void link(void) {
    IOleLink *l = NULL;
    IOleObject *o = NULL;
    IMoniker *m = NULL;
    IUnknown *u = NULL;
    IBindCtx *pbc = NULL;
    IDataObject *d = NULL;
    IStorage *st = memory_storage(), *copy = memory_storage();
    IPersistStorage *p = NULL;
    site_t site = new_site();
    ear_t e = new_ear();
    Source s;
    CLSID c;
    DWORD options = 0, status = 0, n = 0, reg;
    LPOLESTR text = NULL;
    SIZEL size;
    RECT r = {0, 0, 4, 4};
    site.moniker = doc;
    source_start(&s, DIB, 40);
    result("make a link", OleCreateLink(near_source, &IID_IOleLink, OLERENDER_NONE, NULL, &site.site, st, (void **)&l), S_OK);
    IOleLink_QueryInterface(l, &IID_IOleObject, (void **)&o);
    ReadClassStg(st, &c);
    check("a link's class", IsEqualCLSID(&c, &class_link));
    result("options", IOleLink_GetUpdateOptions(l, &options), S_OK);
    check("automatic at first", options == OLEUPDATE_ALWAYS);
    result("bad options", IOleLink_SetUpdateOptions(l, 7), E_INVALIDARG);
    result("source", IOleLink_GetSourceMoniker(l, &m), S_OK);
    check("source is ours", IMoniker_IsEqual(m, near_source) == S_OK && named(l, source_name));
    DROP(m);
    check("not bound", !OleIsRunning(o));
    result("no bound source", IOleLink_GetBoundSource(l, &u), E_FAIL);
    result("not running", IOleLink_BindIfRunning(l), S_FALSE);
    result("nothing to unbind", IOleLink_UnbindSource(l), S_OK);
    result("update without source", IOleLink_Update(l, NULL), MK_E_CANTOPENFILE);
    result("verb without source", IOleObject_DoVerb(o, 0, NULL, &site.site, 0, NULL, &r), MK_E_CANTOPENFILE);
    result("status", IOleObject_GetMiscStatus(o, DVASPECT_CONTENT, &status), REGDB_E_CLASSNOTREG);
    check("status says link", status == (OLEMISC_ISLINKOBJECT | OLEMISC_CANTLINKINSIDE));
    result("size is the source's", IOleObject_SetExtent(o, DVASPECT_CONTENT, &size), E_FAIL);
    result("sink", IOleObject_Advise(o, &e.sink, &n), S_OK);

    IOleCache *cache = NULL;
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    IOleLink_QueryInterface(l, &IID_IOleCache, (void **)&cache);
    IOleCache_Cache(cache, &f, 0, NULL);
    DROP(cache);
    IOleLink_QueryInterface(l, &IID_IDataObject, (void **)&d);
    result("data sink", IDataObject_DAdvise(d, &f, 0, &e.sink, &n), S_OK);

    // The source runs.
    reg = announce((IUnknown *)&s.data, near_source);
    result("bind if running", IOleLink_BindIfRunning(l), S_OK);
    check("bound", OleIsRunning(o));
    // One of these is another number on Windows.
    observe("the container's locks", (unsigned long)site.locks);
    observe("the source's data connections", (unsigned long)s.advised);
    result("bound source", IOleLink_GetBoundSource(l, &u), S_OK);
    check("bound source is ours", u == (IUnknown *)&s.data);
    DROP(u);
    result("source's class", IOleObject_GetUserClassID(o, &c), S_OK);
    check("source's class is ours", IsEqualCLSID(&c, &class_source));
    check("caches are filled", picture(l) == 40);
    recolour(&s, 60);
    check("a change arrives", picture(l) == 60 && e.changes == 1 && e.colour == 60);
    result("verb", IOleObject_DoVerb(o, OLEIVERB_SHOW, NULL, &site.site, 0, NULL, &r), S_OK);
    check("verb goes to the source", s.verbs == 1 && s.last_verb == OLEIVERB_SHOW);
    result("size", IOleObject_GetExtent(o, DVASPECT_CONTENT, &size), S_OK);
    check("size is the source's now", size.cx == 1234 && size.cy == 567);
    result("type", IOleObject_GetUserType(o, USERCLASSTYPE_FULL, &text), S_OK);
    check("type is the source's", text && !wcscmp(text, L"live!"));
    CoTaskMemFree(text);
    IOleObject_GetMiscStatus(o, DVASPECT_CONTENT, &status);
    check("status is both's", status == (OLEMISC_ISLINKOBJECT | OLEMISC_CANTLINKINSIDE | OLEMISC_INSIDEOUT));
    result("lock", OleLockRunning((IUnknown *)o, TRUE, FALSE), S_OK);
    result("unlock", OleLockRunning((IUnknown *)o, FALSE, FALSE), S_OK);
    result("moniker by the site", IOleObject_GetMoniker(o, OLEGETMONIKER_ONLYIFTHERE, OLEWHICHMK_CONTAINER, &m), S_OK);
    check("moniker is the document's", IMoniker_IsEqual(m, doc) == S_OK);
    DROP(m);
    result("saved source", IOleAdviseHolder_SendOnSave(s.ole_sinks), S_OK);
    check("saving is passed on", e.saves == 1);

    // A manual link waits for an update.
    result("manual", IOleLink_SetUpdateOptions(l, OLEUPDATE_ONCALL), S_OK);
    recolour(&s, 80);
    check("a manual link waits", picture(l) == 60);
    result("update", IOleObject_Update(o), S_OK);
    check("updated", picture(l) == 80);
    // S_FALSE on Windows, for a reason that is not known.
    observe("up to date", (unsigned long)IOleObject_IsUpToDate(o));
    result("automatic", IOleLink_SetUpdateOptions(l, OLEUPDATE_ALWAYS), S_OK);
    recolour(&s, 90);
    check("follows again", picture(l) == 90);

    // The source gets another name, and closes.
    CreateFileMoniker(other_name, &m);
    result("rename source", IOleAdviseHolder_SendOnRename(s.ole_sinks, m), S_OK);
    check("the rename does not arrive", !e.renames);
    check("the link has the new name", named(l, other_name));
    DROP(m);
    result("close source", IOleAdviseHolder_SendOnClose(s.ole_sinks), S_OK);
    check("closed", e.closes == 1 && !OleIsRunning(o) && site.locks == 0 && s.unadvised == s.advised);
    check("source let go", s.refs == 2);

    // A name that is given binds a source that runs.
    result("name", IOleLink_SetSourceDisplayName(l, source_name), S_OK);
    check("name is set", named(l, source_name));
    check("and bound", OleIsRunning(o));
    result("let go again", IOleLink_UnbindSource(l), S_OK);

    // The class matters.
    s.clsid = zero_guid;
    s.clsid.Data1 = 5;
    result("another class", IOleLink_BindToSource(l, 0, NULL), OLE_E_CLASSDIFF);
    result("run another class", OleRun((IUnknown *)o), OLE_E_CLASSDIFF);
    result("another class is wanted", IOleLink_BindToSource(l, OLELINKBIND_EVENIFCLASSDIFF, NULL), S_OK);
    IOleObject_GetUserClassID(o, &c);
    check("the class is noted (inferred)", c.Data1 == 5);
    result("close link", IOleObject_Close(o, OLECLOSE_NOSAVE), S_OK);
    check("link closed", !OleIsRunning(o) && e.closes == 1 && s.refs == 2);
    CreateBindCtx(0, &pbc);
    result("update for a while", IOleLink_Update(l, pbc), S_OK);
    check("only for a while (inferred)", !OleIsRunning(o) && s.refs > 2);
    DROP(pbc);
    check("until the context ends", s.refs == 2);

    // Saved, and loaded where the document and the source moved together.
    IOleLink_QueryInterface(l, &IID_IPersistStorage, (void **)&p);
    result("save", OleSave(p, copy, FALSE), S_OK);
    IPersistStorage_SaveCompleted(p, NULL);
    DROP(p);
    DROP(d);
    DROP(o);
    check("link gone", IOleLink_Release(l) == 0 && e.refs == 1 && site.refs == 1);
    result("load", OleLoad(copy, &IID_IOleLink, &site.site, (void **)&l), S_OK);
    check("loaded", named(l, source_name));
    check("loaded picture", picture(l) == 90);
    IOleLink_GetUpdateOptions(l, &options);
    check("loaded options", options == OLEUPDATE_ALWAYS);
    IMoniker *moved_doc = NULL, *moved = NULL;
    WCHAR far_doc[MAX_PATH], far_source[MAX_PATH];
    wsprintfW(far_doc, L"C:\\p14 elsewhere\\%s", wcsrchr(doc_name, L'\\') + 1);
    wsprintfW(far_source, L"C:\\p14 elsewhere\\%s", wcsrchr(source_name, L'\\') + 1);
    CreateFileMoniker(far_doc, &moved_doc);
    CreateFileMoniker(far_source, &moved);
    site.moniker = moved_doc;
    check("the way from the document leads", named(l, far_source));
    DWORD there = announce((IUnknown *)&s.data, moved);
    result("bind by the way", IOleLink_BindToSource(l, 0, NULL), S_OK);
    result("break", IOleLink_SetSourceMoniker(l, NULL, &zero_guid), S_OK);
    check("breaking unbinds", site.locks == 0);
    result("no source", IOleLink_GetSourceMoniker(l, &m), MK_E_UNAVAILABLE);
    result("no name", IOleLink_GetSourceDisplayName(l, &text), E_FAIL);
    result("nothing to run", IOleLink_BindIfRunning(l), E_FAIL);
    result("nothing to update", IOleLink_Update(l, NULL), E_FAIL);
    DROP(l);
    IRunningObjectTable_Revoke(rot, there);
    DROP(moved_doc);
    DROP(moved);
    site.moniker = doc;

    // A damaged link is refused.
    put_stream(copy, L"\1Ole", "\1\0\0\2\1\0\0\0\1\0\0\0\0\0\0\0\0\0\0\0\xff\xff", 22);
    check("damaged link", FAILED(OleLoad(copy, &IID_IOleLink, NULL, (void **)&l)) && !l);
    IRunningObjectTable_Revoke(rot, reg);
    check("all let go", s.refs == 1 && site.refs == 1);
    DROP(st);
    DROP(copy);
    source_end(&s);
}

/// `OleCreateLink*` that fill caches, from files and from data.
static void creating(void) {
    IOleLink *l = NULL;
    Source s;
    ear_t e = new_ear();
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    DWORD advf = 0, number = 0, reg;
    IStorage *st = memory_storage();
    source_start(&s, DIB, 30);
    result("draw a source that is not there", OleCreateLink(near_source, &IID_IOleLink, OLERENDER_DRAW, NULL, NULL, st, (void **)&l), OLE_E_CANT_BINDTOSOURCE);
    result("link to no moniker", OleCreateLink(NULL, &IID_IOleLink, OLERENDER_DRAW, NULL, NULL, st, (void **)&l), E_INVALIDARG);
    DROP(st);
    reg = announce((IUnknown *)&s.data, near_source);
    st = memory_storage();
    result("draw a source", OleCreateLink(near_source, &IID_IOleLink, OLERENDER_DRAW, NULL, NULL, st, (void **)&l), S_OK);
    // Windows had another picture or kept a reference; which is not known.
    check("the source's picture (minwine's own)", picture(l) == 30 && s.refs == 2);
    DROP(l);
    DROP(st);
    st = memory_storage();
    result("left running", OleCreateLinkEx(near_source, &IID_IOleLink, OLECREATE_LEAVERUNNING, OLERENDER_FORMAT, 1, &advf, &f, &e.sink, &number, NULL, st, (void **)&l), S_OK);
    IOleObject *kept = NULL;
    IOleLink_QueryInterface(l, &IID_IOleObject, (void **)&kept);
    check("it runs", number && OleIsRunning(kept) && s.refs > 2);
    DROP(kept);
    recolour(&s, 35);
    check("its sink hears", e.colour == 35);
    DROP(l);
    check("it is let go (minwine's own)", s.refs == 2 && e.refs == 1);
    DROP(st);
    IRunningObjectTable_Revoke(rot, reg);

    st = memory_storage();
    result("link to no file", OleCreateLinkToFile(source_name, &IID_IOleLink, OLERENDER_NONE, NULL, NULL, st, (void **)&l), STG_E_FILENOTFOUND);
    IStorage *file = NULL;
    StgCreateDocfile(source_name, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &file);
    WriteClassStg(file, &class_source);
    DROP(file);
    result("link to a file (minwine's own)", OleCreateLinkToFile(source_name, &IID_IOleLink, OLERENDER_NONE, NULL, NULL, st, (void **)&l), S_OK);
    if (!l) {
        DROP(st);
        source_end(&s);
        return;
    }
    IOleObject *o = NULL;
    CLSID c;
    IOleLink_QueryInterface(l, &IID_IOleObject, (void **)&o);
    IOleObject_GetUserClassID(o, &c);
    check("link to a file has its class", named(l, source_name) && IsEqualCLSID(&c, &class_source));
    FILETIME t;
    IMoniker_GetTimeOfLastChange(near_source, NULL, NULL, &t);
    result("never updated", IOleObject_IsUpToDate(o), S_FALSE);
    DROP(o);
    DROP(l);
    DROP(st);
    st = memory_storage();
    result("link to a file for two", OleCreateLinkToFileEx(source_name, &IID_IOleLink, 0, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, st, (void **)&l), S_OK);
    DROP(l);
    DROP(st);

    // From data: the moniker, then the class.
    s.offers = DIB;
    s.lists = 1;
    st = memory_storage();
    result("no link in data", OleCreateLinkFromData(&s.data, &IID_IOleLink, OLERENDER_DRAW, NULL, NULL, st, (void **)&l), DV_E_FORMATETC);
    s.offers = DIB | LINKED;
    s.moniker = near_source;
    result("link in data", OleQueryLinkFromData(&s.data), S_OK);
    result("link from data", OleCreateLinkFromData(&s.data, &IID_IOleLink, OLERENDER_DRAW, NULL, NULL, st, (void **)&l), S_OK);
    check("link from data has a picture", named(l, source_name) && picture(l) == 35);
    DROP(l);
    DROP(st);
    s.offers = NAMED;
    s.file = source_name;
    st = memory_storage();
    result("link from a named file", OleCreateLinkFromDataEx(&s.data, &IID_IOleLink, 0, OLERENDER_NONE, 0, NULL, NULL, NULL, NULL, NULL, st, (void **)&l), S_OK);
    check("link to the named file", named(l, source_name));
    DROP(l);
    DROP(st);
    DeleteFileW(source_name);
    check("data let go", s.refs == 1);
    source_end(&s);
}

// A source whose `Advise` runs code that has something to do with the link
// that is being bound.
static IOleLink *nosy;
static IMoniker *nosy_moniker;
static HRESULT nested;
static int heard, unheard;
static HRESULT WINAPI nosy_advise(IOleObject *i, IAdviseSink *k, DWORD *n) {
    IOleLink *l = nosy;
    nosy = NULL;
    if (l)
        nested = nosy_moniker ? IOleLink_SetSourceMoniker(l, nosy_moniker, &zero_guid) : IOleLink_BindToSource(l, 0, NULL);
    heard++;
    return ole_advise(i, k, n);
}
static HRESULT WINAPI nosy_unadvise(IOleObject *i, DWORD n) {
    unheard++;
    return ole_unadvise(i, n);
}

/// A bind inside a bind leaves one connection, and none in the end.
static void nested_binds(void) {
    IOleLink *l = NULL;
    IOleObject *o = NULL;
    IMoniker *other = NULL;
    Source s;
    site_t site = new_site();
    IStorage *st = memory_storage();
    IOleObjectVtbl vt = source_ole_vt;
    vt.Advise = nosy_advise, vt.Unadvise = nosy_unadvise;
    source_start(&s, DIB, 30);
    s.ole.lpVtbl = &vt;
    DWORD reg = announce((IUnknown *)&s.data, near_source);
    OleCreateLink(near_source, &IID_IOleLink, OLERENDER_NONE, NULL, &site.site, st, (void **)&l);
    IOleLink_QueryInterface(l, &IID_IOleObject, (void **)&o);
    nosy = l, nested = E_FAIL;
    result("bind", IOleLink_BindToSource(l, 0, NULL), S_OK);
    result("bind inside it", nested, E_FAIL);
    check("one connection", heard - unheard == 1 && site.locks == 1 && OleIsRunning(o));
    result("unbind", IOleLink_UnbindSource(l), S_OK);
    check("none is left", heard == unheard && s.advised == s.unadvised && site.locks == 0 && s.refs == 2);

    // The link gets another source while it is bound to this one.
    CreateFileMoniker(other_name, &other);
    nosy = l, nosy_moniker = other, nested = E_FAIL, heard = unheard = 0;
    result("another source meanwhile", IOleLink_BindToSource(l, 0, NULL), MK_E_NOOBJECT);
    result("given inside it", nested, S_OK);
    check("the other source stays", named(l, other_name) && !OleIsRunning(o));
    check("nothing is left of the first (minwine's own)", heard == 1 && unheard == 1 && s.advised == s.unadvised && site.locks == 0 && s.refs == 2);
    nosy_moniker = NULL;
    DROP(other);
    DROP(o);
    check("nested link gone", IOleLink_Release(l) == 0 && site.refs == 1);
    IRunningObjectTable_Revoke(rot, reg);
    check("nested source gone", s.refs == 1);
    DROP(st);
    source_end(&s);
}

int main(void) {
    OleInitialize(NULL);
    source_formats();
    WCHAR shorter[MAX_PATH];
    lstrcpyW(shorter, temp_name(L"p14-document.xyz"));
    GetFullPathNameW(shorter, MAX_PATH, doc_name, NULL);
    lstrcpyW(shorter, temp_name(L"p14-source.xyz"));
    GetFullPathNameW(shorter, MAX_PATH, source_name, NULL);
    lstrcpyW(shorter, temp_name(L"p14-renamed.xyz"));
    GetFullPathNameW(shorter, MAX_PATH, other_name, NULL);
    CreateFileMoniker(doc_name, &doc);
    CreateFileMoniker(source_name, &near_source);
    GetRunningObjectTable(0, &rot);
    part("link", link);
    part("creating", creating);
    part("nested-binds", nested_binds);
    DROP(rot);
    DROP(doc);
    DROP(near_source);
    OleUninitialize();
    return finish();
}
