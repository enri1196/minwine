// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1490 and D1491, observation only: which JPEG files oleaut32 takes, by
// their sizes, kinds and damage, and what the standard picture does that
// Microsoft does not document: which handles it destroys, what a program that
// listens sees, when it is dirty, a picture that is drawn, selected and loaded
// at once, metafiles. The checks of m11_b_p15_picture_own.c, of which native
// run r2 showed none, run here part by part. It prints names, numbers and
// answers.
#include "m11_typed.h"
#include <ocidl.h>
#include <oleauto.h>
#include <olectl.h>
#include "m11_typed_jpeg.h"
#define check own_check
#define finish own_finish
#define main own_main
#define Image OwnImage
#include "m11_b_p15_picture_own.c"
#undef check
#undef finish
#undef main

static HRESULT loads(const void *b, ULONG n, IPicture **p) {
    *p = NULL;
    HRESULT hr = load(b, n, 0, FALSE, p);
    if (hr) *p = NULL;
    return hr;
}
/// `IPersistStream::Load` into a picture that there is.
static HRESULT load_again(IPicture *p, const void *b, ULONG n) {
    IPersistStream *ps = NULL;
    IStream *s = stream_of(b, n);
    IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
    HRESULT hr = IPersistStream_Load(ps, s);
    IPersistStream_Release(ps), IStream_Release(s);
    return hr;
}
static HBITMAP bitmap(IPicture *p) {
    OLE_HANDLE h = 0;
    IPicture_get_Handle(p, &h);
    return (HBITMAP)(LONG_PTR)(LONG)h;
}
static void says(const char *what, HRESULT hr, IPicture *p) {
    printf("%s: %08lx", what, (unsigned long)hr);
    if (p) {
        BITMAP b = {0};
        short type = -9;
        LONG w = 0, h = 0;
        DWORD px[3] = {0};
        BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 3, -1, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
        HDC dc = CreateCompatibleDC(NULL);
        IPicture_get_Type(p, &type), IPicture_get_Width(p, &w), IPicture_get_Height(p, &h);
        GetObjectW(bitmap(p), sizeof b, &b);
        if (b.bmWidth >= 3) bi.bmiHeader.biWidth = b.bmWidth;
        static DWORD row[70000];
        if (type == PICTYPE_BITMAP && b.bmWidth <= 65535 && GetDIBits(dc, bitmap(p), b.bmHeight - 1, 1, row, &bi, DIB_RGB_COLORS)) memcpy(px, row, sizeof px);
        printf(" type %d, %ldx%ld, %u bits, himetric %ldx%ld, first %06lx %06lx %06lx", type, b.bmWidth, b.bmHeight, b.bmBitsPixel, w, h,
               px[0] & 0xFFFFFF, px[1] & 0xFFFFFF, px[2] & 0xFFFFFF);
        DeleteDC(dc);
    }
    puts("");
    fflush(stdout);
}

// ------------------------------------------------------------ JPEG files

static BYTE file[1 << 16];
static ULONG file_n;
static void take(const BYTE *b, ULONG n) { memcpy(file, b, file_n = n); }
#define TAKE(name) take(file_##name, sizeof file_##name)
/// The place of marker `m` among the segments, or 0.
static ULONG marker(BYTE m) {
    for (ULONG i = 2; i + 4 < file_n && file[i] == 0xFF;) {
        if (file[i + 1] == m) return i;
        i += 2u + (file[i + 2] << 8 | file[i + 3]);
    }
    return 0;
}
static ULONG segment(ULONG i) { return 2u + (file[i + 2] << 8 | file[i + 3]); }
static void insert(ULONG at, const BYTE *b, ULONG n) {
    memmove(file + at + n, file + at, file_n - at), memcpy(file + at, b, n), file_n += n;
}
static void cut_out(ULONG at, ULONG n) { memmove(file + at, file + at + n, file_n - at - n), file_n -= n; }
static void tries(const char *what) {
    IPicture *p;
    HRESULT hr = loads(file, file_n, &p);
    says(what, hr, p);
    if (p) IPicture_Release(p);
}
static void sized(ULONG w, ULONG h) {
    char what[60];
    TAKE(colour);
    const ULONG s = marker(0xC0);
    file[s + 5] = (BYTE)(h >> 8), file[s + 6] = (BYTE)h, file[s + 7] = (BYTE)(w >> 8), file[s + 8] = (BYTE)w;
    snprintf(what, sizeof what, "%lux%lu", w, h);
    tries(what);
}
static void small_sizes(void) { sized(0, 13), sized(19, 0), sized(0, 0), sized(1, 1), sized(19, 1), sized(19, 1000), sized(1000, 1000); }
static void wide_size(void) { sized(65535, 1), sized(65500, 1), sized(65535, 13); }
static void high_size(void) { sized(1, 65535), sized(1, 65500), sized(19, 65535); }
static void size_8k(void) { sized(8192, 8192); }
static void size_9k(void) { sized(9460, 9460); }
static void size_16k(void) { sized(16384, 16384); }
static void size_20k(void) { sized(20000, 20000); }
static void size_27k(void) { sized(26755, 26755); }
static void size_64k(void) { sized(65500, 65500); }
static const BYTE adobe_rgb[] = {0xFF, 0xEE, 0, 14, 'A', 'd', 'o', 'b', 'e', 0, 100, 0, 0, 0, 0, 0};
static const BYTE exif_turned[] = {0xFF, 0xE1, 0, 34, 'E', 'x', 'i', 'f', 0, 0, 'M', 'M', 0, 42, 0, 0, 0, 8,
                                   0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0};
