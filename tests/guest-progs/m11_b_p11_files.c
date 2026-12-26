// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): what an enhanced metafile's header says, its description
// and palette, its bits, files and copies of both formats, and the errors.
#include "m11_b_p11.h"

static const WCHAR about[] = L"minwine\0Two lines\0";

static void near_to(const char *name, long v, long want) {
    check(name, v >= want - 1 && v <= want + 1);
}

static HENHMETAFILE picture(HDC ref, const WCHAR *file, const RECT *frame, const WCHAR *text) {
    HDC dc = CreateEnhMetaFileW(ref, file, frame, text);
    if (!dc)
        return NULL;
    PatBlt(dc, 10, 20, 30, 15, BLACKNESS);
    return CloseEnhMetaFile(dc);
}

static BOOL same(HENHMETAFILE a, HENHMETAFILE b) {
    static BYTE x[8192], y[8192];
    UINT n = GetEnhMetaFileBits(a, sizeof x, x), m = GetEnhMetaFileBits(b, sizeof y, y);
    return n && n == m && !memcmp(x, y, n);
}

static void headers(void) {
    HDC s = GetDC(NULL);
    ENHMETAHEADER h;
    HENHMETAFILE m = picture(NULL, NULL, NULL, about);
    printf("header %u\n", GetEnhMetaFileHeader(m, sizeof h, &h));
    check("type and size", h.iType == EMR_HEADER && h.nSize >= sizeof h);
    check("signature", h.dSignature == ENHMETA_SIGNATURE && h.nVersion == 0x10000);
    printf("bounds %ld %ld %ld %ld\n", h.rclBounds.left, h.rclBounds.top, h.rclBounds.right, h.rclBounds.bottom);
    double x = GetDeviceCaps(s, HORZSIZE) * 100.0 / GetDeviceCaps(s, HORZRES);
    double y = GetDeviceCaps(s, VERTSIZE) * 100.0 / GetDeviceCaps(s, VERTRES);
    near_to("frame left", h.rclFrame.left, (long)(10 * x));
    near_to("frame top", h.rclFrame.top, (long)(20 * y));
    check("device", h.szlDevice.cx == GetDeviceCaps(s, HORZRES) && h.szlDevice.cy == GetDeviceCaps(s, VERTRES));
    check("millimetres",
          h.szlMillimeters.cx == GetDeviceCaps(s, HORZSIZE) && h.szlMillimeters.cy == GetDeviceCaps(s, VERTSIZE));
    check("bytes", h.nBytes == GetEnhMetaFileBits(m, 0, NULL) && h.nBytes % 4 == 0);
    printf("description %lu, handles %u, palette %lu, OpenGL %lu\n", h.nDescription, h.nHandles, h.nPalEntries,
           h.bOpenGL);
    WCHAR w[40];
    char a[40];
    printf("size %u, ", GetEnhMetaFileDescriptionW(m, 0, NULL));
    printf("wide %u ", GetEnhMetaFileDescriptionW(m, 40, w));
    printf("%d, ", !memcmp(w, about, sizeof about));
    printf("narrow %u ", GetEnhMetaFileDescriptionA(m, 40, a));
    printf("%s, %s\n", a, a + strlen(a) + 1);
    DeleteEnhMetaFile(m);

    RECT frame = {100, 200, 5100, 4200};
    m = picture(s, NULL, &frame, NULL);
    GetEnhMetaFileHeader(m, sizeof h, &h);
    printf("frame %ld %ld %ld %ld, ", h.rclFrame.left, h.rclFrame.top, h.rclFrame.right, h.rclFrame.bottom);
    printf("no description %u\n", GetEnhMetaFileDescriptionW(m, 40, w));
    memset(&h, 0xCC, sizeof h);
    check("the header's first part", GetEnhMetaFileHeader(m, 88, &h) != 0 && h.dSignature == ENHMETA_SIGNATURE);
    check("and no more than that", h.cbPixelFormat == 0xCCCCCCCC);
    printf("pixel format %u\n", GetEnhMetaFilePixelFormat(m, 0, NULL));
    DeleteEnhMetaFile(m);
    ReleaseDC(NULL, s);
}

static void palettes(void) {
    struct {
        WORD version, count;
        PALETTEENTRY e[3];
    } lp = {0x300, 3, {{1, 2, 3, 0}, {40, 50, 60, 0}, {255, 0, 7, 0}}};
    HPALETTE p = CreatePalette((LOGPALETTE *)&lp);
    HDC dc = CreateEnhMetaFileA(NULL, NULL, NULL, NULL);
    HPALETTE was = SelectPalette(dc, p, FALSE);
    RealizePalette(dc);
    SelectPalette(dc, was, FALSE);
    HENHMETAFILE m = CloseEnhMetaFile(dc);
    PALETTEENTRY e[8];
    printf("palette %u ", GetEnhMetaFilePaletteEntries(m, 0, NULL));
    UINT n = GetEnhMetaFilePaletteEntries(m, 8, e);
    printf("%u:", n);
    for (UINT i = 0; i < n && i < 8; i++)
        printf(" %d,%d,%d", e[i].peRed, e[i].peGreen, e[i].peBlue);
    printf("\n");
    DeleteEnhMetaFile(m);
    DeleteObject(p);
}

