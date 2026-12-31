// level: crt
// link: gdi32 user32
// cflags: -fms-extensions
//
// Observes gdi32.dll for D1468; nothing is checked. What a deleted object is, which fields
// of a font are cut, how far a played metafile reaches, what bad pointers do, how two
// threads share one device context, and the errors that docs/decisions call inferred. It
// prints no address and no path.
#include "m11_gdi32_ask.h"

static volatile long long answer;
static volatile int ended;
static void said(void) {
    DWORD e = GetLastError();
    if (fault) printf(" fault %lx", fault);
    else if (answer > 0xFFFFF || answer < -0xFFFFF) printf(" %s", answer == 0xFFFFFFFF || answer == -1 ? "-1" : "(large)");
    else printf(" %lld", answer);
    if (e != 4242) printf(" (error %lu)", e);
    fflush(stdout);
}
#define ASK(expr)                                                                                                      \
    ({                                                                                                                 \
        SetLastError(4242);                                                                                            \
        GUARDED(answer = (long long)(expr));                                                                           \
        said();                                                                                                        \
    })
/// Whether there was an answer that is not 0: for handles.
#define MADE(expr)                                                                                                     \
    ({                                                                                                                 \
        SetLastError(4242);                                                                                            \
        GUARDED(answer = (expr) != 0);                                                                                 \
        said();                                                                                                        \
    })
#define LINE(what, expr) (printf("%s:", what), ASK(expr), printf("\n"))
#define HANDLE_LINE(what, expr) (printf("%s:", what), MADE(expr), printf("\n"))
#define PART(f)                                                                                                        \
    ({                                                                                                                 \
        printf("== " #f "\n");                                                                                         \
        fflush(stdout);                                                                                                \
        ended = 0;                                                                                                     \
        GUARDED((run(f), ended = 1));                                                                                  \
        if (!ended) printf("\n!! " #f " ended by %lx\n", fault);                                                       \
    })

static HDC memory;
static HBITMAP canvas;
static DWORD *pixels;
#define SIDE 200

// ---------------------------------------------------------------- objects

static void types(void) {
    LOGPALETTE *p = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *p + 16);
    p->palVersion = 0x300, p->palNumEntries = 2;
    LOGBRUSH lb = {BS_SOLID, 1, 0};
    LOGCOLORSPACEW cs = {0x50534F43, 0x400, sizeof cs, LCS_sRGB, LCS_GM_IMAGES};
    HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL), m = CreateMetaFileW(NULL);
    LineTo(e, 5, 5), LineTo(m, 5, 5);
    HENHMETAFILE eh = CloseEnhMetaFile(e);
    HMETAFILE mh = CloseMetaFile(m);
    struct {
        const char *name;
        HGDIOBJ h;
    } all[] = {{"palette", CreatePalette(p)},     {"brush", CreateSolidBrush(1)}, {"pen", CreatePen(0, 1, 1)},
               {"ext pen", ExtCreatePen(PS_GEOMETRIC, 2, &lb, 0, NULL)},          {"font", CreateFontW(9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, NULL)},
               {"bitmap", CreateBitmap(3, 3, 1, 1, NULL)},                        {"region", CreateRectRgn(0, 0, 3, 3)},
               {"memory dc", CreateCompatibleDC(NULL)},                           {"colour space", CreateColorSpaceW(&cs)},
               {"enhanced metafile", eh},                                         {"metafile", mh}};
    for (int i = 0; i < (int)(sizeof all / sizeof *all); i++) {
        printf("%s: type", all[i].name);
        ASK(GetObjectType(all[i].h));
        printf(", size");
        ASK(GetObjectW(all[i].h, 0, NULL));
        printf(", deleted");
        if (i < 7) ASK(DeleteObject(all[i].h));
        else if (i == 7) ASK(DeleteDC(all[i].h));
        else if (i == 8) ASK(DeleteColorSpace(all[i].h));
        else if (i == 9) ASK(DeleteEnhMetaFile(all[i].h));
        else ASK(DeleteMetaFile(all[i].h));
        printf(", then type");
        ASK(GetObjectType(all[i].h));
        printf(", size");
        ASK(GetObjectW(all[i].h, 0, NULL));
        printf(", deleted again");
        ASK(i == 9 ? DeleteEnhMetaFile(all[i].h) : i == 10 ? DeleteMetaFile(all[i].h) : DeleteObject(all[i].h));
        printf("\n");
    }
    HPALETTE pal = CreatePalette(p);
    HPALETTE was = SelectPalette(memory, pal, FALSE);
    printf("palette in a dc: deleted");
    ASK(DeleteObject(pal));
    printf(", type");
    ASK(GetObjectType(pal));
    printf(", current is it: %d", GetCurrentObject(memory, OBJ_PAL) == pal);
    SelectPalette(memory, was, FALSE);
    printf(", out of it type");
    ASK(GetObjectType(pal));
    printf(", deleted");
    ASK(DeleteObject(pal));
    printf(", type");
    ASK(GetObjectType(pal));
    printf("\n");
    HBRUSH b = CreateSolidBrush(5);
    HGDIOBJ old = SelectObject(memory, b);
    printf("brush in a dc: deleted");
    ASK(DeleteObject(b));
    printf(", type");
    ASK(GetObjectType(b));
    SelectObject(memory, old);
    printf(", out of it type");
    ASK(GetObjectType(b));
    printf("\n");
    HeapFree(GetProcessHeap(), 0, p);
    LINE("unrealize nothing", UnrealizeObject(NULL));
    LINE("unrealize no object", UnrealizeObject((HGDIOBJ)0x1234));
    b = CreateSolidBrush(5);
    LINE("unrealize a brush", UnrealizeObject(b));
    DeleteObject(b);
    LINE("unrealize a deleted brush", UnrealizeObject(b));
}

