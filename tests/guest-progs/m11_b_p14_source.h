// What an object of P14's programs is made from or linked to (D1319): data
// in the formats a program chooses, an `IOleObject`, the sink that hears of
// changes, and a container's site. Every call is counted.
#ifndef M11_B_P14_SOURCE_H
#define M11_B_P14_SOURCE_H
#include "m11_b_p14.h"

DEFINE_GUID(class_source, 0x7b1f0c55, 0x0014, 0x4a6e, 0x9c, 0x02, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab);

enum { DIB = 1, TEXT_BLOCK = 2, EMBEDDED = 4, LINKED = 8, NAMED = 16, METAFILE = 32, PIXELS = 64, WINDOWS_MF = 128, ENHANCED_MF = 256 };
// METAFILE is offered and not given; WINDOWS_MF and ENHANCED_MF are given.

typedef struct {
    IDataObject data;
    IOleObject ole;
    LONG refs;
    /// The formats it offers.
    int offers;
    BYTE colour;
    CLSID clsid;
    IMoniker *moniker;
    const WCHAR *file;
    IDataAdviseHolder *data_sinks;
    IOleAdviseHolder *ole_sinks;
    int gets, advised, unadvised, verbs, last_verb;
    /// It lists what it offers itself; else the registry has the list, which
    /// is then what counts for objects made from data (native run r2).
    int lists;
} Source;

static CLIPFORMAT cf_text, cf_embedded, cf_linked, cf_named;

static void source_formats(void) {
    cf_text = (CLIPFORMAT)RegisterClipboardFormatW(L"P14 Text");
    cf_embedded = (CLIPFORMAT)RegisterClipboardFormatW(L"Embedded Object");
    cf_linked = (CLIPFORMAT)RegisterClipboardFormatW(L"Link Source");
    cf_named = (CLIPFORMAT)RegisterClipboardFormatW(L"FileNameW");
}

static UNUSED FORMATETC etc(CLIPFORMAT cf, DWORD tymed) {
    FORMATETC f = {cf, NULL, DVASPECT_CONTENT, -1, tymed};
    return f;
}

static UNUSED HGLOBAL block_of(const void *p, SIZE_T n) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, n);
    memcpy(GlobalLock(h), p, n);
    GlobalUnlock(h);
    return h;
}

typedef struct {
    BITMAPINFOHEADER head;
    // Three rows of four pixels: 12 bytes each.
    BYTE bits[36];
} Picture;

static Picture picture_of(BYTE colour) {
    Picture p = {{sizeof(BITMAPINFOHEADER), 4, 3, 1, 24, BI_RGB, 36, 3780, 3780, 0, 0}, {0}};
    memset(p.bits, colour, sizeof p.bits);
    return p;
}

/// The colour of the picture in the block, or -1 for anything else.
static UNUSED int colour_of(HGLOBAL h) {
    int c = -1;
    if (h && GlobalSize(h) >= sizeof(Picture)) {
        Picture *p = GlobalLock(h);
        if (p->head.biWidth == 4 && p->head.biHeight == 3 && p->head.biBitCount == 24)
            c = p->bits[5];
        GlobalUnlock(h);
    }
    return c;
}

/// The colour `d` has in its `CF_DIB`, or -1.
static UNUSED int colour_in(IDataObject *d) {
    FORMATETC f = etc(CF_DIB, TYMED_HGLOBAL);
    STGMEDIUM m;
    if (FAILED(IDataObject_GetData(d, &f, &m)))
        return -1;
    int c = m.tymed == TYMED_HGLOBAL ? colour_of(m.hGlobal) : -1;
    ReleaseStgMedium(&m);
    return c;
}

