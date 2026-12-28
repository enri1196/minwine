// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1491, observation only: what native run D26 left open of oleaut32's font
// and picture: what is left of each palette after each call, who hears of a
// weight that is put as "bold", an italic flag of -1, the file of a picture that
// is loaded again, a picture without a description that changes. It prints names,
// numbers and answers.
#define ANOTHER_REST_PROBE
#include "m11_typed_rest_probe.c"

// ------------------------------------------------------------ palettes

static HPALETTE palette_of(int n) {
    LOGPALETTE *l = calloc(1, sizeof *l + 8 * sizeof(PALETTEENTRY));
    l->palVersion = 0x300, l->palNumEntries = (WORD)n;
    return CreatePalette(l);
}
/// A palette is known by how many colours it has.
static int colours(HPALETTE p) {
    WORD n = 0;
    return GetObjectW(p, sizeof n, &n) ? n : 0;
}
static HPALETTE first, second;
static LONG at_first;
static void state(const char *what, IPicture *p, HRESULT hr) {
    OLE_HANDLE h = 0xDEAD;
    printf("  %s: %08lx", what, HR(hr));
    if (p) {
        hr = IPicture_get_hPal(p, &h);
        const HPALETTE of = (HPALETTE)(LONG_PTR)(LONG)h;
        printf(", get %08lx %s", HR(hr), !h ? "none" : h == 0xDEAD ? "not written" : of == first ? "the first" : of == second ? "the second" : "another");
    }
    printf(", colours %d and %d, %ld objects more\n", colours(first), colours(second), objects() - at_first), fflush(stdout);
}
static OLE_HANDLE number(HPALETTE p) { return (OLE_HANDLE)(ULONG_PTR)p; }
static void each_step(void) {
    static const char *const orders[] = {"", "s", "0", "s0", "ss", "sf", "f", "ff0", "s0s0", "0s"};
    IPicture_Release(of_kind(1));
    for (int own = 0; own < 3; own++)
        for (size_t i = 0; i < COUNT(orders); i++) {
            IPicture *p = NULL;
            first = palette_of(3), second = palette_of(5);
            PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_BITMAP, .bmp = {a_bitmap(), first}};
            at_first = objects();
            HRESULT hr = S_OK;
            if (own == 2) p = loaded(&bmp, sizeof bmp);
            else hr = OleCreatePictureIndirect(&d, &IID_IPicture, own, (void **)&p);
            printf("%s, order \"%s\"\n", own == 2 ? "loaded" : own ? "own" : "not own", orders[i]);
            state("made", p, hr);
            for (const char *c = orders[i]; *c; c++) {
                hr = IPicture_set_hPal(p, *c == '0' ? 0 : number(*c == 's' ? second : first));
                state(*c == '0' ? "put none" : *c == 's' ? "put the second" : "put the first", p, hr);
            }
            hr = (HRESULT)IPicture_Release(p), state("released", NULL, hr);
        }
}
/// Many at once: what is left of 20 pictures.
static void sums(void) {
    static const char *const orders[] = {"", "s", "s0", "0", "f", "sf"};
    IPicture_Release(of_kind(1));
    for (int own = 0; own < 3; own++)
        for (size_t i = 0; i < COUNT(orders); i++) {
            const LONG before = objects();
            int a = 0, b = 0;
            for (int n = 0; n < 20; n++) {
                IPicture *p = NULL;
                first = palette_of(3), second = palette_of(5);
                PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_BITMAP, .bmp = {a_bitmap(), first}};
                if (own == 2) p = loaded(&bmp, sizeof bmp), DeleteObject(d.bmp.hbitmap);
                else OleCreatePictureIndirect(&d, &IID_IPicture, own, (void **)&p);
                for (const char *c = orders[i]; *c; c++) IPicture_set_hPal(p, *c == '0' ? 0 : number(*c == 's' ? second : first));
                IPicture_Release(p);
                a += colours(first) == 3, b += colours(second) == 5;
            }
            printf("%s, order \"%s\": %ld objects more, the first is there %d times, the second %d\n", own == 2 ? "loaded" : own ? "own" : "not own", orders[i],
                   objects() - before, a, b);
        }
}
/// What get_hPal says of what has none.
static void no_palettes(void) {
    for (int k = 0; k < 6; k++) {
        OLE_HANDLE h = 0xDEAD;
        IPicture *p = of_kind(k);
        HRESULT hr = IPicture_get_hPal(p, &h);
        printf("%s: get %08lx %s", kind_names[k], HR(hr), !h ? "0" : h == 0xDEAD ? "not written" : "something");
        printf(", put %08lx", HR(IPicture_set_hPal(p, number(palette_of(3)))));
        h = 0xDEAD, hr = IPicture_get_hPal(p, &h);
        printf(", get %08lx %s\n", HR(hr), !h ? "0" : h == 0xDEAD ? "not written" : "something"), fflush(stdout);
    }
}

