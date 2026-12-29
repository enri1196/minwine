// level: crt
// link: gdiplus gdi32 user32
//
// M9 Task 46 follow-up (D744, D746): gdiplus.dll's functions, the three
// tiers SumatraPDF 3.6.1 reaches and its caption and close-button set.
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
// - D746: GdipCreatePen1's checks; the world transform (Translate and
//   Scale, prepended and appended, the right-to-left mirror of
//   SumatraPDF's DrawCloseButton) applied to fills, lines, ellipses and pen
//   rectangles; a World pen's width scaled with it, a zero width one
//   pixel; FillEllipseI aliased and anti-aliased; DrawRectangleI's
//   outline.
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
GpStatus WINAPI GdipCreatePen1(DWORD, float, INT, P *);
GpStatus WINAPI GdipScaleWorldTransform(P, float, float, INT);
GpStatus WINAPI GdipTranslateWorldTransform(P, float, float, INT);
GpStatus WINAPI GdipFillEllipseI(P, P, INT, INT, INT, INT);
GpStatus WINAPI GdipDrawRectangleI(P, P, INT, INT, INT, INT);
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
#define RGB555 0x21005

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
    // A limit until D1623.
    expect("scan0 555", GdipCreateBitmapFromScan0(8, 8, 16, RGB555, buf, &bmp), OK);
    expect("dispose 555", GdipDisposeImage(bmp), OK);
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

static DWORD buf16[16 * 16];

/// A fresh 16 x 16 ARGB bitmap's graphics over buf16, cleared, with
/// smoothing `mode`.
static P graphics16(P *bmp, int mode) {
    P g = NULL;
    memset(buf16, 0, sizeof buf16);
    GdipCreateBitmapFromScan0(16, 16, 64, ARGB32, (BYTE *)buf16, bmp);
    GdipGetImageGraphicsContext(*bmp, &g);
    GdipSetSmoothingMode(g, mode);
    return g;
}

static void done16(P g, P bmp) {
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
}

#define AT(x, y) buf16[(y) * 16 + (x)]
#define ALPHA(x, y) (AT(x, y) >> 24)