static void show_font(const char *what, HFONT f) {
    LOGFONTW l;
    memset(&l, 0xEE, sizeof l);
    GetObjectW(f, sizeof l, &l);
    printf("%s: weight %ld italic %d underline %d strike %d charset %d out %d clip %d quality %d pitch %d\n", what,
           l.lfWeight, l.lfItalic, l.lfUnderline, l.lfStrikeOut, l.lfCharSet, l.lfOutPrecision, l.lfClipPrecision,
           l.lfQuality, l.lfPitchAndFamily);
    DeleteObject(f);
}
static void font_fields(void) {
    show_font("W 300", CreateFontW(10, 0, 0, 0, 300, 300, 300, 300, 300, 300, 300, 300, 300, L"Arial"));
    show_font("A 300", CreateFontA(10, 0, 0, 0, 300, 300, 300, 300, 300, 300, 300, 300, 300, "Arial"));
    show_font("W 256", CreateFontW(10, 0, 0, 0, 256, 256, 256, 256, 256, 256, 256, 256, 256, L"Arial"));
    show_font("W 2", CreateFontW(10, 0, 0, 0, 2, 2, 2, 2, 2, 2, 2, 2, 2, L"Arial"));
    show_font("W -1", CreateFontW(10, 0, 0, 0, -1, -1, -1, -1, -1, -1, -1, -1, -1, L"Arial"));
    show_font("W 0x80000000", CreateFontW(10, 0, 0, 0, 0, 1u << 31, 1u << 31, 1u << 31, 1u << 31, 1u << 31, 1u << 31, 1u << 31, 1u << 31, L"Arial"));
    HFONT f = CreateFontW(10, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"a face name of more than thirty-one characters");
    LOGFONTW l;
    GetObjectW(f, sizeof l, &l);
    printf("a long face: %d characters\n", lstrlenW(l.lfFaceName));
    f = CreateFontA(10, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, "a face name of more than thirty-one characters");
    GetObjectW(f, sizeof l, &l);
    printf("a long face, A: %d characters\n", lstrlenW(l.lfFaceName));
    char a[40];
    HGDIOBJ was = SelectObject(memory, GetStockObject(DEFAULT_GUI_FONT));
    printf("face W: size");
    ASK(GetTextFaceW(memory, 0, NULL));
    printf(" A: size");
    ASK(GetTextFaceA(memory, 0, NULL));
    for (int n = -1; n < 6; n++) {
        WCHAR w[40];
        memset(a, 'z', sizeof a), memset(w, 0x7A, sizeof w);
        printf("\nface with %d: W", n);
        ASK(GetTextFaceW(memory, n, w));
        printf(" ends %d A", w[0] == 0x7A7A ? -1 : lstrlenW(w));
        ASK(GetTextFaceA(memory, n, a));
        printf(" ends %d", a[0] == 'z' ? -1 : (int)strlen(a));
    }
    printf("\nface with 40: A");
    ASK(GetTextFaceA(memory, 40, a) - (int)strlen(a));
    printf(" more than its characters, NULL and 40");
    ASK(GetTextFaceA(memory, 40, NULL) - (int)strlen(a));
    printf("\n");
    SelectObject(memory, was);
}

// ---------------------------------------------------------------- metafiles

/// The rectangle that is not white any more.
static void show_area(void) {
    int l = SIDE, t = SIDE, r = -1, b = -1, n = 0;
    GdiFlush();
    for (int y = 0; y < SIDE; y++)
        for (int x = 0; x < SIDE; x++)
            if ((pixels[y * SIDE + x] & 0xFFFFFF) != 0xFFFFFF) {
                n++;
                l = min(l, x), t = min(t, y), r = max(r, x), b = max(b, y);
            }
    if (r < 0) printf(" nothing");
    else printf(" %d,%d to %d,%d%s", l, t, r, b, n == (r - l + 1) * (b - t + 1) ? "" : " with holes");
}
static void played(HENHMETAFILE h, int l, int t, int r, int b) {
    RECT to = {l, t, r, b};
    PatBlt(memory, 0, 0, SIDE, SIDE, WHITENESS);
    printf("  in %d,%d,%d,%d", l, t, r, b);
    ASK(PlayEnhMetaFile(memory, h, &to));
    show_area();
    printf("\n");
}
static void drawn(const char *what, int how, const RECT *frame) {
    HDC e = CreateEnhMetaFileW(NULL, NULL, frame, NULL);
    SelectObject(e, GetStockObject(BLACK_BRUSH));
    switch (how) {
    case 0: PatBlt(e, 10, 10, 40, 40, BLACKNESS); break;
    case 1: Rectangle(e, 10, 10, 50, 50); break;
    case 2: PatBlt(e, 0, 0, 100, 100, BLACKNESS); break;
    case 3: SetPixelV(e, 10, 10, 0), SetPixelV(e, 49, 49, 0); break;
    case 4: MoveToEx(e, 10, 10, NULL), LineTo(e, 50, 50); break;
    case 5: StretchBlt(e, 10, 10, 40, 40, memory, 0, 0, 5, 5, NOTSRCCOPY); break;
    case 6: Ellipse(e, 10, 10, 50, 50); break;
    case 7:
        SetGraphicsMode(e, GM_ADVANCED);
        Rectangle(e, 10, 10, 50, 50);
        break;
    }
    PatBlt(memory, 0, 0, SIDE, SIDE, WHITENESS);
    HENHMETAFILE h = CloseEnhMetaFile(e);
    ENHMETAHEADER d;
    GetEnhMetaFileHeader(h, sizeof d, &d);
    printf("%s: bounds %ld,%ld,%ld,%ld\n", what, d.rclBounds.left, d.rclBounds.top, d.rclBounds.right, d.rclBounds.bottom);
    played(h, 10, 10, 50, 50);
    played(h, 0, 0, 40, 40);
    played(h, 0, 0, 39, 39);
    played(h, 0, 0, 100, 100);
    played(h, 20, 30, 140, 90);
    played(h, 100, 100, 20, 20);
    played(h, 5, 5, 6, 6);
    played(h, 5, 5, 5, 5);
    DeleteEnhMetaFile(h);
}
static void playing(void) {
    drawn("PatBlt", 0, NULL);
    drawn("Rectangle", 1, NULL);
    drawn("PatBlt at 0", 2, NULL);
    drawn("two pixels", 3, NULL);
    drawn("a line", 4, NULL);
    drawn("StretchBlt", 5, NULL);
    drawn("Ellipse", 6, NULL);
    drawn("Rectangle, advanced", 7, NULL);
    // A frame of so many device pixels.
    HDC s = GetDC(NULL);
    double x = GetDeviceCaps(s, HORZSIZE) * 100.0 / GetDeviceCaps(s, HORZRES);
    double y = GetDeviceCaps(s, VERTSIZE) * 100.0 / GetDeviceCaps(s, VERTRES);
    ReleaseDC(NULL, s);
    RECT f = {0, 0, (int)(100 * x + 0.5), (int)(100 * y + 0.5)};
    drawn("PatBlt at 0 in a frame of 100", 2, &f);
    drawn("PatBlt in a frame of 100", 0, &f);
    drawn("Rectangle in a frame of 100", 1, &f);
}