static void kinds(void) {
    ULONG s;
    TAKE(colour), tries("as it is");
    TAKE(colour), file[marker(0xC0) + 4] = 12, tries("12 bits");
    TAKE(colour), file[marker(0xC0) + 4] = 0, tries("no bits");
    static const BYTE sof[] = {0xC1, 0xC2, 0xC3, 0xC5, 0xC9, 0xCA, 0xCB};
    for (int i = 0; i < 7; i++) {
        char what[20];
        snprintf(what, sizeof what, "frame of %02x", sof[i]);
        TAKE(colour), file[marker(0xC0) + 1] = sof[i], tries(what);
    }
    TAKE(colour), s = marker(0xC0), file[s + 9] = 2, file[s + 3] = 14, cut_out(s + 16, 3), tries("two components in the frame");
    TAKE(colour), s = marker(0xC0), file[s + 9] = 4, tries("four of three components");
    TAKE(colour), s = marker(0xC0), file[s + 9] = 0, file[s + 3] = 8, cut_out(s + 10, 9), tries("no component");
    TAKE(colour), insert(2, adobe_rgb, sizeof adobe_rgb), tries("Adobe's RGB before JFIF");
    TAKE(colour), insert(marker(0xDB), adobe_rgb, sizeof adobe_rgb), tries("Adobe's RGB after JFIF");
    TAKE(colour), cut_out(2, segment(2)), tries("without JFIF");
    TAKE(colour), cut_out(2, segment(2)), insert(2, adobe_rgb, sizeof adobe_rgb), tries("Adobe's RGB without JFIF");
    TAKE(colour), cut_out(2, segment(2)), s = marker(0xC0), file[s + 10] = 'R', file[s + 13] = 'G', file[s + 16] = 'B', s = marker(0xDA),
                  file[s + 5] = 'R', file[s + 7] = 'G', file[s + 9] = 'B', tries("components R, G and B");
    TAKE(colour), insert(2, exif_turned, sizeof exif_turned), tries("turned, by its Exif");
    TAKE(cmyk), tries("CMYK");
}
static void tables(void) {
    ULONG s;
    TAKE(colour), s = marker(0xDB), cut_out(s, segment(s)), tries("without a quantization table");
    TAKE(colour), s = marker(0xC4), cut_out(s, segment(s)), tries("without a Huffman table");
    TAKE(colour), s = marker(0xC4), memset(file + s + 5, 0xFF, 16), tries("too many codes");
    TAKE(colour), s = marker(0xC4), memset(file + s + 5, 0, 16), tries("no codes");
    TAKE(colour), s = marker(0xC4), file[s + 4] = 0x0F, tries("table 15");
    TAKE(colour), s = marker(0xDB), file[s + 4] = 0x0F, tries("quantization table 15");
    TAKE(colour), s = marker(0xC0), file[s + 12] = 3, tries("a quantization table that is not there");
    TAKE(colour), s = marker(0xDA), file[s + 6] = 0x33, tries("Huffman tables that are not there");
    TAKE(colour), s = marker(0xDA), file[s + 5] = 9, tries("a component that is not there");
    TAKE(colour), s = marker(0xC0), file[s + 11] = 0x55, tries("samples of 5x5");
    TAKE(colour), s = marker(0xC0), file[s + 11] = 0, tries("samples of 0x0");
    TAKE(colour), s = marker(0xC0), file[s + 11] = 0x31, tries("samples of 3x1");
    TAKE(colour), s = marker(0xC0), insert(s, file + s, segment(s)), tries("two frames");
    static const BYTE restart[] = {0xFF, 0xDD, 0, 4, 0, 1}, junk[] = {1, 2, 3}, fill[] = {0xFF, 0xFF}, odd[] = {0xFF, 0x02, 0, 4, 0, 0},
                      shorter[] = {0xFF, 0xFE, 0, 1};
    TAKE(colour), insert(marker(0xDA), restart, 6), tries("restarts that are not there");
    TAKE(colour), insert(marker(0xDB), junk, 3), tries("bytes between two segments");
    TAKE(colour), insert(marker(0xDB), fill, 2), tries("fill bytes");
    TAKE(colour), insert(marker(0xDB), odd, 6), tries("a marker that is none");
    TAKE(colour), insert(marker(0xDB), shorter, 4), tries("a length of 1");
}
/// The answers as runs: from which place to which.
static ULONG run_from;
static HRESULT run_hr;
static void run_ends(ULONG to) { printf("  %lu to %lu: %08lx\n", run_from, to - 1, (unsigned long)run_hr); }
static void run_goes_on(ULONG i, HRESULT hr, ULONG first) {
    if (i == first) run_from = i, run_hr = hr;
    if (hr != run_hr) run_ends(i), run_from = i, run_hr = hr;
}
static void lengths_of(const char *what, const BYTE *b, ULONG n) {
    IPicture *p;
    printf("%s, cut after every byte of %lu\n", what, n);
    for (ULONG i = 0; i <= n; i++) {
        run_goes_on(i, loads(b, i, &p), 0);
        if (p) IPicture_Release(p);
    }
    run_ends(n + 1);
}
static void cuts(void) {
    TAKE(colour), printf("frame %lu, scan %lu\n", marker(0xC0), marker(0xDA));
    lengths_of("colour", file_colour, sizeof file_colour);
    TAKE(progressive), printf("frame %lu, scan %lu\n", marker(0xC2), marker(0xDA));
    lengths_of("progressive", file_progressive, sizeof file_progressive);
}
static void damages(const BYTE *b, ULONG n, BYTE m, int how) {
    IPicture *p;
    take(b, n);
    const ULONG end = marker(0xDA) + 14;
    printf("frame %lu, scan %lu; every byte %s\n", marker(m), end - 14, how == 0 ? "0" : how == 1 ? "FF" : how == 2 ? "with another last bit" : "with another first bit");
    for (ULONG i = 0; i < end; i++) {
        const BYTE old = file[i];
        file[i] = how == 0 ? 0 : how == 1 ? 0xFF : how == 2 ? old ^ 1 : old ^ 0x80;
        run_goes_on(i, loads(file, file_n, &p), 0);
        if (p) IPicture_Release(p);
        file[i] = old;
    }
    run_ends(end);
}
static void damaged_0(void) { damages(file_colour, sizeof file_colour, 0xC0, 0); }
static void damaged_1(void) { damages(file_colour, sizeof file_colour, 0xC0, 1); }
static void damaged_2(void) { damages(file_colour, sizeof file_colour, 0xC0, 2); }
static void damaged_3(void) { damages(file_colour, sizeof file_colour, 0xC0, 3); }
static void damaged_p(void) { damages(file_progressive, sizeof file_progressive, 0xC2, 1); }
static void kept_file(void) {
    static BYTE back[4096];
    IPicture *p = NULL;
    IPersistStream *s = NULL;
    TAKE(colour), memset(file + file_n, 0x77, 10), file_n += 10;
    IStream *from = stream_of(file, file_n), *to = stream_of("", 0);
    LARGE_INTEGER zero = {{0}};
    ULARGE_INTEGER at;
    ULONG n = 0;
    HRESULT hr = OleLoadPicture(from, 0, FALSE, &IID_IPicture, (void **)&p);
    IStream_Seek(from, zero, STREAM_SEEK_CUR, &at);
    printf("with 10 bytes after it: %08lx, %ld of %lu read\n", (unsigned long)hr, (long)at.QuadPart, file_n);
    if (hr) return;
    LONG size = saved_size(p, FALSE, back, sizeof back);
    printf("as a file: %ld bytes, %s\n", size, !memcmp(back, file, file_n) ? "the JPEG's" : back[0] == 'B' ? "a bitmap's" : "others");
    size = saved_size(p, TRUE, back, sizeof back);
    printf("as it is in memory: %ld bytes, %s\n", size, !memcmp(back, file, file_n) ? "the JPEG's" : back[0] == 'B' ? "a bitmap's" : "others");
    IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&s);
    hr = IPersistStream_Save(s, to, FALSE);
    to_start(to), IStream_Read(to, back, sizeof back, &n);
    printf("in a stream: %08lx, %lu bytes, %02x %02x %02x %02x\n", (unsigned long)hr, n, back[8], back[9], back[10], back[11]);
    IPicture *q = NULL;
    hr = OleLoadPicture(stream_of(back, n), 0, FALSE, &IID_IPicture, (void **)&q);
    says("which loads", hr, q);
}

