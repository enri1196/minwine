// level: crt
// link: gdiplus gdi32 user32
//
// M9 Task 46 follow-up (D744): gdiplus.dll's 35 functions, the three
// tiers SumatraPDF 3.6.1 reaches.
//
// - A: GdiplusStartup's arguments, versions and hooks; GdiplusNotInitialized
//   before it; GdipAlloc/GdipFree; bitmaps over a caller's buffer
//   (32bppARGB, 32bppPARGB) and their graphics; the state setters'
//   ranges; the page unit's scale.
// - B: solid fills aliased and anti-aliased on GDI+'s pixel grid (centres
//   at integers: an integer rectangle's edge pixels are half covered),
//   SourceOver with straight and premultiplied alpha, SourceCopy, a pen's
//   line, DrawString with a cloned generic default format (NoWrap, centred
//   line, ellipsis) clipped to its rectangle; a graphics on a memory DC
//   drawing through the DC's viewport origin and clip region.
// - C: a bitmap copied from an HBITMAP, the encoder list (a PNG entry) and
//   GdipSaveImageToFile's PNG file (its signature and IHDR).
// - D744 §9: gdi32's CreateDIBSection over a file mapping, which
//   SumatraPDF's page rendering reaches after GDI+.
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. Many rules are minwine's reading (D744's
// "inferred"); no native run has been made, so there are no goldens.
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int GpStatus;
typedef struct {
    UINT32 GdiplusVersion;
    void *DebugEventCallback;
    BOOL SuppressBackgroundThread;
    BOOL SuppressExternalCodecs;
} StartupInput;
typedef GpStatus(WINAPI *HookProc)(ULONG_PTR *);
typedef void(WINAPI *UnhookProc)(ULONG_PTR);
typedef struct {
    HookProc NotificationHook;
    UnhookProc NotificationUnhook;
} StartupOutput;
typedef struct {
    float X, Y, Width, Height;
} GpRectF;
typedef struct {
    CLSID Clsid;
    GUID FormatID;
    const WCHAR *CodecName, *DllName, *FormatDescription, *FilenameExtension, *MimeType;
    DWORD Flags, Version, SigCount, SigSize;
    const BYTE *SigPattern, *SigMask;
} CodecInfo;
typedef void *P;

GpStatus WINAPI GdiplusStartup(ULONG_PTR *, const StartupInput *, StartupOutput *);
void WINAPI GdiplusShutdown(ULONG_PTR);
void *WINAPI GdipAlloc(size_t);
void WINAPI GdipFree(void *);
GpStatus WINAPI GdipCreateBitmapFromScan0(INT, INT, INT, INT, BYTE *, P *);
GpStatus WINAPI GdipCreateBitmapFromHBITMAP(HBITMAP, HPALETTE, P *);
GpStatus WINAPI GdipDisposeImage(P);
GpStatus WINAPI GdipGetImageGraphicsContext(P, P *);
GpStatus WINAPI GdipCreateFromHDC(HDC, P *);
GpStatus WINAPI GdipDeleteGraphics(P);
GpStatus WINAPI GdipSetCompositingMode(P, INT);
GpStatus WINAPI GdipSetCompositingQuality(P, INT);
GpStatus WINAPI GdipSetSmoothingMode(P, INT);
GpStatus WINAPI GdipSetTextRenderingHint(P, INT);
GpStatus WINAPI GdipSetPageUnit(P, INT);
GpStatus WINAPI GdipCreateSolidFill(DWORD, P *);
GpStatus WINAPI GdipSetSolidFillColor(P, DWORD);
GpStatus WINAPI GdipDeleteBrush(P);
GpStatus WINAPI GdipCreatePen2(P, float, INT, P *);
GpStatus WINAPI GdipDeletePen(P);
GpStatus WINAPI GdipFillRectangleI(P, P, INT, INT, INT, INT);
GpStatus WINAPI GdipDrawLineI(P, P, INT, INT, INT, INT);
GpStatus WINAPI GdipCreateFontFromLogfontA(HDC, const LOGFONTA *, P *);
GpStatus WINAPI GdipDeleteFont(P);
GpStatus WINAPI GdipStringFormatGetGenericDefault(P *);
GpStatus WINAPI GdipCloneStringFormat(P, P *);
GpStatus WINAPI GdipDeleteStringFormat(P);
GpStatus WINAPI GdipSetStringFormatFlags(P, INT);
GpStatus WINAPI GdipSetStringFormatAlign(P, INT);
GpStatus WINAPI GdipSetStringFormatLineAlign(P, INT);
GpStatus WINAPI GdipSetStringFormatTrimming(P, INT);
GpStatus WINAPI GdipDrawString(P, const WCHAR *, INT, P, const GpRectF *, P, P);
GpStatus WINAPI GdipGetImageEncodersSize(UINT *, UINT *);
GpStatus WINAPI GdipGetImageEncoders(UINT, UINT, CodecInfo *);
GpStatus WINAPI GdipSaveImageToFile(P, const WCHAR *, const CLSID *, const void *);

