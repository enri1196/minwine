// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1491, observation only: what the probes of native run D24 left open of
// oleaut32's font and picture. The font: the weight in a stream and in a handle
// after other changes, a stream whose name is long, texts for flags, the
// enumerator of its connection points, SetHdc and what it leaves, BOOLs that are
// neither 0 nor 1. The picture: whose the bitmap and the palette are, by the
// number of GDI objects, which file is saved after it was drawn into, the palette
// of a picture without one, parts of icons and metafiles, cursors, and the forms
// of a path. It prints names, numbers and answers; its files are in the
// temporary folder and are deleted.
#include "m11_typed.h"
#include <ocidl.h>
#include <oleauto.h>
#include <olectl.h>

#define COUNT(a) (sizeof(a) / sizeof *(a))
static const GUID none_id;
static LONG objects(void) { return (LONG)GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS); }
static IStream *stream_of(const void *b, ULONG n) {
    IStream *s = NULL;
    LARGE_INTEGER zero = {{0}};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    if (n) IStream_Write(s, b, n, NULL);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    return s;
}
#define HR(call) ((unsigned long)(call))

// ------------------------------------------------------------ the font

static IFont *font;
static IPersistStream *saver;
static void a_font(SHORT weight) {
    FONTDESC d = {sizeof d, (LPOLESTR)L"Arial", {{0}}, weight, 0, FALSE, FALSE, FALSE};
    d.cySize.int64 = 120000;
    OleCreateFontIndirect(&d, &IID_IFont, (void **)&font);
    IFont_QueryInterface(font, &IID_IPersistStream, (void **)&saver);
}
static void saves(const char *what) {
    BYTE b[64] = {0};
    ULONG n = 0;
    LARGE_INTEGER zero = {{0}};
    IStream *s = stream_of("", 0);
    HRESULT hr = IPersistStream_Save(saver, s, TRUE);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL), IStream_Read(s, b, sizeof b, &n), IStream_Release(s);
    printf("%s, saved: %08lx, %lu bytes, charset %d, flags %x, weight %d, size %ld, name of %d\n", what, HR(hr), n, b[1] | b[2] << 8, b[3],
           (SHORT)(b[4] | b[5] << 8), (LONG)(b[6] | b[7] << 8 | b[8] << 16 | (DWORD)b[9] << 24), b[10]);
}
static void has(const char *what) {
    HFONT h = NULL;
    LOGFONTW l;
    memset(&l, 0, sizeof l);
    HRESULT hr = IFont_get_hFont(font, &h);
    GetObjectW(h, sizeof l, &l);
    printf("%s, its handle: %08lx, height %ld, weight %ld, italic %d\n", what, HR(hr), l.lfHeight, l.lfWeight, l.lfItalic);
}
static void says(const char *what) {
    SHORT w = -9, c = -9;
    BOOL b = -9, i = -9;
    CY size = {{0}};
    IFont_get_Weight(font, &w), IFont_get_Bold(font, &b), IFont_get_Italic(font, &i), IFont_get_Charset(font, &c), IFont_get_Size(font, &size);
    printf("%s, it says: weight %d, bold %d, italic %d, charset %d, size %ld\n", what, w, b, i, c, (LONG)size.int64);
}
static void font_weights(void) {
    static const SHORT w[] = {0, 300, 500, 550, 551, 800};
    for (size_t i = 0; i < COUNT(w); i++) {
        char what[40];
        a_font(400), IFont_put_Weight(font, w[i]);
        snprintf(what, sizeof what, "weight %d", w[i]);
        saves(what), has(what), says(what), saves(what), has(what);
        IFont_put_Italic(font, TRUE), snprintf(what, sizeof what, "%d and italic", w[i]);
        saves(what), has(what), says(what);
        IFont_put_Bold(font, TRUE), snprintf(what, sizeof what, "%d, italic and bold", w[i]);
        saves(what), has(what);
    }
}
static void font_flags(void) {
    static const BOOL b[] = {2, -1, 600, 0x10000};
    for (size_t i = 0; i < COUNT(b); i++) {
        a_font(400);
        printf("put %d: bold %08lx, italic %08lx\n", b[i], HR(IFont_put_Bold(font, b[i])), HR(IFont_put_Italic(font, b[i])));
        has("  then"), says("  then"), saves("  then");
    }
    a_font(800), IFont_put_Bold(font, TRUE), has("800 is bold already");
    a_font(300), IFont_put_Bold(font, FALSE), has("300 is not bold already");
}
static void font_streams(void) {
    BYTE b[300] = {1, 0, 0, 0, 0x90, 1, 0xC0, 0xD4, 1, 0};
    static const BYTE lengths[] = {0, 5, 31, 32, 33, 40, 255};
    for (size_t i = 0; i < COUNT(lengths); i++) {
        a_font(400), b[10] = lengths[i], memset(b + 11, 'A', lengths[i]);
        if (lengths[i] >= 5) memcpy(b + 11, "Arial", 5);
        IStream *s = stream_of(b, 11u + lengths[i]);
        BSTR name = NULL;
        printf("a name of %d: %08lx", lengths[i], HR(IPersistStream_Load(saver, s)));
        saves("");
        printf("  its name: %08lx", HR(IFont_get_Name(font, &name)));
        printf(" %u units \"%ls\"\n", SysStringLen(name), name ? name : L"");
        saves("  then");
        IStream_Release(s);
    }
}
static void puts_text(IFontDisp *d, DISPID id, const WCHAR *text) {
    VARIANT v;
    DISPID name = DISPID_PROPERTYPUT;
    DISPPARAMS p = {&v, &name, 1, 1};
    V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(text);
    UINT wrong = 77;
    HRESULT hr = IFontDisp_Invoke(d, id, &none_id, 0x409, DISPATCH_PROPERTYPUT, &p, NULL, NULL, &wrong);
    printf("  \"%ls\" into %ld: %08lx, argument %u\n", text, id, HR(hr), wrong);
    VariantClear(&v);
}
static void font_texts(void) {
    static const WCHAR *const all[] = {L"yes and no", L"True", L"False", L"1", L"0", L"-1", L"", L"700"};
    static const DISPID ids[] = {DISPID_FONT_BOLD, DISPID_FONT_ITALIC, DISPID_FONT_WEIGHT, DISPID_FONT_CHARSET, DISPID_FONT_SIZE};
    IFontDisp *d = NULL;
    for (size_t k = 0; k < COUNT(ids); k++)
        for (size_t i = 0; i < COUNT(all); i++)
            for (int on = 0; on < 2; on++) {
                a_font(on ? 700 : 400), IFont_put_Italic(font, on);
                IFont_QueryInterface(font, &IID_IFontDisp, (void **)&d);
                puts_text(d, ids[k], all[i]), says(on ? "    after it was on" : "    after it was off");
            }
}
static void lists_points(void) {
    IConnectionPointContainer *c = NULL;
    IEnumConnectionPoints *e = NULL;
    IFont_QueryInterface(font, &IID_IConnectionPointContainer, (void **)&c);
    printf("the list: %08lx", HR(IConnectionPointContainer_EnumConnectionPoints(c, &e)));
    printf(" %s\n", e ? "there" : "NULL"), fflush(stdout);
    if (!e) return;
    for (int i = 0; i < 4; i++) {
        IConnectionPoint *p = NULL;
        ULONG n = 77;
        IID iid = none_id;
        HRESULT hr = IEnumConnectionPoints_Next(e, 1, &p, &n);
        if (p) IConnectionPoint_GetConnectionInterface(p, &iid);
        printf("next: %08lx, %lu, %s\n", HR(hr), n, !p ? "none" : IsEqualIID(&iid, &IID_IPropertyNotifySink) ? "notify" : IsEqualIID(&iid, &IID_IFontEventsDisp) ? "events" : "another");
        fflush(stdout);
    }
}
static void font_points(void) { a_font(400), lists_points(); }
static void font_contexts(void) {
    a_font(400), has("at first");
    HDC dc = CreateCompatibleDC(NULL);
    static const struct { const char *what; int mode, w, v; } all[] = {
        {"pixels", MM_TEXT, 0, 0}, {"twips", MM_TWIPS, 0, 0}, {"hundredths", MM_HIMETRIC, 0, 0}, {"tenths", MM_LOMETRIC, 0, 0}, {"three to one", MM_ANISOTROPIC, 300, 100}, {"one to two", MM_ANISOTROPIC, 100, 200}};
    for (size_t i = 0; i < COUNT(all); i++) {
        SetMapMode(dc, all[i].mode);
        if (all[i].w) SetWindowExtEx(dc, all[i].w, all[i].w, NULL), SetViewportExtEx(dc, all[i].v, all[i].v, NULL);
        printf("a context of %s: %08lx\n", all[i].what, HR(IFont_SetHdc(font, dc))), has("  then"), says("  then");
    }
    printf("no context: %08lx\n", HR(IFont_SetHdc(font, NULL))), has("  then");
    printf("the ratio: %08lx\n", HR(IFont_SetRatio(font, 1440, 2540))), has("  then");
    printf("no context: %08lx\n", HR(IFont_SetHdc(font, NULL))), has("  then");
    printf("no context at all: %08lx\n", HR(IFont_SetHdc(font, (HDC)(LONG_PTR)0x1234))), has("  then");
    printf("a ratio below 0: %08lx\n", HR(IFont_SetRatio(font, -96, 2540))), has("  then");
    printf("both below 0: %08lx\n", HR(IFont_SetRatio(font, -96, -2540))), has("  then");
}
/// How long a handle that a program holds lives.
static void font_held(void) {
    static const int held[] = {0, 1, 2};
    for (size_t k = 0; k < COUNT(held); k++) {
        IFont *a = NULL, *b = NULL;
        HFONT h = NULL, other = NULL;
        LOGFONTW l;
        a_font(400), a = font;
        CY size = {.int64 = 180000 + 10000 * (LONGLONG)k};
        IFont_put_Size(a, size), IFont_get_hFont(a, &h);
        for (int i = 0; i < held[k]; i++) printf("hold: %08lx\n", HR(IFont_AddRefHfont(a, h)));
        IPersistStream_Release(saver);
        printf("held %d times, the font's last reference %lu, its handle lives %d\n", held[k], IFont_Release(a), GetObjectW(h, sizeof l, &l) != 0);
        int gone = 0;
        for (int i = 1; i <= 60; i++) {
            a_font(400), IPersistStream_Release(saver), size.int64 = 300000 + 7500 * i;
            IFont_put_Size(font, size), IFont_get_hFont(font, &other), IFont_Release(font);
            if (!gone && !GetObjectW(h, sizeof l, &l)) gone = i;
        }
        printf("  gone after %d others\n", gone);
        a_font(400), b = font;
        for (int i = 0; i < 4; i++) printf("  let go: %08lx, lives %d\n", HR(IFont_ReleaseHfont(b, h)), GetObjectW(h, sizeof l, &l) != 0);
    }
    // Two fonts that are the same, and one that is held by the other font.
    HFONT h = NULL, i = NULL;
    IFont *one, *two;
    a_font(400), one = font, a_font(400), two = font;
    IFont_get_hFont(one, &h), IFont_get_hFont(two, &i);
    printf("one handle: %d; hold %08lx, let go by the other %08lx, again %08lx %08lx\n", h == i, HR(IFont_AddRefHfont(one, h)), HR(IFont_ReleaseHfont(two, h)),
           HR(IFont_ReleaseHfont(two, h)), HR(IFont_ReleaseHfont(two, h)));
    LOGFONTW l;
    printf("it lives %d, and is the font's still %d\n", GetObjectW(h, sizeof l, &l) != 0, !IFont_get_hFont(one, &i) && h == i);
}
static void font_metrics(void) {
    HDC dc = CreateCompatibleDC(NULL);
    TEXTMETRICOLE m;
    a_font(700);
    for (int i = 0; i < 5; i++) {
        memset(&m, 0x55, sizeof m);
        static const char *const what[] = {"no context yet", "a context", "the font selected in it", "a context of twips", "another size"};
        CY size = {.int64 = 240000};
        HFONT h = NULL;
        if (i == 1) IFont_SetHdc(font, dc);
        if (i == 2) IFont_get_hFont(font, &h), SelectObject(dc, h);
        if (i == 3) SelectObject(dc, GetStockObject(SYSTEM_FONT)), SetMapMode(dc, MM_TWIPS), IFont_SetHdc(font, dc);
        if (i == 4) IFont_put_Size(font, size);
        HRESULT hr = IFont_QueryTextMetrics(font, &m);
        printf("%s: %08lx, height %ld, weight %ld, italic %d, first %d, charset %d\n", what[i], HR(hr), m.tmHeight, m.tmWeight, m.tmItalic, m.tmFirstChar, m.tmCharSet);
        has("  then");
    }
}

