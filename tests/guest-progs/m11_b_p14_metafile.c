// level: crt
// link: ole32 user32 gdi32 advapi32 uuid
//
// M11, `m11_b_p14_metafile` (P14, D1414): metafiles as media, in the cache, as
// static objects, as pictures of icons and on the clipboard, with damaged ones and sizes no
// picture has. Self-checking: each value is Microsoft Learn's, [MS-OLEDS]' or
// the SDK headers', or a rule the decision marks as inferred, checked as
// minwine's own.
//
// Native run r2 (52106714478, D1419) went through all of it but for two
// places where Windows ended a part: the rest of `statics` after "an embedded
// object", and that of `icons` after OleGetIconOfClass(NULL), which is not
// called here. Its answers are the ones here; what differs there and is not
// understood is marked "minwine's own".
#define M11_B_P14_METAFILES
#include "m11_b_p14_source.h"

DEFINE_GUID(class_metafile, 0x00000315, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_dib, 0x00000316, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(class_enhanced, 0x00000319, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);

// ------------------------------------------------------------ the pictures' contents

typedef struct {
    BYTE *p;
    UINT n;
} Bytes;

static Bytes windows_bytes(HMETAFILE h) {
    Bytes b = {NULL, GetMetaFileBitsEx(h, 0, NULL)};
    b.p = malloc(b.n + 1);
    GetMetaFileBitsEx(h, b.n, b.p);
    return b;
}
static Bytes enhanced_bytes(HENHMETAFILE h) {
    Bytes b = {NULL, GetEnhMetaFileBits(h, 0, NULL)};
    b.p = malloc(b.n + 1);
    GetEnhMetaFileBits(h, b.n, b.p);
    return b;
}
/// The Windows metafile that has the enhanced one in it.
static Bytes enhanced_in_windows(HENHMETAFILE h) {
    HDC screen = GetDC(NULL);
    Bytes b = {NULL, GetWinMetaFileBits(h, 0, NULL, MM_ANISOTROPIC, screen)};
    b.p = malloc(b.n + 1);
    GetWinMetaFileBits(h, b.n, b.p, MM_ANISOTROPIC, screen);
    ReleaseDC(NULL, screen);
    return b;
}
/// Whether they are the same, and gone.
static int same(Bytes a, Bytes b) {
    int is = a.n && a.n == b.n && !memcmp(a.p, b.p, a.n);
    free(a.p);
    free(b.p);
    return is;
}
static METAFILEPICT pict_of(HGLOBAL h) {
    METAFILEPICT p = {0, 0, 0, NULL};
    if (GlobalSize(h) >= sizeof p) {
        memcpy(&p, GlobalLock(h), sizeof p);
        GlobalUnlock(h);
    }
    return p;
}
static void free_picture(HGLOBAL h) {
    DeleteMetaFile(pict_of(h).hMF);
    GlobalFree(h);
}
/// The bytes of a stream, up to a kilobyte more than are asked for.
static Bytes stream_bytes(IStorage *s, const WCHAR *name) {
    Bytes b = {malloc(65536), 0};
    IStream *t = NULL;
    if (SUCCEEDED(IStorage_OpenStream(s, name, NULL, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, &t))) {
        IStream_Read(t, b.p, 65536, (ULONG *)&b.n);
        IStream_Release(t);
    }
    return b;
}

// ------------------------------------------------------------ what is drawn

enum { WIDE = 40, HIGH = 20 };
static HDC dc;
static DWORD *bits;
static HBITMAP canvas_bitmap;

static void canvas(void) {
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), WIDE, -HIGH, 1, 32, BI_RGB}};
    dc = CreateCompatibleDC(NULL);
    canvas_bitmap = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    SelectObject(dc, canvas_bitmap);
}
static void wipe(void) {
    GdiFlush();
    memset(bits, 0xFF, WIDE * HIGH * 4);
}
static int at(int x, int y) {
    GdiFlush();
    DWORD c = bits[y * WIDE + x] & 0xFFFFFF;
    return c == 0xFFFFFF ? -1 : (int)(c & 0xFF);
}
/// The canvas has the picture's left half in `colour` at the rectangle, and
/// nothing else.
static int shows(int left, int top, int right, int bottom, int colour) {
    int middle = (left + right) / 2, ok = 1;
    for (int y = 0; y < HIGH; y++)
        for (int x = 0; x < WIDE; x++) {
            // The edges are the player's to round.
            int dx = min(abs(x - left), min(abs(x - middle), abs(x + 1 - middle)));
            int dy = min(abs(y - top), min(abs(y - bottom), abs(y + 1 - bottom)));
            if (dx <= 1 || dy <= 1)
                continue;
            int in = x >= left && x < middle && y >= top && y < bottom;
            ok &= at(x, y) == (in ? colour : -1);
        }
    return ok;
}

static IViewObject2 *view_of(void *object) {
    IViewObject2 *v = NULL;
    IUnknown_QueryInterface((IUnknown *)object, &IID_IViewObject2, (void **)&v);
    return v;
}
static HRESULT draw_in(void *object, HDC to, LONG l, LONG t, LONG r, LONG b) {
    RECTL rect = {l, t, r, b};
    IViewObject2 *v = view_of(object);
    HRESULT hr = IViewObject2_Draw(v, DVASPECT_CONTENT, -1, NULL, NULL, NULL, to, &rect, NULL, NULL, 0);
    IViewObject2_Release(v);
    return hr;
}
static int asked_to_go_on;
static BOOL CALLBACK go_on(ULONG_PTR answer) { return asked_to_go_on++, (BOOL)answer; }

// ------------------------------------------------------------ media

static void media(void) {
    HMETAFILE mf = windows_metafile(0x20);
    HGLOBAL h = picture_block(MM_ANISOTROPIC, 2000, 1000, mf);
    HGLOBAL copy = OleDuplicateData(h, CF_METAFILEPICT, 0);
    METAFILEPICT p = pict_of(copy);
    check("a copy of a picture", copy && copy != h && p.hMF && p.hMF != mf);
    check("a copy's place and size", p.mm == MM_ANISOTROPIC && p.xExt == 2000 && p.yExt == 1000);
    check("a copy's records", same(windows_bytes(p.hMF), windows_bytes(mf)));
    STGMEDIUM m = {TYMED_MFPICT, {.hMetaFilePict = copy}, NULL};
    ReleaseStgMedium(&m);
    check("a released picture is gone", !GetMetaFileBitsEx(p.hMF, 0, NULL) && m.tymed == TYMED_NULL);
    check("the first one is not", GetMetaFileBitsEx(mf, 0, NULL) != 0);
    free_picture(h);

    HENHMETAFILE emf = enhanced_metafile(0x20);
    HENHMETAFILE other = OleDuplicateData(emf, CF_ENHMETAFILE, 0);
    check("a copy of an enhanced one", other && other != emf && same(enhanced_bytes(other), enhanced_bytes(emf)));
    m.tymed = TYMED_ENHMF;
    m.hEnhMetaFile = other;
    ReleaseStgMedium(&m);
    check("a released enhanced one is gone", !GetEnhMetaFileBits(other, 0, NULL) && GetEnhMetaFileBits(emf, 0, NULL));

    // What is none.
    HGLOBAL small = block_of("few", 3), dead = picture_block(MM_ANISOTROPIC, 1, 1, (HMETAFILE)(ULONG_PTR)0x1230);
    check("no copy of a small block", !OleDuplicateData(small, CF_METAFILEPICT, 0));
    HGLOBAL of_dead = OleDuplicateData(dead, CF_METAFILEPICT, 0);
    check("a copy of a dead metafile's block", of_dead != NULL);
    if (of_dead)
        GlobalFree(of_dead);
    check("no copy of the wrong kind", !OleDuplicateData(emf, CF_METAFILEPICT, 0));
    m.tymed = TYMED_MFPICT;
    m.hMetaFilePict = small;
    ReleaseStgMedium(&m);
    m.tymed = TYMED_MFPICT;
    m.hMetaFilePict = dead;
    ReleaseStgMedium(&m);
    DeleteEnhMetaFile(emf);
}

