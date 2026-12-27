// level: crt
// link: ole32 user32 gdi32 uuid
//
// M11, `m11_b_p14_cache` (P14, D1319): who hears of a change of an object,
// and the pictures and data kept for it. Self-checking: each value is
// Microsoft Learn's or the SDK headers', or a rule the decision marks as
// inferred, checked as minwine's own. Native run r1 (51923981536, D1403) had
// this program to its end; where Windows differs from Learn, it is Windows'
// answer that is here.
#include "m11_b_p14_source.h"

/// `CreateDataAdviseHolder`.
static void data_sinks(void) {
    IDataAdviseHolder *h = NULL;
    Source s;
    ear_t e = new_ear(), once = new_ear(), blind = new_ear();
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    DWORD n = 0, m = 0, k = 0;
    source_start(&s, DIB, 7);
    result("data holder NULL", CreateDataAdviseHolder(NULL), E_INVALIDARG);
    result("data holder", CreateDataAdviseHolder(&h), S_OK);
    result("data advise", IDataAdviseHolder_Advise(h, &s.data, &f, 0, &e.sink, &n), S_OK);
    check("data advise number", n != 0 && e.changes == 0 && e.refs == 2);
    result("data advise first and once", IDataAdviseHolder_Advise(h, &s.data, &f, ADVF_PRIMEFIRST | ADVF_ONLYONCE, &once.sink, &m), S_OK);
    check("data told at once", once.changes == 1 && once.colour == 7 && once.refs == 1);
    result("data advise without data", IDataAdviseHolder_Advise(h, &s.data, &f, ADVF_NODATA, &blind.sink, &k), S_OK);
    result("data send", IDataAdviseHolder_SendOnDataChange(h, &s.data, 0, 0), S_OK);
    check("data told", e.changes == 1 && e.colour == 7 && once.changes == 1);
    check("data told without data", blind.changes == 1 && blind.empty == 1);
    IEnumSTATDATA *l = NULL;
    STATDATA d[3];
    ULONG got = 0;
    result("data list", IDataAdviseHolder_EnumAdvise(h, &l), S_OK);
    result("data list next", IEnumSTATDATA_Next(l, 3, d, &got), S_FALSE);
    check("data list two", got == 2 && d[0].pAdvSink == &e.sink && d[0].dwConnection == n && d[1].advf == ADVF_NODATA &&
                               d[0].formatetc.cfFormat == CF_DIB);
    for (ULONG i = 0; i < got; i++)
        IAdviseSink_Release(d[i].pAdvSink);
    DROP(l);
    result("data unadvise", IDataAdviseHolder_Unadvise(h, n), S_OK);
    result("data unadvise again", IDataAdviseHolder_Unadvise(h, n), OLE_E_NOCONNECTION);
    result("data advise no sink", IDataAdviseHolder_Advise(h, &s.data, &f, 0, NULL, &n), E_INVALIDARG);
    check("data holder gone", IDataAdviseHolder_Release(h) == 0 && e.refs == 1 && blind.refs == 1);
    source_end(&s);
}

/// `CreateOleAdviseHolder`.
static void ole_sinks_test(void) {
    IOleAdviseHolder *h = NULL;
    IEnumSTATDATA *l = NULL;
    IMoniker *m = NULL;
    ear_t e = new_ear();
    DWORD n = 0;
    CreateItemMoniker(L"!", L"new name", &m);
    result("ole holder NULL", CreateOleAdviseHolder(NULL), E_INVALIDARG);
    result("ole holder", CreateOleAdviseHolder(&h), S_OK);
    result("ole advise", IOleAdviseHolder_Advise(h, &e.sink, &n), S_OK);
    result("ole rename", IOleAdviseHolder_SendOnRename(h, m), S_OK);
    result("ole save", IOleAdviseHolder_SendOnSave(h), S_OK);
    result("ole close", IOleAdviseHolder_SendOnClose(h), S_OK);
    check("ole told", e.renames == 1 && e.saves == 1 && e.closes == 1 && e.changes == 0);
    result("ole list (inferred)", IOleAdviseHolder_EnumAdvise(h, &l), E_NOTIMPL);
    result("ole unadvise", IOleAdviseHolder_Unadvise(h, n), S_OK);
    result("ole unadvise again", IOleAdviseHolder_Unadvise(h, n), OLE_E_NOCONNECTION);
    check("ole holder gone", IOleAdviseHolder_Release(h) == 0 && e.refs == 1);
    DROP(m);
}