// ------------------------------------------------------------ the picture

#pragma pack(push, 1)
static const struct {
    BITMAPFILEHEADER f;
    BITMAPINFOHEADER i;
    BYTE bits[24];
} bmp = {{0x4D42, 78, 0, 0, 54}, {40, 3, 2, 1, 24, 0, 24, 2835, 2835, 0, 0},
         {1, 2, 3, 40, 50, 60, 0xFF, 0, 0, 0, 0, 0, 10, 11, 12, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0}};
#pragma pack(pop)
static IPicture *loaded(const void *b, ULONG n) {
    IPicture *p = NULL;
    IStream *s = stream_of(b, n);
    HRESULT hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)&p);
    if (hr) printf("load: %08lx\n", HR(hr));
    IStream_Release(s);
    return p;
}
static HBITMAP a_bitmap(void) {
    HDC dc = GetDC(NULL);
    HBITMAP b = CreateCompatibleBitmap(dc, 5, 4);
    ReleaseDC(NULL, dc);
    return b;
}
static HPALETTE a_palette(void) {
    LOGPALETTE l = {0x300, 1, {{1, 2, 3, 0}}};
    return CreatePalette(&l);
}
static HICON an_icon(void) {
    static const BYTE and[8] = {0x0F, 0x0F, 0x0F, 0x0F, 0xF0, 0xF0, 0xF0, 0xF0}, xor[8] = {0xF0, 0, 0xF0, 0, 0, 0, 0, 0};
    BYTE a[16], x[16];
    for (int i = 0; i < 8; i++) a[2 * i] = and[i], x[2 * i] = xor[i], a[2 * i + 1] = x[2 * i + 1] = 0;
    return CreateIcon(NULL, 8, 8, 1, 1, a, x);
}
/// How many GDI objects are there after 50 pictures that are gone.
static void picture_owned(void) {
    static const char *const kinds[] = {"a bitmap", "a bitmap with a palette", "an icon", "a bitmap, no such interface"};
    for (int own = 0; own < 2; own++)
        for (int k = 0; k < 4; k++) {
            const LONG before = objects();
            LONG refs = -1;
            int lives = 0, there = 0;
            for (int i = 0; i < 50; i++) {
                PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = k == 2 ? PICTYPE_ICON : PICTYPE_BITMAP};
                HPALETTE pal = NULL;
                IPicture *p = NULL;
                if (k == 2) d.icon.hicon = an_icon();
                else d.bmp.hbitmap = a_bitmap();
                if (k == 1) d.bmp.hpal = pal = a_palette();
                OleCreatePictureIndirect(&d, k == 3 ? &IID_IStream : &IID_IPicture, own, (void **)&p);
                if (p) refs = (LONG)IPicture_Release(p);
                BITMAP b;
                ICONINFO n;
                if (k == 2) {
                    if (GetIconInfo(d.icon.hicon, &n)) lives++, DeleteObject(n.hbmColor), DeleteObject(n.hbmMask);
                } else
                    lives += GetObjectW(d.bmp.hbitmap, sizeof b, &b) != 0;
                there += pal && GetObjectType(pal) == OBJ_PAL;
            }
            printf("%s, own %d: %ld more GDI objects of 50, the last reference %ld, %d live, %d palettes\n", kinds[k], own, objects() - before, refs, lives, there);
        }
    LONG before = objects();
    for (int i = 0; i < 50; i++) {
        IPicture *p = loaded(&bmp, sizeof bmp);
        IPicture_Release(p);
    }
    printf("50 that were loaded: %ld more GDI objects\n", objects() - before);
}
static LONG saved(IPicture *p, BOOL copy, BYTE *b, ULONG room, HRESULT *hr) {
    IStream *s = stream_of("", 0);
    LARGE_INTEGER zero = {{0}};
    LONG n = -1;
    *hr = IPicture_SaveAsFile(p, s, copy, &n);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    memset(b, 0, room), IStream_Read(s, b, room, NULL), IStream_Release(s);
    return n;
}
/// Which bytes are saved after the program drew into the bitmap.
static void picture_files(void) {
    for (int bits = 0; bits < 16; bits++) {
        const int keep = !(bits & 1), tell = bits >> 1 & 1, copy = bits >> 2 & 1, select = bits >> 3 & 1;
        // Ten bytes after the pixels say which file it is.
        BYTE more[sizeof bmp + 10], b[2048];
        memset(more, 0x77, sizeof more), memcpy(more, &bmp, sizeof bmp);
        IPicture *p = loaded(more, sizeof more);
        OLE_HANDLE h = 0;
        HDC dc = CreateCompatibleDC(NULL);
        BOOL kept = -9;
        HRESULT hr = IPicture_put_KeepOriginalFormat(p, keep);
        IPicture_get_KeepOriginalFormat(p, &kept), IPicture_get_Handle(p, &h);
        printf("keep %d (%08lx, %d), told %d, copy %d, %s: ", keep, HR(hr), kept, tell, copy, select ? "selected by it" : "by the handle");
        if (select) IPicture_SelectPicture(p, dc, NULL, NULL);
        else SelectObject(dc, (HGDIOBJ)(LONG_PTR)(LONG)h);
        SetPixel(dc, 0, 0, RGB(0x99, 0x88, 0x77)), GdiFlush();
        if (select) IPicture_SelectPicture(p, NULL, NULL, NULL);
        DeleteDC(dc);
        if (tell) printf("changed %08lx, ", HR(IPicture_PictureChanged(p)));
        const LONG n = saved(p, copy, b, sizeof b, &hr);
        const DWORD at = b[10] | b[11] << 8;
        printf("%08lx, %ld bytes, %d bits, pixels at %lu, the last row", HR(hr), n, b[28], at);
        for (int i = 0; i < 12; i++) printf(" %02x", b[(at < 1900 ? at : 0) + 12 + i]);
        puts(""), IPicture_Release(p);
    }
}
static void picture_none(void) {
    static const BYTE std[] = {0x6C, 0x74, 0, 0, 0, 0, 0, 0};
    IPicture *all[3] = {loaded(std, sizeof std), loaded(&bmp, sizeof bmp), NULL};
    PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_ICON, .icon = {an_icon()}};
    OleCreatePictureIndirect(&d, &IID_IPicture, TRUE, (void **)&all[2]);
    static const char *const names[] = {"none", "a bitmap", "an icon"};
    for (int i = 0; i < 3; i++) {
        OLE_HANDLE h = 77;
        DWORD bits = 77;
        BOOL keep = 77;
        if (!all[i]) continue;
        printf("%s: hPal %08lx", names[i], HR(IPicture_get_hPal(all[i], &h)));
        printf(" %d", (int)h), h = 77;
        printf(", put %08lx", HR(IPicture_set_hPal(all[i], 0)));
        printf(", handle %08lx %s", HR(IPicture_get_Handle(all[i], &h)), h == 77 ? "as it was" : h ? "there" : "0");
        printf(", attributes %08lx %lx", HR(IPicture_get_Attributes(all[i], &bits)), bits);
        printf(", keep %08lx %d", HR(IPicture_get_KeepOriginalFormat(all[i], &keep)), keep);
        printf(", changed %08lx", HR(IPicture_PictureChanged(all[i])));
        HDC dc = CreateCompatibleDC(NULL), old = (HDC)(LONG_PTR)5;
        printf(", select %08lx", HR(IPicture_SelectPicture(all[i], dc, &old, &h)));
        printf(", render %08lx\n", HR(IPicture_Render(all[i], dc, 0, 0, 1, 1, 0, 0, 1, 1, NULL)));
    }
}
static DWORD *px;
static HDC surface(void) {
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 16, -16, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&px, NULL, 0));
    return dc;
}
static void drawn(const char *what, IPicture *p, const LONG *to, const LONG *from) {
    HDC dc = surface();
    LONG w = 0, h = 0;
    IPicture_get_Width(p, &w), IPicture_get_Height(p, &h);
    PatBlt(dc, 0, 0, 16, 16, WHITENESS);
    // In eighths of the picture.
    HRESULT hr = IPicture_Render(p, dc, to[0], to[1], to[2], to[3], from[0] * w / 8, from[1] * h / 8, from[2] * w / 8, from[3] * h / 8, NULL);
    GdiFlush();
    printf("%s: %08lx\n", what, HR(hr));
    for (int y = 0; y < 12; y++) {
        printf("  ");
        for (int x = 0; x < 16; x++) {
            const DWORD c = px[16 * y + x] & 0xFFFFFF;
            putchar(c == 0xFFFFFF ? '.' : c ? '+' : '#');
        }
        puts("");
    }
}
static void picture_parts(void) {
    HDC rec = CreateMetaFileW(NULL);
    SetMapMode(rec, MM_ANISOTROPIC), SetWindowExtEx(rec, 80, 80, NULL), SelectObject(rec, GetStockObject(BLACK_BRUSH));
    SelectObject(rec, GetStockObject(NULL_PEN)), Rectangle(rec, 0, 0, 41, 41), Rectangle(rec, 60, 60, 81, 81);
    PICTDESC m = {.cbSizeofstruct = sizeof m, .picType = PICTYPE_METAFILE, .wmf = {CloseMetaFile(rec), 1440, 1440}};
    PICTDESC i = {.cbSizeofstruct = sizeof i, .picType = PICTYPE_ICON, .icon = {an_icon()}};
    IPicture *all[3] = {NULL, NULL, loaded(&bmp, sizeof bmp)};
    static const char *const names[] = {"an icon", "a metafile", "a bitmap"};
    OleCreatePictureIndirect(&i, &IID_IPicture, TRUE, (void **)&all[0]), OleCreatePictureIndirect(&m, &IID_IPicture, TRUE, (void **)&all[1]);
    static const LONG to[] = {2, 2, 8, 8}, turned[] = {10, 2, -8, 8}, whole[] = {0, 8, 8, -8}, left[] = {0, 8, 4, -8}, low[] = {4, 4, 4, -4}, up[] = {0, 0, 8, 8}, more[] = {-4, 12, 16, -16};
    for (int k = 0; k < 3; k++) {
        if (!all[k]) continue;
        puts(names[k]);
        drawn("the whole", all[k], to, whole), drawn("the left half", all[k], to, left), drawn("the lower right quarter", all[k], to, low);
        drawn("upside down", all[k], to, up), drawn("turned by its place", all[k], turned, whole), drawn("more than there is", all[k], to, more);
    }
}
static void picture_cursors(void) {
    BYTE file[22 + 40 + 8 + 64] = {0, 0, 2, 0, 1, 0, 8, 8, 0, 0, 3, 0, 2, 0, 112, 0, 0, 0, 22};
    BITMAPINFOHEADER h = {40, 8, 16, 1, 1, 0, 0, 0, 0, 0, 0};
    memcpy(file + 22, &h, 40), file[66] = file[67] = file[68] = 0xFF, memset(file + 70, 0xF0, 64);
    IPicture *p = loaded(file, sizeof file);
    if (p) {
        SHORT t = -9;
        OLE_HANDLE n = 0;
        ICONINFO i = {.fIcon = 9};
        IPicture_get_Type(p, &t), IPicture_get_Handle(p, &n);
        printf("a cursor file: type %d, its handle: %d, icon %d, hot spot %lu,%lu\n", t, GetIconInfo((HICON)(LONG_PTR)(LONG)n, &i), i.fIcon, i.xHotspot, i.yHotspot);
        // The handle of a program in 64 bits has more bits on minwine (D369).
        for (int k = 0; k < 4; k++) {
            BYTE b[512];
            HRESULT hr;
            if (k == 2) IPicture_put_KeepOriginalFormat(p, FALSE);
            const LONG size = saved(p, k & 1, b, sizeof b, &hr);
            printf("  keep %d, copy %d: %08lx, %ld bytes", k < 2, k & 1, HR(hr), size);
            for (int c = 0; c < 50; c++) printf(" %02x", b[c]);
            puts("");
        }
    }
    ICONINFO made = {FALSE, 3, 2, CreateBitmap(8, 16, 1, 1, NULL), NULL};
    const struct { const char *what; HICON h; } all[] = {{"a cursor", (HICON)CreateIconIndirect(&made)}, {"an icon", an_icon()}, {"the arrow", (HICON)LoadCursorW(NULL, (LPCWSTR)IDC_ARROW)}};
    for (size_t k = 0; k < COUNT(all); k++) {
        PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_ICON, .icon = {all[k].h}};
        SHORT t = -9;
        BYTE b[8192];
        HRESULT hr = OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p);
        printf("of %s: %08lx", all[k].what, HR(hr));
        if (hr) { puts(""); continue; }
        IPicture_get_Type(p, &t);
        LONG n = saved(p, TRUE, b, sizeof b, &hr);
        printf(" type %d, its file %08lx %ld bytes, first %02x %02x %02x %02x %02x, %dx%d, %02x %02x %02x %02x, %d bits\n", t, HR(hr), n, b[0], b[1], b[2], b[3], b[4], b[6], b[7], b[10], b[11], b[12], b[13], b[36]);
    }
}
static WCHAR folder[MAX_PATH], path[MAX_PATH];
static void loads_path(const char *what, const WCHAR *form, WCHAR slash) {
    WCHAR text[3 * MAX_PATH], name[MAX_PATH];
    IPicture *p = (IPicture *)(LONG_PTR)4;
    wcscpy(name, path);
    for (WCHAR *c = name; *c; c++)
        if (*c == '\\') *c = slash;
    _snwprintf(text, COUNT(text), form, name);
    HRESULT hr = OleLoadPicturePath(text, NULL, 0, 0, &IID_IPicture, (void **)&p);
    printf("%s: %08lx %s\n", what, HR(hr), !p ? "NULL" : p == (IPicture *)(LONG_PTR)4 ? "as it was" : "there");
}
static void picture_paths(void) {
    HANDLE f;
    DWORD n;
    GetTempPathW(MAX_PATH, folder);
    _snwprintf(path, MAX_PATH, L"%lsm11 typed %lu.bmp", folder, GetCurrentProcessId());
    f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL), WriteFile(f, &bmp, sizeof bmp, &n, NULL), CloseHandle(f);
    loads_path("a path", L"%ls", '\\'), loads_path("slashes", L"%ls", '/');
    loads_path("file:///", L"file:///%ls", '/'), loads_path("file:///, backslashes", L"file:///%ls", '\\'), loads_path("file://", L"file://%ls", '\\');
    loads_path("file:", L"file:%ls", '\\'), loads_path("FILE:///", L"FILE:///%ls", '/');
    WCHAR *space = wcschr(path + wcslen(folder), ' '), was[MAX_PATH];
    wcscpy(was, path);
    WCHAR rest[MAX_PATH];
    wcscpy(rest, space + 1), wcscpy(space, L"%20"), wcscat(path, rest);
    loads_path("a path with %20", L"%ls", '\\'), loads_path("file:/// with %20", L"file:///%ls", '/');
    wcscpy(path, was);
    SetCurrentDirectoryW(folder);
    WCHAR *name = was + wcslen(folder);
    IPicture *p = NULL;
    printf("a name alone: %08lx\n", HR(OleLoadPicturePath(name, NULL, 0, 0, &IID_IPicture, (void **)&p)));
    printf("no text: %08lx\n", HR(OleLoadPicturePath((LPOLESTR)L"", NULL, 0, 0, &IID_IPicture, (void **)&p)));
    VARIANT v;
    IDispatch *d = (IDispatch *)(LONG_PTR)4;
    V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(L"C:\\no such picture.bmp");
    HRESULT hr = OleLoadPictureFile(v, &d);
    printf("a file that is not there: %08lx %s\n", HR(hr), !d ? "NULL" : d == (IDispatch *)(LONG_PTR)4 ? "as it was" : "there");
    V_BSTR(&v) = SysAllocString(L""), d = (IDispatch *)(LONG_PTR)4, hr = OleLoadPictureFile(v, &d);
    printf("a file without a name: %08lx %s\n", HR(hr), !d ? "NULL" : d == (IDispatch *)(LONG_PTR)4 ? "as it was" : "there");
    V_VT(&v) = VT_ERROR, V_ERROR(&v) = DISP_E_PARAMNOTFOUND, d = (IDispatch *)(LONG_PTR)4, hr = OleLoadPictureFile(v, &d);
    printf("no argument: %08lx %s\n", HR(hr), !d ? "NULL" : d == (IDispatch *)(LONG_PTR)4 ? "as it was" : "there");
    V_VT(&v) = VT_EMPTY, d = (IDispatch *)(LONG_PTR)4, hr = OleLoadPictureFile(v, &d);
    printf("an empty argument: %08lx %s\n", HR(hr), !d ? "NULL" : d == (IDispatch *)(LONG_PTR)4 ? "as it was" : "there");
    DeleteFileW(path);
}

