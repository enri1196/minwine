// The two test fonts of the gdi_glyph case (tools/gdi/make_test_fonts.py), for
// the font programs of M11, P10 (D1310).
#include "m11_b_p10.h"

#define TAG(a, b, c, d) ((DWORD)(a) | (DWORD)(b) << 8 | (DWORD)(c) << 16 | (DWORD)(d) << 24)

static inline BYTE *load(const char *name, DWORD *size) {
    HANDLE f = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    *size = GetFileSize(f, NULL);
    BYTE *p = HeapAlloc(GetProcessHeap(), 0, *size);
    DWORD n;
    if (!ReadFile(f, p, *size, &n, NULL))
        *size = 0;
    CloseHandle(f);
    return p;
}

static inline HFONT font(const char *face, int weight) {
    LOGFONTW lf = {-16};
    lf.lfWeight = weight;
    lf.lfCharSet = DEFAULT_CHARSET;
    MultiByteToWideChar(CP_ACP, 0, face, -1, lf.lfFaceName, 32);
    return CreateFontIndirectW(&lf);
}

/// Whether the family `face` is realized.
static inline int there(const char *face) {
    char name[64] = "";
    HGDIOBJ was = SelectObject(dc, font(face, 400));
    GetTextFaceA(dc, 64, name);
    DeleteObject(SelectObject(dc, was));
    return !strcmp(name, face);
}
