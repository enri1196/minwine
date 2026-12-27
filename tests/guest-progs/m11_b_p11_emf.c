// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): what is drawn on an enhanced metafile's DC, played, is
// what the same calls draw on the target. On Windows (run 52106714478) that is
// so but for shapes (8 pixels), arcs (29), curves (40) and mapping modes (58):
// there a played line or arc is not quite the one that was drawn, and minwine
// keeps to what was drawn (D1418).
#include "m11_b_p11_scenes.h"

static HENHMETAFILE record(void (*draw)(HDC)) {
    RECT frame = screen_frame();
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
    draw(dc);
    return CloseEnhMetaFile(dc);
}

int main(int argc, char **argv) {
    RECT all = screen_rect();
    for (size_t i = 0; i < SCENES; i++) {
        Canvas a = canvas(), b = canvas();
        scenes[i].draw(a.dc);
        HENHMETAFILE m = record(scenes[i].draw);
        BOOL played = PlayEnhMetaFile(b.dc, m, &all);
        int off = differ(&a, &b);
        printf("%s: recorded %d, played %d, draws %d, ", scenes[i].name, m != NULL, played, drawn(&a) != 0);
        if (off) {
            printf("%d pixels differ\n", off);
            fails++;
            if (argc > 1)
                compare(&a, &b);
        } else {
            printf("the same\n");
        }
        DeleteEnhMetaFile(m);
        drop(&a);
        drop(&b);
    }
    return fails;
}