static int CALLBACK count_records(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)r, (void)n;
    ++*(int *)l;
    return 1;
}
static int CALLBACK changes_record(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)n;
    if (r->iType == EMR_LINETO) {
        GUARDED(((ENHMETARECORD *)r)->dParm[0] = 77);
        *(DWORD *)l = fault ? fault : 1;
        fault = 0;
    }
    return 1;
}
static int CALLBACK deletes_file(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)n;
    if (r->iType == EMR_HEADER) DeleteEnhMetaFile((HENHMETAFILE)l);
    return 1;
}
static int CALLBACK leaves(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)n, (void)l;
    if (r->iType == EMR_LINETO) RaiseException(0xE0001468, 0, 0, NULL);
    return 1;
}
static int CALLBACK counts_old(HDC dc, HANDLETABLE *t, METARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)n;
    ++((int *)l)[0];
    ((int *)l)[1] = r->rdFunction;
    return 1;
}
static int CALLBACK old_leaves(HDC dc, HANDLETABLE *t, METARECORD *r, int n, LPARAM l) {
    (void)dc, (void)t, (void)r, (void)n, (void)l;
    RaiseException(0xE0001468, 0, 0, NULL);
    return 1;
}

static BYTE *bits, *old_bits;
static UINT size, old_size;
static HENHMETAFILE emf;
static HMETAFILE wmf;
static void make_files(void) {
    HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, L"a program\0a picture\0"), m = CreateMetaFileW(NULL);
    LineTo(e, 5, 5), LineTo(e, 50, 50), LineTo(m, 5, 5), LineTo(m, 50, 50);
    emf = CloseEnhMetaFile(e), wmf = CloseMetaFile(m);
    bits = emf_bits(emf, &size);
    old_size = GetMetaFileBitsEx(wmf, 0, NULL);
    old_bits = HeapAlloc(GetProcessHeap(), 0, old_size + 16);
    GetMetaFileBitsEx(wmf, old_size, old_bits);
}

static void files(void) {
    static BYTE b[8192];
    RECT box = {0, 0, 50, 50};
    int n = 0, old[2] = {0};
    LINE("every record", (EnumEnhMetaFile(NULL, emf, count_records, &n, NULL), n));
    LINE("every old record", (EnumMetaFile(NULL, wmf, counts_old, (LPARAM)old), old[0]));
    printf("the last one is %x\n", old[1]);
    LINE("records on a dc without a rectangle", EnumEnhMetaFile(memory, emf, count_records, &n, NULL));
    LINE("records without a procedure", EnumEnhMetaFile(NULL, emf, NULL, &n, NULL));
    LINE("records of none", EnumEnhMetaFile(NULL, NULL, count_records, &n, NULL));
    DWORD did = 0;
    LINE("a record is written to", EnumEnhMetaFile(NULL, emf, changes_record, &did, NULL));
    GetEnhMetaFileBits(emf, sizeof b, b);
    printf("  its writing: %lx, the metafile has it: %d\n", did, memcmp(b, bits, size) != 0);
    HENHMETAFILE h = SetEnhMetaFileBits(size, bits);
    LINE("deleted by its procedure", EnumEnhMetaFile(NULL, h, deletes_file, h, NULL));
    int level = SaveDC(memory);
    RestoreDC(memory, level);
    LINE("a procedure leaves", EnumEnhMetaFile(memory, emf, leaves, NULL, &box));
    int now = SaveDC(memory);
    printf("  levels of saved states more: %d, mode %d, window %d\n", now - level, GetMapMode(memory), GetGraphicsMode(memory));
    RestoreDC(memory, level);
    LINE("an old procedure leaves", EnumMetaFile(memory, wmf, old_leaves, 0));
    now = SaveDC(memory);
    printf("  levels of saved states more: %d\n", now - level);
    RestoreDC(memory, level);

    LINE("bits in a small place", GetEnhMetaFileBits(emf, size - 1, b));
    LINE("old bits in a small place", GetMetaFileBitsEx(wmf, old_size - 1, b));
    LINE("bits of nothing", GetEnhMetaFileBits(NULL, 0, NULL));
    LINE("bits of a brush", GetEnhMetaFileBits(GetStockObject(0), 0, NULL));
    HANDLE_LINE("no bits", SetEnhMetaFileBits(size, NULL));
    memset(b, 0, sizeof b);
    HANDLE_LINE("bits of zeros", SetEnhMetaFileBits(size, b));
    HANDLE_LINE("too few bits", SetEnhMetaFileBits(size - 4, bits));
    HANDLE_LINE("no old bits", SetMetaFileBitsEx(old_size, NULL));
    HANDLE_LINE("old bits of zeros", SetMetaFileBitsEx(old_size, b));
    HANDLE_LINE("too few old bits", SetMetaFileBitsEx(old_size - 4, old_bits));
    // One record that reaches too far, and one of no size.
    memcpy(b, bits, size);
    UINT second = *(DWORD *)(b + 4);
    *(DWORD *)(b + second + 4) = 0x7FFFFFF0;
    HANDLE_LINE("a record that reaches too far", h = SetEnhMetaFileBits(size, b));
    if (h) {
        LINE("  every record of it", (n = 0, EnumEnhMetaFile(NULL, h, count_records, &n, NULL)));
        printf("  records: %d\n", n);
        LINE("  played", PlayEnhMetaFile(memory, h, &box));
        DeleteEnhMetaFile(h);
    }
    *(DWORD *)(b + second + 4) = 0;
    HANDLE_LINE("a record of no size", h = SetEnhMetaFileBits(size, b));
    if (h) DeleteEnhMetaFile(h);
    memcpy(b, old_bits, old_size);
    *(DWORD *)(b + 18) = 0x7FFFFF0;
    HMETAFILE w;
    HANDLE_LINE("an old record that reaches too far", w = SetMetaFileBitsEx(old_size, b));
    if (w) {
        LINE("  every record of it", (old[0] = 0, EnumMetaFile(NULL, w, counts_old, (LPARAM)old)));
        printf("  records: %d\n", old[0]);
        LINE("  played", PlayMetaFile(memory, w));
        DeleteMetaFile(w);
    }
    LINE("the old format in mode 0", GetWinMetaFileBits(emf, 0, NULL, 0, memory));
    LINE("the old format in mode 9", GetWinMetaFileBits(emf, 0, NULL, 9, memory));
    LINE("the old format without a dc", GetWinMetaFileBits(emf, 0, NULL, MM_ANISOTROPIC, NULL) != 0);
    LINE("the old format in a small place", GetWinMetaFileBits(emf, 5, b, MM_ANISOTROPIC, memory));
    HANDLE_LINE("from no old bits", SetWinMetaFileBits(old_size, NULL, memory, NULL));
    memset(b, 0, sizeof b);
    HANDLE_LINE("from old bits of zeros", SetWinMetaFileBits(old_size, b, memory, NULL));
    METAFILEPICT mp = {99, 5, 5, NULL};
    HANDLE_LINE("from a mode of 99", SetWinMetaFileBits(old_size, old_bits, memory, &mp));
    HANDLE_LINE("from no dc", SetWinMetaFileBits(old_size, old_bits, (HDC)0x1234, NULL));
    ENHMETAHEADER hd;
    RECT turned = {500, 500, 100, 100};
    HDC e = CreateEnhMetaFileW(NULL, NULL, &turned, NULL);
    printf("a turned frame: %d", e != NULL);
    LineTo(e, 30, 30);
    h = CloseEnhMetaFile(e);
    if (h && GetEnhMetaFileHeader(h, sizeof hd, &hd))
        printf(" %s", hd.rclFrame.left == 500 && hd.rclFrame.right == 100 ? "as given" : "another");
    printf("\n");
    LINE("the old dc's path", (w = NULL, e = CreateMetaFileW(NULL), BeginPath(e)));
    LINE("the old dc's gradient", GdiGradientFill(e, BAD, 0, BAD, 0, 0));
    LINE("the old dc's transform", SetGraphicsMode(e, GM_ADVANCED));
    LINE("an open metafile's dc deleted", DeleteDC(e));
    LINE("  closed then", CloseMetaFile(e) != NULL);
    e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    LINE("an open enhanced metafile's dc deleted", DeleteDC(e));
    LINE("  closed then", CloseEnhMetaFile(e) != NULL);
    LINE("closed as the other", (e = CreateMetaFileW(NULL), CloseEnhMetaFile(e)) != NULL);
    LINE("  as itself", CloseMetaFile(e) != NULL);
    LINE("closing no metafile", CloseEnhMetaFile(memory) != NULL);
}