// ------------------------------------------------------------ the cache

static FORMATETC windows_etc = {CF_METAFILEPICT, NULL, DVASPECT_CONTENT, -1, TYMED_MFPICT};
static FORMATETC enhanced_etc = {CF_ENHMETAFILE, NULL, DVASPECT_CONTENT, -1, TYMED_ENHMF};

static IOleCache2 *new_cache(void) {
    IOleCache2 *c = NULL;
    CreateDataCache(NULL, &class_source, &IID_IOleCache2, (void **)&c);
    return c;
}
static IDataObject *data_of(void *object) {
    IDataObject *d = NULL;
    IUnknown_QueryInterface((IUnknown *)object, &IID_IDataObject, (void **)&d);
    return d;
}
static IPersistStorage *saver_of(void *object) {
    IPersistStorage *p = NULL;
    IUnknown_QueryInterface((IUnknown *)object, &IID_IPersistStorage, (void **)&p);
    return p;
}
/// Whether the object gives this Windows metafile in this size.
static int gives_windows(void *object, HMETAFILE want, LONG x, LONG y) {
    IDataObject *d = data_of(object);
    STGMEDIUM m = {0};
    HRESULT hr = IDataObject_GetData(d, &windows_etc, &m);
    IDataObject_Release(d);
    if (FAILED(hr) || m.tymed != TYMED_MFPICT)
        return 0;
    METAFILEPICT p = pict_of(m.hMetaFilePict);
    int ok = p.mm == MM_ANISOTROPIC && p.xExt == x && p.yExt == y && p.hMF != want && same(windows_bytes(p.hMF), windows_bytes(want));
    ReleaseStgMedium(&m);
    return ok;
}
static int gives_enhanced(void *object, HENHMETAFILE want) {
    IDataObject *d = data_of(object);
    STGMEDIUM m = {0};
    HRESULT hr = IDataObject_GetData(d, &enhanced_etc, &m);
    IDataObject_Release(d);
    int ok = hr == S_OK && m.tymed == TYMED_ENHMF && m.hEnhMetaFile != want && same(enhanced_bytes(m.hEnhMetaFile), enhanced_bytes(want));
    if (hr == S_OK)
        ReleaseStgMedium(&m);
    return ok;
}

/// A cache with the one metafile or the other goes through a storage.
static void kept(int enhanced) {
    printf("-- %s\n", enhanced ? "enhanced" : "windows");
    HMETAFILE mf = windows_metafile(0x40);
    HENHMETAFILE emf = enhanced_metafile(0x40);
    FORMATETC f = enhanced ? enhanced_etc : windows_etc;
    STGMEDIUM m = {f.tymed, {NULL}, NULL}, got = {0};
    if (enhanced)
        m.hEnhMetaFile = emf;
    else
        m.hMetaFilePict = picture_block(MM_ANISOTROPIC, 2000, 1000, mf);
    IOleCache2 *c = new_cache(), *again = new_cache();
    IDataObject *d = data_of(c);
    IStorage *s = memory_storage(), *t = memory_storage();
    IPersistStorage *p = saver_of(c), *q = saver_of(again);
    DWORD n = 0;
    SIZEL size = {0, 0};
    IPersistStorage_InitNew(p, s);
    FORMATETC bad = f;
    bad.tymed = TYMED_HGLOBAL;
    // The entry is there, on the medium of its format.
    result("cache in memory", IOleCache2_Cache(c, &bad, 0, &n), CACHE_S_FORMATETC_NOTSUPPORTED);
    result("cache", IOleCache2_Cache(c, &f, 0, &n), CACHE_S_SAMECACHE);
    result("blank", draw_in(c, dc, 0, 0, 9, 9), OLE_E_BLANK);
    result("asked while blank", IDataObject_QueryGetData(d, &f), S_FALSE);
    result("set", IOleCache2_SetData(c, &f, &m, FALSE), S_OK);
    result("asked", IDataObject_QueryGetData(d, &f), S_OK);
    result("asked for in memory", IDataObject_QueryGetData(d, &bad), DV_E_TYMED);
    result("got in memory", IDataObject_GetData(d, &bad, &got), DV_E_TYMED);
    check("given", enhanced ? gives_enhanced(c, emf) : gives_windows(c, mf, 2000, 1000));
    wipe();
    result("draw", draw_in(c, dc, 10, 5, 30, 15), S_OK);
    check("drawn", shows(10, 5, 30, 15, 0x40));
    IViewObject2 *v = view_of(c);
    result("extent", IViewObject2_GetExtent(v, DVASPECT_CONTENT, -1, NULL, &size), S_OK);
    check("extent's size", abs(size.cx - 2000) <= 30 && abs(size.cy - 1000) <= 30);
    LOGPALETTE *colours = NULL;
    result("no colours", IViewObject2_GetColorSet(v, DVASPECT_CONTENT, -1, NULL, NULL, NULL, &colours), S_FALSE);
    IViewObject2_Release(v);

    // [MS-OLEDS] 2.3.4: a format of 8 bytes, no device, the aspect, lindex,
    // the flags, a zero, the size, the length, the data, and for a Windows
    // metafile 18 bytes more. An enhanced one is kept as a Windows metafile.
    // The run has a stream that is another, where is not known.
    result("save", IPersistStorage_Save(p, t, FALSE), S_OK);
    Bytes st = stream_bytes(t, L"\2OlePres000"), want = enhanced ? enhanced_in_windows(emf) : windows_bytes(mf);
    DWORD head[10] = {0xFFFFFFFF, f.cfFormat, 4, DVASPECT_CONTENT, 0xFFFFFFFF, 0, 0, size.cx, size.cy, want.n};
    check("stream (minwine's own)", st.n == sizeof head + want.n + (enhanced ? 0 : 18) && !memcmp(st.p, head, sizeof head) &&
                        !memcmp(st.p + sizeof head, want.p, want.n));
    free(st.p);
    free(want.p);
    result("load", IPersistStorage_Load(q, t), S_OK);
    check("given after a load", enhanced ? gives_enhanced(again, emf) : gives_windows(again, mf, 2000, 1000));
    wipe();
    result("draw after a load", draw_in(again, dc, 4, 2, 36, 18), S_OK);
    check("drawn after a load", shows(4, 2, 36, 18, 0x40));
    // From the storage once more, when it is not in memory.
    result("discard", IOleCache2_DiscardCache(again, DISCARDCACHE_NOSAVE), S_OK);
    wipe();
    result("draw after a discard", draw_in(again, dc, 4, 2, 36, 18), S_OK);
    check("drawn after a discard", shows(4, 2, 36, 18, 0x40));

    // Given away it is the cache's.
    result("set and given", IOleCache2_SetData(c, &f, &m, TRUE), S_OK);
    // In the run it is still there: Windows' cache has the handle itself.
    IOleCache2_Release(c);
    IDataObject_Release(d);
    IPersistStorage_Release(p);
    c = NULL;
    check("gone with the cache (inferred)", enhanced ? !GetEnhMetaFileBits(emf, 0, NULL) : !GetMetaFileBitsEx(mf, 0, NULL));
    if (enhanced)
        DeleteMetaFile(mf);
    else
        DeleteEnhMetaFile(emf);
    DROP(q);
    DROP(again);
    DROP(s);
    DROP(t);
}
static void kept_windows(void) { kept(0); }
static void kept_enhanced(void) { kept(1); }