// ------------------------------------------------------------ handles

static IPicture *pic;
static IPersistStream *saver;
static void a_picture(void) {
    loads(&bmp, sizeof bmp, &pic);
    IPicture_QueryInterface(pic, &IID_IPersistStream, (void **)&saver);
}
static HPALETTE a_palette(void) {
    LOGPALETTE l = {0x300, 1, {{1, 2, 3, 0}}};
    return CreatePalette(&l);
}
static HMETAFILE a_metafile(void) {
    HDC dc = CreateMetaFileW(NULL);
    SetMapMode(dc, MM_ANISOTROPIC), SetWindowExtEx(dc, 100, 100, NULL);
    SelectObject(dc, GetStockObject(BLACK_BRUSH)), Rectangle(dc, 0, 0, 100, 100);
    return CloseMetaFile(dc);
}
static HENHMETAFILE an_enhanced(void) {
    RECT r = {0, 0, 2540, 1270};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &r, NULL);
    SelectObject(dc, GetStockObject(BLACK_BRUSH)), Rectangle(dc, 0, 0, 96, 48);
    return CloseEnhMetaFile(dc);
}
static int lives(UINT type, HANDLE h) {
    ICONINFO i;
    if (type == PICTYPE_METAFILE) return GetMetaFileBitsEx(h, 0, NULL) != 0;
    if (type == PICTYPE_ENHMETAFILE) return GetEnhMetaFileBits(h, 0, NULL) != 0;
    if (type == PICTYPE_ICON) return GetIconInfo(h, &i);
    return GetObjectType(h) != 0;
}
static const char *const type_names[] = {"none", "a bitmap", "a metafile", "an icon", "an enhanced metafile"};
static HANDLE handle_of(PICTDESC *d, UINT type) {
    memset(d, 0, sizeof *d);
    d->cbSizeofstruct = sizeof *d, d->picType = type;
    switch (type) {
    case PICTYPE_BITMAP: return d->bmp.hpal = a_palette(), d->bmp.hbitmap = CreateBitmap(4, 4, 1, 1, NULL);
    case PICTYPE_METAFILE: return d->wmf.xExt = 1440, d->wmf.yExt = 720, d->wmf.hmeta = a_metafile();
    case PICTYPE_ICON: return d->icon.hicon = CreateIcon(NULL, 8, 8, 1, 1, bmp.bits, bmp.bits);
    }
    return d->emf.hemf = an_enhanced();
}
static UINT owned_type;
static void owned(void) {
    const UINT t = owned_type;
    for (int own = 0; own < 2; own++) {
        PICTDESC d;
        IPicture *p = NULL;
        void *none = NULL;
        HANDLE h = handle_of(&d, t);
        HPALETTE pal = d.bmp.hpal;
        HRESULT hr = OleCreatePictureIndirect(&d, &IID_IStream, own, &none);
        printf("%s, own %d, no such interface: %08lx, it %s", type_names[t], own, (unsigned long)hr, lives(t, h) ? "lives" : "is gone");
        if (t == PICTYPE_BITMAP) printf(", the palette %s", GetObjectType(pal) ? "lives" : "is gone");
        puts("");
        h = handle_of(&d, t), pal = d.bmp.hpal;
        hr = OleCreatePictureIndirect(&d, &IID_IPicture, own, (void **)&p);
        says("  made", hr, p);
        OLE_HANDLE got = 0, gp = 0;
        DWORD bits = 9;
        IPicture_get_Handle(p, &got), IPicture_get_Attributes(p, &bits);
        hr = IPicture_get_hPal(p, &gp);
        printf("  the handle %s, palette %08lx %s, attributes %lx\n", got == (OLE_HANDLE)(ULONG_PTR)h ? "it is" : got ? "another" : "0", (unsigned long)hr,
               gp == (OLE_HANDLE)(ULONG_PTR)pal ? "that" : gp ? "another" : "0", bits);
        IPicture_Release(p);
        printf("  after the last: it %s", lives(t, h) ? "lives" : "is gone");
        if (t == PICTYPE_BITMAP) printf(", the palette %s", GetObjectType(pal) ? "lives" : "is gone");
        puts("");
        fflush(stdout);
    }
}
static void owned_bitmap(void) { owned_type = PICTYPE_BITMAP, owned(); }
static void owned_metafile(void) { owned_type = PICTYPE_METAFILE, owned(); }
static void owned_icon(void) { owned_type = PICTYPE_ICON, owned(); }
static void owned_enhanced(void) { owned_type = PICTYPE_ENHMETAFILE, owned(); }
static void palettes(void) {
    for (int own = 0; own < 2; own++) {
        PICTDESC d;
        IPicture *p = NULL;
        handle_of(&d, PICTYPE_BITMAP);
        HPALETTE a = d.bmp.hpal, b = a_palette();
        OleCreatePictureIndirect(&d, &IID_IPicture, own, (void **)&p);
        HRESULT hr = IPicture_set_hPal(p, (OLE_HANDLE)(ULONG_PTR)b);
        printf("own %d: %08lx, the old palette %s", own, (unsigned long)hr, GetObjectType(a) ? "lives" : "is gone");
        hr = IPicture_set_hPal(p, (OLE_HANDLE)(ULONG_PTR)b);
        printf(", the same again %08lx, it %s", (unsigned long)hr, GetObjectType(b) ? "lives" : "is gone");
        hr = IPicture_set_hPal(p, 0);
        printf(", none %08lx, it %s", (unsigned long)hr, GetObjectType(b) ? "lives" : "is gone");
        hr = IPicture_set_hPal(p, (OLE_HANDLE)(ULONG_PTR)GetStockObject(BLACK_BRUSH));
        printf(", a brush %08lx\n", (unsigned long)hr);
        IPicture_Release(p);
    }
}