// ---------------------------------------------------------------- bad pointers

static BITMAPINFO info = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 8, 8, 1, 32, BI_RGB}};
static TRIVERTEX vertices[2] = {{0, 0, 0, 0, 0, 0}, {50, 50, 0xFF00, 0, 0, 0}};
static GRADIENT_RECT mesh = {0, 1};

/// The calls whose pointers are bad, on `dc`.
static void bad_calls(HDC dc, int i) {
    SIZE s;
    WORD g[64];
    INT dx[8];
    switch (i) {
    case 0: printf("TextOutA"); ASK(TextOutA(dc, 0, 0, BAD, 5)); break;
    case 1: printf("TextOutW"); ASK(TextOutW(dc, 0, 0, BAD, 5)); break;
    case 2: printf("ExtTextOutW, rectangle"); ASK(ExtTextOutW(dc, 0, 0, ETO_OPAQUE, BAD, L"hello", 5, NULL)); break;
    case 3: printf("ExtTextOutW, rectangle not used"); ASK(ExtTextOutW(dc, 0, 0, 0, BAD, L"hello", 5, NULL)); break;
    case 4: printf("ExtTextOutW, spacing"); ASK(ExtTextOutW(dc, 0, 0, 0, NULL, L"hello", 5, BAD)); break;
    case 5: printf("GdiComment"); ASK(GdiComment(dc, 10, BAD)); break;
    case 6: printf("Polyline"); ASK(Polyline(dc, BAD, 5)); break;
    case 7: printf("Polygon"); ASK(Polygon(dc, BAD, 5)); break;
    case 8: printf("PolyPolygon, points"); dx[0] = 3; ASK(PolyPolygon(dc, BAD, dx, 1)); break;
    case 9: printf("PolyPolygon, counts"); ASK(PolyPolygon(dc, (POINT *)vertices, BAD, 1)); break;
    case 10: printf("PolyBezier"); ASK(PolyBezier(dc, BAD, 4)); break;
    case 11: printf("PolyDraw, types"); ASK(PolyDraw(dc, (POINT *)vertices, BAD, 2)); break;
    case 12: printf("gradient, vertices"); ASK(GdiGradientFill(dc, BAD, 2, &mesh, 1, GRADIENT_FILL_RECT_H)); break;
    case 13: printf("gradient, mesh"); ASK(GdiGradientFill(dc, vertices, 2, BAD, 1, GRADIENT_FILL_RECT_H)); break;
    case 14: printf("PlgBlt"); ASK(PlgBlt(dc, BAD, memory, 0, 0, 5, 5, NULL, 0, 0)); break;
    case 15: printf("StretchDIBits, bits"); ASK(StretchDIBits(dc, 0, 0, 5, 5, 0, 0, 5, 5, BAD, &info, 0, SRCCOPY)); break;
    case 16: printf("StretchDIBits, info"); ASK(StretchDIBits(dc, 0, 0, 5, 5, 0, 0, 5, 5, vertices, BAD, 0, SRCCOPY)); break;
    case 17: printf("SetDIBitsToDevice, bits"); ASK(SetDIBitsToDevice(dc, 0, 0, 5, 5, 0, 0, 0, 5, BAD, &info, 0)); break;
    case 18: printf("SetDIBitsToDevice, info"); ASK(SetDIBitsToDevice(dc, 0, 0, 5, 5, 0, 0, 0, 5, vertices, BAD, 0)); break;
    case 19: printf("SetWorldTransform"); SetGraphicsMode(dc, GM_ADVANCED); ASK(SetWorldTransform(dc, BAD)); break;
    case 20: printf("ModifyWorldTransform"); ASK(ModifyWorldTransform(dc, BAD, MWT_LEFTMULTIPLY)); break;
    case 21: printf("SetColorAdjustment"); ASK(SetColorAdjustment(dc, BAD)); break;
    case 22: printf("MoveToEx"); ASK(MoveToEx(dc, 3, 3, BAD)); break;
    case 23: printf("SetWindowOrgEx"); ASK(SetWindowOrgEx(dc, 0, 0, BAD)); break;
    case 24: printf("LPtoDP"); ASK(LPtoDP(dc, BAD, 3)); break;
    case 25: printf("GetTextExtentPoint32A, text"); ASK(GetTextExtentPoint32A(dc, BAD, 5, &s)); break;
    case 26: printf("GetTextExtentPoint32A, size"); ASK(GetTextExtentPoint32A(dc, "hello", 5, BAD)); break;
    case 27: printf("GetTextExtentPoint32W, text"); ASK(GetTextExtentPoint32W(dc, BAD, 5, &s)); break;
    case 28: printf("GetTextExtentPoint32W, size"); ASK(GetTextExtentPoint32W(dc, L"hello", 5, BAD)); break;
    case 29: printf("GetGlyphIndicesA, text"); ASK(GetGlyphIndicesA(dc, BAD, 5, g, 0)); break;
    case 30: printf("GetGlyphIndicesW, text"); ASK(GetGlyphIndicesW(dc, BAD, 5, g, 0)); break;
    case 31: printf("GetGlyphIndicesW, out"); ASK(GetGlyphIndicesW(dc, L"hello", 5, BAD, 0)); break;
    case 32: printf("GetTextFaceA"); ASK(GetTextFaceA(dc, 32, BAD)); break;
    case 33: printf("GetTextFaceW"); ASK(GetTextFaceW(dc, 32, BAD)); break;
    case 34: printf("GetTextMetricsA"); ASK(GetTextMetricsA(dc, BAD)); break;
    case 35: printf("GetTextMetricsW"); ASK(GetTextMetricsW(dc, BAD)); break;
    case 36: printf("GetOutlineTextMetricsA"); ASK(GetOutlineTextMetricsA(dc, 1000, BAD)); break;
    case 37: printf("GetOutlineTextMetricsW"); ASK(GetOutlineTextMetricsW(dc, 1000, BAD)); break;
    case 38: printf("GetKerningPairsW"); ASK(GetKerningPairsW(dc, 100, BAD)); break;
    case 39: printf("GetCharWidth32W"); ASK(GetCharWidth32W(dc, 65, 70, BAD)); break;
    case 40: printf("GetClipBox"); ASK(GetClipBox(dc, BAD)); break;
    case 41: printf("RectVisible"); ASK(RectVisible(dc, BAD)); break;
    case 42: printf("GetViewportOrgEx"); ASK(GetViewportOrgEx(dc, BAD)); break;
    case 43: printf("GetICMProfileW, name"); { DWORD n = 260; ASK(GetICMProfileW(dc, &n, BAD)); } break;
    case 44: printf("GetICMProfileA, name"); { DWORD n = 260; ASK(GetICMProfileA(dc, &n, BAD)); } break;
    case 45: printf("GetICMProfileA, size"); ASK(GetICMProfileA(dc, BAD, (char *)g)); break;
    case 46: printf("SetICMProfileW"); ASK(SetICMProfileW(dc, BAD)); break;
    case 47: printf("SetICMProfileA"); ASK(SetICMProfileA(dc, BAD)); break;
    case 48: printf("SetBoundsRect"); ASK(SetBoundsRect(dc, BAD, DCB_ENABLE)); break;
    case 49: printf("GetBoundsRect"); ASK(GetBoundsRect(dc, BAD, 0)); break;
    }
}
static void bad_drawing(void) {
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateCompatibleBitmap(memory, 50, 50));
    for (int i = 0; i < 50; i++) bad_calls(dc, i), printf("\n");
}
/// What a metafile has of a call that was bad, and of one after it.
static void bad_recording(void) {
    for (int i = 0; i < 26; i++) {
        HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
        bad_calls(e, i);
        printf("; then a line");
        ASK(LineTo(e, 9, 9));
        HENHMETAFILE h = CloseEnhMetaFile(e);
        UINT n;
        int found = 0;
        BYTE *b = emf_bits(h, &n);
        int whole = h ? emf_count(b, n, EMR_LINETO, &found) : 0;
        printf("; closed %d whole %d lines %d records %lu\n", h != NULL, whole, found, h ? ((ENHMETAHEADER *)b)->nRecords : 0);
        HeapFree(GetProcessHeap(), 0, b);
        if (h) DeleteEnhMetaFile(h);
    }
}