/// A view takes the picture its source has: of several an enhanced metafile
/// first, then a Windows one. The first that it says to have counts, given or
/// not.
static void views(void) {
    static const struct {
        int offers;
        CLIPFORMAT want;
    } each[] = {
        {WINDOWS_MF, CF_METAFILEPICT},
        {ENHANCED_MF, CF_ENHMETAFILE},
        {DIB | ENHANCED_MF, CF_ENHMETAFILE},
        {DIB | WINDOWS_MF | ENHANCED_MF, CF_ENHMETAFILE},
    };
    for (size_t i = 0; i < ARRAYSIZE(each); i++) {
        Source src;
        source_start(&src, each[i].offers, 0x60);
        IOleCache2 *c = new_cache();
        FORMATETC any = {0, NULL, DVASPECT_CONTENT, -1, TYMED_NULL};
        IEnumSTATDATA *e = NULL;
        STATDATA st = {0};
        DWORD n = 0;
        IOleCache2_Cache(c, &any, 0, &n);
        result("fill a view", IOleCache2_InitCache(c, &src.data), S_OK);
        IOleCache2_EnumCache(c, &e);
        IEnumSTATDATA_Next(e, 1, &st, NULL);
        check("a view's format", st.formatetc.cfFormat == each[i].want);
        wipe();
        result("draw a view", draw_in(c, dc, 10, 5, 30, 15), S_OK);
        if (each[i].want != CF_DIB)
            check("view drawn", shows(10, 5, 30, 15, 0x60));
        // It is filled again with the same format only.
        src.colour = 0x80;
        result("fill it again", IOleCache2_UpdateCache(c, &src.data, UPDFCACHE_ALL, NULL), S_OK);
        wipe();
        draw_in(c, dc, 10, 5, 30, 15);
        check("view follows", at(13, 9) == 0x80);
        DROP(e);
        DROP(c);
        source_end(&src);
    }
    Source src;
    source_start(&src, DIB | METAFILE, 0x60);
    IOleCache2 *c = new_cache();
    FORMATETC any = {0, NULL, DVASPECT_CONTENT, -1, TYMED_NULL};
    DWORD n = 0;
    IOleCache2_Cache(c, &any, 0, &n);
    result("one that is not given", IOleCache2_InitCache(c, &src.data), CACHE_E_NOCACHE_UPDATED);
    result("leaves the view blank", draw_in(c, dc, 10, 5, 30, 15), OLE_E_BLANK);
    DROP(c);
    source_end(&src);
}

/// Pictures whose metafile has units of a fixed size: a cache takes only
/// MM_ANISOTROPIC.
static void mappings(void) {
    static const struct {
        LONG mm, x, y, unit_x, unit_y;
        const char *name;
    } each[] = {{MM_HIMETRIC, 2000, 1000, 1, 1, "hundredths"}, {MM_LOMETRIC, 200, 100, 10, 10, "tenths"}, {MM_ISOTROPIC, 2000, 1000, 1, 1, "isotropic"}};
    for (size_t i = 0; i < ARRAYSIZE(each); i++) {
        HDC w = CreateMetaFileW(NULL);
        HBRUSH b = CreateSolidBrush(RGB(0x30, 0x30, 0x30));
        printf("-- %s\n", each[i].name);
        // The y axis goes up.
        LONG up = each[i].mm == MM_ISOTROPIC ? 1 : -1;
        if (up > 0)
            SetWindowExtEx(w, 2000, 1000, NULL);
        SelectObject(w, b);
        PatBlt(w, 0, 0, each[i].x / 2, up * each[i].y, PATCOPY);
        HGLOBAL h = picture_block(each[i].mm, each[i].x, each[i].y, CloseMetaFile(w));
        DeleteObject(b);
        IOleCache2 *c = new_cache();
        STGMEDIUM m = {TYMED_MFPICT, {.hMetaFilePict = h}, NULL};
        DWORD n;
        IOleCache2_Cache(c, &windows_etc, 0, &n);
        result("set", IOleCache2_SetData(c, &windows_etc, &m, FALSE), E_FAIL);
        ReleaseStgMedium(&m);
        result("draw", draw_in(c, dc, 10, 5, 30, 15), OLE_E_BLANK);
        DROP(c);
    }
}

/// Every size a presentation can say, and rectangles of every kind.
static void extremes(void) {
    static const LONG sizes[][2] = {{0, 0}, {1, 1}, {-3, -2}, {0x7FFFFFFF, 0x7FFFFFFF}, {LONG_MIN, LONG_MIN}, {0x7FFFFFFF, 1}, {0, 0x7FFFFFFF}};
    for (size_t i = 0; i < ARRAYSIZE(sizes); i++) {
        HMETAFILE mf = windows_metafile(0x50);
        STGMEDIUM m = {TYMED_MFPICT, {.hMetaFilePict = picture_block(MM_ANISOTROPIC, sizes[i][0], sizes[i][1], mf)}, NULL};
        IOleCache2 *c = new_cache();
        DWORD n;
        IOleCache2_Cache(c, &windows_etc, 0, &n);
        result("set", IOleCache2_SetData(c, &windows_etc, &m, FALSE), S_OK);
        check("size as it was", gives_windows(c, mf, sizes[i][0], sizes[i][1]));
        wipe();
        result("draw", draw_in(c, dc, 10, 5, 30, 15), S_OK);
        // It sets a window, so the size does not matter.
        check("drawn", shows(10, 5, 30, 15, 0x50));
        ReleaseStgMedium(&m);
        DROP(c);
    }
    // Rectangles that are none; the program goes on.
    static const LONG places[][4] = {{5, 5, 5, 5}, {30, 15, 10, 5}, {LONG_MIN, LONG_MIN, LONG_MAX, LONG_MAX}, {LONG_MAX, LONG_MAX, LONG_MIN, LONG_MIN}, {0, 0, LONG_MAX, 1}};
    for (int enhanced = 0; enhanced < 2; enhanced++) {
        IOleCache2 *c = new_cache();
        STGMEDIUM m = {0};
        FORMATETC f = enhanced ? enhanced_etc : windows_etc;
        DWORD n;
        m.tymed = f.tymed;
        if (enhanced)
            m.hEnhMetaFile = enhanced_metafile(0x50);
        else
            m.hMetaFilePict = picture_block(MM_ANISOTROPIC, 2000, 1000, windows_metafile(0x50));
        IOleCache2_Cache(c, &f, 0, &n);
        IOleCache2_SetData(c, &f, &m, TRUE);
        for (size_t i = 0; i < ARRAYSIZE(places); i++)
            result("odd place", draw_in(c, dc, places[i][0], places[i][1], places[i][2], places[i][3]), enhanced || i < 2 ? S_OK : E_FAIL);
        wipe();
        result("draw after them", draw_in(c, dc, 10, 5, 30, 15), S_OK);
        check("drawn after them", shows(10, 5, 30, 15, 0x50));
        DROP(c);
    }
}

// ------------------------------------------------------------ where it is drawn