#ifdef M11_B_P14_METAFILES
/// The two metafiles: 20 by 10 millimetres, the left half in a grey.
static void half_in(HDC dc, BYTE colour) {
    HBRUSH b = CreateSolidBrush(RGB(colour, colour, colour));
    HGDIOBJ old = SelectObject(dc, b);
    PatBlt(dc, 0, 0, 50, 50, PATCOPY);
    if (old) SelectObject(dc, old);
    DeleteObject(b);
}
static HMETAFILE windows_metafile(BYTE colour) {
    HDC dc = CreateMetaFileW(NULL);
    SetWindowOrgEx(dc, 0, 0, NULL);
    SetWindowExtEx(dc, 100, 50, NULL);
    half_in(dc, colour);
    return CloseMetaFile(dc);
}
static HGLOBAL picture_block(LONG mm, LONG x, LONG y, HMETAFILE mf) {
    METAFILEPICT p = {mm, x, y, mf};
    return block_of(&p, sizeof p);
}
static HENHMETAFILE enhanced_metafile(BYTE colour) {
    HDC screen = GetDC(NULL);
    RECT frame = {0, 0, 2000, 1000};
    HDC dc = CreateEnhMetaFileW(screen, NULL, &frame, NULL);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 100, 50, NULL);
    SetViewportExtEx(dc, MulDiv(2000, GetDeviceCaps(screen, HORZRES), GetDeviceCaps(screen, HORZSIZE) * 100),
                     MulDiv(1000, GetDeviceCaps(screen, VERTRES), GetDeviceCaps(screen, VERTSIZE) * 100), NULL);
    half_in(dc, colour);
    ReleaseDC(NULL, screen);
    return CloseEnhMetaFile(dc);
}
#endif

static UNUSED IStorage *memory_storage(void) {
    ILockBytes *b = NULL;
    IStorage *s = NULL;
    CreateILockBytesOnHGlobal(NULL, TRUE, &b);
    StgCreateDocfileOnILockBytes(b, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &s);
    ILockBytes_Release(b);
    return s;
}

static UNUSED void put_stream(IStorage *s, const WCHAR *name, const void *p, ULONG n) {
    IStream *t = NULL;
    IStorage_CreateStream(s, name, STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, 0, &t);
    IStream_Write(t, p, n, NULL);
    IStream_Release(t);
}

/// How long stream `name` is, or -1 when there is none.
static UNUSED int stream_size(IStorage *s, const WCHAR *name) {
    IStream *t = NULL;
    STATSTG st;
    if (FAILED(IStorage_OpenStream(s, name, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, &t)))
        return -1;
    IStream_Stat(t, &st, STATFLAG_NONAME);
    IStream_Release(t);
    return (int)st.cbSize.QuadPart;
}

// ------------------------------------------------------------ the source

#define SOURCE(p, m) CONTAINING_RECORD(p, Source, m)
static HRESULT source_query(Source *s, REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IDataObject))
        *out = &s->data;
    else if (IsEqualIID(iid, &IID_IOleObject))
        *out = &s->ole;
    else
        return *out = NULL, E_NOINTERFACE;
    s->refs++;
    return S_OK;
}
#define PART(T, I, m)                                                                                                  \
    static HRESULT WINAPI T##_##m##_qi(I *i, REFIID iid, void **o) { return T##_query(CONTAINING_RECORD(i, T##_t, m), iid, o); } \
    static ULONG WINAPI T##_##m##_add(I *i) { return ++CONTAINING_RECORD(i, T##_t, m)->refs; }                         \
    static ULONG WINAPI T##_##m##_release(I *i) { return --CONTAINING_RECORD(i, T##_t, m)->refs; }
typedef Source source_t;
PART(source, IDataObject, data)
PART(source, IOleObject, ole)