static int CALLBACK font_seen(const LOGFONTW *f, const TEXTMETRICW *t, DWORD k, LPARAM l) {
    (void)f, (void)t, (void)k, (void)l;
    return 0;
}
static void bad_others(void) {
    void *p;
    BYTE b[256];
    RECT box = {0, 0, 50, 50};
    // A BITMAPINFO whose masks and colours are behind the end of what can be read.
    char *end = page_end();
    BITMAPINFOHEADER *cut = (void *)(end - sizeof *cut);
    *cut = (BITMAPINFOHEADER){sizeof *cut, 8, 8, 1, 8, BI_RGB};
    HANDLE_LINE("CreateDIBSection, bits", CreateDIBSection(NULL, &info, 0, BAD, NULL, 0));
    HANDLE_LINE("CreateDIBSection, info", CreateDIBSection(NULL, BAD, 0, &p, NULL, 0));
    HANDLE_LINE("CreateDIBSection, no info", CreateDIBSection(NULL, NULL, 0, &p, NULL, 0));
    HANDLE_LINE("CreateDIBSection, colours cut", CreateDIBSection(NULL, (void *)cut, 0, &p, NULL, 0));
    cut->biBitCount = 32, cut->biCompression = BI_BITFIELDS;
    HANDLE_LINE("CreateDIBSection, masks cut", CreateDIBSection(NULL, (void *)cut, 0, &p, NULL, 0));
    DWORD *four = (void *)(end - 4);
    *four = 40;
    HANDLE_LINE("CreateDIBSection, header cut", CreateDIBSection(NULL, (void *)four, 0, &p, NULL, 0));
    HANDLE_LINE("CreateDIBSection, bits nowhere", CreateDIBSection(NULL, &info, 0, NULL, NULL, 0));
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL);
    HANDLE only = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READONLY, 0, 4096, NULL);
    HANDLE_LINE("CreateDIBSection, offset 2", CreateDIBSection(NULL, &info, 0, &p, map, 2));
    HANDLE_LINE("CreateDIBSection, offset 4", CreateDIBSection(NULL, &info, 0, &p, map, 4));
    HANDLE_LINE("CreateDIBSection, past the end", CreateDIBSection(NULL, &info, 0, &p, map, 4000));
    HANDLE_LINE("CreateDIBSection, read only", CreateDIBSection(NULL, &info, 0, &p, only, 0));
    HANDLE_LINE("CreateDIBSection, no section", CreateDIBSection(NULL, &info, 0, &p, (HANDLE)0x1234, 0));
    HANDLE_LINE("CreateDIBitmap, info", CreateDIBitmap(memory, &info.bmiHeader, CBM_INIT, b, BAD, 0));
    HANDLE_LINE("CreateDIBitmap, bits", CreateDIBitmap(memory, &info.bmiHeader, CBM_INIT, BAD, &info, 0));
    HANDLE_LINE("CreateDIBitmap, header", CreateDIBitmap(memory, BAD, 0, NULL, NULL, 0));
    HANDLE_LINE("CreateDIBitmap, no info", CreateDIBitmap(memory, &info.bmiHeader, CBM_INIT, b, NULL, 0));
    HANDLE_LINE("CreateDIBitmap, no bits", CreateDIBitmap(memory, &info.bmiHeader, CBM_INIT, NULL, &info, 0));
    HANDLE_LINE("CreateBitmap", CreateBitmap(8, 8, 1, 1, BAD));
    HANDLE_LINE("CreateBitmapIndirect", CreateBitmapIndirect(BAD));
    HANDLE_LINE("CreateFontIndirectW", CreateFontIndirectW(BAD));
    HANDLE_LINE("CreateFontIndirectA", CreateFontIndirectA(BAD));
    HANDLE_LINE("CreateFontW", CreateFontW(9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, BAD));
    HANDLE_LINE("CreateFontA", CreateFontA(9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, BAD));
    HANDLE_LINE("CreatePalette", CreatePalette(BAD));
    HANDLE_LINE("CreatePenIndirect", CreatePenIndirect(BAD));
    HANDLE_LINE("CreateBrushIndirect", CreateBrushIndirect(BAD));
    HANDLE_LINE("CreateRectRgnIndirect", CreateRectRgnIndirect(BAD));
    HANDLE_LINE("CreatePolygonRgn", CreatePolygonRgn(BAD, 3, 1));
    HANDLE_LINE("ExtCreateRegion", ExtCreateRegion(NULL, 64, BAD));
    HANDLE_LINE("CreateDIBPatternBrushPt", CreateDIBPatternBrushPt(BAD, 0));
    HANDLE_LINE("CreateColorSpaceW", CreateColorSpaceW(BAD));
    HANDLE_LINE("CreateDCW, driver", CreateDCW(BAD, NULL, NULL, NULL));
    HANDLE_LINE("CreateDCW, device", CreateDCW(L"DISPLAY", BAD, NULL, NULL));
    HANDLE_LINE("CreateDCA, driver", CreateDCA(BAD, NULL, NULL, NULL));
    HANDLE_LINE("CreateDCA, device", CreateDCA("DISPLAY", BAD, NULL, NULL));
    LINE("GetObjectW", GetObjectW(canvas, sizeof(BITMAP), BAD));
    LINE("GetObjectA of a font", GetObjectA(GetStockObject(SYSTEM_FONT), sizeof(LOGFONTA), BAD));
    LINE("GetRgnBox", GetRgnBox(CreateRectRgn(0, 0, 3, 3), BAD));
    LINE("GetRegionData", GetRegionData(CreateRectRgn(0, 0, 3, 3), 200, BAD));
    LINE("GetBitmapBits", GetBitmapBits(canvas, 50, BAD));
    LINE("SetBitmapBits", SetBitmapBits(canvas, 50, BAD));
    LINE("GetDIBits, bits", GetDIBits(memory, canvas, 0, 5, BAD, &info, 0));
    LINE("GetDIBits, info", GetDIBits(memory, canvas, 0, 5, b, BAD, 0));
    LINE("SetDIBits, bits", SetDIBits(memory, canvas, 0, 5, BAD, &info, 0));
    LINE("SetDIBColorTable", SetDIBColorTable(memory, 0, 2, BAD));
    LINE("GetPaletteEntries", GetPaletteEntries(GetStockObject(DEFAULT_PALETTE), 0, 2, BAD));
    LINE("CombineTransform", CombineTransform(BAD, BAD, BAD));
    LINE("GetRasterizerCaps", GetRasterizerCaps(BAD, 6));
    LINE("AddFontResourceExW", AddFontResourceExW(BAD, 0, NULL));
    LINE("AddFontResourceExA", AddFontResourceExA(BAD, 0, NULL));
    DWORD count;
    HANDLE_LINE("AddFontMemResourceEx", AddFontMemResourceEx(BAD, 100, NULL, &count));
    LINE("EnumFontFamiliesW, face", EnumFontFamiliesW(memory, BAD, font_seen, 0));
    LINE("EnumFontFamiliesA, face", EnumFontFamiliesA(memory, BAD, (void *)font_seen, 0));
    LINE("EnumFontFamiliesExW, font", EnumFontFamiliesExW(memory, BAD, font_seen, 0, 0));
    LINE("EnumFontFamiliesExA, font", EnumFontFamiliesExA(memory, BAD, (void *)font_seen, 0, 0));
    LINE("EnumFontFamiliesExW, no procedure", EnumFontFamiliesExW(memory, NULL, NULL, 0, 0));
    HANDLE_LINE("SetEnhMetaFileBits", SetEnhMetaFileBits(100, BAD));
    HANDLE_LINE("SetMetaFileBitsEx", SetMetaFileBitsEx(100, BAD));
    HANDLE_LINE("SetWinMetaFileBits, bits", SetWinMetaFileBits(100, BAD, memory, NULL));
    HANDLE_LINE("SetWinMetaFileBits, picture", SetWinMetaFileBits(old_size, old_bits, memory, BAD));
    LINE("GetEnhMetaFileBits", GetEnhMetaFileBits(emf, size, BAD));
    LINE("GetEnhMetaFileHeader", GetEnhMetaFileHeader(emf, 100, BAD));
    LINE("GetEnhMetaFileDescriptionW", GetEnhMetaFileDescriptionW(emf, 100, BAD));
    LINE("GetEnhMetaFileDescriptionA", GetEnhMetaFileDescriptionA(emf, 100, BAD));
    LINE("GetWinMetaFileBits", GetWinMetaFileBits(emf, 100000, BAD, MM_ANISOTROPIC, memory));
    LINE("PlayEnhMetaFile", PlayEnhMetaFile(memory, emf, BAD));
    LINE("EnumEnhMetaFile", EnumEnhMetaFile(memory, emf, count_records, &box, BAD));
    LINE("PlayEnhMetaFileRecord", PlayEnhMetaFileRecord(memory, (void *)b, BAD, 1));
    HANDLE_LINE("CreateEnhMetaFileW, frame", CreateEnhMetaFileW(NULL, NULL, BAD, NULL));
    HANDLE_LINE("CreateEnhMetaFileW, description", CreateEnhMetaFileW(NULL, NULL, NULL, BAD));
    HANDLE_LINE("CreateEnhMetaFileA, name", CreateEnhMetaFileA(NULL, BAD, NULL, NULL));
    HANDLE_LINE("CreateEnhMetaFileW, name", CreateEnhMetaFileW(NULL, BAD, NULL, NULL));
    LINE("LineDDA without a procedure", LineDDA(0, 0, 3, 3, NULL, 0));
    LINE("LineDDA of nothing", LineDDA(3, 3, 3, 3, NULL, 0));
    LINE("PtInRegion at the end", PtInRegion(CreateRectRgn(0, 0, 0x7FFFFFFF, 0x7FFFFFFF), 0x7FFFFFFE, 0x7FFFFFFE));
}

