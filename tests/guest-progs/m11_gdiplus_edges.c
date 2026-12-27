// level: crt
// link: gdiplus gdi32 user32
//
// M11 (D1356): gdiplus.dll at its edges.
//
// - settings: one thread changes a graphics' compositing mode and draws,
//   another changes the graphics' other settings all the while; no setting is
//   lost. The same for a string format.
// - kinds: each function given NULL and each other kind of object.
// - high: every structure and output above 2 GB in a 32-bit process, at the
//   end of its page, with nothing after it.
// - rows: bottom-up rows, 24-bit rows, a graphics deleted after its bitmap.
// - far: lines, ellipses and rectangles to the ends of the coordinates, which
//   draw what is on the bitmap, and at once.
// - files: a file that cannot be made, and one written over a longer one.
// - leaks: failed and repeated calls leave no GDI object and no handle.
//
// Self-checking (D49): "FAIL <what>" and an exit code of 1. An argument runs
// only that group. Learn leaves two threads on one object to the program; that
// no setting is lost then is minwine's own promise (D1356), and so is that another
// kind of object is refused: on Windows a call loses its setting while another
// thread is in the object, and a wrong kind is taken as it comes until the program
// ends (native run 52106714478, which confirms the refusal of NULL and nothing
// after "kinds"). Those two groups run last.
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int Status;
typedef void *P;
typedef struct {
    UINT32 version;
    void *callback;
    BOOL no_thread, no_codecs;
} Input;
typedef struct {
    Status(WINAPI *hook)(ULONG_PTR *);
    void(WINAPI *unhook)(ULONG_PTR);
} Output;
typedef struct {
    float x, y, w, h;
} RectF;

Status WINAPI GdiplusStartup(ULONG_PTR *, const Input *, Output *);
void WINAPI GdiplusShutdown(ULONG_PTR);
void *WINAPI GdipAlloc(size_t);
void WINAPI GdipFree(void *);
Status WINAPI GdipCreateBitmapFromScan0(INT, INT, INT, INT, BYTE *, P *);
Status WINAPI GdipCreateBitmapFromHBITMAP(HBITMAP, HPALETTE, P *);
Status WINAPI GdipDisposeImage(P);
Status WINAPI GdipGetImageGraphicsContext(P, P *);
Status WINAPI GdipCreateFromHDC(HDC, P *);
Status WINAPI GdipDeleteGraphics(P);
Status WINAPI GdipSetCompositingMode(P, INT);
Status WINAPI GdipSetCompositingQuality(P, INT);
Status WINAPI GdipSetSmoothingMode(P, INT);
Status WINAPI GdipSetTextRenderingHint(P, INT);
Status WINAPI GdipSetPageUnit(P, INT);
Status WINAPI GdipScaleWorldTransform(P, float, float, INT);
Status WINAPI GdipTranslateWorldTransform(P, float, float, INT);
Status WINAPI GdipCreateSolidFill(DWORD, P *);
Status WINAPI GdipSetSolidFillColor(P, DWORD);
Status WINAPI GdipDeleteBrush(P);
Status WINAPI GdipCreatePen1(DWORD, float, INT, P *);
Status WINAPI GdipCreatePen2(P, float, INT, P *);
Status WINAPI GdipDeletePen(P);
Status WINAPI GdipFillRectangleI(P, P, INT, INT, INT, INT);
Status WINAPI GdipFillEllipseI(P, P, INT, INT, INT, INT);
Status WINAPI GdipDrawRectangleI(P, P, INT, INT, INT, INT);
Status WINAPI GdipDrawLineI(P, P, INT, INT, INT, INT);
Status WINAPI GdipCreateFontFromLogfontA(HDC, const LOGFONTA *, P *);
Status WINAPI GdipDeleteFont(P);
Status WINAPI GdipStringFormatGetGenericDefault(P *);
Status WINAPI GdipCloneStringFormat(P, P *);
Status WINAPI GdipDeleteStringFormat(P);
Status WINAPI GdipSetStringFormatFlags(P, INT);
Status WINAPI GdipSetStringFormatAlign(P, INT);
Status WINAPI GdipSetStringFormatLineAlign(P, INT);
Status WINAPI GdipSetStringFormatTrimming(P, INT);
Status WINAPI GdipDrawString(P, const WCHAR *, INT, P, const RectF *, P, P);
Status WINAPI GdipGetImageEncodersSize(UINT *, UINT *);
Status WINAPI GdipGetImageEncoders(UINT, UINT, void *);
Status WINAPI GdipSaveImageToFile(P, const WCHAR *, const CLSID *, const void *);