// ------------------------------------------------------------ the class objects

static void class_objects(void) {
    typedef HRESULT(WINAPI * GetClass)(REFCLSID, REFIID, void **);
    GetClass get = (GetClass)(void *)GetProcAddress(GetModuleHandleW(L"oleaut32.dll"), "DllGetClassObject");
    static const GUID nobody = {0x12345678, 0x1234, 0x1234, {1, 2, 3, 4, 5, 6, 7, 8}};
    static const GUID std_font = {0x0BE35203, 0x8F91, 0x11CE, {0x9D, 0xE3, 0, 0xAA, 0, 0x4B, 0xB8, 0x51}};
    static const GUID std_picture = {0x0BE35204, 0x8F91, 0x11CE, {0x9D, 0xE3, 0, 0xAA, 0, 0x4B, 0xB8, 0x51}};
    static const GUID automation = {0x00020424, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    const struct { const char *what; const GUID *id; } all[] = {{"the font", &std_font}, {"the picture", &std_picture}, {"IFont's id", &IID_IFont},
        {"nobody's id", &nobody}, {"no id", &none_id}, {"automation's", &automation}, {"IDispatch's", &IID_IDispatch}};
    const struct { const char *what; const IID *iid; } as[] = {{"IClassFactory", &IID_IClassFactory}, {"IUnknown", &IID_IUnknown}, {"IPSFactoryBuffer", &IID_IPSFactoryBuffer}, {"IStream", &IID_IStream}};
    for (size_t i = 0; i < COUNT(all); i++)
        for (size_t k = 0; k < COUNT(as); k++) {
            IUnknown *u = (IUnknown *)(LONG_PTR)4;
            HRESULT hr = get(all[i].id, as[k].iid, (void **)&u);
            printf("%s as %s: %08lx %s\n", all[i].what, as[k].what, HR(hr), !u ? "NULL" : u == (IUnknown *)(LONG_PTR)4 ? "as it was" : "there");
        }
}

static const Part parts[] = {
    {"font-weights", font_weights, 0}, {"font-flags", font_flags, 0}, {"font-streams", font_streams, 0}, {"font-texts", font_texts, 0},
    {"font-points", font_points, 0}, {"font-contexts", font_contexts, 0}, {"font-held", font_held, 0}, {"font-metrics", font_metrics, 0},
    {"picture-owned", picture_owned, 0}, {"picture-files", picture_files, 0},
    {"picture-none", picture_none, 0}, {"picture-parts", picture_parts, 0}, {"picture-cursors", picture_cursors, 0}, {"picture-paths", picture_paths, 0}, {"class-objects", class_objects, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