static void places(void) {
    for (int enhanced = 0; enhanced < 2; enhanced++) {
        printf("-- %s\n", enhanced ? "enhanced" : "windows");
        IOleCache2 *c = new_cache();
        STGMEDIUM m = {0};
        FORMATETC f = enhanced ? enhanced_etc : windows_etc;
        DWORD n;
        m.tymed = f.tymed;
        if (enhanced)
            m.hEnhMetaFile = enhanced_metafile(0x70);
        else
            m.hMetaFilePict = picture_block(MM_ANISOTROPIC, 2000, 1000, windows_metafile(0x70));
        IOleCache2_Cache(c, &f, 0, &n);
        IOleCache2_SetData(c, &f, &m, TRUE);

        // In the DC's own units, which stay as they were.
        SIZE w = {0, 0}, v = {0, 0};
        SetMapMode(dc, MM_ANISOTROPIC);
        SetWindowExtEx(dc, 400, 200, NULL);
        SetViewportExtEx(dc, WIDE, HIGH, NULL);
        wipe();
        result("draw in units", draw_in(c, dc, 100, 50, 300, 150), S_OK);
        check("drawn in units", shows(10, 5, 30, 15, 0x70));
        GetWindowExtEx(dc, &w);
        GetViewportExtEx(dc, &v);
        check("the DC is as it was", GetMapMode(dc) == MM_ANISOTROPIC && w.cx == 400 && w.cy == 200 && v.cx == WIDE && v.cy == HIGH);
        SetMapMode(dc, MM_TEXT);

        // Under a world transform.
        XFORM x = {0.5f, 0, 0, 0.5f, 2, 1}, now;
        SetGraphicsMode(dc, GM_ADVANCED);
        SetWorldTransform(dc, &x);
        wipe();
        result("draw transformed", draw_in(c, dc, 16, 8, 56, 28), S_OK);
        // A Windows one was somewhere else in the run.
        check(enhanced ? "drawn transformed" : "drawn transformed (minwine's own)", shows(10, 5, 30, 15, 0x70));
        GetWorldTransform(dc, &now);
        check("the transform is as it was", !memcmp(&x, &now, sizeof x));
        ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
        SetGraphicsMode(dc, GM_COMPATIBLE);

        // Not for a picture as short as this one; Learn has DRAW_E_ABORT for
        // one that is stopped.
        RECTL r = {10, 5, 30, 15}, window = {0, 0, 400, 200}, inner = {100, 50, 300, 150};
        IViewObject2 *view = view_of(c);
        wipe();
        asked_to_go_on = 0;
        result("not told to stop", IViewObject2_Draw(view, DVASPECT_CONTENT, -1, NULL, NULL, NULL, dc, &r, NULL, go_on, 0), S_OK);
        check("nobody was asked", !asked_to_go_on && shows(10, 5, 30, 15, 0x70));
        wipe();
        result("told to go on", IViewObject2_Draw(view, DVASPECT_CONTENT, -1, NULL, NULL, NULL, dc, &r, NULL, go_on, 1), S_OK);
        check("went on", !asked_to_go_on && shows(10, 5, 30, 15, 0x70));

        // Into metafiles.
        HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
        result("draw into an enhanced one", draw_in(c, e, 100, 50, 300, 150), S_OK);
        HENHMETAFILE emf = CloseEnhMetaFile(e);
        ENHMETAHEADER h = {0};
        GetEnhMetaFileHeader(emf, sizeof h, &h);
        check("it is there", abs(h.rclBounds.left - 100) <= 1 && abs(h.rclBounds.top - 50) <= 1 && abs(h.rclBounds.right - 199) <= 2 &&
                                 abs(h.rclBounds.bottom - 149) <= 2);
        DeleteEnhMetaFile(emf);
        HDC o = CreateMetaFileW(NULL);
        SetWindowOrgEx(o, 0, 0, NULL);
        SetWindowExtEx(o, 400, 200, NULL);
        result("draw into a windows one without its window", IViewObject2_Draw(view, DVASPECT_CONTENT, -1, NULL, NULL, NULL, o, &inner, NULL, NULL, 0), E_INVALIDARG);
        // Only a Windows metafile goes into another.
        result("draw into a windows one", IViewObject2_Draw(view, DVASPECT_CONTENT, -1, NULL, NULL, NULL, o, &inner, &window, NULL, 0), enhanced ? HRESULT_FROM_WIN32(ERROR_ARITHMETIC_OVERFLOW) : S_OK);
        // The outer one's window is its own again.
        SelectObject(o, GetStockObject(BLACK_BRUSH));
        PatBlt(o, 360, 160, 40, 40, PATCOPY);
        HMETAFILE outer = CloseMetaFile(o);
        SetMapMode(dc, MM_ANISOTROPIC);
        SetViewportExtEx(dc, WIDE, HIGH, NULL);
        wipe();
        check("play the outer one", PlayMetaFile(dc, outer));
        SetWindowOrgEx(dc, 0, 0, NULL);
        SetMapMode(dc, MM_TEXT);
        check("the outer one's own", at(38, 18) == 0);
        for (int y = 14; y < HIGH; y++)
            for (int i = 34; i < WIDE; i++)
                bits[y * WIDE + i] = 0xFFFFFF;
        check("the inner one's place", enhanced ? at(13, 9) == -1 : shows(10, 5, 30, 15, 0x70));
        DeleteMetaFile(outer);
        IViewObject2_Release(view);
        DROP(c);
    }
}

// ------------------------------------------------------------ damaged streams

/// A presentation stream with this data, which says it has `n` bytes.
static IStorage *presentation(DWORD cf, LONG x, LONG y, const void *p, ULONG real, DWORD n) {
    IStorage *s = memory_storage();
    DWORD head[10] = {0xFFFFFFFF, cf, 4, DVASPECT_CONTENT, 0xFFFFFFFF, 0, 0, (DWORD)x, (DWORD)y, n};
    BYTE *b = calloc(1, sizeof head + real + 18);
    memcpy(b, head, sizeof head);
    memcpy(b + sizeof head, p, real);
    put_stream(s, L"\2OlePres000", b, sizeof head + real + (cf == CF_METAFILEPICT ? 18 : 0));
    free(b);
    return s;
}
enum { BAD_WINDOWS = E_OUTOFMEMORY, BAD_ENHANCED = (HRESULT)0x80070006 };
/// A cache loads it or does not, and lives on after every use of it. The
/// header is looked at when it is loaded, the records are not.
static void survives(const char *what, IStorage *s, int good, HRESULT loads) {
    IOleCache2 *c = new_cache();
    IPersistStorage *p = saver_of(c);
    IDataObject *d = data_of(c);
    IStorage *t = memory_storage();
    STGMEDIUM m = {0};
    HRESULT hr = IPersistStorage_Load(p, s);
    printf("-- %s\n", what);
    result("load", hr, loads);
    int own = loads == S_OK && !good; // The run gave and drew something.
    HRESULT w = IDataObject_GetData(d, &windows_etc, &m);
    if (w == S_OK)
        ReleaseStgMedium(&m);
    HRESULT e = IDataObject_GetData(d, &enhanced_etc, &m);
    if (e == S_OK)
        ReleaseStgMedium(&m);
    check(own ? "given (minwine's own)" : "given", good ? w == S_OK || e == S_OK : FAILED(w) && FAILED(e));
    wipe();
    hr = draw_in(c, dc, 10, 5, 30, 15);
    check(own ? "drawn (minwine's own)" : "drawn", good ? hr == S_OK : FAILED(hr) && at(13, 9) == -1);
    SIZEL size;
    IViewObject2 *v = view_of(c);
    check("extent", (IViewObject2_GetExtent(v, DVASPECT_CONTENT, -1, NULL, &size) == S_OK) == (loads == S_OK));
    IViewObject2_Release(v);
    result("save", IPersistStorage_Save(p, t, FALSE), S_OK);
    if (loads == S_OK)
        check("saved as it was (minwine's own)", same(stream_bytes(s, L"\2OlePres000"), stream_bytes(t, L"\2OlePres000")));
    DROP(d);
    DROP(p);
    check("let go", IOleCache2_Release(c) == 0);
    DROP(t);
    DROP(s);
}
static void put32(Bytes b, UINT at, DWORD v) { memcpy(b.p + at, &v, 4); }
static Bytes copy_of(Bytes b) {
    Bytes c = {malloc(b.n + 1), b.n};
    memcpy(c.p, b.p, b.n);
    return c;
}
#define ONE(cf, what, b, good, loads) survives(what, presentation(cf, 2000, 1000, (b).p, (b).n, (b).n), good, loads)