/// Which bit the format is, and its medium.
static int source_format(Source *s, FORMATETC *f, DWORD *tymed) {
    int bit = f->cfFormat == CF_DIB            ? DIB
              : f->cfFormat == cf_text         ? TEXT_BLOCK
              : f->cfFormat == cf_embedded     ? EMBEDDED
              : f->cfFormat == cf_linked       ? LINKED
              : f->cfFormat == cf_named        ? NAMED
              : f->cfFormat == CF_METAFILEPICT ? s->offers & WINDOWS_MF ? WINDOWS_MF : METAFILE
              : f->cfFormat == CF_ENHMETAFILE  ? ENHANCED_MF
              : f->cfFormat == CF_BITMAP       ? PIXELS
                                               : 0;
    *tymed = bit == EMBEDDED ? TYMED_ISTORAGE : bit == LINKED ? TYMED_ISTREAM : bit == METAFILE || bit == WINDOWS_MF ? TYMED_MFPICT : bit == ENHANCED_MF ? TYMED_ENHMF : bit == PIXELS ? TYMED_GDI : TYMED_HGLOBAL;
    return bit & s->offers;
}
static HRESULT WINAPI source_ask(IDataObject *i, FORMATETC *f) {
    DWORD tymed;
    if (!source_format(SOURCE(i, data), f, &tymed))
        return DV_E_FORMATETC;
    return tymed & f->tymed ? S_OK : DV_E_TYMED;
}
static HRESULT WINAPI source_here(IDataObject *i, FORMATETC *f, STGMEDIUM *m) {
    HRESULT hr = source_ask(i, f);
    if (FAILED(hr) || f->cfFormat != cf_embedded || m->tymed != TYMED_ISTORAGE)
        return DV_E_FORMATETC;
    WriteClassStg(m->pstg, &SOURCE(i, data)->clsid);
    put_stream(m->pstg, L"native", "what it holds", 14);
    return S_OK;
}
static HRESULT WINAPI source_get(IDataObject *i, FORMATETC *f, STGMEDIUM *m) {
    Source *s = SOURCE(i, data);
    DWORD tymed;
    int bit = source_format(s, f, &tymed);
    if (!bit)
        return DV_E_FORMATETC;
    if (!(tymed & f->tymed))
        return DV_E_TYMED;
    memset(m, 0, sizeof *m);
    m->tymed = tymed;
    s->gets++;
    Picture p = picture_of(s->colour);
    if (bit == DIB)
        m->hGlobal = block_of(&p, sizeof p);
    else if (bit == TEXT_BLOCK)
        m->hGlobal = block_of("the text", 9);
    else if (bit == NAMED)
        m->hGlobal = block_of(s->file, (wcslen(s->file) + 1) * 2);
    else if (bit == PIXELS)
        m->hBitmap = CreateBitmap(4, 3, 1, 32, NULL);
    else if (bit == LINKED) {
        IPersistStream *ps;
        CreateStreamOnHGlobal(NULL, TRUE, &m->pstm);
        IMoniker_QueryInterface(s->moniker, &IID_IPersistStream, (void **)&ps);
        OleSaveToStream(ps, m->pstm);
        IPersistStream_Release(ps);
        WriteClassStm(m->pstm, &s->clsid);
    } else if (bit == EMBEDDED) {
        m->pstg = memory_storage();
        source_here(i, f, m);
#ifdef M11_B_P14_METAFILES
    } else if (bit == WINDOWS_MF) {
        m->hMetaFilePict = picture_block(MM_ANISOTROPIC, 2000, 1000, windows_metafile(s->colour));
    } else if (bit == ENHANCED_MF) {
        m->hEnhMetaFile = enhanced_metafile(s->colour);
#endif
    } else
        return DV_E_FORMATETC;
    return S_OK;
}
static HRESULT WINAPI source_canonical(IDataObject *i, FORMATETC *f, FORMATETC *o) { return o->ptd = NULL, DATA_S_SAMEFORMATETC; }
static HRESULT WINAPI source_set(IDataObject *i, FORMATETC *f, STGMEDIUM *m, BOOL r) { return S_OK; }
typedef struct {
    IEnumFORMATETC list;
    LONG refs;
    ULONG count, at;
    FORMATETC all[9];
} Lister;
static HRESULT WINAPI l_qi(IEnumFORMATETC *e, REFIID iid, void **o) {
    int ok = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IEnumFORMATETC);
    if (ok) ((Lister *)e)->refs++;
    return *o = ok ? e : NULL, ok ? S_OK : E_NOINTERFACE;
}
static ULONG WINAPI l_add(IEnumFORMATETC *e) { return (ULONG)++((Lister *)e)->refs; }
static ULONG WINAPI l_release(IEnumFORMATETC *e) {
    LONG n = --((Lister *)e)->refs;
    if (!n) HeapFree(GetProcessHeap(), 0, e);
    return (ULONG)n;
}
static HRESULT WINAPI l_next(IEnumFORMATETC *e, ULONG n, FORMATETC *f, ULONG *got) {
    Lister *l = (Lister *)e;
    ULONG k = 0;
    while (k < n && l->at < l->count) f[k++] = l->all[l->at++];
    if (got) *got = k;
    return k == n ? S_OK : S_FALSE;
}
static HRESULT WINAPI l_skip(IEnumFORMATETC *e, ULONG n) { return ((Lister *)e)->at += n, S_OK; }
static HRESULT WINAPI l_reset(IEnumFORMATETC *e) { return ((Lister *)e)->at = 0, S_OK; }
static HRESULT WINAPI l_clone(IEnumFORMATETC *e, IEnumFORMATETC **o) { return *o = NULL, E_NOTIMPL; }
static IEnumFORMATETCVtbl lister_vt = {l_qi, l_add, l_release, l_next, l_skip, l_reset, l_clone};
static HRESULT WINAPI source_enum(IDataObject *i, DWORD d, IEnumFORMATETC **o) {
    Source *s = SOURCE(i, data);
    *o = NULL;
    if (!s->lists) return OLE_S_USEREG;
    if (d != DATADIR_GET) return E_NOTIMPL;
    Lister *l = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *l);
    CLIPFORMAT all[] = {cf_embedded, cf_linked, cf_named, CF_METAFILEPICT, CF_ENHMETAFILE, CF_DIB, CF_BITMAP, cf_text};
    l->list.lpVtbl = &lister_vt;
    l->refs = 1;
    for (int k = 0; k < 8; k++) {
        FORMATETC f = etc(all[k], 0);
        if (source_format(s, &f, &f.tymed)) l->all[l->count++] = f;
    }
    return *o = &l->list, S_OK;
}
static HRESULT WINAPI source_advise(IDataObject *i, FORMATETC *f, DWORD a, IAdviseSink *k, DWORD *n) {
    Source *s = SOURCE(i, data);
    s->advised++;
    return IDataAdviseHolder_Advise(s->data_sinks, i, f, a, k, n);
}
static HRESULT WINAPI source_unadvise(IDataObject *i, DWORD n) {
    Source *s = SOURCE(i, data);
    s->unadvised++;
    return IDataAdviseHolder_Unadvise(s->data_sinks, n);
}
static HRESULT WINAPI source_sinks(IDataObject *i, IEnumSTATDATA **o) {
    return IDataAdviseHolder_EnumAdvise(SOURCE(i, data)->data_sinks, o);
}
static IDataObjectVtbl source_data_vt = {source_data_qi,  source_data_add,  source_data_release, source_get,
                                         source_here,     source_ask,       source_canonical,    source_set,
                                         source_enum,     source_advise,    source_unadvise,     source_sinks};

