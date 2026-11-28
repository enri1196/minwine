// level: kernel32-only
// link: comctl32 user32 gdi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
// rc: png_icons.rc
//
// PNG images in icon and cursor resources (D441), self-checking (case
// png_icons). The resources (png_icons.rc, made with the images by
// tools/icons/make_png_icons.py) are RT_ICON images, DIBs and PNGs, in
// RT_GROUP_ICON directories:
//
// - 101: a 16 and a 32 DIB, a 48 and a 256 PNG (ids 1 to 4);
// - 102: the two PNGs only, as Notepad++'s toolbar icons are;
// - 103: a 24 x 24 PNG whose directory entry says 64 x 64 (id 5);
// - 104: a truncated PNG (id 6); 105: a PNG declaring 1024 x 1024 (id 7);
// - cursor group 201: a 32 x 32 PNG cursor with hot spot (5, 7) (id 20);
// - a Common-Controls 6 manifest, for LoadIconWithScaleDown.
//
// The 48 is transparent on its left third, opaque red in the middle and
// half-transparent blue on its right third; the 256 has a green, a blue,
// a transparent and a yellow quadrant. Checked: LoadIconWithScaleDown's
// choice with PNG images taking part, LoadImageW, LoadIconW, LoadCursorW,
// CreateIconFromResource(Ex) at the image's own size, the default size
// and another, LookupIconIdFromDirectoryEx, GetIconInfo's bitmaps
// (alpha kept in the colour bitmap, the mask set where alpha is 0), the
// pixels DrawIconEx and an image list draw into a DIB section (the half
// alpha blended), and the bad images failing.
//
// With the argument `oracle` (case png_icons_oracle, goldens from Wine
// 11.22) it leaves out what Wine does otherwise: the scale-down choice
// (Wine takes LoadImage's closest image, D434), the HRESULT of a bad image
// (Wine answers S_OK with no icon) and the mask of a half-transparent
// pixel (Wine sets it; minwine's rule sets it only where alpha is 0).
//
// Prints "FAIL <name> got <value> want <value>" for a difference, then
// "png icons: pass|fail", and exits with the number of failures. Expected
// values are Windows' documentation (CreateIconFromResourceEx's actual
// size, LoadIconWithScaleDown's choice, LookupIconIdFromDirectoryEx's
// closest size) and minwine's rules where it is silent (D441: the mask
// from alpha, the 256-pixel limit). No native run yet.

#include "k32.h"
#include <commctrl.h>

static int failures;
/// The `oracle` argument: only what Wine 11.22 does as Learn says.
static int oracle_mode;