#define OK 0
#define INVALID_PARAMETER 2
#define OUT_OF_MEMORY 3
#define NOT_IMPLEMENTED 6
#define UNKNOWN_IMAGE_FORMAT 13
#define UNSUPPORTED_VERSION 17
#define NOT_INITIALIZED 18
#define ARGB32 0x26200A
#define PARGB32 0xE200B
#define RGB565 0x21005

static int fails;

static void expect(const char *what, long long got, long long want) {
    if (got != want) {
        printf("FAIL %s got %lld (0x%llx) want %lld (0x%llx)\n", what, got, (unsigned long long)got, want,
               (unsigned long long)want);
        fails++;
    }
}

static void expect_true(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

static ULONG_PTR token;

static void tier_a(void) {
    P brush = NULL;
    expect("solid fill before startup", GdipCreateSolidFill(0xFF000000, &brush), NOT_INITIALIZED);
    StartupInput in = {1, NULL, TRUE, FALSE};
    StartupOutput out = {0};
    expect("startup null token", GdiplusStartup(NULL, &in, &out), INVALID_PARAMETER);
    expect("startup suppressed thread, null output", GdiplusStartup(&token, &in, NULL), INVALID_PARAMETER);
    StartupInput v3 = {3, NULL, FALSE, FALSE};
    expect("startup version 3", GdiplusStartup(&token, &v3, NULL), UNSUPPORTED_VERSION);
    expect("startup", GdiplusStartup(&token, &in, &out), OK);
    expect_true("token nonzero", token != 0);
    expect_true("hooks given", out.NotificationHook != NULL && out.NotificationUnhook != NULL);
    ULONG_PTR hook = 0;
    if (out.NotificationHook) {
        expect("notification hook", out.NotificationHook(&hook), OK);
        expect_true("hook token nonzero", hook != 0);
        out.NotificationUnhook(hook);
    }
    void *m = GdipAlloc(64);
    expect_true("GdipAlloc", m != NULL);
    if (m) {
        memset(m, 0x5A, 64);
        GdipFree(m);
    }

    BYTE buf[8 * 8 * 4];
    P bmp = NULL;
    expect("scan0 width 0", GdipCreateBitmapFromScan0(0, 8, 32, ARGB32, buf, &bmp), INVALID_PARAMETER);
    expect("scan0 stride 30", GdipCreateBitmapFromScan0(8, 8, 30, ARGB32, buf, &bmp), INVALID_PARAMETER);
    expect("scan0 null out", GdipCreateBitmapFromScan0(8, 8, 32, ARGB32, buf, NULL), INVALID_PARAMETER);
    expect("scan0 565 (minwine's limit)", GdipCreateBitmapFromScan0(8, 8, 16, RGB565, buf, &bmp), NOT_IMPLEMENTED);
    expect("scan0 argb", GdipCreateBitmapFromScan0(8, 8, 32, ARGB32, buf, &bmp), OK);
    P g = NULL;
    expect("graphics of null image", GdipGetImageGraphicsContext(NULL, &g), INVALID_PARAMETER);
    expect("graphics of image", GdipGetImageGraphicsContext(bmp, &g), OK);
    expect("compositing quality high", GdipSetCompositingQuality(g, 2), OK);
    expect("compositing quality 5", GdipSetCompositingQuality(g, 5), INVALID_PARAMETER);
    expect("smoothing antialias", GdipSetSmoothingMode(g, 4), OK);
    expect("smoothing 6", GdipSetSmoothingMode(g, 6), INVALID_PARAMETER);
    expect("smoothing -1", GdipSetSmoothingMode(g, -1), INVALID_PARAMETER);
    expect("text hint cleartype", GdipSetTextRenderingHint(g, 5), OK);
    expect("text hint 6", GdipSetTextRenderingHint(g, 6), INVALID_PARAMETER);
    expect("page unit pixel", GdipSetPageUnit(g, 2), OK);
    expect("page unit world", GdipSetPageUnit(g, 0), INVALID_PARAMETER);
    expect("page unit 7", GdipSetPageUnit(g, 7), INVALID_PARAMETER);
    expect("compositing mode 2", GdipSetCompositingMode(g, 2), INVALID_PARAMETER);
    expect("delete graphics", GdipDeleteGraphics(g), OK);
    expect("delete graphics null", GdipDeleteGraphics(NULL), INVALID_PARAMETER);
    expect("dispose image", GdipDisposeImage(bmp), OK);
    // GDI+'s own memory: scan0 NULL.
    expect("scan0 null buffer", GdipCreateBitmapFromScan0(5, 3, 0, ARGB32, NULL, &bmp), OK);
    expect("dispose own image", GdipDisposeImage(bmp), OK);
}

static DWORD buf8[8 * 8];

static int count_nonzero(const DWORD *p, int n) {
    int c = 0;
    for (int i = 0; i < n; i++)
        c += p[i] != 0;
    return c;
}

static void tier_b_bitmap(void) {
    P bmp, g, brush, pen;
    memset(buf8, 0, sizeof buf8);
    GdipCreateBitmapFromScan0(8, 8, 32, ARGB32, (BYTE *)buf8, &bmp);
    GdipGetImageGraphicsContext(bmp, &g);
    expect("solid fill", GdipCreateSolidFill(0xFF102030, &brush), OK);

    // Aliased: the pixels whose centres the rectangle holds.
    GdipSetSmoothingMode(g, 3);
    expect("fill aliased", GdipFillRectangleI(g, brush, 1, 1, 3, 2), OK);
    expect("aliased count", count_nonzero(buf8, 64), 6);
    expect("aliased (1,1)", buf8[1 * 8 + 1], 0xFF102030);
    expect("aliased (3,2)", buf8[2 * 8 + 3], 0xFF102030);
    expect("aliased (4,2)", buf8[2 * 8 + 4], 0);
    expect("fill empty", GdipFillRectangleI(g, brush, 0, 0, 0, 5), OK);
    expect("fill wrong brush", GdipFillRectangleI(g, g, 0, 0, 1, 1), INVALID_PARAMETER);

    // Anti-aliased: an integer rectangle's edges cut its edge pixels.
    memset(buf8, 0, sizeof buf8);
    GdipSetSmoothingMode(g, 4);
    GdipFillRectangleI(g, brush, 0, 0, 4, 2);
    expect("aa corner (0,0)", buf8[0], 0x40102030);
    expect("aa edge (1,0)", buf8[1], 0x80102030);
    expect("aa inside (1,1)", buf8[8 + 1], 0xFF102030);
    expect("aa corner (4,2)", buf8[2 * 8 + 4], 0x40102030);
    expect("aa outside (5,1)", buf8[8 + 5], 0);

    // SourceOver over opaque white with half alpha; SourceCopy.
    for (int i = 0; i < 64; i++)
        buf8[i] = 0xFFFFFFFF;
    GdipSetSmoothingMode(g, 3);
    GdipSetSolidFillColor(brush, 0x80FF0000);
    GdipFillRectangleI(g, brush, 0, 0, 1, 1);
    expect("source over half red on white", buf8[0], 0xFFFF7F7F);
    expect("compositing copy", GdipSetCompositingMode(g, 1), OK);
    GdipFillRectangleI(g, brush, 1, 0, 1, 1);
    expect("source copy", buf8[1], 0x80FF0000);
    GdipSetCompositingMode(g, 0);

    // A pen's line, one pixel wide on row 5 (centres at integers).
    memset(buf8, 0, sizeof buf8);
    GdipSetSmoothingMode(g, 4);
    GdipSetSolidFillColor(brush, 0xFF0000FF);
    expect("pen display unit", GdipCreatePen2(brush, 1.0f, 1, &pen), INVALID_PARAMETER);
    expect("pen negative", GdipCreatePen2(brush, -1.0f, 2, &pen), INVALID_PARAMETER);
    expect("pen", GdipCreatePen2(brush, 1.0f, 0, &pen), OK);
    expect("line", GdipDrawLineI(g, pen, 0, 5, 8, 5), OK);
    expect("line (3,5)", buf8[5 * 8 + 3], 0xFF0000FF);
    expect("line (3,4)", buf8[4 * 8 + 3], 0);
    expect("line (3,6)", buf8[6 * 8 + 3], 0);
    expect("delete brush given a pen", GdipDeleteBrush(pen), INVALID_PARAMETER);
    expect("delete pen", GdipDeletePen(pen), OK);

    // The page unit scales: 3 points at 96 dpi are 4 pixels (centres 0 to
    // 3, or 4 when the scale rounds up: 5 is outside either way).
    memset(buf8, 0, sizeof buf8);
    GdipSetSmoothingMode(g, 3);
    GdipSetPageUnit(g, 3);
    GdipFillRectangleI(g, brush, 0, 0, 3, 3);
    expect("points (3,3)", buf8[3 * 8 + 3], 0xFF0000FF);
    expect("points (5,5)", buf8[5 * 8 + 5], 0);
    GdipSetPageUnit(g, 2);

    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);

    // Premultiplied: half red over nothing.
    DWORD one = 0;
    GdipCreateBitmapFromScan0(1, 1, 4, PARGB32, (BYTE *)&one, &bmp);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipSetSolidFillColor(brush, 0x80FF0000);
    GdipFillRectangleI(g, brush, 0, 0, 1, 1);
    expect("pargb half red", one, 0x80800000);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
    expect("delete brush", GdipDeleteBrush(brush), OK);
}

