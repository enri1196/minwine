// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): Windows metafiles. What is recorded with the calls Learn
// lists for them, played, is what the same calls draw; also through the bits,
// through SetWinMetaFileBits into an enhanced metafile, and back. On Windows
// (run 52106714478) all of it is so but for the enhanced ones, which lie or are
// scaled otherwise, the colour of a brush by a palette's index once the palette
// has changed, and a blend, which is worse there than "nearly the same". What
// Windows does with these is open, and minwine keeps to what was drawn (D1418).
#include "m11_b_p11_scenes.h"

static HMETAFILE record(void (*draw)(HDC)) {
    HDC dc = CreateMetaFileW(NULL);
    draw(dc);
    return CloseMetaFile(dc);
}

static HMETAFILE again(HMETAFILE m) {
    static BYTE b[65536];
    UINT n = GetMetaFileBitsEx(m, 0, NULL);
    if (!n || n > sizeof b || GetMetaFileBitsEx(m, n, b) != n)
        return NULL;
    return SetMetaFileBitsEx(n, b);
}

static HENHMETAFILE enhanced(HMETAFILE m, METAFILEPICT *pict) {
    static BYTE b[65536];
    UINT n = GetMetaFileBitsEx(m, sizeof b, b);
    return n ? SetWinMetaFileBits(n, b, NULL, pict) : NULL;
}

static void result(const char *what, const Canvas *a, const Canvas *b, int all) {
    int off = differ(a, b);
    if (off) {
        printf(", %s: %d pixels differ", what, off);
        fails++;
        if (all)
            compare(a, b);
    } else {
        printf(", %s: the same", what);
    }
}

/// An enhanced metafile as a Windows metafile in `mode`, without the enhanced
/// one in it, so that SetWinMetaFileBits and the player have the records.
static HMETAFILE windows(HENHMETAFILE e, int mode, HDC dc) {
    static BYTE b[262144];
    UINT need = GetWinMetaFileBits(e, 0, NULL, mode, dc);
    UINT n = GetWinMetaFileBits(e, sizeof b, b, mode, dc);
    return n && n == need ? SetMetaFileBitsEx(n, b) : NULL;
}

int main(int argc, char **argv) {
    RECT all = screen_rect();
    HDC screen = GetDC(NULL);
    METAFILEPICT text = {MM_TEXT, all.right, all.bottom, NULL};
    for (size_t i = 0; i < SCENES; i++) {
        Canvas a = canvas();
        scenes[i].draw(a.dc);
        printf("%s", scenes[i].name);
        if (i < WMF_SCENES) {
            Canvas b = canvas(), c = canvas(), d = canvas();
            HMETAFILE m = record(scenes[i].draw), n = again(m);
            HENHMETAFILE e = enhanced(m, &text);
            PlayMetaFile(b.dc, m);
            result("played", &a, &b, argc > 1);
            PlayMetaFile(c.dc, n);
            result("from its bits", &a, &c, argc > 1);
            PlayEnhMetaFile(d.dc, e, &all);
            result("enhanced", &a, &d, argc > 1);
            DeleteEnhMetaFile(e);
            DeleteMetaFile(n);
            DeleteMetaFile(m);
            drop(&b);
            drop(&c);
            drop(&d);
        }
        Canvas f = canvas(), g = canvas();
        RECT frame = screen_frame();
        HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
        scenes[i].draw(dc);
        HENHMETAFILE e = CloseEnhMetaFile(dc);
        HMETAFILE m = windows(e, MM_TEXT, screen), n = windows(e, MM_ANISOTROPIC, screen);
        PlayMetaFile(f.dc, m);
        // A Windows metafile has no blending (an eighth of that scene blends),
        // and its lines after a transform are not quite at the same pixels.
        int off = differ(&a, &f), ok = off * 7 < W * H;
        printf(", converted: %s", !off ? "the same" : ok ? "nearly the same" : "FAILED");
        fails += !ok;
        if (off && argc > 1) {
            fprintf(stderr, "%d\n", off);
            compare(&a, &f);
        }
        SetMapMode(g.dc, MM_ANISOTROPIC);
        SetViewportExtEx(g.dc, all.right, all.bottom, NULL);
        PlayMetaFile(g.dc, n);
        off = differ(&f, &g);
        printf(", scalable: %s\n", off ? "FAILED" : "as in pixels");
        fails += off != 0;
        if (off && argc > 1)
            compare(&f, &g);
        DeleteMetaFile(m);
        DeleteMetaFile(n);
        DeleteEnhMetaFile(e);
        drop(&f);
        drop(&g);
        drop(&a);
    }
    ReleaseDC(NULL, screen);
    return fails;
}