static void expect(const char *name, long long got, long long want) {
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

/// A colour within `tol` of `want` in each channel (0x00RRGGBB).
static void expect_rgb(const char *name, unsigned got, unsigned want, int tol) {
    for (int sh = 0; sh < 24; sh += 8) {
        int d = (int)((got >> sh) & 0xFF) - (int)((want >> sh) & 0xFF);
        if (d > tol || d < -tol) {
            failures++;
            out("FAIL ");
            out(name);
            out(" got ");
            hex(got & 0xFFFFFF);
            out(" want ");
            hex(want);
            out("\n");
            return;
        }
    }
}

static const char *cat(const char *a, const char *b) {
    static char buf[4][80];
    static int next;
    char *d = buf[next++ % 4];
    int k = 0;
    while (*a && k < 40)
        d[k++] = *a++;
    while (*b && k < 79)
        d[k++] = *b++;
    d[k] = 0;
    return d;
}

#define WHITE 0xFFFFFF
#define RED 0xC8280A
#define HALF_BLUE 0x7F7FFF
#define GREEN 0x00A000
#define BLUE 0x0000C8
#define YELLOW 0xE6DC00
#define CYAN 0x00C8E6
#define MAGENTA 0xFF00FF

static HDC dc;
static unsigned *bits;

/// A 256 x 256 top-down 32-bpp DIB section selected into a memory DC.
static void make_canvas(void) {
    BITMAPINFO bi;
    char *p = (char *)&bi;
    for (unsigned i = 0; i < sizeof bi; i++)
        p[i] = 0;
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 256;
    bi.bmiHeader.biHeight = -256;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void *pv = 0;
    HBITMAP dib = CreateDIBSection(0, &bi, DIB_RGB_COLORS, &pv, 0, 0);
    dc = CreateCompatibleDC(0);
    SelectObject(dc, dib);
    bits = pv;
}

static void clear(void) {
    for (int i = 0; i < 256 * 256; i++)
        bits[i] = WHITE;
}

static unsigned px(int x, int y) {
    return bits[y * 256 + x] & 0xFFFFFF;
}

/// The icon's size from GetIconInfo's colour bitmap; its hot spot and kind.
static void facts(const char *name, HICON h, int want_w, int want_h) {
    ICONINFO ii;
    expect(cat(name, "-handle"), h != 0, 1);
    if (!h || !GetIconInfo(h, &ii)) {
        expect(cat(name, "-info"), 0, 1);
        return;
    }
    BITMAP bm;
    int w = 0, hh = 0, bpp = 0;
    if (ii.hbmColor && GetObjectW(ii.hbmColor, sizeof bm, &bm)) {
        w = bm.bmWidth;
        hh = bm.bmHeight;
        bpp = bm.bmBitsPixel;
    }
    expect(cat(name, "-width"), w, want_w);
    expect(cat(name, "-height"), hh, want_h);
    expect(cat(name, "-bpp"), bpp, 32);
    if (ii.hbmMask && GetObjectW(ii.hbmMask, sizeof bm, &bm)) {
        expect(cat(name, "-mask-height"), bm.bmHeight, want_h);
        expect(cat(name, "-mask-bpp"), bm.bmBitsPixel, 1);
    }
    DeleteObject(ii.hbmColor);
    DeleteObject(ii.hbmMask);
}

static void draw(HICON h) {
    clear();
    DrawIconEx(dc, 0, 0, h, 0, 0, 0, 0, DI_NORMAL);
}

static HMODULE self;

static HICON scale_down(const char *name, int id, int size) {
    HICON h = 0;
    HRESULT hr = LoadIconWithScaleDown(self, MAKEINTRESOURCEW(id), size, size, &h);
    expect(cat(name, "-hr"), hr, S_OK);
    facts(name, h, size, size);
    return h;
}

/// The 48 x 48 PNG's three bands at its own size.
static void bands48(const char *name, HICON h) {
    draw(h);
    expect_rgb(cat(name, "-transparent"), px(8, 24), WHITE, 0);
    expect_rgb(cat(name, "-opaque"), px(24, 24), RED, 0);
    expect_rgb(cat(name, "-half"), px(40, 24), HALF_BLUE, 2);
}

static void scale_down_cases(void) {
    // 64: the smallest image that covers it is the 256 PNG, scaled down.
    HICON h = scale_down("sd-mixed-64", 101, 64);
    if (h && !oracle_mode) {
        draw(h);
        expect_rgb("sd-mixed-64-green", px(16, 16), GREEN, 0);
        expect_rgb("sd-mixed-64-blue", px(48, 16), BLUE, 0);
        expect_rgb("sd-mixed-64-transparent", px(16, 48), WHITE, 0);
        expect_rgb("sd-mixed-64-yellow", px(48, 48), YELLOW, 0);
        DestroyIcon(h);
    }
    h = scale_down("sd-mixed-48", 101, 48);
    if (h) {
        bands48("sd-mixed-48", h);
        DestroyIcon(h);
    }
    h = scale_down("sd-mixed-16", 101, 16);
    if (h) {
        draw(h);
        expect_rgb("sd-mixed-16-dib", px(8, 8), CYAN, 0);
        DestroyIcon(h);
    }
    // PNG images only (Notepad++'s case): 32 from the 48.
    h = scale_down("sd-png-32", 102, 32);
    if (h) {
        draw(h);
        expect_rgb("sd-png-32-transparent", px(4, 16), WHITE, 0);
        expect_rgb("sd-png-32-opaque", px(16, 16), RED, 0);
        expect_rgb("sd-png-32-half", px(28, 16), HALF_BLUE, 2);
        DestroyIcon(h);
    }
    // Bad images: a failure HRESULT and no icon.
    static const int bad[] = {104, 105};
    for (int i = 0; i < 2; i++) {
        HICON b = (HICON)1;
        HRESULT hr = LoadIconWithScaleDown(self, MAKEINTRESOURCEW(bad[i]), 32, 32, &b);
        if (!oracle_mode)
            expect(cat(i ? "sd-oversize" : "sd-truncated", "-failed"), FAILED(hr), 1);
        expect(cat(i ? "sd-oversize" : "sd-truncated", "-null"), b == 0, 1);
    }
}

static void load_image_cases(void) {
    HICON h = LoadImageW(self, MAKEINTRESOURCEW(102), IMAGE_ICON, 256, 256, 0);
    facts("li-png-256", h, 256, 256);
    if (h) {
        draw(h);
        expect_rgb("li-png-256-yellow", px(200, 200), YELLOW, 0);
        expect_rgb("li-png-256-transparent", px(60, 200), WHITE, 0);
        DestroyIcon(h);
    }
    h = LoadImageW(self, MAKEINTRESOURCEW(101), IMAGE_ICON, 48, 48, 0);
    facts("li-mixed-48", h, 48, 48);
    if (h) {
        bands48("li-mixed-48", h);
        // GetIconInfo: the colour bitmap keeps the alpha; the mask is set
        // where alpha is 0 (D441).
        ICONINFO ii;
        if (GetIconInfo(h, &ii)) {
            static unsigned c[48 * 48];
            BITMAPINFO bi;
            char *p = (char *)&bi;
            for (unsigned i = 0; i < sizeof bi; i++)
                p[i] = 0;
            bi.bmiHeader.biSize = sizeof bi.bmiHeader;
            bi.bmiHeader.biWidth = 48;
            bi.bmiHeader.biHeight = -48;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            int rows = GetDIBits(dc, ii.hbmColor, 0, 48, c, &bi, DIB_RGB_COLORS);
            expect("li-mixed-48-color-rows", rows, 48);
            expect("li-mixed-48-color-opaque", c[24 * 48 + 24], 0xFFC8280A);
            expect("li-mixed-48-color-half-alpha", c[24 * 48 + 40] >> 24, 128);
            expect("li-mixed-48-color-transparent", c[24 * 48 + 8] >> 24, 0);
            // The mask read as 32-bpp pixels: white where set.
            rows = GetDIBits(dc, ii.hbmMask, 0, 48, c, &bi, DIB_RGB_COLORS);
            expect("li-mixed-48-mask-rows", rows, 48);
            expect("li-mixed-48-mask-transparent", c[24 * 48 + 8] & 0xFFFFFF, WHITE);
            expect("li-mixed-48-mask-opaque", c[24 * 48 + 24] & 0xFFFFFF, 0);
            if (!oracle_mode)
                expect("li-mixed-48-mask-half", c[24 * 48 + 40] & 0xFFFFFF, 0);
            DeleteObject(ii.hbmColor);
            DeleteObject(ii.hbmMask);
        }
        DestroyIcon(h);
    }
    // LoadIconW: the system's size, the closest image (the 48) scaled.
    h = LoadIconW(self, MAKEINTRESOURCEW(102));
    facts("loadicon-png", h, 32, 32);
    // The directory says 64; the image is 24 x 24: its own size at 0, 0.
    h = LoadImageW(self, MAKEINTRESOURCEW(103), IMAGE_ICON, 0, 0, 0);
    facts("li-mismatch-own", h, 24, 24);
    if (h) {
        draw(h);
        expect_rgb("li-mismatch-own-colour", px(12, 12), MAGENTA, 0);
        expect_rgb("li-mismatch-own-outside", px(30, 12), WHITE, 0);
        DestroyIcon(h);
    }
    h = LoadImageW(self, MAKEINTRESOURCEW(103), IMAGE_ICON, 64, 64, 0);
    facts("li-mismatch-64", h, 64, 64);
    if (h) {
        draw(h);
        expect_rgb("li-mismatch-64-colour", px(60, 60), MAGENTA, 0);
        DestroyIcon(h);
    }
    expect("li-truncated", LoadImageW(self, MAKEINTRESOURCEW(104), IMAGE_ICON, 32, 32, 0) == 0, 1);
    expect("li-oversize", LoadImageW(self, MAKEINTRESOURCEW(105), IMAGE_ICON, 0, 0, 0) == 0, 1);
    // The PNG cursor: its hot spot from the resource, its own size.
    HCURSOR c = LoadCursorW(self, MAKEINTRESOURCEW(201));
    facts("cursor-png", c, 32, 32);
    ICONINFO ii;
    if (c && GetIconInfo(c, &ii)) {
        expect("cursor-png-kind", ii.fIcon, FALSE);
        expect("cursor-png-hot-x", ii.xHotspot, 5);
        expect("cursor-png-hot-y", ii.yHotspot, 7);
        DeleteObject(ii.hbmColor);
        DeleteObject(ii.hbmMask);
        draw(c);
        expect_rgb("cursor-png-inside", px(16, 16), 0, 0);
        expect_rgb("cursor-png-outside", px(2, 2), WHITE, 0);
    }
}

static void resource(int id, LPCWSTR type, PBYTE *p, DWORD *n) {
    HRSRC r = FindResourceW(self, MAKEINTRESOURCEW(id), type);
    *p = r ? LockResource(LoadResource(self, r)) : 0;
    *n = r ? SizeofResource(self, r) : 0;
}

static void from_resource_cases(void) {
    PBYTE p;
    DWORD n;
    resource(3, MAKEINTRESOURCEW(3), &p, &n);
    expect("res-png-found", p != 0, 1);
    if (!p)
        return;
    HICON h = CreateIconFromResourceEx(p, n, TRUE, 0x00030000, 0, 0, 0);
    facts("cifr-own-size", h, 48, 48);
    if (h) {
        bands48("cifr-own-size", h);
        DestroyIcon(h);
    }
    h = CreateIconFromResourceEx(p, n, TRUE, 0x00030000, 0, 0, LR_DEFAULTSIZE);
    facts("cifr-default-size", h, 32, 32);
    DestroyIcon(h);
    h = CreateIconFromResourceEx(p, n, TRUE, 0x00030000, 20, 20, 0);
    facts("cifr-20", h, 20, 20);
    DestroyIcon(h);
    h = CreateIconFromResource(p, n, TRUE, 0x00030000);
    facts("cifr-plain", h, 32, 32);
    resource(6, MAKEINTRESOURCEW(3), &p, &n);
    expect("cifr-truncated", p && CreateIconFromResourceEx(p, n, TRUE, 0x00030000, 0, 0, 0) == 0, 1);
    resource(7, MAKEINTRESOURCEW(3), &p, &n);
    expect("cifr-oversize", p && CreateIconFromResourceEx(p, n, TRUE, 0x00030000, 0, 0, 0) == 0, 1);
}

static void lookup_cases(void) {
    PBYTE p;
    DWORD n;
    resource(101, MAKEINTRESOURCEW(14), &p, &n);
    if (!p) {
        expect("lookup-group", 0, 1);
        return;
    }
    expect("lookup-16", LookupIconIdFromDirectoryEx(p, TRUE, 16, 16, 0), 1);
    expect("lookup-32", LookupIconIdFromDirectoryEx(p, TRUE, 32, 32, 0), 2);
    expect("lookup-48", LookupIconIdFromDirectoryEx(p, TRUE, 48, 48, 0), 3);
    expect("lookup-256", LookupIconIdFromDirectoryEx(p, TRUE, 256, 256, 0), 4);
    resource(102, MAKEINTRESOURCEW(14), &p, &n);
    expect("lookup-png-only-32", p ? LookupIconIdFromDirectoryEx(p, TRUE, 32, 32, 0) : 0, 3);
}

static void image_list_cases(void) {
    HICON h = LoadImageW(self, MAKEINTRESOURCEW(101), IMAGE_ICON, 48, 48, 0);
    HIMAGELIST il = ImageList_Create(48, 48, ILC_COLOR32 | ILC_MASK, 1, 1);
    expect("il-created", il != 0, 1);
    if (!il || !h)
        return;
    expect("il-add", ImageList_ReplaceIcon(il, -1, h), 0);
    expect("il-count", ImageList_GetImageCount(il), 1);
    clear();
    ImageList_Draw(il, 0, dc, 0, 0, ILD_NORMAL);
    expect_rgb("il-draw-transparent", px(8, 24), WHITE, 0);
    expect_rgb("il-draw-opaque", px(24, 24), RED, 0);
    ImageList_Destroy(il);
    DestroyIcon(h);
}

/// The first argument after the program's name.
static const WCHAR *arg(void) {
    const WCHAR *c = GetCommandLineW();
    if (*c == L'"') {
        c++;
        while (*c && *c != L'"')
            c++;
        if (*c)
            c++;
    } else {
        while (*c && *c != L' ')
            c++;
    }
    while (*c == L' ')
        c++;
    return c;
}

void entry(void) {
    const WCHAR *a = arg();
    oracle_mode = a[0] == L'o' && a[1] == L'r' && a[2] == L'a' && a[3] == L'c' && a[4] == L'l' && a[5] == L'e';
    self = GetModuleHandleW(0);
    make_canvas();
    scale_down_cases();
    load_image_cases();
    from_resource_cases();
    lookup_cases();
    image_list_cases();
    out(failures ? "png icons: fail\n" : "png icons: pass\n");
    ExitProcess(failures);
}
