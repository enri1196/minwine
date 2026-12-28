// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1491, observation only: what native runs D24 and D25 left open of
// oleaut32's font and picture: what a picture writes into a stream after its file
// is let go, after it was changed and when it was made of a handle; which file
// such a picture has; whose the palettes are at the end; icons of 32x32 beside
// what user32 draws; the flags for a line; weights that are refused. It prints
// names, numbers and answers.
#define main controls_main
#define parts controls_parts
#include "m11_typed_controls_probe.c"
#undef main
#undef parts

static IPicture *of_kind(int k) {
    static const UINT types[] = {PICTYPE_BITMAP, PICTYPE_METAFILE, PICTYPE_ENHMETAFILE, PICTYPE_ICON};
    PICTDESC d = {.cbSizeofstruct = sizeof d};
    IPicture *p = NULL;
    HDC dc;
    if (k == 0) return loaded(&bmp, sizeof bmp);
    if (k == 5) {
        OleCreatePictureIndirect(NULL, &IID_IPicture, TRUE, (void **)&p);
        return p;
    }
    d.picType = types[k - 1];
    switch (k) {
    case 1: d.bmp.hbitmap = CreateBitmap(5, 4, 1, 1, NULL); break;
    case 2:
        dc = CreateMetaFileW(NULL), SetMapMode(dc, MM_ANISOTROPIC), SetWindowExtEx(dc, 80, 80, NULL), Rectangle(dc, 0, 0, 40, 40);
        d.wmf.hmeta = CloseMetaFile(dc), d.wmf.xExt = 1440, d.wmf.yExt = 720;
        break;
    case 3: dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL), Rectangle(dc, 0, 0, 40, 40), d.emf.hemf = CloseEnhMetaFile(dc); break;
    case 4: d.icon.hicon = an_icon(); break;
    }
    OleCreatePictureIndirect(&d, &IID_IPicture, TRUE, (void **)&p);
    return p;
}
static const char *const kind_names[] = {"a file", "a bitmap", "a metafile", "an enhanced metafile", "an icon", "no description"};
static void in_a_stream(const char *what, IPicture *p) {
    static BYTE b[20000];
    ULONG n = 0;
    LARGE_INTEGER zero = {{0}};
    IPersistStream *ps = NULL;
    IStream *s = stream_of("", 0);
    IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
    memset(b, 0, sizeof b);
    HRESULT hr = IPersistStream_Save(ps, s, FALSE);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL), IStream_Read(s, b, sizeof b, &n);
    printf("  %s, in a stream: %08lx, %lu bytes:", what, HR(hr), n);
    for (ULONG i = 0; i < n && i < 24; i++) printf(" %02x", b[i]);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    IPicture *q = NULL;
    SHORT t = -9;
    hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)&q);
    if (q) IPicture_get_Type(q, &t);
    printf("; it loads: %08lx, type %d\n", HR(hr), t);
    IPersistStream_Release(ps), IStream_Release(s), fflush(stdout);
}
static void as_a_file(const char *what, IPicture *p) {
    static BYTE b[20000];
    BOOL keep = -9;
    HRESULT hr = IPicture_get_KeepOriginalFormat(p, &keep);
    printf("  %s, keep: %08lx %d", what, HR(hr), keep);
    for (int copy = 0; copy < 2; copy++) {
        LONG n = saved(p, copy, b, sizeof b, &hr);
        printf(", copy %d: %08lx %ld bytes %02x %02x", copy, HR(hr), n, b[0], b[1]);
    }
    puts(""), fflush(stdout);
}
static void streams(void) {
    for (int k = 0; k < 6; k++) {
        IPicture *p = of_kind(k);
        puts(kind_names[k]);
        in_a_stream("as it is", p);
        IPicture_put_KeepOriginalFormat(p, FALSE), in_a_stream("the file is let go", p);
        p = of_kind(k), IPicture_PictureChanged(p), in_a_stream("changed", p);
        IPicture_put_KeepOriginalFormat(p, FALSE), in_a_stream("and let go", p);
    }
}
static void files(void) {
    for (int k = 0; k < 6; k++) {
        IPicture *p = of_kind(k);
        puts(kind_names[k]);
        as_a_file("as it is", p);
        printf("  put FALSE: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, FALSE))), as_a_file("then", p);
        printf("  put TRUE: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, TRUE))), as_a_file("then", p);
        printf("  put 2: %08lx\n", HR(IPicture_put_KeepOriginalFormat(p, 2))), as_a_file("then", p);
        IPicture_PictureChanged(p), as_a_file("changed", p);
    }
}
static void palettes(void) {
    for (int own = 0; own < 2; own++)
        for (int put = 0; put < 3; put++) {
            const LONG before = objects();
            int first = 0, second = 0;
            for (int i = 0; i < 20; i++) {
                PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_BITMAP, .bmp = {a_bitmap(), a_palette()}};
                HPALETTE b = a_palette();
                IPicture *p = NULL;
                OleCreatePictureIndirect(&d, &IID_IPicture, own, (void **)&p);
                if (put) IPicture_set_hPal(p, (OLE_HANDLE)(ULONG_PTR)b);
                if (put == 2) IPicture_set_hPal(p, 0);
                IPicture_Release(p);
                first += GetObjectType(d.bmp.hpal) == OBJ_PAL, second += GetObjectType(b) == OBJ_PAL;
            }
            printf("own %d, %s: %ld more GDI objects of 60, the first palette lives %d of 20 times, the second %d\n", own,
                   put == 0 ? "no palette put" : put == 1 ? "another put" : "another put, then none", objects() - before, first, second);
        }
}

// ------------------------------------------------------------ icons

static HICON big_icon(int colour) {
    static BYTE and[128], xor[128];
    static DWORD dots[32 * 32];
    for (int y = 0; y < 32; y++)
        for (int x = 0; x < 32; x++) {
            const int hole = (x < 8) != (y < 8);
            if (hole) and[4 * y + x / 8] |= (BYTE)(0x80 >> x % 8);
            if (!hole && (x / 4 + y / 4) & 1) xor[4 * y + x / 8] |= (BYTE)(0x80 >> x % 8);
            dots[32 * y + x] = hole ? 0 : RGB(8 * x, 8 * y, 0x40);
        }
    ICONINFO i = {TRUE, 0, 0, CreateBitmap(32, 32, 1, 1, and), NULL};
    if (!colour) return CreateIcon(NULL, 32, 32, 1, 1, and, xor);
    HDC dc = GetDC(NULL);
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 32, -32, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    i.hbmColor = CreateDIBitmap(dc, &bi.bmiHeader, CBM_INIT, dots, &bi, DIB_RGB_COLORS);
    ReleaseDC(NULL, dc);
    return CreateIconIndirect(&i);
}
static HDC wide_surface(DWORD **bits) {
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 80, -80, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)bits, NULL, 0));
    PatBlt(dc, 0, 0, 80, 80, WHITENESS);
    return dc;
}
static DWORD sum(const DWORD *b) {
    DWORD s = 0;
    for (int i = 0; i < 80 * 80; i++) s = s * 31 + (b[i] & 0xFFFFFF);
    return s;
}
static void box(const DWORD *b) {
    int l = 80, t = 80, r = -1, u = -1, n = 0;
    for (int y = 0; y < 80; y++)
        for (int x = 0; x < 80; x++)
            if ((b[80 * y + x] & 0xFFFFFF) != 0xFFFFFF) l = x < l ? x : l, t = y < t ? y : t, r = x > r ? x : r, u = y, n++;
    if (n) printf("%d pixels in %d,%d..%d,%d, corners %06lx %06lx", n, l, t, r, u, b[80 * t + l] & 0xFFFFFF, b[80 * u + r] & 0xFFFFFF);
    else printf("nothing");
}
static void icons(void) {
    static const struct { const char *what; LONG x, y, cx, cy; int fx, fy, fw, fh; } all[] = {
        {"as large as it is", 4, 4, 32, 32, 0, 8, 8, -8}, {"twice as large", 4, 4, 64, 64, 0, 8, 8, -8}, {"half as large", 4, 4, 16, 16, 0, 8, 8, -8},
        {"the left half", 4, 4, 16, 32, 0, 8, 4, -8}, {"the upper half", 4, 4, 32, 16, 0, 8, 8, -4}, {"the lower right quarter", 4, 4, 32, 32, 4, 4, 4, -4},
        {"upside down", 4, 4, 32, 32, 0, 0, 8, 8}, {"mirrored by its place", 36, 4, -32, 32, 0, 8, 8, -8}, {"mirrored by its part", 4, 4, 32, 32, 8, 8, -8, -8},
        {"more than there is", 4, 4, 64, 64, -4, 12, 16, -16}, {"nothing of it", 4, 4, 32, 32, 8, 8, 8, -8}};
    for (int colour = 0; colour < 2; colour++) {
        PICTDESC d = {.cbSizeofstruct = sizeof d, .picType = PICTYPE_ICON, .icon = {big_icon(colour)}};
        IPicture *p = NULL;
        LONG w = 0, h = 0;
        OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p);
        IPicture_get_Width(p, &w), IPicture_get_Height(p, &h);
        printf("an icon of %s, himetric %ldx%ld\n", colour ? "colours" : "two colours", w, h);
        for (size_t i = 0; i < COUNT(all); i++) {
            DWORD *a, *b, *c;
            HDC to = wide_surface(&a), like = wide_surface(&b), plain = wide_surface(&c);
            HRESULT hr = IPicture_Render(p, to, all[i].x, all[i].y, all[i].cx, all[i].cy, all[i].fx * w / 8, all[i].fy * h / 8, all[i].fw * w / 8, all[i].fh * h / 8, NULL);
            DrawIconEx(like, all[i].x, all[i].y, d.icon.hicon, all[i].cx, all[i].cy, 0, NULL, DI_NORMAL);
            DrawIcon(plain, all[i].x, all[i].y, d.icon.hicon), GdiFlush();
            printf("  %s: %08lx, ", all[i].what, HR(hr)), box(a);
            printf("; as DrawIconEx %d, as DrawIcon %d\n", sum(a) == sum(b), sum(a) == sum(c)), fflush(stdout);
        }
    }
}