static void kernel_thunks(void) {
    static const char *names[] = {"OpenAdapterFromLuid", "CloseAdapter", "CreateDevice", "DestroyDevice", "Escape",
                                  "EnumAdapters", "EnumAdapters2", "QueryAdapterInfo", "CreateKeyedMutex2",
                                  "CreateDCFromMemory", "DestroyDCFromMemory", "DestroyAllocation", "DestroyKeyedMutex",
                                  "DestroySynchronizationObject", "OpenKeyedMutex", "OpenResource2",
                                  "OpenResourceFromNtHandle", "OpenSynchronizationObject", "OpenSyncObjectFromNtHandle",
                                  "QueryResourceInfo", "QueryResourceInfoFromNtHandle"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        char full[80] = "D3DKMT";
        lstrcatA(full, names[i]);
        UINT(WINAPI * f)(void *) = (void *)GetProcAddress(GetModuleHandleW(L"gdi32.dll"), full);
        BYTE none[512] = {0};
        volatile UINT r[3] = {0};
        DWORD how[3];
        GUARDED(r[0] = f(NULL));
        how[0] = fault;
        GUARDED(r[1] = f(BAD));
        how[1] = fault;
        GUARDED(r[2] = f(none));
        how[2] = fault;
        printf("%s: NULL %x %lx, bad %x %lx, zeros %x %lx\n", names[i], r[0], how[0], r[1], how[1], r[2], how[2]);
    }
}