// ------------------------------------------------------------ drawing and selecting

static HDC surface(DWORD **px) {
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 8, -8, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)px, NULL, 0));
    PatBlt(dc, 0, 0, 8, 8, WHITENESS);
    return dc;
}
static HRESULT draws(IPicture *p, HDC dc) {
    LONG w = 0, h = 0;
    IPicture_get_Width(p, &w), IPicture_get_Height(p, &h);
    return IPicture_Render(p, dc, 0, 0, 3, 2, 0, h, w, -h, NULL);
}
static const char *selected_in(HDC dc) { return GetCurrentObject(dc, OBJ_BITMAP) == bitmap(pic) ? "selected" : "not selected"; }
static void selects(void) {
    DWORD *px = NULL;
    HDC dc = CreateCompatibleDC(NULL), other = CreateCompatibleDC(NULL), was = (HDC)1, now = NULL, to = surface(&px);
    OLE_HANDLE h = 9;
    a_picture();
    HGDIOBJ first = GetCurrentObject(dc, OBJ_BITMAP);
    printf("select: %08lx", (unsigned long)IPicture_SelectPicture(pic, dc, &was, &h));
    printf(", before %s, bitmap %s, %s\n", was ? "one" : "none", h == 0 ? "0" : h == 9 ? "not written" : h == (OLE_HANDLE)(ULONG_PTR)first ? "the one before" : "another",
           selected_in(dc));
    HRESULT hr = draws(pic, to);
    GdiFlush();
    printf("drawn while it is selected: %08lx, pixel %06lx, still %s\n", (unsigned long)hr, px[0] & 0xFFFFFF, selected_in(dc));
    hr = draws(pic, dc);
    printf("drawn into where it is selected: %08lx, still %s\n", (unsigned long)hr, selected_in(dc));
    printf("saved while it is selected: %ld bytes, still %s\n", saved_size(pic, TRUE, NULL, 0), selected_in(dc));
    h = 9, was = (HDC)1;
    hr = IPicture_SelectPicture(pic, other, &was, &h);
    IPicture_get_CurDC(pic, &now);
    printf("into another: %08lx, before %s, there %s, here %s, now %s, bitmap %s\n", (unsigned long)hr, was == dc ? "the first" : was ? "another" : "none", selected_in(other),
           selected_in(dc), now == other ? "the other" : now == dc ? "the first" : "none", h == 0 ? "0" : h == 9 ? "not written" : "one");
    hr = IPicture_SelectPicture(pic, other, &was, &h);
    printf("again: %08lx, %s\n", (unsigned long)hr, selected_in(other));
    hr = IPicture_SelectPicture(pic, (HDC)0x1234, &was, &h);
    IPicture_get_CurDC(pic, &now);
    printf("into none: %08lx, there %s, now %s\n", (unsigned long)hr, selected_in(other), now == other ? "the other" : now ? "another" : "none");
    IPicture_SelectPicture(pic, dc, NULL, NULL);
    const HBITMAP b = bitmap(pic);
    hr = load_again(pic, &bmp, sizeof bmp);
    IPicture_get_CurDC(pic, &now);
    printf("loaded while it is selected: %08lx, the old bitmap %s and %s, now %s\n", (unsigned long)hr, GetObjectType(b) ? "lives" : "is gone",
           GetCurrentObject(dc, OBJ_BITMAP) == b ? "is there" : "is not there", now ? "one" : "none");
    IPicture_SelectPicture(pic, dc, NULL, NULL);
    IPersistStream_Release(saver);
    const HBITMAP last = bitmap(pic);
    printf("the last reference: %lu", (unsigned long)IPicture_Release(pic));
    printf(", its bitmap %s and %s\n", GetObjectType(last) ? "lives" : "is gone", GetCurrentObject(dc, OBJ_BITMAP) == last ? "is there" : "is not there");
}
static void metafiles(void) {
    DWORD *px = NULL;
    HDC to = surface(&px);
    IPicture *p = NULL;
    HMETAFILE m = a_metafile();
    BYTE b[600] = {0}, back[1200];
    WORD *w = (WORD *)b;
    UINT n = GetMetaFileBitsEx(m, sizeof b - 22, b + 22);
    w[0] = 0xCDD7, w[1] = 0x9AC6, w[5] = 1440, w[6] = 720, w[7] = 1440;
    for (int i = 0; i < 10; i++) w[10] ^= w[i];
    HRESULT hr = loads(b, n + 22, &p);
    says("a placeable metafile", hr, p);
    if (p) {
        hr = draws(p, to), GdiFlush();
        printf("  drawn: %08lx, pixels %06lx %06lx\n", (unsigned long)hr, px[0] & 0xFFFFFF, px[3] & 0xFFFFFF);
        for (int copy = 0; copy < 2; copy++) {
            LONG size = saved_size(p, copy, back, sizeof back);
            printf("  saved, copy %d: %ld bytes of %u, %02x %02x\n", copy, size, n + 22, back[0], back[1]);
        }
    }
    hr = loads(b + 22, n, &p);
    says("one without its header", hr, p);
    b[20] ^= 1;
    hr = loads(b, n + 22, &p);
    says("one with a wrong checksum", hr, p);
    HENHMETAFILE e = an_enhanced();
    static BYTE eb[4096];
    n = GetEnhMetaFileBits(e, sizeof eb, eb);
    hr = loads(eb, n, &p);
    says("an enhanced metafile", hr, p);
    if (p) {
        PatBlt(to, 0, 0, 8, 8, WHITENESS), hr = draws(p, to), GdiFlush();
        printf("  drawn: %08lx, pixels %06lx %06lx\n", (unsigned long)hr, px[0] & 0xFFFFFF, px[3] & 0xFFFFFF);
        for (int copy = 0; copy < 2; copy++) {
            LONG size = saved_size(p, copy, eb, sizeof eb);
            printf("  saved, copy %d: %ld bytes of %u, %02x %02x\n", copy, size, n, eb[0], eb[1]);
        }
    }
    PICTDESC d;
    handle_of(&d, PICTYPE_METAFILE);
    OleCreatePictureIndirect(&d, &IID_IPicture, TRUE, (void **)&p);
    PatBlt(to, 0, 0, 8, 8, WHITENESS), hr = draws(p, to), GdiFlush();
    printf("a program's metafile, drawn: %08lx, pixels %06lx %06lx\n", (unsigned long)hr, px[0] & 0xFFFFFF, px[3] & 0xFFFFFF);
    LONG size = saved_size(p, TRUE, back, sizeof back);
    printf("  saved: %ld bytes, %02x %02x\n", size, back[0], back[1]);
}