static HRESULT WINAPI ole_site(IOleObject *i, IOleClientSite *c) { return S_OK; }
static HRESULT WINAPI ole_get_site(IOleObject *i, IOleClientSite **c) { return *c = NULL, S_OK; }
static HRESULT WINAPI ole_names(IOleObject *i, LPCOLESTR a, LPCOLESTR b) { return S_OK; }
static HRESULT WINAPI ole_close(IOleObject *i, DWORD o) { return S_OK; }
static HRESULT WINAPI ole_set_moniker(IOleObject *i, DWORD w, IMoniker *m) { return S_OK; }
static HRESULT WINAPI ole_get_moniker(IOleObject *i, DWORD a, DWORD w, IMoniker **m) { return *m = NULL, E_NOTIMPL; }
static HRESULT WINAPI ole_from_data(IOleObject *i, IDataObject *d, BOOL c, DWORD r) { return S_FALSE; }
static HRESULT WINAPI ole_clipboard(IOleObject *i, DWORD r, IDataObject **d) { return *d = NULL, E_NOTIMPL; }
static HRESULT WINAPI ole_verb(IOleObject *i, LONG v, LPMSG m, IOleClientSite *c, LONG x, HWND w, LPCRECT r) {
    Source *s = SOURCE(i, ole);
    s->verbs++;
    s->last_verb = (int)v;
    return S_OK;
}
static HRESULT WINAPI ole_verbs(IOleObject *i, IEnumOLEVERB **e) { return *e = NULL, OLE_S_USEREG; }
static HRESULT WINAPI ole_update(IOleObject *i) { return S_OK; }
static HRESULT WINAPI ole_current(IOleObject *i) { return S_OK; }
static HRESULT WINAPI ole_class(IOleObject *i, CLSID *c) { return *c = SOURCE(i, ole)->clsid, S_OK; }
static HRESULT WINAPI ole_type(IOleObject *i, DWORD f, LPOLESTR *o) {
    *o = CoTaskMemAlloc(12);
    return wcscpy(*o, L"live!"), S_OK;
}
static HRESULT WINAPI ole_set_extent(IOleObject *i, DWORD a, SIZEL *s) { return S_OK; }
static HRESULT WINAPI ole_extent(IOleObject *i, DWORD a, SIZEL *s) { return s->cx = 1234, s->cy = 567, S_OK; }
static HRESULT WINAPI ole_advise(IOleObject *i, IAdviseSink *k, DWORD *n) {
    return IOleAdviseHolder_Advise(SOURCE(i, ole)->ole_sinks, k, n);
}
static HRESULT WINAPI ole_unadvise(IOleObject *i, DWORD n) { return IOleAdviseHolder_Unadvise(SOURCE(i, ole)->ole_sinks, n); }
static HRESULT WINAPI ole_sinks(IOleObject *i, IEnumSTATDATA **e) { return *e = NULL, E_NOTIMPL; }
static HRESULT WINAPI ole_status(IOleObject *i, DWORD a, DWORD *s) { return *s = OLEMISC_INSIDEOUT, S_OK; }
static HRESULT WINAPI ole_colours(IOleObject *i, LOGPALETTE *p) { return S_OK; }
static IOleObjectVtbl source_ole_vt = {
    source_ole_qi, source_ole_add, source_ole_release, ole_site,      ole_get_site, ole_names,  ole_close,   ole_set_moniker,
    ole_get_moniker, ole_from_data, ole_clipboard,     ole_verb,      ole_verbs,    ole_update, ole_current, ole_class,
    ole_type,      ole_set_extent, ole_extent,         ole_advise,    ole_unadvise, ole_sinks,  ole_status,  ole_colours};