// ---------------------------------------------------------------- two threads

static HDC both_on;
static volatile LONG go, refused, errors[4];
static DWORD WINAPI draws(void *data) {
    (void)data;
    InterlockedIncrement(&go);
    while (go < 2) YieldProcessor();
    for (int i = 0; i < 2000; i++) {
        SetLastError(0);
        if (!LineTo(both_on, i & 63, i & 31)) {
            LONG n = InterlockedIncrement(&refused);
            if (n < 4) errors[n] = GetLastError();
        }
    }
    return 0;
}
static void two_threads(void) {
    for (int k = 0; k < 6; k++) {
        both_on = k & 1 ? memory : CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
        go = refused = 0;
        HANDLE t[2] = {CreateThread(NULL, 0, draws, NULL, 0, NULL), CreateThread(NULL, 0, draws, NULL, 0, NULL)};
        DWORD w = WaitForMultipleObjects(2, t, TRUE, 20000);
        printf("two threads on %s: %s refused %s", k & 1 ? "a bitmap" : "a metafile", w ? "wait" : "ended",
               refused ? "some" : "none");
        if (refused) printf(" (error %ld)", errors[1]);
        if (!(k & 1)) {
            int n = closed_with(both_on, EMR_LINETO);
            printf(", of 4000 lines it has %s", n == 4000 ? "all" : n < 0 ? "no records" : n + refused == 4000 ? "those not refused" : "fewer");
        }
        printf("\n");
    }
}

static void texts(void) {
    SIZE s;
    int fit = 7;
    LINE("the extent of -1", GetTextExtentPoint32W(memory, L"hello", -1, &s));
    LINE("the extent of -1, A", GetTextExtentPoint32A(memory, "hello", -1, &s));
    LINE("the glyphs' extent of -1", GetTextExtentExPointI(memory, NULL, -1, 0, &fit, NULL, &s));
    LINE("text of -1", TextOutW(memory, 0, 0, L"hello", -1));
    LINE("text of -1, A", TextOutA(memory, 0, 0, "hello", -1));
    LINE("text of nothing", TextOutW(memory, 0, 0, NULL, 5));
    LINE("text of nothing, A", TextOutA(memory, 0, 0, NULL, 5));
    LINE("glyphs of -1", GetGlyphIndicesW(memory, L"hello", -1, NULL, 0));
    LINE("glyphs of -1, A", GetGlyphIndicesA(memory, "hello", -1, NULL, 0));
    LINE("glyphs without a place", GetGlyphIndicesW(memory, L"hello", 5, NULL, 0));
    LINE("placement of nothing", GetCharacterPlacementW(memory, NULL, 5, 0, NULL, 0));
    LINE("placement of 0", GetCharacterPlacementW(memory, L"hello", 0, 0, NULL, 0));
    LINE("several texts, -1", PolyTextOutW(memory, NULL, -1));
    LINE("no charset", TranslateCharsetInfo(NULL, NULL, TCI_SRCCHARSET));
    LINE("no signature", TranslateCharsetInfo(NULL, (void *)&s, TCI_SRCFONTSIG));
    LINE("a gamut", CheckColorsInGamut(memory, NULL, NULL, 0));
    LINE("a target", ColorMatchToTarget(memory, memory, CS_ENABLE));
    LINE("a target, action 9", ColorMatchToTarget(memory, memory, 9));
    LINE("ICM mode 9", SetICMMode(memory, 9));
    DOCINFOW doc = {sizeof doc, L"m11", NULL, NULL, 0};
    LINE("StartDoc", StartDocW(memory, &doc));
    LINE("StartPage", StartPage(memory));
    LINE("EndPage", EndPage(memory));
    LINE("EndDoc", EndDoc(memory));
    LINE("AbortDoc", AbortDoc(memory));
    LINE("SetAbortProc", SetAbortProc(memory, NULL));
    HANDLE_LINE("ResetDC", ResetDCW(memory, NULL));
}