// ------------------------------------------------------------ files that are kept

static HRESULT load_in(IPicture *p, const void *b, ULONG n) {
    IPersistStream *ps = NULL;
    IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
    IStream *s = stream_of(b, n);
    HRESULT hr = IPersistStream_Load(ps, s);
    IStream_Release(s), IPersistStream_Release(ps);
    return hr;
}
static void keeps(void) {
    static const BYTE none[] = {0x6C, 0x74, 0, 0, 0, 0, 0, 0};
    for (int k = 0; k < 6; k++) {
        IPicture *p = of_kind(k);
        puts(kind_names[k]);
        printf("  put TRUE: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, TRUE))), as_a_file("then", p);
        printf("  load: %08lx\n", HR(load_in(p, &bmp, sizeof bmp))), as_a_file("then", p);
        printf("  put TRUE: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, TRUE))), as_a_file("then", p);
        printf("  put FALSE: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, FALSE))), as_a_file("then", p);
        printf("  put FALSE again: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, FALSE)));
        printf("  load: %08lx\n", HR(load_in(p, &bmp, sizeof bmp))), as_a_file("then", p);
        printf("  load no picture: %08lx\n", HR(load_in(p, "none at all", 11))), as_a_file("then", p);
        printf("  load an empty one: %08lx\n", HR(load_in(p, none, sizeof none))), as_a_file("then", p);
        in_a_stream("then", p);
        SHORT t = -9;
        LONG w = -9, h = -9;
        IPicture_get_Type(p, &t), IPicture_get_Width(p, &w), IPicture_get_Height(p, &h);
        printf("  type %d, %ldx%ld\n", t, w, h);
        printf("  put FALSE, then load: %08lx", HR(IPicture_put_KeepOriginalFormat(p, FALSE))), printf(" %08lx\n", HR(load_in(p, &bmp, sizeof bmp)));
        as_a_file("then", p);
    }
}

// ------------------------------------------------------------ who hears

static char heard[200];
static HRESULT STDMETHODCALLTYPE ear_qi(IPropertyNotifySink *s, REFIID iid, void **out) {
    *out = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IPropertyNotifySink) ? s : NULL;
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE ear_count(IPropertyNotifySink *s UNUSED) { return 2; }
static HRESULT STDMETHODCALLTYPE ear_changed(IPropertyNotifySink *s UNUSED, DISPID id) {
    return snprintf(heard + strlen(heard), sizeof heard - strlen(heard), " %ld", id), S_OK;
}
static HRESULT STDMETHODCALLTYPE ear_edit(IPropertyNotifySink *s UNUSED, DISPID id) {
    return snprintf(heard + strlen(heard), sizeof heard - strlen(heard), " edit %ld", id), S_OK;
}
static IPropertyNotifySinkVtbl ear_vtbl = {ear_qi, ear_count, ear_count, ear_changed, ear_edit};
static IPropertyNotifySink ear = {&ear_vtbl};
static void listens_to(void *object) {
    IConnectionPointContainer *c = NULL;
    IConnectionPoint *p = NULL;
    DWORD cookie;
    IUnknown_QueryInterface((IUnknown *)object, &IID_IConnectionPointContainer, (void **)&c);
    IConnectionPointContainer_FindConnectionPoint(c, &IID_IPropertyNotifySink, &p);
    printf("listen %08lx\n", HR(IConnectionPoint_Advise(p, (IUnknown *)&ear, &cookie)));
}
static void heard_of(const char *what, HRESULT hr) { printf("%s: %08lx, heard:%s\n", what, HR(hr), *heard ? heard : " nothing"), *heard = 0, fflush(stdout); }
static LONG weight_there(void) {
    HFONT h = NULL;
    LOGFONTW l;
    memset(&l, 0, sizeof l), IFont_get_hFont(font, &h), GetObjectW(h, sizeof l, &l);
    return l.lfWeight;
}
static void bolds(void) {
    static const SHORT w[] = {300, 400, 401, 550, 551, 700, 701, 800};
    static const BOOL b[] = {FALSE, TRUE, 2, -1};
    a_font(400), listens_to(font);
    for (size_t i = 0; i < COUNT(w); i++)
        for (size_t k = 0; k < COUNT(b); k++) {
            char what[80];
            SHORT is = -9;
            IFont_put_Weight(font, w[i]), *heard = 0;
            const LONG was = weight_there();
            HRESULT hr = IFont_put_Bold(font, b[k]);
            IFont_get_Weight(font, &is);
            snprintf(what, sizeof what, "weight %d, bold %d: %ld to %ld, says %d", w[i], b[k], was, weight_there(), is), heard_of(what, hr);
        }
    // The other setters, with what there is and with another value.
    IFont_put_Weight(font, 400), *heard = 0;
    heard_of("weight 400 again", IFont_put_Weight(font, 400)), heard_of("charset again", IFont_put_Charset(font, 0));
    heard_of("size again", IFont_put_Size(font, (CY){.int64 = 120000})), heard_of("name in capitals", IFont_put_Name(font, (WCHAR *)L"ARIAL"));
    heard_of("underline FALSE", IFont_put_Underline(font, FALSE)), heard_of("underline 2", IFont_put_Underline(font, 2));
    heard_of("underline TRUE", IFont_put_Underline(font, TRUE)), heard_of("underline -1", IFont_put_Underline(font, -1));
    heard_of("strikethrough 2", IFont_put_Strikethrough(font, 2)), heard_of("strikethrough 3", IFont_put_Strikethrough(font, 3));
}
static void italics(void) {
    static const BOOL all[] = {-1, 1, 0, 2, 3, 0x100, 0x101, 0xFF, -2, 0x7FFFFFFF, (BOOL)0x80000001};
    a_font(400), listens_to(font);
    for (int was = 0; was < 2; was++)
        for (size_t i = 0; i < COUNT(all); i++) {
            char what[80];
            BOOL is = -9;
            HFONT h = NULL;
            LOGFONTW l;
            IFont_put_Italic(font, was), *heard = 0;
            HRESULT hr = IFont_put_Italic(font, all[i]);
            IFont_get_Italic(font, &is), memset(&l, 0, sizeof l), IFont_get_hFont(font, &h), GetObjectW(h, sizeof l, &l);
            snprintf(what, sizeof what, "italic %d, put %d: says %d, in the handle %d", was, all[i], is, l.lfItalic), heard_of(what, hr);
        }
}
static void changes(void) {
    for (int k = 0; k < 6; k++) {
        IPicture *p = of_kind(k);
        printf("%s: ", kind_names[k]), listens_to(p);
        heard_of("  changed", IPicture_PictureChanged(p));
        heard_of("  a palette", IPicture_set_hPal(p, number(palette_of(3))));
        heard_of("  not kept", IPicture_put_KeepOriginalFormat(p, FALSE)), heard_of("  kept", IPicture_put_KeepOriginalFormat(p, TRUE));
        heard_of("  loaded", load_in(p, &bmp, sizeof bmp)), heard_of("  loaded, and none", load_in(p, "none at all", 11));
        IPersistStream *ps = NULL;
        IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
        printf("  dirty %08lx\n", HR(IPersistStream_IsDirty(ps)));
    }
}
/// A picture that is in a device context is loaded once more.
static void loaded_twice(void) {
    for (int i = 0; i < 4; i++) {
        IPicture *p = loaded(&bmp, sizeof bmp);
        HDC dc = CreateCompatibleDC(NULL), was = NULL;
        OLE_HANDLE h = 0, seen = 0;
        printf("select: %08lx", HR(IPicture_SelectPicture(p, dc, &was, &h)));
        IPicture_get_Handle(p, &seen);
        const HGDIOBJ old = GetCurrentObject(dc, OBJ_BITMAP);
        const LONG before = objects();
        BITMAP b;
        printf(", load: %08lx", HR(load_in(p, &bmp, sizeof bmp)));
        printf(", %ld objects more, the same one in the context %d, it is a bitmap %d", objects() - before, GetCurrentObject(dc, OBJ_BITMAP) == old, GetObjectW(old, sizeof b, &b) != 0);
        OLE_HANDLE now = 0;
        IPicture_get_Handle(p, &now), printf(", its handle is the same %d", now == seen);
        HDC in = (HDC)1;
        IPicture_get_CurDC(p, &in), printf(", its context %s\n", in == dc ? "the same" : in ? "another" : "none"), fflush(stdout);
        IPicture_Release(p), DeleteDC(dc);
    }
}

static const Part last_parts[] = {{"each-step", each_step, 0}, {"sums", sums, 0}, {"no-palettes", no_palettes, 0}, {"keeps", keeps, 0}, {"bolds", bolds, 0},
                             {"italics", italics, 0}, {"changes", changes, 0}, {"loaded-twice", loaded_twice, 0}};
#ifndef ANOTHER_LAST_PROBE
int main(int argc, char **argv) {
    (void)parts, (void)controls_parts, (void)controls_main;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(last_parts, COUNT(last_parts), argc, argv);
}
#endif