static void d746(void) {
    P bmp, g, brush, pen;
    // GdipCreatePen1 (D746 §3): CreatePen2's checks.
    expect("pen1 null out", GdipCreatePen1(0xFF000000, 1.0f, 0, NULL), INVALID_PARAMETER);
    expect("pen1 display unit", GdipCreatePen1(0xFF000000, 1.0f, 1, &pen), INVALID_PARAMETER);
    expect("pen1 negative", GdipCreatePen1(0xFF000000, -2.0f, 0, &pen), INVALID_PARAMETER);
    expect("pen1 unit 7", GdipCreatePen1(0xFF000000, 1.0f, 7, &pen), INVALID_PARAMETER);
    GdipCreateSolidFill(0xFF102030, &brush);

    // Translate, prepended: an aliased 2 x 1 fill moves to (4, 2).
    g = graphics16(&bmp, 3);
    expect("translate bad order", GdipTranslateWorldTransform(g, 1.0f, 1.0f, 2), INVALID_PARAMETER);
    expect("scale nan", GdipScaleWorldTransform(g, 0.0f / 0.0f, 1.0f, 0), INVALID_PARAMETER);
    expect("translate wrong object", GdipTranslateWorldTransform(brush, 1.0f, 1.0f, 0), INVALID_PARAMETER);
    expect("translate", GdipTranslateWorldTransform(g, 4.0f, 2.0f, 0), OK);
    GdipFillRectangleI(g, brush, 0, 0, 2, 1);
    expect("translated count", count_nonzero(buf16, 256), 2);
    expect("translated (4,2)", AT(4, 2), 0xFF102030);
    expect("translated (5,2)", AT(5, 2), 0xFF102030);
    done16(g, bmp);

    // DrawCloseButton's mirror: Scale(-1, 1), Translate(16, 0) appended:
    // x maps to 16 - x, so 1..3 lands on 13..15 (centres 13 and 14).
    g = graphics16(&bmp, 3);
    expect("mirror scale", GdipScaleWorldTransform(g, -1.0f, 1.0f, 0), OK);
    expect("mirror translate", GdipTranslateWorldTransform(g, 16.0f, 0.0f, 1), OK);
    GdipFillRectangleI(g, brush, 1, 0, 2, 1);
    expect("mirrored count", count_nonzero(buf16, 256), 2);
    expect("mirrored (13,0)", AT(13, 0), 0xFF102030);
    expect("mirrored (14,0)", AT(14, 0), 0xFF102030);
    // Then TranslateTransform(2, 3), prepended: before the mirror.
    GdipTranslateWorldTransform(g, 2.0f, 3.0f, 0);
    GdipFillRectangleI(g, brush, 1, 0, 2, 1);
    expect("mirrored then moved (11,3)", AT(11, 3), 0xFF102030);
    expect("mirrored then moved (12,3)", AT(12, 3), 0xFF102030);
    done16(g, bmp);
    // The same two in the other order (the translation prepended) lands
    // left of the bitmap: nothing drawn.
    g = graphics16(&bmp, 3);
    GdipScaleWorldTransform(g, -1.0f, 1.0f, 0);
    GdipTranslateWorldTransform(g, 16.0f, 0.0f, 0);
    GdipFillRectangleI(g, brush, 1, 0, 2, 1);
    expect("prepended translation count", count_nonzero(buf16, 256), 0);
    done16(g, bmp);

    // FillEllipseI (D746 §4): an 8 x 8 circle at (0, 0).
    g = graphics16(&bmp, 3);
    expect("ellipse wrong brush", GdipFillEllipseI(g, g, 0, 0, 8, 8), INVALID_PARAMETER);
    expect("ellipse empty", GdipFillEllipseI(g, brush, 0, 0, 8, 0), OK);
    expect("ellipse empty count", count_nonzero(buf16, 256), 0);
    expect("ellipse aliased", GdipFillEllipseI(g, brush, 0, 0, 8, 8), OK);
    int n = count_nonzero(buf16, 256);
    expect_true("ellipse aliased about pi 4 squared pixels", n >= 44 && n <= 56);
    expect("ellipse centre", AT(4, 4), 0xFF102030);
    expect("ellipse corner", AT(0, 0), 0);
    expect("ellipse outside", AT(9, 4), 0);
    done16(g, bmp);
    g = graphics16(&bmp, 4);
    GdipFillEllipseI(g, brush, 0, 0, 8, 8);
    expect("ellipse aa centre", AT(4, 4), 0xFF102030);
    expect_true("ellipse aa left edge partial", ALPHA(0, 4) > 64 && ALPHA(0, 4) < 192);
    expect("ellipse aa corner", AT(0, 0), 0);
    done16(g, bmp);

    // DrawRectangleI (D746 §4): a 1-pixel pen centred on the edges of
    // (2, 2)-(6, 5): the ring of centres 2..6 x 2..5 less 3..5 x 3..4.
    g = graphics16(&bmp, 3);
    expect("pixel pen", GdipCreatePen1(0xFF0000FF, 1.0f, 2, &pen), OK);
    expect("rectangle wrong pen", GdipDrawRectangleI(g, brush, 2, 2, 4, 3), INVALID_PARAMETER);
    expect("rectangle negative", GdipDrawRectangleI(g, pen, 2, 2, -4, 3), OK);
    expect("rectangle negative count", count_nonzero(buf16, 256), 0);
    expect("rectangle", GdipDrawRectangleI(g, pen, 2, 2, 4, 3), OK);
    expect("rectangle count", count_nonzero(buf16, 256), 14);
    expect("rectangle (2,2)", AT(2, 2), 0xFF0000FF);
    expect("rectangle (6,5)", AT(6, 5), 0xFF0000FF);
    expect("rectangle inside (4,3)", AT(4, 3), 0);
    // A pixel pen is not scaled by the world transform: still 1 pixel.
    memset(buf16, 0, sizeof buf16);
    GdipScaleWorldTransform(g, 2.0f, 2.0f, 0);
    GdipDrawLineI(g, pen, 0, 3, 8, 3);
    expect("pixel pen scaled row 6", AT(4, 6), 0xFF0000FF);
    expect("pixel pen scaled row 5", AT(4, 5), 0);
    expect("pixel pen scaled row 7", AT(4, 7), 0);
    GdipDeletePen(pen);
    done16(g, bmp);

    // A World pen is: width 1 under Scale(2, 2) is rows 5 (half), 6 and 7
    // (half) around y = 6; width 0 is one pixel (Learn).
    g = graphics16(&bmp, 4);
    GdipScaleWorldTransform(g, 2.0f, 2.0f, 0);
    expect("world pen", GdipCreatePen1(0xFF00FF00, 1.0f, 0, &pen), OK);
    GdipDrawLineI(g, pen, 0, 3, 8, 3);
    expect("world pen row 6", AT(4, 6), 0xFF00FF00);
    expect_true("world pen row 5 half", ALPHA(4, 5) >= 0x7E && ALPHA(4, 5) <= 0x81);
    expect("world pen row 4", AT(4, 4), 0);
    GdipDeletePen(pen);
    memset(buf16, 0, sizeof buf16);
    GdipCreatePen1(0xFF00FF00, 0.0f, 0, &pen);
    GdipDrawLineI(g, pen, 0, 3, 8, 3);
    expect("zero pen row 6", AT(4, 6), 0xFF00FF00);
    expect("zero pen row 5", AT(4, 5), 0);
    GdipDeletePen(pen);
    done16(g, bmp);
    GdipDeleteBrush(brush);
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
    d746();
    tier_c();
    dib_over_mapping();
    GdiplusShutdown(token);
    P brush = NULL;
    expect("solid fill after shutdown", GdipCreateSolidFill(0xFF000000, &brush), NOT_INITIALIZED);
    printf("t46 gdiplus: %s\n", fails ? "fail" : "pass");
    return fails;
}