// ------------------------------------------------------------ who listens, and dirty

typedef struct {
    const void *vtbl;
    LONG refs;
    void (*then)(void);
} Sink;
static HRESULT STDMETHODCALLTYPE sink_qi(Sink *s, REFIID iid, void **out) {
    const int ok = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IPropertyNotifySink);
    *out = ok ? s : NULL;
    if (ok) InterlockedIncrement(&s->refs);
    return ok ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE sink_addref(Sink *s) { return InterlockedIncrement(&s->refs); }
static ULONG STDMETHODCALLTYPE sink_release(Sink *s) { return InterlockedDecrement(&s->refs); }
static int is_dirty(void) { return IPersistStream_IsDirty(saver) == S_OK; }
static HRESULT hears(Sink *s, const char *what, LONG id) {
    LONG w = 0;
    HDC dc = NULL;
    IPicture_get_Width(pic, &w), IPicture_get_CurDC(pic, &dc);
    printf("  %s %ld, %s then, width %ld, %s\n", what, id, is_dirty() ? "dirty" : "clean", w, dc ? "selected" : "not selected");
    fflush(stdout);
    once(&s->then);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sink_changed(Sink *s, DISPID id) { return hears(s, "changed", id); }
static HRESULT STDMETHODCALLTYPE sink_edit(Sink *s, DISPID id) { return hears(s, "asked", id); }
static const void *const notify_vtbl[] = {sink_qi, sink_addref, sink_release, sink_changed, sink_edit};
static Sink listener = {notify_vtbl, 1, NULL};
static void listens(void) {
    IConnectionPointContainer *c = NULL;
    IConnectionPoint *p = NULL;
    DWORD cookie;
    IPicture_QueryInterface(pic, &IID_IConnectionPointContainer, (void **)&c);
    printf("the point: %08lx\n", (unsigned long)IConnectionPointContainer_FindConnectionPoint(c, &IID_IPropertyNotifySink, &p));
    IConnectionPoint_Advise(p, (IUnknown *)&listener, &cookie);
    IConnectionPoint_Release(p), IConnectionPointContainer_Release(c);
}
static void changes(void) { printf("    (changed meanwhile: %08lx)\n", (unsigned long)IPicture_PictureChanged(pic)); }
static LONG room;
static void (*writing)(void);
static HRESULT STDMETHODCALLTYPE st_qi(void *s, REFIID iid UNUSED, void **out) { return *out = s, S_OK; }
static ULONG STDMETHODCALLTYPE st_refs(void *s UNUSED) { return 2; }
static HRESULT STDMETHODCALLTYPE st_write(void *s UNUSED, const void *b UNUSED, ULONG n, ULONG *done) {
    printf("  write of %lu\n", n);
    once(&writing);
    if (room < (LONG)n) return STG_E_MEDIUMFULL;
    room -= (LONG)n;
    if (done) *done = n;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE st_no(void) { return puts("  another call"), E_NOTIMPL; }
static const void *const st_vtbl[] = {st_qi, st_refs, st_refs, st_no, st_write, st_no, st_no, st_no, st_no, st_no, st_no, st_no, st_no, st_no};
static const void *full = st_vtbl;
static void says_dirty(const char *what) { printf("%s: %s\n", what, is_dirty() ? "dirty" : "clean"); }
static void saves(LONG n, BOOL clears) {
    room = n;
    HRESULT hr = IPersistStream_Save(saver, (IStream *)&full, clears);
    printf("save into %ld, clears %d: %08lx\n", n, clears, (unsigned long)hr);
    says_dirty("  after it");
}
static HRESULT loads_again(const void *b, ULONG n) { return load_again(pic, b, n); }
static void dirty(void) {
    PICTDESC d;
    HPALETTE pal = a_palette();
    a_picture(), says_dirty("loaded");
    IPicture_set_hPal(pic, (OLE_HANDLE)(ULONG_PTR)pal), says_dirty("a palette");
    IPicture_put_KeepOriginalFormat(pic, FALSE), says_dirty("the file is not kept");
    IPicture_PictureChanged(pic), says_dirty("changed");
    saves(1000, FALSE), saves(4, TRUE), saves(1000, TRUE);
    writing = changes;
    saves(1000, TRUE);
    IPicture_PictureChanged(pic), loads_again(&bmp, sizeof bmp), says_dirty("loaded again");
    IPicture_PictureChanged(pic), loads_again("no picture at all", 17), says_dirty("a load that fails");
    handle_of(&d, PICTYPE_BITMAP);
    OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&pic);
    IPicture_QueryInterface(pic, &IID_IPersistStream, (void **)&saver);
    says_dirty("made of a bitmap");
}
static void order(void) {
    HDC dc = CreateCompatibleDC(NULL);
    a_picture(), listens();
    puts("a palette"), IPicture_set_hPal(pic, (OLE_HANDLE)(ULONG_PTR)a_palette());
    puts("the file"), IPicture_put_KeepOriginalFormat(pic, FALSE), IPicture_put_KeepOriginalFormat(pic, TRUE);
    puts("selected"), IPicture_SelectPicture(pic, dc, NULL, NULL);
    puts("changed"), IPicture_PictureChanged(pic);
    puts("a load"), printf("  %08lx\n", (unsigned long)loads_again(file_colour, sizeof file_colour));
    puts("a load that fails"), printf("  %08lx\n", (unsigned long)loads_again("no picture at all", 17));
    LONG w = 0;
    IPicture_get_Width(pic, &w), printf("  the width is %ld\n", w);
    listener.then = changes;
    puts("a load, and one that says it changed"), loads_again(&bmp, sizeof bmp);
    says_dirty("after it");
    printf("the file is of %ld bytes\n", saved_size(pic, FALSE, NULL, 0));
}

// ------------------------------------------------------------ two threads

static LONG bad, reads;
static HDC mine[2];
static void draws_it(int k) {
    if (draws(pic, mine[k]) != S_OK) InterlockedIncrement(&bad);
}
static void draws_0(int r UNUSED) { draws_it(0); }
static void draws_1(int r UNUSED) { draws_it(1); }
static void loads_it(int r) {
    if ((r & 1 ? loads_again(file_colour, sizeof file_colour) : loads_again(&bmp, sizeof bmp)) != S_OK) InterlockedIncrement(&bad);
}
static void saves_it(int r UNUSED) {
    if (saved_size(pic, TRUE, NULL, 0) <= 0) InterlockedIncrement(&reads);
}
static void selects_it(int r UNUSED) {
    if (IPicture_SelectPicture(pic, mine[1], NULL, NULL) != S_OK) InterlockedIncrement(&reads);
    IPicture_SelectPicture(pic, NULL, NULL, NULL);
}
static void changes_it(int r UNUSED) { IPicture_PictureChanged(pic); }
static void surfaces(void) {
    DWORD *px;
    a_picture();
    for (int k = 0; k < 2; k++) mine[k] = surface(&px);
}
static LONG objects(void) { return (LONG)GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS); }
static void race(const char *what, void (*a)(int), void (*b)(int)) {
    surfaces();
    const LONG before = objects();
    together(2000, a, b, NULL, NULL);
    printf("%s: %ld and %ld wrong, %ld more GDI objects\n", what, bad, reads, objects() - before);
}
static void race_draw(void) { race("two draw", draws_0, draws_1); }
static void race_load(void) { race("one draws, one loads", draws_0, loads_it); }
static void race_loads(void) { race("two load", loads_it, loads_it); }
static void race_save(void) { race("one draws, one saves", draws_0, saves_it); }
static void race_select(void) { race("one draws, one selects", draws_0, selects_it); }
static void race_changed(void) { race("one loads, one says it changed", loads_it, changes_it); }

