// The data object of P14's programs: a text on a global block, one on a
// stream, one in a storage, and a bitmap; every call is counted (D1319).
#ifndef M11_B_P14_DATA_H
#define M11_B_P14_DATA_H
#include "m11_b_p14.h"

typedef struct {
    IDataObject data;
    LONG refs;
    int gets, queries, enums, sets;
    HRESULT refuse;
    IDataAdviseHolder *holder;
} Data;

static CLIPFORMAT cf_block, cf_stream, cf_storage, cf_file;
static const char block_text[] = "a block of nineteen";
static const char stream_text[] = "what a stream holds";

static UNUSED void data_formats(void) {
    cf_block = (CLIPFORMAT)RegisterClipboardFormatW(L"P14 Block");
    cf_stream = (CLIPFORMAT)RegisterClipboardFormatW(L"P14 Stream");
    cf_storage = (CLIPFORMAT)RegisterClipboardFormatW(L"P14 Storage");
    cf_file = (CLIPFORMAT)RegisterClipboardFormatW(L"P14 File");
}

static UNUSED FORMATETC etc(CLIPFORMAT cf, DWORD tymed) {
    FORMATETC f = {cf, NULL, DVASPECT_CONTENT, -1, tymed};
    return f;
}

/// The formats `EnumFormatEtc` lists.
static void data_list(FORMATETC f[5]) {
    f[0] = etc(cf_block, TYMED_HGLOBAL);
    f[1] = etc(cf_stream, TYMED_ISTREAM);
    f[2] = etc(cf_storage, TYMED_ISTORAGE);
    f[3] = etc(CF_BITMAP, TYMED_GDI);
    f[4] = etc(cf_file, TYMED_FILE);
}

static UNUSED HGLOBAL block_of(const void *p, SIZE_T n) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, n);
    memcpy(GlobalLock(h), p, n);
    GlobalUnlock(h);
    return h;
}

static UNUSED int block_is(HGLOBAL h, const char *text) {
    if (!h || GlobalSize(h) < strlen(text) + 1)
        return 0;
    int same = !strcmp(GlobalLock(h), text);
    GlobalUnlock(h);
    return same;
}

static UNUSED IStorage *memory_storage(void) {
    ILockBytes *b = NULL;
    IStorage *s = NULL;
    CreateILockBytesOnHGlobal(NULL, TRUE, &b);
    StgCreateDocfileOnILockBytes(b, STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, &s);
    ILockBytes_Release(b);
    return s;
}

static HRESULT WINAPI data_qi(IDataObject *i, REFIID iid, void **out) {
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IDataObject)) {
        *out = NULL;
        return E_NOINTERFACE;
    }
    *out = i;
    IDataObject_AddRef(i);
    return S_OK;
}
static ULONG WINAPI data_add(IDataObject *i) {
    return (ULONG)InterlockedIncrement(&((Data *)i)->refs);
}
static ULONG WINAPI data_release(IDataObject *i) {
    return (ULONG)InterlockedDecrement(&((Data *)i)->refs);
}
static HRESULT WINAPI data_query(IDataObject *i, FORMATETC *f) {
    FORMATETC list[5];
    data_list(list);
    ((Data *)i)->queries++;
    for (int n = 0; n < 5; n++)
        if (list[n].cfFormat == f->cfFormat)
            return list[n].tymed & f->tymed ? S_OK : DV_E_TYMED;
    return DV_E_FORMATETC;
}
static HRESULT WINAPI data_get(IDataObject *i, FORMATETC *f, STGMEDIUM *m) {
    Data *d = (Data *)i;
    HRESULT hr = data_query(i, f);
    d->queries--;
    d->gets++;
    if (d->refuse)
        return d->refuse;
    if (FAILED(hr))
        return hr;
    memset(m, 0, sizeof *m);
    if (f->cfFormat == cf_block) {
        m->tymed = TYMED_HGLOBAL;
        m->hGlobal = block_of(block_text, sizeof block_text);
    } else if (f->cfFormat == cf_stream) {
        m->tymed = TYMED_ISTREAM;
        CreateStreamOnHGlobal(NULL, TRUE, &m->pstm);
        // The seek pointer stays at the end, as Microsoft's page allows.
        IStream_Write(m->pstm, stream_text, sizeof stream_text, NULL);
    } else if (f->cfFormat == cf_storage) {
        IStream *s = NULL;
        m->tymed = TYMED_ISTORAGE;
        m->pstg = memory_storage();
        IStorage_CreateStream(m->pstg, L"inside", STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, 0, &s);
        IStream_Write(s, block_text, sizeof block_text, NULL);
        IStream_Release(s);
    } else if (f->cfFormat == CF_BITMAP) {
        m->tymed = TYMED_GDI;
        m->hBitmap = CreateBitmap(7, 5, 1, 1, NULL);
    } else {
        return DV_E_FORMATETC;
    }
    return S_OK;
}
static HRESULT WINAPI data_get_here(IDataObject *i, FORMATETC *f, STGMEDIUM *m) {
    if (f->cfFormat != cf_storage || m->tymed != TYMED_ISTORAGE)
        return DV_E_FORMATETC;
    IStream *s = NULL;
    IStorage_CreateStream(m->pstg, L"inside", STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, 0, &s);
    IStream_Write(s, block_text, sizeof block_text, NULL);
    IStream_Release(s);
    return S_OK;
}
static HRESULT WINAPI data_canonical(IDataObject *i, FORMATETC *f, FORMATETC *out) {
    out->ptd = NULL;
    return DATA_S_SAMEFORMATETC;
}
static HRESULT WINAPI data_set(IDataObject *i, FORMATETC *f, STGMEDIUM *m, BOOL release) {
    ((Data *)i)->sets++;
    return E_NOTIMPL;
}