// ------------------------------------------------------------ the font

static void lines(void) {
    static const BOOL all[] = {1, 2, -1, 0x100, 0x10000, 0};
    for (size_t i = 0; i < COUNT(all); i++) {
        BOOL u = -9, s = -9;
        HFONT h = NULL;
        LOGFONTW l;
        a_font(400);
        printf("%d: underline %08lx, strikethrough %08lx", all[i], HR(IFont_put_Underline(font, all[i])), HR(IFont_put_Strikethrough(font, all[i])));
        IFont_get_Underline(font, &u), IFont_get_Strikethrough(font, &s), IFont_get_hFont(font, &h), GetObjectW(h, sizeof l, &l);
        printf(", get %d %d, in the handle %d %d\n", u, s, l.lfUnderline, l.lfStrikeOut), saves("  then");
    }
}
static void refused_weights(void) {
    static const SHORT all[] = {-1, 1, 1000, 1001, 32767, -32768};
    for (size_t i = 0; i < COUNT(all); i++) {
        a_font(400);
        printf("weight %d: %08lx\n", all[i], HR(IFont_put_Weight(font, all[i]))), says("  then"), has("  then");
    }
    static const SHORT sets[] = {-1, 255, 256, 300};
    for (size_t i = 0; i < COUNT(sets); i++) {
        a_font(400);
        printf("charset %d: %08lx\n", sets[i], HR(IFont_put_Charset(font, sets[i]))), says("  then");
    }
}
static void odd_names(void) {
    IPicture *p = NULL;
    SHORT t = -9;
    HRESULT hr = OleLoadPicturePath((LPOLESTR)L"", NULL, 0, 0, &IID_IPicture, (void **)&p);
    if (p) IPicture_get_Type(p, &t);
    printf("a path without a name: %08lx, type %d\n", HR(hr), t);
    VARIANT v;
    IDispatch *d = NULL;
    V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(L"");
    hr = OleLoadPictureFile(v, &d), t = -9, p = NULL;
    if (d) IDispatch_QueryInterface(d, &IID_IPicture, (void **)&p), IPicture_get_Type(p, &t);
    printf("a file without a name: %08lx, type %d\n", HR(hr), t);
    V_BSTR(&v) = NULL, d = (IDispatch *)(LONG_PTR)4, hr = OleLoadPictureFile(v, &d);
    printf("no text at all: %08lx %s\n", HR(hr), !d ? "NULL" : d == (IDispatch *)(LONG_PTR)4 ? "as it was" : "there");
    V_VT(&v) = VT_NULL, d = (IDispatch *)(LONG_PTR)4, hr = OleLoadPictureFile(v, &d);
    printf("Null: %08lx %s\n", HR(hr), !d ? "NULL" : d == (IDispatch *)(LONG_PTR)4 ? "as it was" : "there");
}

static const Part parts[] = {{"streams", streams, 0}, {"files", files, 0}, {"palettes", palettes, 0}, {"icons", icons, 0},
                             {"lines", lines, 0}, {"refused-weights", refused_weights, 0}, {"odd-names", odd_names, 0}};
#ifndef ANOTHER_REST_PROBE
int main(int argc, char **argv) {
    (void)controls_parts, (void)controls_main;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
#endif