#define TW 64
#define TH 24
static DWORD text[TW * TH];

static void tier_b_text(HDC dc) {
    P bmp, g, brush, font, generic, sf;
    GdipCreateBitmapFromScan0(TW, TH, TW * 4, ARGB32, (BYTE *)text, &bmp);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipSetSmoothingMode(g, 2);
    GdipSetTextRenderingHint(g, 5);
    GdipCreateSolidFill(0xFF000000, &brush);
    LOGFONTA lf = {0};
    lf.lfHeight = -14;
    lf.lfWeight = FW_NORMAL;
    strcpy(lf.lfFaceName, "Arial");
    expect("font null logfont", GdipCreateFontFromLogfontA(dc, NULL, &font), INVALID_PARAMETER);
    expect("font", GdipCreateFontFromLogfontA(dc, &lf, &font), OK);
    expect("generic default", GdipStringFormatGetGenericDefault(&generic), OK);
    P again = NULL;
    GdipStringFormatGetGenericDefault(&again);
    expect_true("generic default is one object", again == generic);
    expect("clone", GdipCloneStringFormat(generic, &sf), OK);
    expect("flags no wrap", GdipSetStringFormatFlags(sf, 0x1000), OK);
    expect("line align centre", GdipSetStringFormatLineAlign(sf, 1), OK);
    expect("line align 3", GdipSetStringFormatLineAlign(sf, 3), INVALID_PARAMETER);
    expect("align near", GdipSetStringFormatAlign(sf, 0), OK);
    expect("trimming ellipsis", GdipSetStringFormatTrimming(sf, 3), OK);
    expect("trimming 6", GdipSetStringFormatTrimming(sf, 6), INVALID_PARAMETER);

    GpRectF all = {0, 0, TW, TH};
    expect("draw string", GdipDrawString(g, L"Hello", -1, font, &all, sf, brush), OK);
    int drawn = count_nonzero(text, TW * TH);
    expect_true("draw string drew", drawn > 10);
    expect("draw string null text", GdipDrawString(g, NULL, -1, font, &all, sf, brush), INVALID_PARAMETER);

    // A long string in a small rectangle: trimmed with an ellipsis, and
    // nothing outside the rectangle (clipped).
    memset(text, 0, sizeof text);
    GpRectF small = {4, 4, 30, 16};
    expect("draw trimmed", GdipDrawString(g, L"Hello wonderful world of text", -1, font, &small, sf, brush), OK);
    int inside = 0, outside = 0;
    for (int y = 0; y < TH; y++)
        for (int x = 0; x < TW; x++)
            if (text[y * TW + x]) {
                if (x >= 4 && x < 34 && y >= 4 && y < 20)
                    inside++;
                else
                    outside++;
            }
    expect_true("trimmed text drawn", inside > 10);
    expect("trimmed text outside its rectangle", outside, 0);

    GdipDeleteStringFormat(sf);
    expect("delete generic keeps it", GdipDeleteStringFormat(generic), OK);
    expect("generic still usable", GdipCloneStringFormat(generic, &sf), OK);
    GdipDeleteStringFormat(sf);
    expect("delete font", GdipDeleteFont(font), OK);
    GdipDeleteBrush(brush);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
}