static void files(void) {
    DeleteFileW(L"p11.emf");
    DeleteFileW(L"p11b.emf");
    DeleteFileW(L"p11.wmf");
    DeleteFileW(L"p11b.wmf");
    HENHMETAFILE m = picture(NULL, L"p11.emf", NULL, about);
    check("a metafile on disk", m != NULL);
    HENHMETAFILE r = GetEnhMetaFileA("p11.emf"), c = CopyEnhMetaFileW(m, L"p11b.emf");
    check("read again", r && same(m, r));
    check("copied", c && same(m, c));
    HENHMETAFILE d = CopyEnhMetaFileA(c, NULL), e = GetEnhMetaFileW(L"p11b.emf");
    check("copied to memory", d && same(m, d));
    check("the copy read", e && same(m, e));
    DeleteEnhMetaFile(m);
    DeleteEnhMetaFile(r);
    DeleteEnhMetaFile(c);
    DeleteEnhMetaFile(d);
    DeleteEnhMetaFile(e);
    check("deleted handles leave the file", GetFileAttributesA("p11.emf") != INVALID_FILE_ATTRIBUTES);

    HDC dc = CreateMetaFileA("p11.wmf");
    Rectangle(dc, 1, 2, 3, 4);
    HMETAFILE w = CloseMetaFile(dc), x = GetMetaFileW(L"p11.wmf"), y = CopyMetaFileA(w, "p11b.wmf"),
              z = CopyMetaFileW(w, NULL), q = GetMetaFileA("p11b.wmf");
    HMETAFILE all[] = {w, x, y, z, q};
    BYTE b[5][256];
    UINT n[5];
    for (int i = 0; i < 5; i++)
        n[i] = GetMetaFileBitsEx(all[i], 256, b[i]);
    // The header, RECTANGLE and EOF.
    printf("Windows metafiles %u %u %u %u %u\n", n[0], n[1], n[2], n[3], n[4]);
    for (int i = 1; i < 5; i++)
        check("the same bytes", n[i] && !memcmp(b[0], b[i], n[0]));
    METAHEADER *h = (METAHEADER *)b[0];
    printf("type %u, header %u, version %x, size %lu, objects %u, largest %lu\n", h->mtType, h->mtHeaderSize,
           h->mtVersion, h->mtSize, h->mtNoObjects, h->mtMaxRecord);
    for (int i = 0; i < 5; i++)
        check("deleted", DeleteMetaFile(all[i]));
    for (const char *const *f = (const char *[]){"p11.emf", "p11b.emf", "p11.wmf", "p11b.wmf", NULL}; *f; f++)
        check("removed", DeleteFileA(*f));
}

static void errors(void) {
    CALL(DeleteEnhMetaFile(NULL) != 0);
    CALL(GetEnhMetaFileW(L"p11-none.emf") != NULL);
    CALL(GetMetaFileW(L"p11-none.wmf") != NULL);
    CALL(CreateEnhMetaFileW(NULL, L"p11-none\\a.emf", NULL, NULL) != NULL);
    CALL(CreateMetaFileW(L"p11-none\\a.wmf") != NULL);
    CALL(CloseEnhMetaFile(NULL) != NULL);
    CALL(CloseMetaFile(NULL) != NULL);
    HENHMETAFILE m = picture(NULL, NULL, NULL, NULL);
    BYTE b[64];
    CALL(GetEnhMetaFileBits(m, 8, b));
    CALL(PlayEnhMetaFile(NULL, m, &(RECT){0, 0, 10, 10}));
    CALL(DeleteEnhMetaFile(m));
    CALL(DeleteEnhMetaFile(m) != 0);
    CALL(GetEnhMetaFileBits(m, 0, NULL));
    // One format's functions do not know the other's handles.
    HDC dc = CreateMetaFileW(NULL);
    CALL(CloseEnhMetaFile(dc) != NULL);
    HMETAFILE w = CloseMetaFile(dc);
    CALL(w != NULL);
    CALL(DeleteEnhMetaFile((HENHMETAFILE)w) != 0);
    CALL(DeleteMetaFile(w));
    // Learn's list of what a Windows metafile's DC does not take.
    dc = CreateMetaFileW(NULL);
    printf("path %d, curve %d, mode %d\n", BeginPath(dc), PolyBezier(dc, (POINT[4]){{0}}, 4),
           SetGraphicsMode(dc, GM_ADVANCED));
    DeleteMetaFile(CloseMetaFile(dc));
}

int main(void) {
    headers();
    palettes();
    files();
    errors();
    return fails;
}