static const Part parts[] = {
    {"own-creating", creating, 0}, {"own-errors", errors, 0}, {"own-original", original, 0}, {"own-sizes", sizes, 0},
    {"own-damaged", damaged, 0}, {"own-icons", icons, 0}, {"own-changed", changed, 0}, {"own-on-disk", on_disk, 0},
    {"small-sizes", small_sizes, 0}, {"wide-size", wide_size, 0}, {"high-size", high_size, 0}, {"size-8k", size_8k, 0}, {"size-9k", size_9k, 0},
    {"size-16k", size_16k, 0}, {"size-20k", size_20k, 0}, {"size-27k", size_27k, 0}, {"size-64k", size_64k, 0}, {"kinds", kinds, 0},
    {"tables", tables, 0}, {"cuts", cuts, 0}, {"damaged-0", damaged_0, 0}, {"damaged-1", damaged_1, 0}, {"damaged-2", damaged_2, 0},
    {"damaged-3", damaged_3, 0}, {"damaged-p", damaged_p, 0}, {"kept-file", kept_file, 0}, {"owned-bitmap", owned_bitmap, 0},
    {"owned-metafile", owned_metafile, 0}, {"owned-icon", owned_icon, 0}, {"owned-enhanced", owned_enhanced, 0}, {"palettes", palettes, 0},
    {"selects", selects, 0}, {"metafiles", metafiles, 0}, {"dirty", dirty, 0}, {"order", order, 0}, {"race-draw", race_draw, 0},
    {"race-load", race_load, 0}, {"race-loads", race_loads, 0}, {"race-save", race_save, 0}, {"race-select", race_select, 0},
    {"race-changed", race_changed, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