static UNUSED void source_start(Source *s, int offers, BYTE colour) {
    memset(s, 0, sizeof *s);
    s->data.lpVtbl = &source_data_vt;
    s->ole.lpVtbl = &source_ole_vt;
    s->refs = 1;
    s->offers = offers;
    s->colour = colour;
    s->clsid = class_source;
    CreateDataAdviseHolder(&s->data_sinks);
    CreateOleAdviseHolder(&s->ole_sinks);
}
static UNUSED void source_end(Source *s) {
    IDataAdviseHolder_Release(s->data_sinks);
    IOleAdviseHolder_Release(s->ole_sinks);
}
/// The source has another colour, and says so.
static UNUSED HRESULT recolour(Source *s, BYTE colour) {
    s->colour = colour;
    return IDataAdviseHolder_SendOnDataChange(s->data_sinks, &s->data, 0, 0);
}

// ------------------------------------------------------------ the sink

typedef struct {
    IAdviseSink sink;
    LONG refs;
    int changes, empty, colour, views, renames, saves, closes;
} ear_t;
static HRESULT ear_query(ear_t *e, REFIID iid, void **out) {
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IAdviseSink))
        return *out = NULL, E_NOINTERFACE;
    *out = &e->sink;
    e->refs++;
    return S_OK;
}
PART(ear, IAdviseSink, sink)
#define EAR(p) CONTAINING_RECORD(p, ear_t, sink)
static void WINAPI ear_data(IAdviseSink *i, FORMATETC *f, STGMEDIUM *m) {
    EAR(i)->changes++;
    if (m->tymed == TYMED_NULL)
        EAR(i)->empty++;
    else if (f->cfFormat == CF_DIB)
        EAR(i)->colour = colour_of(m->hGlobal);
}
static void WINAPI ear_view(IAdviseSink *i, DWORD a, LONG x) { EAR(i)->views += a == DVASPECT_CONTENT && x == -1; }
static void WINAPI ear_rename(IAdviseSink *i, IMoniker *m) { EAR(i)->renames += m != NULL; }
static void WINAPI ear_save(IAdviseSink *i) { EAR(i)->saves++; }
static void WINAPI ear_close(IAdviseSink *i) { EAR(i)->closes++; }
static IAdviseSinkVtbl ear_vt = {ear_sink_qi, ear_sink_add, ear_sink_release, ear_data, ear_view, ear_rename, ear_save, ear_close};
static UNUSED ear_t new_ear(void) {
    ear_t e = {{&ear_vt}, 1, 0, 0, -1, 0, 0, 0, 0};
    return e;
}