static void damaged(void) {
    HMETAFILE mf = windows_metafile(0x90);
    HENHMETAFILE emf = enhanced_metafile(0x90);
    Bytes w = windows_bytes(mf), e = enhanced_bytes(emf), inside = enhanced_in_windows(emf), b;
    DeleteMetaFile(mf);
    DeleteEnhMetaFile(emf);
    ONE(CF_METAFILEPICT, "a whole one", w, 1, S_OK);
    ONE(CF_ENHMETAFILE, "a whole enhanced one", inside, 1, S_OK);
    free(inside.p);
    ONE(CF_ENHMETAFILE, "an enhanced one's own bytes", e, 0, BAD_ENHANCED);
    survives("no size", presentation(CF_METAFILEPICT, 0, 0, w.p, w.n, w.n), 1, S_OK);
    survives("the largest size", presentation(CF_METAFILEPICT, -1, -1, w.p, w.n, w.n), 1, S_OK);
    survives("a huge size", presentation(CF_ENHMETAFILE, 0x7FFFFFFF, 0x7FFFFFFF, e.p, e.n, e.n), 0, BAD_ENHANCED);

    b = w;
    b.n = 10;
    ONE(CF_METAFILEPICT, "half a header", b, 0, BAD_WINDOWS);
    b.n = 18;
    ONE(CF_METAFILEPICT, "a header alone", b, 0, BAD_WINDOWS);
    b.n = w.n - 3;
    ONE(CF_METAFILEPICT, "no end", b, 0, BAD_WINDOWS);
    b.n = 1;
    ONE(CF_METAFILEPICT, "one byte", b, 0, BAD_WINDOWS);
    b = copy_of(w);
    put32(b, 18, 0);
    ONE(CF_METAFILEPICT, "a record of no size", b, 0, S_OK);
    put32(b, 18, 0xFFFFFFFF);
    ONE(CF_METAFILEPICT, "a record of the largest size", b, 0, S_OK);
    put32(b, 18, 0x80000001);
    ONE(CF_METAFILEPICT, "a record whose size overflows", b, 0, S_OK);
    free(b.p);
    b = copy_of(w);
    // More handles than it makes, and a largest record that is none.
    b.p[10] = b.p[11] = 0xFF;
    put32(b, 12, 0xFFFFFFFF);
    ONE(CF_METAFILEPICT, "counts too large", b, 1, S_OK);
    memset(b.p, 0xCC, b.n);
    ONE(CF_METAFILEPICT, "noise", b, 0, BAD_WINDOWS);
    free(b.p);

    b = e;
    b.n = 60;
    ONE(CF_ENHMETAFILE, "half an enhanced header", b, 0, BAD_ENHANCED);
    b.n = 108;
    ONE(CF_ENHMETAFILE, "an enhanced header alone", b, 0, BAD_ENHANCED);
    b.n = e.n - 4;
    ONE(CF_ENHMETAFILE, "an enhanced one cut short", b, 0, BAD_ENHANCED);
    b = copy_of(e);
    put32(b, 48, 0xFFFFFFFF);
    ONE(CF_ENHMETAFILE, "more bytes than there are", b, 0, BAD_ENHANCED);
    free(b.p);
    b = copy_of(e);
    put32(b, 4, 0xFFFFFFFC);
    ONE(CF_ENHMETAFILE, "a header larger than all", b, 0, BAD_ENHANCED);
    memset(b.p, 0xCC, b.n);
    ONE(CF_ENHMETAFILE, "enhanced noise", b, 0, BAD_ENHANCED);
    free(b.p);
    // A Windows metafile is what an enhanced one is kept as.
    ONE(CF_ENHMETAFILE, "the one as the other", w, 1, S_OK);
    ONE(CF_METAFILEPICT, "the other as the one", e, 0, BAD_WINDOWS);

    // A length the stream does not have: no picture is made for one that
    // nothing can have; of another what is there is read.
    static const DWORD lengths[] = {0x7FFFFFFF, 0xFFFFFFFF, 0x10000};
    for (size_t i = 0; i < ARRAYSIZE(lengths); i++) {
        IStorage *s = presentation(CF_METAFILEPICT, 2000, 1000, w.p, w.n, lengths[i]);
        IOleCache2 *c = new_cache();
        IPersistStorage *p = saver_of(c);
        check("a length that is not there", FAILED(IPersistStorage_Load(p, s)) == (lengths[i] != 0x10000));
        DROP(p);
        DROP(c);
        DROP(s);
    }

    // As data that is given to a cache.
    IOleCache2 *c = new_cache();
    DWORD n;
    IOleCache2_Cache(c, &windows_etc, 0, &n);
    IOleCache2_Cache(c, &enhanced_etc, 0, &n);
    STGMEDIUM m = {TYMED_MFPICT, {.hMetaFilePict = picture_block(MM_ANISOTROPIC, 1, 1, (HMETAFILE)(ULONG_PTR)0x4560)}, NULL};
    check("set a dead one", FAILED(IOleCache2_SetData(c, &windows_etc, &m, FALSE)));
    GlobalFree(m.hMetaFilePict);
    m.hMetaFilePict = block_of("few", 3);
    check("set a small one", FAILED(IOleCache2_SetData(c, &windows_etc, &m, FALSE)));
    GlobalFree(m.hMetaFilePict);
    m.hMetaFilePict = picture_block(77, 1, 1, windows_metafile(1));
    check("set one in no mode", FAILED(IOleCache2_SetData(c, &windows_etc, &m, FALSE)));
    free_picture(m.hMetaFilePict);
    m.tymed = TYMED_ENHMF;
    m.hEnhMetaFile = (HENHMETAFILE)(ULONG_PTR)0x4560;
    check("set a dead enhanced one", FAILED(IOleCache2_SetData(c, &enhanced_etc, &m, FALSE)));
    DROP(c);
    free(w.p);
    free(e.p);
}

// ------------------------------------------------------------ objects

static CLSID class_in(IStorage *s) {
    CLSID c = {0};
    ReadClassStg(s, &c);
    return c;
}