typedef struct {
    IEnumFORMATETC list;
    LONG refs;
    ULONG at;
} List;
static HRESULT WINAPI list_qi(IEnumFORMATETC *i, REFIID iid, void **out) {
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IEnumFORMATETC))
        return E_NOINTERFACE;
    *out = i;
    IEnumFORMATETC_AddRef(i);
    return S_OK;
}
static ULONG WINAPI list_add(IEnumFORMATETC *i) {
    return (ULONG)++((List *)i)->refs;
}
static ULONG WINAPI list_release(IEnumFORMATETC *i) {
    LONG n = --((List *)i)->refs;
    if (!n)
        CoTaskMemFree(i);
    return (ULONG)n;
}
static HRESULT WINAPI list_next(IEnumFORMATETC *i, ULONG n, FORMATETC *out, ULONG *got) {
    FORMATETC all[5];
    ULONG k = 0;
    data_list(all);
    while (k < n && ((List *)i)->at < 5)
        out[k++] = all[((List *)i)->at++];
    if (got)
        *got = k;
    return k == n ? S_OK : S_FALSE;
}
static HRESULT WINAPI list_skip(IEnumFORMATETC *i, ULONG n) {
    ((List *)i)->at += n;
    return S_OK;
}
static HRESULT WINAPI list_reset(IEnumFORMATETC *i) {
    ((List *)i)->at = 0;
    return S_OK;
}
static HRESULT WINAPI list_clone(IEnumFORMATETC *i, IEnumFORMATETC **out) {
    *out = NULL;
    return E_NOTIMPL;
}
static IEnumFORMATETCVtbl list_vt = {list_qi, list_add, list_release, list_next, list_skip, list_reset, list_clone};

static HRESULT WINAPI data_enum(IDataObject *i, DWORD direction, IEnumFORMATETC **out) {
    *out = NULL;
    if (direction != DATADIR_GET)
        return E_NOTIMPL;
    ((Data *)i)->enums++;
    List *l = CoTaskMemAlloc(sizeof *l);
    l->list.lpVtbl = &list_vt;
    l->refs = 1;
    l->at = 0;
    *out = &l->list;
    return S_OK;
}
static HRESULT WINAPI data_advise(IDataObject *i, FORMATETC *f, DWORD advf, IAdviseSink *sink, DWORD *connection) {
    Data *d = (Data *)i;
    return d->holder ? IDataAdviseHolder_Advise(d->holder, i, f, advf, sink, connection) : OLE_E_ADVISENOTSUPPORTED;
}
static HRESULT WINAPI data_unadvise(IDataObject *i, DWORD connection) {
    Data *d = (Data *)i;
    return d->holder ? IDataAdviseHolder_Unadvise(d->holder, connection) : OLE_E_ADVISENOTSUPPORTED;
}
static HRESULT WINAPI data_enum_advise(IDataObject *i, IEnumSTATDATA **out) {
    Data *d = (Data *)i;
    *out = NULL;
    return d->holder ? IDataAdviseHolder_EnumAdvise(d->holder, out) : OLE_E_ADVISENOTSUPPORTED;
}
static IDataObjectVtbl data_vt = {data_qi,  data_add,     data_release, data_get,      data_get_here,   data_query, data_canonical,
                                  data_set, data_enum, data_advise,  data_unadvise, data_enum_advise};
#endif