#define ARGB32 0x26200A
#define RGB24 0x21808
#define BAD 2

static int fails, oks;

static void check(const char *what, int ok) {
    if (ok) {
        oks++;
        return;
    }
    fails++;
    printf("FAIL %s\n", what);
}

static ULONG_PTR token;
static const CLSID png = {0x557CF406, 0x1A04, 0x11D3, {0x9A, 0x73, 0, 0, 0xF8, 0x1E, 0xF3, 0x2E}};

/// `size` bytes that end at a page's end, with an unmapped page behind them,
/// above 2 GB in a 32-bit program.
static void *at_end(size_t size) {
    size_t whole = (size + 0xFFF) & ~(size_t)0xFFF;
#ifdef _WIN64
    BYTE *p = VirtualAlloc(NULL, whole + 0x1000, MEM_RESERVE, PAGE_NOACCESS);
#else
    BYTE *p = NULL;
    for (ULONG_PTR at = 0x90000000; !p && at < 0xB0000000; at += 0x10000)
        p = VirtualAlloc((void *)at, whole + 0x1000, MEM_RESERVE, PAGE_NOACCESS);
#endif
    if (!p || !VirtualAlloc(p, whole, MEM_COMMIT, PAGE_READWRITE))
        ExitProcess(99);
    return p + whole - size;
}

static P font_of(const char *face, int height) {
    LOGFONTA lf = {.lfHeight = height, .lfWeight = FW_NORMAL};
    strcpy(lf.lfFaceName, face);
    P font = NULL;
    GdipCreateFontFromLogfontA(NULL, &lf, &font);
    return font;
}

// ------------------------------------------------------------ settings

static volatile LONG stop;

static DWORD WINAPI other_settings(void *g) {
    for (int i = 0; !stop; i++) {
        GdipSetTextRenderingHint(g, i % 6);
        GdipSetCompositingQuality(g, i % 3);
        GdipScaleWorldTransform(g, 1, 1, i & 1);
    }
    return 0;
}

static DWORD WINAPI other_format(void *f) {
    for (int i = 0; !stop; i++) {
        GdipSetStringFormatTrimming(f, i % 3);
        GdipSetStringFormatAlign(f, i % 3);
    }
    return 0;
}

static void settings(void) {
    DWORD pixel = 0;
    P bmp, g, brush;
    GdipCreateBitmapFromScan0(1, 1, 4, ARGB32, (BYTE *)&pixel, &bmp);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipSetSmoothingMode(g, 3);
    GdipCreateSolidFill(0x80FF0000, &brush);
    HANDLE t = CreateThread(NULL, 0, other_settings, g, 0, NULL);
    int lost = 0;
    for (int i = 0; i < 40000; i++) {
        pixel = 0xFFFFFFFF;
        GdipSetCompositingMode(g, i & 1);
        GdipFillRectangleI(g, brush, 0, 0, 1, 1);
        lost += pixel != (i & 1 ? 0x80FF0000 : 0xFFFF7F7F);
    }
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (lost)
        printf("  %d of 40000 drawings had another mode\n", lost);
    check("graphics: no setting lost", lost == 0);
    GdipDeleteBrush(brush);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);

    static DWORD tall[16 * 64];
    P font = font_of("Arial", -12), generic, format;
    GdipCreateBitmapFromScan0(16, 64, 64, ARGB32, (BYTE *)tall, &bmp);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipCreateSolidFill(0xFF000000, &brush);
    GdipStringFormatGetGenericDefault(&generic);
    GdipCloneStringFormat(generic, &format);
    GdipSetStringFormatFlags(format, 0x1000);
    stop = 0;
    t = CreateThread(NULL, 0, other_format, format, 0, NULL);
    RectF all = {0, 0, 16, 64};
    lost = 0;
    for (int i = 0; i < 4000; i++) {
        memset(tall, 0, sizeof tall);
        GdipSetStringFormatLineAlign(format, i & 1 ? 2 : 0);
        GdipDrawString(g, L"I", -1, font, &all, format, brush);
        int top = 0, bottom = 0;
        for (int k = 0; k < 16 * 32; k++) {
            top += tall[k] != 0;
            bottom += tall[16 * 32 + k] != 0;
        }
        lost += i & 1 ? top || !bottom : bottom || !top;
    }
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (lost)
        printf("  %d of 4000 strings had another line alignment\n", lost);
    check("format: no setting lost", lost == 0);
    GdipDeleteStringFormat(format);
    GdipDeleteFont(font);
    GdipDeleteBrush(brush);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
}