static void statics(void) {
    static const struct {
        int offers;
        CLIPFORMAT asked, want;
        const CLSID *clsid;
    } each[] = {
        {WINDOWS_MF, 0, CF_METAFILEPICT, &class_metafile},
        {ENHANCED_MF, 0, CF_ENHMETAFILE, &class_enhanced},
        {DIB | WINDOWS_MF | ENHANCED_MF, CF_ENHMETAFILE, CF_ENHMETAFILE, &class_enhanced},
        {DIB | WINDOWS_MF | ENHANCED_MF, CF_METAFILEPICT, CF_METAFILEPICT, &class_metafile},
        {DIB | WINDOWS_MF | ENHANCED_MF, CF_DIB, CF_DIB, &class_dib},
        // As a view takes them.
        {DIB | WINDOWS_MF | ENHANCED_MF, 0, CF_ENHMETAFILE, &class_enhanced},
    };
    Source src;
    IOleObject *o = NULL;
    IStorage *s;
    for (size_t i = 0; i < ARRAYSIZE(each); i++) {
        printf("-- static %zu\n", i);
        source_start(&src, each[i].offers, 0xA0);
        s = memory_storage();
        FORMATETC f = etc(each[i].asked, each[i].asked == CF_DIB ? TYMED_HGLOBAL : each[i].asked == CF_METAFILEPICT ? TYMED_MFPICT : TYMED_ENHMF);
        // Without a list of its formats, for a class without a key, there is
        // nothing to make; with its own list no run has shown it.
        result("query", OleQueryCreateFromData(&src.data), S_FALSE);
        result("nothing to make", OleCreateFromData(&src.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), DV_E_FORMATETC);
        src.lists = 1;
        result("query with a list", OleQueryCreateFromData(&src.data), OLE_S_STATIC);
        result("no object of it", OleCreateFromData(&src.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), OLE_E_STATIC);
        if (!each[i].asked)
            result("no format on a medium", OleCreateStaticFromData(&src.data, &IID_IOleObject, OLERENDER_DRAW, &f, NULL, s, (void **)&o), DV_E_TYMED);
        result("create", OleCreateStaticFromData(&src.data, &IID_IOleObject, each[i].asked ? OLERENDER_FORMAT : OLERENDER_DRAW, each[i].asked ? &f : NULL, NULL, s, (void **)&o), S_OK);
        if (!o)
            continue;
        CLSID c = {0}, in = class_in(s);
        IOleObject_GetUserClassID(o, &c);
        check("class", IsEqualCLSID(&c, each[i].clsid) && IsEqualCLSID(&in, each[i].clsid));
        CLIPFORMAT cf = 0;
        ReadFmtUserTypeStg(s, &cf, NULL);
        check("format", cf == each[i].want);
        wipe();
        result("draw", draw_in(o, dc, 10, 5, 30, 15), S_OK);
        if (each[i].want != CF_DIB) {
            check("drawn", shows(10, 5, 30, 15, 0xA0));
            SIZEL size = {0, 0};
            result("extent", IOleObject_GetExtent(o, DVASPECT_CONTENT, &size), S_OK);
            check("extent's size", abs(size.cx - 2000) <= 30 && abs(size.cy - 1000) <= 30);
        }
        IStorage *t = memory_storage();
        IPersistStorage *p = saver_of(o);
        result("save", OleSave(p, t, FALSE), S_OK);
        DROP(p);
        DROP(o);
        Bytes b = stream_bytes(t, L"CONTENTS");
        if (each[i].want == CF_METAFILEPICT) {
            // Learn, OleSave: a placeable metafile.
            HMETAFILE mf = SetMetaFileBitsEx(b.n - 22, b.p + 22);
            WORD word[11], sum = 0;
            memcpy(word, b.p, sizeof word);
            for (int j = 0; j < 11; j++)
                sum ^= word[j];
            check("contents", b.n > 22 && word[0] == 0xCDD7 && word[1] == 0x9AC6 && !sum && mf);
            check("contents' size", word[7] && abs((word[5] - word[3]) * 2540 / word[7] - 2000) <= 20);
            DeleteMetaFile(mf);
        } else if (each[i].want == CF_ENHMETAFILE) {
            HENHMETAFILE emf = SetEnhMetaFileBits(b.n, b.p);
            // The run has other bytes, which are not known.
            check("contents (minwine's own)", emf != NULL);
            DeleteEnhMetaFile(emf);
        } else {
            check("contents", b.n > 14 && !memcmp(b.p, "BM", 2));
        }
        result("load", OleLoad(t, &IID_IOleObject, NULL, (void **)&o), S_OK);
        wipe();
        result("draw after a load", draw_in(o, dc, 10, 5, 30, 15), S_OK);
        if (each[i].want != CF_DIB)
            check("drawn after a load", shows(10, 5, 30, 15, 0xA0));
        DROP(o);
        // Cut short, its bytes are nobody's picture: that shows when it is
        // drawn.
        for (UINT n = 0; n < b.n; n += n < 30 ? 7 : 40) {
            put_stream(t, L"CONTENTS", b.p, n);
            HRESULT hr = OleLoad(t, &IID_IOleObject, NULL, (void **)&o);
            HRESULT drawn = hr == S_OK ? draw_in(o, dc, 0, 0, 5, 5) : S_OK;
            if (hr != S_OK || SUCCEEDED(drawn)) {
                check("a static object cut short", 0);
                printf("  at %u of %u: %08lx %08lx\n", n, b.n, (unsigned long)hr, (unsigned long)drawn);
            }
            if (hr == S_OK)
                DROP(o);
        }
        free(b.p);
        DROP(t);
        DROP(s);
        check("source let go", src.refs == 1);
        source_end(&src);
    }
    source_start(&src, WINDOWS_MF, 1);
    s = memory_storage();
    FORMATETC f = etc(CF_ENHMETAFILE, TYMED_ENHMF);
    result("a format it does not have", OleCreateStaticFromData(&src.data, &IID_IOleObject, OLERENDER_FORMAT, &f, NULL, s, (void **)&o), DV_E_FORMATETC);
    // Learn: the two are no use here.
    result("nothing drawn", OleCreateStaticFromData(&src.data, &IID_IOleObject, OLERENDER_NONE, NULL, NULL, s, (void **)&o), E_INVALIDARG);
    result("as it is", OleCreateStaticFromData(&src.data, &IID_IOleObject, OLERENDER_ASIS, NULL, NULL, s, (void **)&o), E_INVALIDARG);
    check("no object", !o);
    DROP(s);
    // An object whose picture is a metafile (no run has shown it).
    src.offers = EMBEDDED | WINDOWS_MF;
    src.lists = 1;
    s = memory_storage();
    result("an embedded object", OleCreateFromData(&src.data, &IID_IOleObject, OLERENDER_DRAW, NULL, NULL, s, (void **)&o), S_OK);
    src.colour = 0xB0;
    wipe();
    result("draw it", draw_in(o, dc, 10, 5, 30, 15), S_OK);
    check("it is drawn", shows(10, 5, 30, 15, 1));
    if (o)
        DROP(o);
    DROP(s);
    source_end(&src);
}

// ------------------------------------------------------------ icons