// ---------------------------------------------------------------- asked for run C51

static void about(const char *what, void (*draw)(HDC), const RECT *frame) {
    HDC e = CreateEnhMetaFileW(NULL, NULL, frame, NULL), s = GetDC(NULL);
    draw(e);
    HENHMETAFILE h = CloseEnhMetaFile(e);
    ENHMETAHEADER d;
    GetEnhMetaFileHeader(h, sizeof d, &d);
    double x = d.szlMillimeters.cx * 100.0 / d.szlDevice.cx, y = d.szlMillimeters.cy * 100.0 / d.szlDevice.cy;
    printf("%s: bounds %ld,%ld,%ld,%ld frame in pixels %.2f,%.2f,%.2f,%.2f\n", what, d.rclBounds.left, d.rclBounds.top,
           d.rclBounds.right, d.rclBounds.bottom, d.rclFrame.left / x, d.rclFrame.top / y, d.rclFrame.right / x,
           d.rclFrame.bottom / y);
    played(h, 10, 10, 50, 50);
    int n = 0;
    RECT to = {10, 10, 50, 50};
    printf("  its records:");
    ASK((EnumEnhMetaFile(memory, h, count_records, &n, &to), n));
    for (int mode = MM_TEXT; mode <= MM_ANISOTROPIC; mode += 7) {
        printf(" in the old format, mode %d:", mode);
        ASK(GetWinMetaFileBits(h, 0, NULL, mode, s) != 0);
    }
    printf("\n");
    ReleaseDC(NULL, s);
    DeleteEnhMetaFile(h);
}
static void draws_nothing(HDC e) { (void)e; }
static void draws_a_pixel(HDC e) { SetPixel(e, 7, 9, 0); }
static void draws_a_row(HDC e) { PatBlt(e, 3, 9, 20, 1, BLACKNESS); }
static void draws_a_column(HDC e) { PatBlt(e, 3, 9, 1, 20, BLACKNESS); }
static void says(HDC e) { GdiComment(e, 4, (const BYTE *)"abcd"); }

static void late(void) {
    RECT empty = {5, 5, 5, 5}, turned = {900, 900, 100, 100}, flat = {0, 300, 2000, 300};
    about("nothing", draws_nothing, NULL);
    about("a comment", says, NULL);
    about("a pixel", draws_a_pixel, NULL);
    about("a row", draws_a_row, NULL);
    about("a column", draws_a_column, NULL);
    about("a pixel in an empty frame", draws_a_pixel, &empty);
    about("a pixel in a turned frame", draws_a_pixel, &turned);
    about("a pixel in a flat frame", draws_a_pixel, &flat);
    about("nothing in a frame", draws_nothing, &(RECT){0, 0, 2000, 2000});

    // A BITMAPINFO at the end of a page.
    char *end = page_end();
    void *place;
    const struct {
        const char *what;
        int bpp, used, entry;
        UINT usage;
    } c[] = {{"colours", 8, 0, 4, DIB_RGB_COLORS}, {"few colours", 8, 3, 4, DIB_RGB_COLORS},
             {"numbers", 8, 0, 2, DIB_PAL_COLORS},  {"few numbers", 4, 3, 2, DIB_PAL_COLORS},
             {"half the colours", 8, 0, 2, DIB_RGB_COLORS}};
    for (int i = 0; i < 5; i++) {
        BITMAPINFOHEADER h = {sizeof h, 4, 4, 1, c[i].bpp, BI_RGB, 0, 0, 0, c[i].used, 0};
        int n = c[i].entry * (c[i].used ? c[i].used : 256);
        BITMAPINFO *at = (void *)(end - n - sizeof h);
        memset(at, 0, sizeof h + n), memcpy(at, &h, sizeof h);
        printf("a section of %s:", c[i].what);
        MADE(CreateDIBSection(memory, at, c[i].usage, &place, NULL, 0));
        printf("\n");
    }

    // The bits of a metafile with bytes behind them, and a size that is more than there is.
    UINT n;
    HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    LineTo(e, 5, 5);
    BYTE *b = emf_bits(CloseEnhMetaFile(e), &n);
    HANDLE_LINE("bits with 8 more", SetEnhMetaFileBits(n + 8, b));
    memcpy(end - n, b, n);
    HANDLE_LINE("bits to the page's end", SetEnhMetaFileBits(n, (BYTE *)end - n));
    HANDLE_LINE("bits that reach over it", SetEnhMetaFileBits(n + 4, (BYTE *)end - n));

    HDC w = CreateMetaFileW(NULL);
    LINE("an escape of a bad input on an open metafile", Escape(w, 0xF, 4, BAD, NULL));
    LINE("an escape of -1 bytes", Escape(w, 0xF, -1, "abcd", NULL));
    LINE("an escape of 65536 bytes", Escape(w, 0xF, 65536, (const char *)b, NULL));
    DeleteMetaFile(CloseMetaFile(w));
    LINE("a profile of a bad name", SetICMProfileW(memory, BAD));
    LINE("a font resource of bad names", CreateScalableFontResourceA(0, "a", BAD, NULL));
    LINE("a comment of a bad place", GdiComment(memory, 4, BAD));
}

int main(void) {
    memory = CreateCompatibleDC(NULL);
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), SIDE, -SIDE, 1, 32, BI_RGB}};
    canvas = CreateDIBSection(NULL, &bi, 0, (void **)&pixels, NULL, 0);
    SelectObject(memory, canvas);
    PART(types);
    PART(font_fields);
    PART(playing);
    PART(make_files);
    PART(files);
    PART(bad_drawing);
    PART(bad_recording);
    PART(bad_others);
    PART(kernel_thunks);
    PART(texts);
    PART(late);
    // Windows ends the program here (run C50).
    PART(two_threads);
    printf("end\n");
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