// A memory DC over a w x h top-down 32-bit DIB section.
static HDC dib_dc(int w, int h, DWORD **out, HBITMAP *bm) {
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    HDC d = CreateCompatibleDC(NULL);
    *bm = CreateDIBSection(d, &bi, DIB_RGB_COLORS, (void **)out, NULL, 0);
    SelectObject(d, *bm);
    return d;
}

static void tier_b_hdc(void) {
    DWORD *bits;
    HBITMAP bm;
    HDC dc = dib_dc(16, 16, &bits, &bm);
    for (int i = 0; i < 256; i++)
        bits[i] = 0xFFFFFF;
    P g = NULL, brush;
    expect("graphics of null hdc", GdipCreateFromHDC(NULL, &g), OUT_OF_MEMORY);
    expect("graphics of hdc", GdipCreateFromHDC(dc, &g), OK);
    GdipCreateSolidFill(0xFFFF0000, &brush);
    expect("hdc fill", GdipFillRectangleI(g, brush, 2, 2, 3, 3), OK);
    expect("hdc fill (2,2)", bits[2 * 16 + 2] & 0xFFFFFF, 0xFF0000);
    expect("hdc fill (4,4)", bits[4 * 16 + 4] & 0xFFFFFF, 0xFF0000);
    expect("hdc fill (5,5)", bits[5 * 16 + 5] & 0xFFFFFF, 0xFFFFFF);

    // The DC's viewport origin moves the drawing.
    SetViewportOrgEx(dc, 6, 6, NULL);
    GdipSetSolidFillColor(brush, 0xFF00FF00);
    GdipFillRectangleI(g, brush, 0, 0, 1, 1);
    expect("hdc origin (6,6)", bits[6 * 16 + 6] & 0xFFFFFF, 0x00FF00);
    expect("hdc origin (0,0)", bits[0] & 0xFFFFFF, 0xFFFFFF);
    SetViewportOrgEx(dc, 0, 0, NULL);

    // The DC's clip region bounds it.
    IntersectClipRect(dc, 0, 0, 10, 10);
    GdipSetSolidFillColor(brush, 0xFF0000FF);
    GdipFillRectangleI(g, brush, 8, 8, 4, 4);
    expect("hdc clip (9,9)", bits[9 * 16 + 9] & 0xFFFFFF, 0x0000FF);
    expect("hdc clip (10,10)", bits[10 * 16 + 10] & 0xFFFFFF, 0xFFFFFF);
    SelectClipRgn(dc, NULL);

    // Anti-aliased half black over white, inside the rectangle.
    GdipSetSmoothingMode(g, 4);
    GdipSetSolidFillColor(brush, 0x80000000);
    GdipFillRectangleI(g, brush, 11, 11, 3, 3);
    expect("hdc half black", bits[12 * 16 + 12] & 0xFFFFFF, 0x7F7F7F);

    GdipDeleteBrush(brush);
    GdipDeleteGraphics(g);
    tier_b_text(dc);
    DeleteDC(dc);
    DeleteObject(bm);
}