typedef struct {
    int comments, texts, dibs, after;
    char comment[4][300], text[4][100];
} Seen;
static int CALLBACK on_record(HDC to, HANDLETABLE *t, METARECORD *r, int n, LPARAM p) {
    Seen *s = (Seen *)p;
    const char *b = (const char *)&r->rdParm[2];
    if (r->rdFunction == META_ESCAPE && r->rdParm[0] == MFCOMMENT && s->comments < 4) {
        // Those of another meaning have a signature.
        if (r->rdParm[1] < 300)
            memcpy(s->comment[s->comments++], b, r->rdParm[1]);
        if (s->texts)
            s->after = 1;
    } else if (r->rdFunction == META_TEXTOUT && s->texts < 4) {
        memcpy(s->text[s->texts++], &r->rdParm[1], min(r->rdParm[0], 99));
    } else if (r->rdFunction == META_EXTTEXTOUT && s->texts < 4) {
        memcpy(s->text[s->texts++], &r->rdParm[4 + (r->rdParm[3] & 6 ? 4 : 0)], min(r->rdParm[2], 99));
    }
    s->dibs += r->rdFunction == META_STRETCHDIB || r->rdFunction == META_DIBSTRETCHBLT || r->rdFunction == META_DIBBITBLT;
    return 1;
}
static Seen seen_in(HGLOBAL h) {
    static Seen s;
    memset(&s, 0, sizeof s);
    EnumMetaFile(NULL, pict_of(h).hMF, on_record, (LPARAM)&s);
    return s;
}
/// A picture of an icon: what every one has.
static Seen iconic(const char *what, HGLOBAL h) {
    METAFILEPICT p = pict_of(h);
    printf("-- %s\n", what);
    check("picture", h && p.mm == MM_ANISOTROPIC && p.xExt > 0 && p.yExt > 0 && p.hMF);
    Seen s = seen_in(h);
    check("icon", s.dibs >= 2 && s.comments >= 1 && !strcmp(s.comment[0], "IconOnly"));
    return s;
}
/// An icon of 32 by 32, its left half in green.
static HICON green(void) {
    HDC screen = GetDC(NULL), m = CreateCompatibleDC(screen);
    HBITMAP colour = CreateCompatibleBitmap(screen, 32, 32);
    BYTE and[128];
    for (int i = 0; i < 128; i++)
        and[i] = i % 4 < 2 ? 0 : 0xFF;
    HBITMAP mask = CreateBitmap(32, 32, 1, 1, and);
    HGDIOBJ old = SelectObject(m, colour);
    PatBlt(m, 0, 0, 32, 32, BLACKNESS);
    HBRUSH b = CreateSolidBrush(RGB(0, 0xC0, 0));
    HGDIOBJ was = SelectObject(m, b);
    PatBlt(m, 0, 0, 16, 32, PATCOPY);
    SelectObject(m, was);
    SelectObject(m, old);
    DeleteObject(b);
    ICONINFO i = {TRUE, 0, 0, mask, colour};
    HICON h = CreateIconIndirect(&i);
    DeleteObject(mask);
    DeleteObject(colour);
    DeleteDC(m);
    ReleaseDC(NULL, screen);
    return h;
}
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
}
#define CLASS_KEY L"CLSID\\{7B1F0C55-0014-4A6E-9C02-0123456789AB}"

static void icons(void) {
    HICON h = green();
    check("no picture of no icon", !OleMetafilePictFromIconAndLabel(NULL, L"label", NULL, 0));
    HGLOBAL g = OleMetafilePictFromIconAndLabel((HICON)(ULONG_PTR)0x1230, L"label", NULL, 0);
    check("a picture of what is no icon", g != NULL);
    if (g)
        free_picture(g);
    g = OleMetafilePictFromIconAndLabel(h, NULL, NULL, 0);
    Seen s = iconic("an icon alone", g);
    // What more there is in the run is not known; perhaps an empty text.
    check("nothing else (minwine's own)", s.comments == 1 && s.texts == 0);
    METAFILEPICT p = pict_of(g);
    check("as wide as the icon (minwine's own)", abs(p.xExt * GetDeviceCaps(dc, LOGPIXELSX) / 2540 - 32) <= 1);
    check("higher than wide (minwine's own)", p.yExt > p.xExt);
    // Drawn by a cache, its left half is there.
    STGMEDIUM m = {TYMED_MFPICT, {.hMetaFilePict = g}, NULL};
    FORMATETC f = windows_etc;
    f.dwAspect = DVASPECT_ICON;
    IOleCache2 *c = new_cache();
    DWORD n;
    RECT r = {4, 2, 36, 18};
    result("cache it", IOleCache2_Cache(c, &f, ADVF_NODATA, &n), S_OK);
    result("set it", IOleCache2_SetData(c, &f, &m, TRUE), S_OK);
    wipe();
    result("draw it", OleDraw((IUnknown *)c, DVASPECT_ICON, dc, &r), S_OK);
    GdiFlush();
    check("it is drawn (minwine's own)", (bits[6 * WIDE + 10] & 0xFFFFFF) == 0x00C000 && at(30, 6) == -1 && at(2, 6) == -1);
    DROP(c);

    g = OleMetafilePictFromIconAndLabel(h, L"a label", L"C:\\icons.dll", 7);
    s = iconic("an icon of a file", g);
    check("label", s.texts == 1 && !strcmp(s.text[0], "a label"));
    check("where it is from", s.comments == 3 && !strcmp(s.comment[1], "C:\\icons.dll") && !strcmp(s.comment[2], "7") && s.after);
    // There is room for a label without one.
    check("no higher with a label", pict_of(g).yExt == p.yExt);
    free_picture(g);
    // Learn: the first icon of a file has no comment.
    g = OleMetafilePictFromIconAndLabel(h, L"", L"C:\\icons.dll", 0);
    s = iconic("the first icon", g);
    check("no comment of it (minwine's own)", s.comments == 1 && s.texts == 0);
    free_picture(g);

    // Labels no icon has.
    WCHAR *many = malloc(100001 * sizeof(WCHAR));
    for (int i = 0; i < 100000; i++)
        many[i] = i % 7 ? 'x' : ' ';
    many[100000] = 0;
    g = OleMetafilePictFromIconAndLabel(h, many, many, 0xFFFFFFFF);
    p = pict_of(g);
    check("a label of a hundred thousand", g && p.xExt > 0 && p.yExt > 0 && p.yExt < 200000);
    if (g)
        free_picture(g);
    for (int i = 0; i < 100000; i++)
        many[i] = 'w';
    g = OleMetafilePictFromIconAndLabel(h, many, NULL, 0);
    check("a word of a hundred thousand", g && pict_of(g).xExt > 0);
    if (g)
        free_picture(g);
    free(many);
    DestroyIcon(h);

    // By class and by file: no run has shown these.
    drop_key(CLASS_KEY);
    g = OleGetIconOfClass(&class_source, NULL, TRUE);
    s = iconic("a class nobody registered", g);
    check("its label", s.texts == 1 && !strcmp(s.text[0], "Document"));
    free_picture(g);
    put(CLASS_KEY, L"Kind of Thing");
    put(CLASS_KEY L"\\DefaultIcon", L"%SystemRoot%\\system32\\user32.dll,1");
    g = OleGetIconOfClass(&class_source, L"mine", FALSE);
    s = iconic("a class with a label", g);
    check("its label", s.texts == 1 && !strcmp(s.text[0], "mine"));
    free_picture(g);
    g = OleGetIconOfClass(&class_source, L"mine", TRUE);
    s = iconic("a class with its type", g);
    check("its label", s.texts >= 1 && !strncmp(s.text[0], "Kind of", 7));
    free_picture(g);
    check("no file", !OleGetIconOfFile(NULL, TRUE));
    const WCHAR *name = temp_name(L"p14pic.p14m");
    FILE *fp = _wfopen(name, L"wb");
    fputs("x", fp);
    fclose(fp);
    g = OleGetIconOfFile((LPOLESTR)name, TRUE);
    s = iconic("a file", g);
    check("its label", s.texts >= 1 && !strncmp(s.text[0], "p14pic", 6));
    free_picture(g);
    g = OleGetIconOfFile((LPOLESTR)name, FALSE);
    s = iconic("a file without a class", g);
    check("its label", s.texts == 1 && !strcmp(s.text[0], "Document"));
    free_picture(g);
    put(L".p14m", L"P14.Metafile");
    put(L"P14.Metafile\\CLSID", L"{7B1F0C55-0014-4A6E-9C02-0123456789AB}");
    g = OleGetIconOfFile((LPOLESTR)name, FALSE);
    s = iconic("a file with a class", g);
    check("its label", s.texts >= 1 && !strncmp(s.text[0], "Kind of", 7));
    free_picture(g);
    DeleteFileW(name);
    drop_key(CLASS_KEY);
    drop_key(L".p14m");
    drop_key(L"P14.Metafile");
}