/// Draw `v` over a black bitmap: the colour in its middle, or -1.
static int drawn(IViewObject2 *v) {
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 8, 8, 1, 32, BI_RGB}};
    RECTL r = {0, 0, 8, 8};
    DWORD *bits = NULL;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, b);
    HRESULT hr = IViewObject2_Draw(v, DVASPECT_CONTENT, -1, NULL, NULL, NULL, dc, &r, NULL, NULL, 0);
    int c = SUCCEEDED(hr) ? (int)(bits[4 * 8 + 4] & 0xFF) : -1;
    SelectObject(dc, old);
    DeleteObject(b);
    DeleteDC(dc);
    return c;
}

static void cache(void) {
    IUnknown *u = NULL;
    IOleCache2 *c = NULL;
    IOleCacheControl *run = NULL;
    IViewObject2 *v = NULL;
    IPersistStorage *p = NULL;
    IDataObject *d = NULL;
    Source s;
    ear_t e = new_ear();
    FORMATETC dib = etc(CF_DIB, TYMED_HGLOBAL), view = etc(0, 0), text = etc(cf_text, TYMED_HGLOBAL);
    STGMEDIUM m;
    DWORD first = 0, second = 0, same = 0;
    SIZEL size = {1, 1};
    source_start(&s, DIB | TEXT_BLOCK, 40);
    result("cache", CreateDataCache(NULL, &class_source, &IID_IUnknown, (void **)&u), S_OK);
    result("cache part for another", CreateDataCache(u, &class_source, &IID_IOleCache, (void **)&c), E_INVALIDARG);
    IUnknown_QueryInterface(u, &IID_IOleCache2, (void **)&c);
    IUnknown_QueryInterface(u, &IID_IOleCacheControl, (void **)&run);
    IUnknown_QueryInterface(u, &IID_IViewObject2, (void **)&v);
    IUnknown_QueryInterface(u, &IID_IPersistStorage, (void **)&p);
    IUnknown_QueryInterface(u, &IID_IDataObject, (void **)&d);
    check("cache interfaces", c && run && v && p && d);
    IStorage *st = memory_storage(), *other = memory_storage();
    result("cache new", IPersistStorage_InitNew(p, st), S_OK);
    result("cache new again", IPersistStorage_InitNew(p, st), CO_E_ALREADYINITIALIZED);
    CLSID clsid;
    result("cache class", IPersistStorage_GetClassID(p, &clsid), S_OK);
    check("cache class is the caller's", IsEqualCLSID(&clsid, &class_source));

    result("cache a view", IOleCache2_Cache(c, &view, ADVF_PRIMEFIRST, &first), S_OK);
    result("cache a text", IOleCache2_Cache(c, &text, 0, &second), CACHE_S_FORMATETC_NOTSUPPORTED);
    result("cache the same", IOleCache2_Cache(c, &text, 0, &same), CACHE_S_SAMECACHE);
    check("cache the same number", same == second && first != second && first);
    FORMATETC bad = dib;
    bad.lindex = 2;
    result("cache a part", IOleCache2_Cache(c, &bad, 0, &same), DV_E_LINDEX);
    result("cache a blank view", IViewObject2_GetExtent(v, DVASPECT_CONTENT, -1, NULL, &size), OLE_E_BLANK);
    check("cache draws nothing", drawn(v) == -1);
    result("view sink", IViewObject2_SetAdvise(v, DVASPECT_CONTENT, 0, &e.sink), S_OK);
    IAdviseSink *back = NULL;
    DWORD aspects = 0;
    result("view sink back", IViewObject2_GetAdvise(v, &aspects, NULL, &back), S_OK);
    check("view sink is ours", back == &e.sink && aspects == DVASPECT_CONTENT);
    DROP(back);
    IEnumSTATDATA *l = NULL;
    STATDATA list[3];
    ULONG got = 0;
    IOleCache2_EnumCache(c, &l);
    IEnumSTATDATA_Next(l, 3, list, &got);
    DROP(l);
    check("cache list", got == 2 && list[0].dwConnection == first && list[1].formatetc.cfFormat == cf_text);

    // What runs fills the caches and tells of changes.
    result("cache update without source", IOleCache2_UpdateCache(c, NULL, UPDFCACHE_ALL, NULL), OLE_E_NOTRUNNING);
    result("run", IOleCacheControl_OnRun(run, &s.data), S_OK);
    check("run connects both", s.advised == 2 && colour_in(d) == 40 && e.views == 1);
    recolour(&s, 80);
    // How often the view's sink hears of it is not known: three times in all
    // in native run r2, for a reason that is not seen.
    check("change arrives", colour_in(d) == 80);
    observe("views told of", (unsigned long)e.views);
    check("cache draws the picture", drawn(v) == 80);
    // 4 and 3 pixels at 3780 a metre, in hundredths of a millimetre.
    result("picture size", IViewObject2_GetExtent(v, DVASPECT_CONTENT, -1, NULL, &size), S_OK);
    check("picture size is its own", size.cx > 100 && size.cx < 110 && size.cy > 75 && size.cy < 84);
    DWORD key = 0;
    result("freeze", IViewObject2_Freeze(v, DVASPECT_CONTENT, -1, NULL, &key), S_OK);
    recolour(&s, 90);
    check("frozen", drawn(v) == 80);
    result("unfreeze", IViewObject2_Unfreeze(v, key), S_OK);
    check("thawed", drawn(v) == 90);
    result("stop", IOleCacheControl_OnStop(run), S_OK);
    recolour(&s, 100);
    check("stopped", colour_in(d) == 90 && s.unadvised == 2);
    result("cache from an object", IOleCache2_InitCache(c, &s.data), S_OK);
    check("cache from an object has it", colour_in(d) == 100);
    s.offers = DIB;
    result("some not updated", IOleCache2_UpdateCache(c, &s.data, UPDFCACHE_ALL, NULL), S_OK);
    s.offers = 0;
    result("none updated", IOleCache2_UpdateCache(c, &s.data, UPDFCACHE_ALL, NULL), CACHE_E_NOCACHE_UPDATED);

    // The program's own data.
    Picture own = picture_of(33);
    m.tymed = TYMED_HGLOBAL;
    m.hGlobal = block_of(&own, sizeof own);
    m.pUnkForRelease = NULL;
    result("set data", IOleCache2_SetData(c, &dib, &m, TRUE), S_OK);
    check("set data is there", colour_in(d) == 33);
    // The entry comes before the medium, which is gone here (the probe's [clipboard]).
    FORMATETC absent = etc(CF_PRIVATEFIRST, TYMED_HGLOBAL);
    result("no entry, no medium", IOleCache2_SetData(c, &absent, &m, FALSE), OLE_E_BLANK);
    own.head.biWidth = 40000;
    m.tymed = TYMED_HGLOBAL;
    m.hGlobal = block_of(&own, sizeof own);
    check("a picture larger than its data", FAILED(IOleCache2_SetData(c, &dib, &m, FALSE)) && colour_in(d) == 33);
    ReleaseStgMedium(&m);
    FORMATETC gdi = etc(CF_BITMAP, TYMED_GDI);
    BITMAP b = {0};
    result("as a bitmap", IDataObject_GetData(d, &gdi, &m), S_OK);
    check("the bitmap", m.tymed == TYMED_GDI && GetObjectW(m.hBitmap, sizeof b, &b) == sizeof b && b.bmWidth == 4 && b.bmHeight == 3);
    ReleaseStgMedium(&m);
    FORMATETC none = etc(CF_UNICODETEXT, TYMED_HGLOBAL);
    result("not in the cache", IDataObject_GetData(d, &none, &m), OLE_E_BLANK);
    result("not said to be in it", IDataObject_QueryGetData(d, &none), S_FALSE);
    m = (STGMEDIUM){TYMED_HGLOBAL, {.hGlobal = block_of("abc", 4)}, NULL};
    result("no entry to set", IOleCache2_SetData(c, &none, &m, FALSE), OLE_E_BLANK);
    ReleaseStgMedium(&m);

    // Kept in the storage. A copy elsewhere leaves the object as new as it was.
    check("cache dirty", IPersistStorage_IsDirty(p) == S_OK);
    result("saved without a save", IPersistStorage_SaveCompleted(p, NULL), E_UNEXPECTED);
    result("cache save", IPersistStorage_Save(p, other, FALSE), S_OK);
    result("cache saved", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    check("a copy leaves it dirty", IPersistStorage_IsDirty(p) == S_OK);
    check("streams", stream_size(other, L"\2OlePres000") > 76 && stream_size(other, L"\2OlePres001") > 9 &&
                         stream_size(other, L"\2OlePres002") == -1);
    result("uncache", IOleCache2_Uncache(c, second), S_OK);
    result("uncache again", IOleCache2_Uncache(c, second), OLE_E_NOCONNECTION);
    result("text gone", IDataObject_QueryGetData(d, &text), S_FALSE);
    DROP(d);
    DROP(p);
    DROP(v);
    DROP(run);
    DROP(c);
    check("cache gone", IUnknown_Release(u) == 0 && e.refs == 1);
    check("storage let go", IStorage_Release(st) == 0);

    result("cache to load", CreateDataCache(NULL, &class_source, &IID_IPersistStorage, (void **)&p), S_OK);
    result("cache load", IPersistStorage_Load(p, other), S_OK);
    IPersistStorage_QueryInterface(p, &IID_IDataObject, (void **)&d);
    IPersistStorage_QueryInterface(p, &IID_IOleCache2, (void **)&c);
    check("loaded picture", colour_in(d) == 33);
    result("discard", IOleCache2_DiscardCache(c, DISCARDCACHE_NOSAVE), S_OK);
    check("read again when needed", colour_in(d) == 33);
    result("loaded text", IDataObject_GetData(d, &text, &m), S_OK);
    check("the text", m.tymed == TYMED_HGLOBAL && !strcmp(GlobalLock(m.hGlobal), "the text"));
    GlobalUnlock(m.hGlobal);
    ReleaseStgMedium(&m);
    DROP(c);
    DROP(d);
    DROP(p);

    // A damaged picture is refused.
    put_stream(other, L"\2OlePres000", "\xff\xff\xff\xff\x08\0\0\0\x04\0\0\0", 12);
    CreateDataCache(NULL, &class_source, &IID_IPersistStorage, (void **)&p);
    check("damaged picture", FAILED(IPersistStorage_Load(p, other)));
    DROP(p);
    DROP(other);
    check("source let go", s.refs == 1);
    source_end(&s);
}

static void put_colour(IOleCache2 *c, FORMATETC *f, BYTE colour) {
    Picture own = picture_of(colour);
    STGMEDIUM m = {TYMED_HGLOBAL, {.hGlobal = block_of(&own, sizeof own)}, NULL};
    result("  a picture", IOleCache2_SetData(c, f, &m, TRUE), S_OK);
}
static int text_is(IDataObject *d, FORMATETC *f, const char *want) {
    STGMEDIUM m;
    if (FAILED(IDataObject_GetData(d, f, &m)))
        return 0;
    int same = !strcmp(GlobalLock(m.hGlobal), want);
    GlobalUnlock(m.hGlobal);
    ReleaseStgMedium(&m);
    return same;
}
static void put_text(IOleCache2 *c, FORMATETC *f, const char *text) {
    STGMEDIUM m = {TYMED_HGLOBAL, {.hGlobal = block_of(text, strlen(text) + 1)}, NULL};
    result("  a text", IOleCache2_SetData(c, f, &m, TRUE), S_OK);
}

/// Which storage is the object's own, through copies, `Save As` and
/// `HandsOffStorage`: what the cache reads again after `DiscardCache` shows
/// it.
static void storages(void) {
    IPersistStorage *p = NULL;
    IOleCache2 *c = NULL;
    IDataObject *d = NULL;
    FORMATETC dib = etc(CF_DIB, TYMED_HGLOBAL), text = etc(cf_text, TYMED_HGLOBAL);
    DWORD picture = 0, words = 0;
    CreateDataCache(NULL, &class_source, &IID_IPersistStorage, (void **)&p);
    IPersistStorage_QueryInterface(p, &IID_IOleCache2, (void **)&c);
    IPersistStorage_QueryInterface(p, &IID_IDataObject, (void **)&d);
    IOleCache2_Cache(c, &dib, 0, &picture);
    IOleCache2_Cache(c, &text, 0, &words);
    put_colour(c, &dib, 10);
    result("discard without a storage", IOleCache2_DiscardCache(c, DISCARDCACHE_SAVEIFDIRTY), OLE_E_NOSTORAGE);
    check("nothing is lost", colour_in(d) == 10);

    IStorage *own = memory_storage(), *copy = memory_storage(), *moved = memory_storage();
    IPersistStorage_InitNew(p, own);
    put_text(c, &text, "one");
    result("save own", IPersistStorage_Save(p, own, TRUE), S_OK);
    result("discard after a save (inferred)", IOleCache2_DiscardCache(c, DISCARDCACHE_NOSAVE), S_OK);
    check("the own storage is read", colour_in(d) == 10 && text_is(d, &text, "one"));
    result("saved own", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    check("clean", IPersistStorage_IsDirty(p) == S_FALSE);

    // A copy has the new picture, the own storage still the old one.
    put_colour(c, &dib, 20);
    result("copy", IPersistStorage_Save(p, copy, FALSE), S_OK);
    result("copied", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    check("still dirty", IPersistStorage_IsDirty(p) == S_OK);
    result("discard after a copy", IOleCache2_DiscardCache(c, DISCARDCACHE_SAVEIFDIRTY), S_OK);
    check("the new picture was kept", colour_in(d) == 20 && text_is(d, &text, "one"));
    check("clean now", IPersistStorage_IsDirty(p) == S_FALSE);

    // An entry less: the copy's streams are not numbered as the own ones.
    result("uncache the picture", IOleCache2_Uncache(c, picture), S_OK);
    result("copy again", IPersistStorage_Save(p, copy, FALSE), S_OK);
    result("copied again", IPersistStorage_SaveCompleted(p, NULL), S_OK);
    result("discard", IOleCache2_DiscardCache(c, DISCARDCACHE_NOSAVE), S_OK);
    check("the text is still the text", text_is(d, &text, "one"));

    // Save As: the other storage becomes the own one.
    put_text(c, &text, "two");
    result("save as", IPersistStorage_Save(p, moved, FALSE), S_OK);
    result("hands off", IPersistStorage_HandsOffStorage(p), S_OK);
    check("the old one is let go", refs(own) == 1);
    result("no storage to complete", IPersistStorage_SaveCompleted(p, NULL), E_INVALIDARG);
    result("discard in between (inferred)", IOleCache2_DiscardCache(c, DISCARDCACHE_SAVEIFDIRTY), OLE_E_NOSTORAGE);
    result("save in between", IPersistStorage_Save(p, copy, FALSE), S_OK);
    result("saved as", IPersistStorage_SaveCompleted(p, moved), S_OK);
    // The last save was not to it.
    check("dirty after it", IPersistStorage_IsDirty(p) == S_OK);
    result("completed twice", IPersistStorage_SaveCompleted(p, NULL), E_UNEXPECTED);
    result("discard after it", IOleCache2_DiscardCache(c, DISCARDCACHE_NOSAVE), S_OK);
    check("read from the new one", text_is(d, &text, "two"));

    // The same without a save in between: a copy before it does not count
    // (native run r2, 52106714478, D1419).
    put_text(c, &text, "three");
    IPersistStorage_Save(p, copy, FALSE);
    IPersistStorage_HandsOffStorage(p);
    result("saved as again", IPersistStorage_SaveCompleted(p, copy), S_OK);
    check("not clean after it", IPersistStorage_IsDirty(p) == S_OK);
    IOleCache2_DiscardCache(c, DISCARDCACHE_NOSAVE);
    check("read from the last one", text_is(d, &text, "three"));
    DROP(d);
    DROP(c);
    check("gone", IPersistStorage_Release(p) == 0);
    check("all storages let go", IStorage_Release(own) == 0 && IStorage_Release(copy) == 0 && IStorage_Release(moved) == 0);
}

int main(void) {
    OleInitialize(NULL);
    source_formats();
    part("data-sinks", data_sinks);
    part("ole-sinks", ole_sinks_test);
    part("cache", cache);
    part("storages", storages);
    OleUninitialize();
    return finish();
}