static void tier_c(void) {
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 4;
    bi.bmiHeader.biHeight = -3;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    DWORD *bits;
    HBITMAP hbm = CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    for (int i = 0; i < 12; i++)
        bits[i] = 0x00102030 * (i + 1);
    P img = NULL;
    expect("from hbitmap null", GdipCreateBitmapFromHBITMAP(NULL, NULL, &img), INVALID_PARAMETER);
    expect("from hbitmap", GdipCreateBitmapFromHBITMAP(hbm, NULL, &img), OK);

    UINT n = 0, size = 0;
    expect("encoders size", GdipGetImageEncodersSize(&n, &size), OK);
    expect("one encoder", n, 1);
    CodecInfo *codecs = GdipAlloc(size);
    expect("encoders wrong count", GdipGetImageEncoders(n + 1, size, codecs), 1);
    expect("encoders", GdipGetImageEncoders(n, size, codecs), OK);
    const CLSID *png = NULL;
    for (UINT i = 0; i < n; i++)
        if (codecs[i].MimeType && wcscmp(codecs[i].MimeType, L"image/png") == 0)
            png = &codecs[i].Clsid;
    expect_true("png encoder listed", png != NULL);
    static const GUID format_png = {0xB96B3CAF, 0x0728, 0x11D3, {0x9D, 0x7B, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E}};
    if (png) {
        expect_true("png format id", memcmp(&codecs[0].FormatID, &format_png, 16) == 0);
        expect("unknown encoder", GdipSaveImageToFile(img, L"t46_gdiplus.png", &format_png, NULL),
               UNKNOWN_IMAGE_FORMAT);
        expect("save png", GdipSaveImageToFile(img, L"t46_gdiplus.png", png, NULL), OK);
        BYTE head[33] = {0};
        DWORD got = 0;
        HANDLE f = CreateFileW(L"t46_gdiplus.png", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
        expect_true("png file exists", f != INVALID_HANDLE_VALUE);
        if (f != INVALID_HANDLE_VALUE) {
            ReadFile(f, head, sizeof head, &got, NULL);
            CloseHandle(f);
        }
        static const BYTE sig[8] = {0x89, 'P', 'N', 'G', 0x0D, 0x0A, 0x1A, 0x0A};
        expect_true("png signature", got == 33 && memcmp(head, sig, 8) == 0);
        expect_true("png IHDR", memcmp(head + 12, "IHDR", 4) == 0);
        expect("png width", head[19], 4);
        expect("png height", head[23], 3);
        expect("png depth", head[24], 8);
        expect("png colour type RGB", head[25], 2);
        DeleteFileW(L"t46_gdiplus.png");
    }
    GdipFree(codecs);
    expect("dispose hbitmap copy", GdipDisposeImage(img), OK);
    DeleteObject(hbm);
}

// D744 §9: gdi32's CreateDIBSection over a file mapping (SumatraPDF's
// rendered pages): the bits are in a view at the offset, shared with the
// mapping; GetObject reports the handle and offset; a misaligned offset
// fails.
static void dib_over_mapping(void) {
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x20000, NULL);
    expect_true("file mapping", map != NULL);
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 8;
    bi.bmiHeader.biHeight = -4;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    DWORD *bits = (DWORD *)1;
    expect("section offset 2", (long long)(ULONG_PTR)CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)&bits, map, 2), 0);
    expect_true("section offset 2 bits", bits == NULL);
    HBITMAP hbm = CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)&bits, map, 0x10010);
    expect_true("section dib", hbm != NULL && bits != NULL);
    if (hbm && bits) {
        bits[0] = 0x00ABCDEF;
        bits[31] = 0x00123456;
        DWORD *view = MapViewOfFile(map, FILE_MAP_READ, 0, 0x10000, 0x1000);
        expect_true("view", view != NULL);
        if (view) {
            expect("shared first pixel", view[4], 0x00ABCDEF);
            expect("shared last pixel", view[4 + 31], 0x00123456);
            UnmapViewOfFile(view);
        }
        DIBSECTION ds = {0};
        expect("getobject dibsection", GetObjectW(hbm, sizeof ds, &ds), sizeof ds);
        expect_true("dshSection", ds.dshSection == map);
        expect("dsOffset", ds.dsOffset, 0x10010);
        expect_true("bmBits", ds.dsBm.bmBits == bits);
        expect("delete section dib", DeleteObject(hbm), 1);
    }
    CloseHandle(map);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    tier_a();
    tier_b_bitmap();
    tier_b_hdc();
    tier_c();
    dib_over_mapping();
    GdiplusShutdown(token);
    P brush = NULL;
    expect("solid fill after shutdown", GdipCreateSolidFill(0xFF000000, &brush), NOT_INITIALIZED);
    printf("t46 gdiplus: %s\n", fails ? "fail" : "pass");
    return fails;
}