// ------------------------------------------------------------ the clipboard

static HWND holder;

/// Put one format on the clipboard, and leave it open for reading.
static HANDLE give(UINT cf, HANDLE h) {
    OpenClipboard(holder);
    EmptyClipboard();
    HANDLE has = SetClipboardData(cf, h);
    CloseClipboard();
    OpenClipboard(holder);
    return has;
}
static void clipboard(void) {
    holder = CreateWindowExA(0, "STATIC", "holder", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    HENHMETAFILE emf = enhanced_metafile(0x50);
    check("an enhanced one is given", give(CF_ENHMETAFILE, emf) == emf);
    check("both are there", CountClipboardFormats() == 2 && EnumClipboardFormats(0) == CF_ENHMETAFILE &&
                                EnumClipboardFormats(CF_ENHMETAFILE) == CF_METAFILEPICT &&
                                IsClipboardFormatAvailable(CF_METAFILEPICT));
    HGLOBAL h = GetClipboardData(CF_METAFILEPICT);
    METAFILEPICT p = pict_of(h);
    ENHMETAHEADER head = {.iType = 0};
    GetEnhMetaFileHeader(emf, sizeof head, &head);
    check("as a windows one", p.mm == MM_ANISOTROPIC && GetMetaFileBitsEx(p.hMF, 0, NULL) != 0);
    check("of its size", p.xExt == head.rclFrame.right - head.rclFrame.left && p.yExt == head.rclFrame.bottom - head.rclFrame.top);
    check("the same when asked again", GetClipboardData(CF_METAFILEPICT) == h);
    check("the enhanced one is as it was", GetClipboardData(CF_ENHMETAFILE) == emf);
    EmptyClipboard();
    check("both are gone", !GetEnhMetaFileBits(emf, 0, NULL) && !GetMetaFileBitsEx(p.hMF, 0, NULL));
    CloseClipboard();

    HMETAFILE mf = windows_metafile(0x60);
    h = picture_block(MM_ANISOTROPIC, 2000, 1000, mf);
    check("a windows one is given", give(CF_METAFILEPICT, h) == h);
    check("both are there again", CountClipboardFormats() == 2 && EnumClipboardFormats(0) == CF_METAFILEPICT &&
                                      EnumClipboardFormats(CF_METAFILEPICT) == CF_ENHMETAFILE);
    emf = GetClipboardData(CF_ENHMETAFILE);
    check("as an enhanced one", GetEnhMetaFileHeader(emf, sizeof head, &head) == sizeof head);
    // Its frame is the picture's size, give or take a pixel.
    LONG w = head.rclFrame.right - head.rclFrame.left, t = head.rclFrame.bottom - head.rclFrame.top;
    check("of its size", w > 1900 && w < 2100 && t > 900 && t < 1100);
    wipe();
    RECT r = {10, 10, 50, 30};
    PlayEnhMetaFile(dc, emf, &r);
    check("it draws the picture", shows(10, 10, 50, 30, 0x60));

    // Setting it again lets go of the old one.
    HMETAFILE other = windows_metafile(0x70);
    HGLOBAL again = picture_block(MM_ANISOTROPIC, 2000, 1000, other);
    check("replaced", SetClipboardData(CF_METAFILEPICT, again) == again && !GetMetaFileBitsEx(mf, 0, NULL));
    EmptyClipboard();
    check("gone as well", !GetMetaFileBitsEx(other, 0, NULL));
    CloseClipboard();

    // What cannot be converted.
    h = picture_block(MM_ANISOTROPIC, 1, 1, (HMETAFILE)(ULONG_PTR)0x1230);
    give(CF_METAFILEPICT, h);
    check("a dead one has no enhanced one", !GetClipboardData(CF_ENHMETAFILE));
    EmptyClipboard();
    CloseClipboard();
    give(CF_METAFILEPICT, block_of("few", 3));
    check("nor has a short block", !GetClipboardData(CF_ENHMETAFILE));
    EmptyClipboard();
    CloseClipboard();
    mf = windows_metafile(0x10);
    give(CF_METAFILEPICT, picture_block(MM_ANISOTROPIC, 0x7FFFFFFF, 0x7FFFFFFF, mf));
    emf = GetClipboardData(CF_ENHMETAFILE);
    check("one of a huge size", !emf || GetEnhMetaFileBits(emf, 0, NULL) != 0);
    EmptyClipboard();
    CloseClipboard();
    DestroyWindow(holder);
}

/// The two formats, one list at a time.
static ULONG both_at;
static HRESULT WINAPI both_qi(IEnumFORMATETC *i, REFIID iid, void **out) { return *out = i, S_OK; }
static ULONG WINAPI both_ref(IEnumFORMATETC *i) { return 1; }
static HRESULT WINAPI both_next(IEnumFORMATETC *i, ULONG n, FORMATETC *f, ULONG *got) {
    ULONG k = 0;
    while (k < n && both_at < 2)
        f[k++] = both_at++ ? enhanced_etc : windows_etc;
    if (got)
        *got = k;
    return k == n ? S_OK : S_FALSE;
}
static HRESULT WINAPI both_skip(IEnumFORMATETC *i, ULONG n) { return both_at += n, both_at <= 2 ? S_OK : S_FALSE; }
static HRESULT WINAPI both_reset(IEnumFORMATETC *i) { return both_at = 0, S_OK; }
static HRESULT WINAPI both_clone(IEnumFORMATETC *i, IEnumFORMATETC **out) { return *out = NULL, E_NOTIMPL; }
static IEnumFORMATETCVtbl both_vt = {both_qi, both_ref, both_ref, both_next, both_skip, both_reset, both_clone};
static IEnumFORMATETC both = {&both_vt};
static HRESULT WINAPI both_enum(IDataObject *i, DWORD d, IEnumFORMATETC **out) { return both_at = 0, *out = &both, S_OK; }

/// OLE's clipboard gives both metafiles, before and after it is flushed.
static void offered(void) {
    Source src;
    source_start(&src, WINDOWS_MF | ENHANCED_MF, 0x30);
    // The source names its formats, as a clipboard's must.
    IDataObjectVtbl listing = *src.data.lpVtbl;
    listing.EnumFormatEtc = both_enum;
    src.data.lpVtbl = &listing;
    HMETAFILE mf = windows_metafile(0x30);
    HENHMETAFILE emf = enhanced_metafile(0x30);
    result("offer", OleSetClipboard(&src.data), S_OK);
    for (int flushed = 0; flushed < 2; flushed++) {
        IDataObject *d = NULL;
        result("get", OleGetClipboard(&d), S_OK);
        check("gives the windows one", gives_windows(d, mf, 2000, 1000));
        check("gives the enhanced one", gives_enhanced(d, emf));
        DROP(d);
        if (!flushed)
            result("flush", OleFlushClipboard(), S_OK);
    }
    result("clear", OleSetClipboard(NULL), S_OK);
    DeleteMetaFile(mf);
    DeleteEnhMetaFile(emf);
    src.data.lpVtbl = &source_data_vt;
    source_end(&src);
}

int main(void) {
    OleInitialize(NULL);
    source_formats();
    canvas();
    part("media", media);
    part("a windows metafile", kept_windows);
    part("an enhanced metafile", kept_enhanced);
    part("views", views);
    part("mappings", mappings);
    part("extremes", extremes);
    part("places", places);
    part("damaged", damaged);
    part("statics", statics);
    part("icons", icons);
    part("clipboard", clipboard);
    part("the OLE clipboard", offered);
    DeleteDC(dc);
    DeleteObject(canvas_bitmap);
    OleUninitialize();
    return finish();
}