// ------------------------------------------------------------ kinds

enum { NONE, GRAPHICS, IMAGE, BRUSH, PEN, FONT, FORMAT, KINDS };

static void kinds(void) {
    static DWORD bits[64];
    P o[KINDS] = {0}, out = (P)1;
    RectF r = {0, 0, 8, 8};
    GdipCreateBitmapFromScan0(8, 8, 32, ARGB32, (BYTE *)bits, &o[IMAGE]);
    GdipGetImageGraphicsContext(o[IMAGE], &o[GRAPHICS]);
    GdipCreateSolidFill(0xFF000000, &o[BRUSH]);
    GdipCreatePen1(0xFF000000, 1, 0, &o[PEN]);
    o[FONT] = font_of("Arial", -8);
    GdipStringFormatGetGenericDefault(&o[FORMAT]);
    GdipCloneStringFormat(o[FORMAT], &o[FORMAT]);
    for (int k = 0; k < KINDS; k++) {
        P x = o[k];
        char what[40];
        int bad = 0, n = 0;
#define REFUSED(kind, call)                                                                                            \
    if (k != kind) {                                                                                                   \
        n++;                                                                                                           \
        if ((call) != BAD) {                                                                                           \
            bad++;                                                                                                     \
            printf("  kind %d: %s\n", k, #call);                                                                       \
        }                                                                                                              \
    }
        REFUSED(IMAGE, GdipDisposeImage(x))
        REFUSED(IMAGE, GdipGetImageGraphicsContext(x, &out))
        REFUSED(IMAGE, GdipSaveImageToFile(x, L"no.png", &png, NULL))
        REFUSED(GRAPHICS, GdipDeleteGraphics(x))
        REFUSED(GRAPHICS, GdipSetCompositingMode(x, 0))
        REFUSED(GRAPHICS, GdipSetCompositingQuality(x, 0))
        REFUSED(GRAPHICS, GdipSetSmoothingMode(x, 0))
        REFUSED(GRAPHICS, GdipSetTextRenderingHint(x, 0))
        REFUSED(GRAPHICS, GdipSetPageUnit(x, 2))
        REFUSED(GRAPHICS, GdipScaleWorldTransform(x, 1, 1, 0))
        REFUSED(GRAPHICS, GdipTranslateWorldTransform(x, 0, 0, 0))
        REFUSED(GRAPHICS, GdipFillRectangleI(x, o[BRUSH], 0, 0, 1, 1))
        REFUSED(GRAPHICS, GdipFillEllipseI(x, o[BRUSH], 0, 0, 1, 1))
        REFUSED(GRAPHICS, GdipDrawRectangleI(x, o[PEN], 0, 0, 1, 1))
        REFUSED(GRAPHICS, GdipDrawLineI(x, o[PEN], 0, 0, 1, 1))
        REFUSED(GRAPHICS, GdipDrawString(x, L"x", 1, o[FONT], &r, o[FORMAT], o[BRUSH]))
        REFUSED(BRUSH, GdipSetSolidFillColor(x, 0))
        REFUSED(BRUSH, GdipDeleteBrush(x))
        REFUSED(BRUSH, GdipCreatePen2(x, 1, 0, &out))
        REFUSED(BRUSH, GdipFillRectangleI(o[GRAPHICS], x, 0, 0, 1, 1))
        REFUSED(BRUSH, GdipFillEllipseI(o[GRAPHICS], x, 0, 0, 1, 1))
        REFUSED(BRUSH, GdipDrawString(o[GRAPHICS], L"x", 1, o[FONT], &r, o[FORMAT], x))
        REFUSED(PEN, GdipDeletePen(x))
        REFUSED(PEN, GdipDrawRectangleI(o[GRAPHICS], x, 0, 0, 1, 1))
        REFUSED(PEN, GdipDrawLineI(o[GRAPHICS], x, 0, 0, 1, 1))
        REFUSED(FONT, GdipDeleteFont(x))
        REFUSED(FONT, GdipDrawString(o[GRAPHICS], L"x", 1, x, &r, o[FORMAT], o[BRUSH]))
        REFUSED(FORMAT, GdipCloneStringFormat(x, &out))
        REFUSED(FORMAT, GdipDeleteStringFormat(x))
        REFUSED(FORMAT, GdipSetStringFormatFlags(x, 0))
        REFUSED(FORMAT, GdipSetStringFormatAlign(x, 0))
        REFUSED(FORMAT, GdipSetStringFormatLineAlign(x, 0))
        REFUSED(FORMAT, GdipSetStringFormatTrimming(x, 0))
        if (k != NONE) // no format is the generic default
            REFUSED(FORMAT, GdipDrawString(o[GRAPHICS], L"x", 1, o[FONT], &r, x, o[BRUSH]))
        sprintf(what, "object of kind %d refused", k);
        check(what, bad == 0 && n > 20);
    }
    check("no output from a refused call", out == (P)1);
    check("NULL outputs", GdipCreateSolidFill(0, NULL) == BAD && GdipCreatePen1(0, 1, 0, NULL) == BAD &&
                              GdipCreatePen2(o[BRUSH], 1, 0, NULL) == BAD &&
                              GdipGetImageGraphicsContext(o[IMAGE], NULL) == BAD &&
                              GdipCloneStringFormat(o[FORMAT], NULL) == BAD &&
                              GdipStringFormatGetGenericDefault(NULL) == BAD &&
                              GdipGetImageEncodersSize(NULL, NULL) == BAD);
    check("string without text or place", GdipDrawString(o[GRAPHICS], NULL, 0, o[FONT], &r, NULL, o[BRUSH]) == BAD &&
                                              GdipDrawString(o[GRAPHICS], L"", 0, o[FONT], NULL, NULL, o[BRUSH]) == BAD &&
                                              GdipDrawString(o[GRAPHICS], L"", -2, o[FONT], &r, NULL, o[BRUSH]) == BAD);
    check("empty string", GdipDrawString(o[GRAPHICS], L"x", 0, o[FONT], &r, NULL, o[BRUSH]) == 0);
    check("delete each", GdipDeleteGraphics(o[GRAPHICS]) == 0 && GdipDisposeImage(o[IMAGE]) == 0 &&
                             GdipDeleteBrush(o[BRUSH]) == 0 && GdipDeletePen(o[PEN]) == 0 &&
                             GdipDeleteFont(o[FONT]) == 0 && GdipDeleteStringFormat(o[FORMAT]) == 0);
}

// ------------------------------------------------------------ high

static void high(void) {
    ULONG_PTR *t = at_end(sizeof *t);
    Input *in = at_end(sizeof *in);
    Output *out = at_end(sizeof *out);
    *in = (Input){1, NULL, TRUE, FALSE};
    check("startup", GdiplusStartup(t, in, out) == 0 && *t != 0 && out->hook && out->unhook);
    *t = 0;
    check("hook", out->hook(t) == 0 && *t != 0);
    out->unhook(*t);
    GdiplusShutdown(1);

    BYTE *rows = at_end(5 * 3 * 4);
    memset(rows, 0, 60);
    P *slot = at_end(sizeof *slot);
    check("bitmap", GdipCreateBitmapFromScan0(5, 3, 20, ARGB32, rows, slot) == 0);
    P bmp = *slot;
    check("graphics", GdipGetImageGraphicsContext(bmp, slot) == 0);
    P g = *slot;
    check("brush", GdipCreateSolidFill(0xFF123456, slot) == 0);
    P brush = *slot;
    GdipSetSmoothingMode(g, 3);
    check("fill", GdipFillRectangleI(g, brush, 0, 0, 9, 9) == 0);
    check("last pixel", ((DWORD *)rows)[14] == 0xFF123456);

    LOGFONTA *lf = at_end(sizeof *lf);
    memset(lf, 'A', sizeof *lf); // a face name with no end
    lf->lfHeight = -10, lf->lfWidth = 0, lf->lfEscapement = 0, lf->lfOrientation = 0, lf->lfWeight = 400;
    check("font", GdipCreateFontFromLogfontA(NULL, lf, slot) == 0);
    P font = *slot;
    WCHAR *text = at_end(2 * sizeof *text);
    text[0] = 'i', text[1] = 'i';
    RectF *r = at_end(sizeof *r);
    *r = (RectF){0, 0, 50, 20};
    check("string with a length", GdipDrawString(g, text, 2, font, r, NULL, brush) == 0);
    text[1] = 0;
    check("string to its end", GdipDrawString(g, text, -1, font, r, NULL, brush) == 0);

    UINT n, size;
    GdipGetImageEncodersSize(&n, &size);
    BYTE *codecs = at_end(size);
    check("encoders", GdipGetImageEncoders(n, size, codecs) == 0 && codecs[size - 1] == 0xFF);
    CLSID *id = at_end(sizeof *id);
    *id = png;
    WCHAR *name = at_end(sizeof L"m11_gdiplus.png");
    memcpy(name, L"m11_gdiplus.png", sizeof L"m11_gdiplus.png");
    check("save", GdipSaveImageToFile(bmp, name, id, NULL) == 0);
    check("saved", DeleteFileW(name) != 0);
    GdipDeleteFont(font);
    GdipDeleteBrush(brush);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
}

// ------------------------------------------------------------ rows

static void rows(void) {
    DWORD up[4] = {0};
    P bmp, g, brush;
    GdipCreateSolidFill(0xFFAABBCC, &brush);
    check("bottom-up rows", GdipCreateBitmapFromScan0(2, 2, -8, ARGB32, (BYTE *)&up[2], &bmp) == 0);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipSetSmoothingMode(g, 3);
    GdipFillRectangleI(g, brush, 0, 0, 1, 1);
    check("their first row is the last in memory", up[2] == 0xFFAABBCC && !up[0] && !up[1] && !up[3]);
    check("bitmap first", GdipDisposeImage(bmp) == 0);
    check("then its graphics", GdipDeleteGraphics(g) == 0);

    BYTE three[2 * 8];
    memset(three, 0x11, sizeof three);
    check("24-bit rows", GdipCreateBitmapFromScan0(2, 2, 8, RGB24, three, &bmp) == 0);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipSetSmoothingMode(g, 3);
    GdipFillRectangleI(g, brush, 1, 1, 1, 1);
    static const BYTE want[16] = {0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11,
                                  0x11, 0x11, 0x11, 0xCC, 0xBB, 0xAA, 0x11, 0x11};
    check("only their pixel", memcmp(three, want, 16) == 0);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
    check("stride below a row", GdipCreateBitmapFromScan0(3, 1, -8, ARGB32, (BYTE *)up, &bmp) == BAD);
    check("too large", GdipCreateBitmapFromScan0(0x7FFFFFFF, 0x7FFFFFFF, 0, ARGB32, NULL, &bmp) == 3);
    GdipDeleteBrush(brush);
}

// ------------------------------------------------------------ far

static void far_away(void) {
    static DWORD px[16 * 16];
    P bmp, g, brush, pen;
    GdipCreateBitmapFromScan0(16, 16, 64, ARGB32, (BYTE *)px, &bmp);
    GdipGetImageGraphicsContext(bmp, &g);
    GdipSetSmoothingMode(g, 3);
    GdipCreateSolidFill(0xFF0000FF, &brush);
    GdipCreatePen1(0xFF00FF00, 1, 2, &pen);
    DWORD start = GetTickCount();
    check("line down", GdipDrawLineI(g, pen, 3, 8, 3, 0x7FFFFFFF) == 0);
    check("its pixels", px[15 * 16 + 3] == 0xFF00FF00 && !px[15 * 16 + 2] && !px[15 * 16 + 4] && !px[6 * 16 + 3]);
    check("line up and across", GdipDrawLineI(g, pen, 0x7FFFFFFF, 0x7FFFFFFF, -0x7FFFFFFF, -0x7FFFFFFF) == 0);
    check("its pixels", px[9 * 16 + 9] == 0xFF00FF00 && !px[1 * 16 + 9]);
    check("frame", GdipDrawRectangleI(g, pen, 12, -0x40000000, 0x7FFFFFFF, 0x7FFFFFFF) == 0);
    check("its pixels", px[1 * 16 + 12] == 0xFF00FF00 && !px[1 * 16 + 14]);
    memset(px, 0, sizeof px);
    check("ellipse", GdipFillEllipseI(g, brush, -0x40000000, -0x40000000, 0x7FFFFFFF, 0x7FFFFFFF) == 0);
    check("over all of the bitmap", px[0] == 0xFF0000FF && px[255] == 0xFF0000FF);
    check("at once", GetTickCount() - start < 2000);
    GdipDeletePen(pen);
    GdipDeleteBrush(brush);
    GdipDeleteGraphics(g);
    GdipDisposeImage(bmp);
}

// ------------------------------------------------------------ files

static DWORD length_of(const WCHAR *name) {
    HANDLE f = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    DWORD n = f == INVALID_HANDLE_VALUE ? 0 : GetFileSize(f, NULL);
    CloseHandle(f);
    return n;
}

static void files(void) {
    P bmp;
    GdipCreateBitmapFromScan0(2, 2, 0, ARGB32, NULL, &bmp);
    SetLastError(0);
    check("no such folder", GdipSaveImageToFile(bmp, L"no-such-folder\\x.png", &png, NULL) == 7);
    check("no such folder: error", GetLastError() == ERROR_PATH_NOT_FOUND);
    check("no name", GdipSaveImageToFile(bmp, NULL, &png, NULL) == BAD);
    check("no encoder", GdipSaveImageToFile(bmp, L"m11_gdiplus.png", NULL, NULL) == BAD);
    HANDLE f = CreateFileW(L"m11_gdiplus.png", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    static BYTE junk[5000];
    DWORD n;
    WriteFile(f, junk, sizeof junk, &n, NULL);
    SetLastError(0);
    check("file in use", GdipSaveImageToFile(bmp, L"m11_gdiplus.png", &png, NULL) == 7);
    check("file in use: error", GetLastError() == ERROR_SHARING_VIOLATION);
    CloseHandle(f);
    check("over a longer file", GdipSaveImageToFile(bmp, L"m11_gdiplus.png", &png, NULL) == 0);
    n = length_of(L"m11_gdiplus.png");
    check("nothing of it left, and closed", n > 40 && n < 500);
    DeleteFileW(L"m11_gdiplus.png");
    GdipDisposeImage(bmp);
}

// ------------------------------------------------------------ leaks

/// The place of a new GDI object in the process's table (a handle's low
/// word): it grows with the objects that were not deleted.
static int gdi_place(void) {
    HBRUSH b = CreateSolidBrush(0x123456);
    int at = (ULONG_PTR)b & 0xFFFF;
    DeleteObject(b);
    return at;
}

static void leaks(void) {
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP hbm = CreateBitmap(4, 4, 1, 32, NULL);
    HFONT hfont = CreateFontA(-10, 5, 100, 100, 400, 0, 0, 0, 0, 0, 0, 0, 0, "Arial");
    P x;
    DWORD before, after;
    GdipCreateBitmapFromScan0(1, 1, 0, ARGB32, NULL, &x);
    GdipSaveImageToFile(x, L"m11_gdiplus.png", &png, NULL);
    GetProcessHandleCount(GetCurrentProcess(), &before);
    int bad = 0, place = gdi_place();
    for (int i = 0; i < 300; i++) {
        P b = NULL, g = NULL;
        bad += GdipCreateBitmapFromHBITMAP(hbm, NULL, &b) != 0 || GdipDisposeImage(b) != 0;
        bad += GdipCreateBitmapFromHBITMAP((HBITMAP)hfont, NULL, &b) == 0;
        bad += GdipCreateFromHDC(dc, &g) != 0 || GdipDeleteGraphics(g) != 0;
        if (i < 20)
            bad += GdipSaveImageToFile(x, L"m11_gdiplus.png", &png, NULL) != 0;
        bad += GdipSaveImageToFile(x, L"no-such-folder\\x.png", &png, NULL) != 7;
    }
    GetProcessHandleCount(GetCurrentProcess(), &after);
    check("repeated calls", bad == 0);
    check("no handle left", after == before);
    check("no GDI object left", gdi_place() < place + 100);
    DeleteFileW(L"m11_gdiplus.png");
    GdipDisposeImage(x);
    DeleteObject(hfont);
    DeleteObject(hbm);
    DeleteDC(dc);
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } groups[] = {{"high", high}, {"rows", rows}, {"far", far_away}, {"files", files}, {"leaks", leaks}, {"settings", settings}, {"kinds", kinds}};
    setvbuf(stdout, NULL, _IONBF, 0);
    Input in = {1, NULL, FALSE, FALSE};
    check("startup", GdiplusStartup(&token, &in, NULL) == 0);
    for (int i = 0; i < (int)(sizeof groups / sizeof *groups); i++)
        if (argc < 2 || strcmp(argv[1], groups[i].name) == 0)
            groups[i].run();
    GdiplusShutdown(token);
    printf("m11 gdiplus edges: %d ok, %d failures\n", oks, fails);
    return fails != 0;
}