// ------------------------------------------------------------ the site

typedef struct {
    IOleClientSite site;
    IOleContainer container;
    LONG refs;
    int locks;
    /// The document's.
    IMoniker *moniker;
} site_t;
static HRESULT site_query(site_t *s, REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IOleClientSite))
        *out = &s->site;
    else if (IsEqualIID(iid, &IID_IOleContainer) || IsEqualIID(iid, &IID_IParseDisplayName))
        *out = &s->container;
    else
        return *out = NULL, E_NOINTERFACE;
    s->refs++;
    return S_OK;
}
PART(site, IOleClientSite, site)
PART(site, IOleContainer, container)
static HRESULT WINAPI site_save(IOleClientSite *i) { return S_OK; }
static HRESULT WINAPI site_moniker(IOleClientSite *i, DWORD a, DWORD w, IMoniker **m) {
    site_t *s = CONTAINING_RECORD(i, site_t, site);
    *m = w == OLEWHICHMK_CONTAINER ? s->moniker : NULL;
    if (!*m)
        return E_FAIL;
    IMoniker_AddRef(*m);
    return S_OK;
}
static HRESULT WINAPI site_container(IOleClientSite *i, IOleContainer **c) {
    return site_query(CONTAINING_RECORD(i, site_t, site), &IID_IOleContainer, (void **)c);
}
static HRESULT WINAPI site_show(IOleClientSite *i) { return S_OK; }
static HRESULT WINAPI site_window(IOleClientSite *i, BOOL s) { return S_OK; }
static HRESULT WINAPI site_layout(IOleClientSite *i) { return E_NOTIMPL; }
static IOleClientSiteVtbl site_vt = {site_site_qi, site_site_add, site_site_release, site_save,  site_moniker,
                                     site_container, site_show,   site_window,       site_layout};
static HRESULT WINAPI in_parse(IOleContainer *i, IBindCtx *b, LPOLESTR n, ULONG *e, IMoniker **m) { return *m = NULL, E_NOTIMPL; }
static HRESULT WINAPI in_enum(IOleContainer *i, DWORD f, IEnumUnknown **e) { return *e = NULL, E_NOTIMPL; }
static HRESULT WINAPI in_lock(IOleContainer *i, BOOL lock) {
    CONTAINING_RECORD(i, site_t, container)->locks += lock ? 1 : -1;
    return S_OK;
}
static IOleContainerVtbl container_vt = {site_container_qi, site_container_add, site_container_release, in_parse, in_enum, in_lock};
static UNUSED site_t new_site(void) {
    site_t s = {{&site_vt}, {&container_vt}, 1, 0, NULL};
    return s;
}
#endif
