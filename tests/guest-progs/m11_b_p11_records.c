// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): enumeration. The procedure gets each record with the
// handle table; playing every one of them is playing the metafile; and records
// that were tampered with neither crash the process nor stop the others.
#include "m11_b_p11_scenes.h"

typedef struct {
    int count, stop, play, tables, dc, last;
    HDC want;
} Seen;

static int CALLBACK each(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM data) {
    Seen *s = (Seen *)data;
    s->count++;
    s->tables += t != NULL && n > 0;
    s->dc += dc == s->want;
    s->last = r->iType;
    if (s->play && !PlayEnhMetaFileRecord(dc, t, r, n))
        printf("record %lu was not played\n", r->iType);
    return s->count != s->stop;
}

static int CALLBACK list(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM data) {
    (void)dc;
    (void)data;
    printf(" %lu(%lu)", r->iType, r->nSize);
    if (r->iType == EMR_CREATEBRUSHINDIRECT)
        printf("[%lu of %d, table %s]", r->dParm[0], n, t->objectHandle[r->dParm[0]] ? "used" : "free");
    return 1;
}

static int CALLBACK old(HDC dc, HANDLETABLE *t, METARECORD *r, int n, LPARAM data) {
    Seen *s = (Seen *)data;
    s->count++;
    s->dc += dc == s->want;
    if (s->play)
        PlayMetaFileRecord(dc, t, r, n);
    else
        printf(" %04x(%lu)", r->rdFunction, r->rdSize);
    return s->count != s->stop;
}

static HENHMETAFILE record(void (*draw)(HDC)) {
    RECT frame = screen_frame();
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
    draw(dc);
    return CloseEnhMetaFile(dc);
}

static void small(HDC dc) {
    HBRUSH b = CreateSolidBrush(RGB(9, 8, 7));
    HGDIOBJ was = SelectObject(dc, b);
    Rectangle(dc, 1, 2, 30, 40);
    SelectObject(dc, was);
    DeleteObject(b);
}

static void kinds(void) {
    HENHMETAFILE m = record(small);
    ENHMETAHEADER h;
    GetEnhMetaFileHeader(m, sizeof h, &h);
    // Without a DC and without a rectangle.
    Seen s = {0};
    check("without a DC", EnumEnhMetaFile(NULL, m, each, &s, NULL));
    check("all records", s.count == (int)h.nRecords && s.tables == s.count && s.dc == s.count && s.last == EMR_EOF);
    s = (Seen){.stop = 2};
    check("stopped", !EnumEnhMetaFile(NULL, m, each, &s, NULL) && s.count == 2);
    // The header's size is its writer's matter.
    printf("records from the second:");
    EnumEnhMetaFile(NULL, m, list, NULL, NULL);
    printf("\n");
    SetLastError(0);
    Canvas c = canvas();
    s = (Seen){.want = c.dc};
    check("no rectangle", !EnumEnhMetaFile(c.dc, m, each, &s, NULL));
    drop(&c);
    DeleteEnhMetaFile(m);

    HDC dc = CreateMetaFileW(NULL);
    small(dc);
    HMETAFILE w = CloseMetaFile(dc);
    printf("Windows records:");
    s = (Seen){0};
    EnumMetaFile(NULL, w, old, (LPARAM)&s);
    printf("\n");
    DeleteMetaFile(w);
}

static void played(void) {
    RECT all = screen_rect();
    for (size_t i = 0; i < SCENES; i++) {
        Canvas a = canvas(), b = canvas();
        HENHMETAFILE m = record(scenes[i].draw);
        Seen s = {.play = 1, .want = b.dc};
        scenes[i].draw(a.dc);
        BOOL ok = EnumEnhMetaFile(b.dc, m, each, &s, &all);
        int same = !differ(&a, &b);
        DeleteEnhMetaFile(m);
        if (i < WMF_SCENES) {
            Canvas c = canvas();
            HDC dc = CreateMetaFileW(NULL);
            scenes[i].draw(dc);
            HMETAFILE w = CloseMetaFile(dc);
            s = (Seen){.play = 1, .want = c.dc};
            ok &= EnumMetaFile(c.dc, w, old, (LPARAM)&s);
            same += 2 * !differ(&a, &c);
            DeleteMetaFile(w);
            drop(&c);
        } else {
            same += 2;
        }
        printf("%s by records: %d, %s\n", scenes[i].name, ok, same == 3 ? "the same" : "FAILED");
        fails += same != 3;
        drop(&a);
        drop(&b);
    }
}

static int CALLBACK comment(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM data) {
    (void)dc;
    (void)t;
    (void)n;
    if (r->iType == EMR_GDICOMMENT && r->dParm[0] == 6)
        *(int *)data += !memcmp(&r->dParm[1], "minwin", 6);
    return 1;
}

static void comments(void) {
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    check("a comment", GdiComment(dc, 6, (const BYTE *)"minwin"));
    HENHMETAFILE m = CloseEnhMetaFile(dc);
    int n = 0;
    EnumEnhMetaFile(NULL, m, comment, &n, NULL);
    check("is in the metafile", n == 1);
    dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    PlayEnhMetaFile(dc, m, &(RECT){0, 0, 10, 10});
    HENHMETAFILE o = CloseEnhMetaFile(dc);
    n = 0;
    EnumEnhMetaFile(NULL, o, comment, &n, NULL);
    printf("and in one it is played into: %d\n", n);
    DeleteEnhMetaFile(m);
    DeleteEnhMetaFile(o);
    dc = CreateCompatibleDC(NULL);
    check("on no metafile", !GdiComment(dc, 6, (const BYTE *)"minwin"));
    DeleteDC(dc);
}

/// Each DWORD of each record in turn replaced: whatever is still a metafile is
/// played and enumerated.
static void damaged(void) {
    static BYTE good[65536], bad[65536];
    static const DWORD values[] = {0, 1, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, 0x10000, 100};
    RECT all = {0, 0, W, H};
    int tried = 0;
    for (size_t i = 0; i < SCENES; i++) {
        HENHMETAFILE m = record(scenes[i].draw);
        UINT n = GetEnhMetaFileBits(m, sizeof good, good);
        DeleteEnhMetaFile(m);
        Canvas c = canvas();
        for (UINT at = 0, k = 0; at + 4 <= n && at < 2600; at += 4, k++) {
            memcpy(bad, good, n);
            memcpy(bad + at, &values[k % 7], 4);
            m = SetEnhMetaFileBits(n, bad);
            if (m) {
                Seen s = {.want = NULL};
                PlayEnhMetaFile(c.dc, m, &all);
                EnumEnhMetaFile(NULL, m, each, &s, NULL);
                DeleteEnhMetaFile(m);
            }
            tried++;
        }
        if (i < WMF_SCENES) {
            HDC dc = CreateMetaFileW(NULL);
            scenes[i].draw(dc);
            HMETAFILE w = CloseMetaFile(dc);
            n = GetMetaFileBitsEx(w, sizeof good, good);
            DeleteMetaFile(w);
            for (UINT at = 0, k = 0; at + 4 <= n && at < 1200; at += 2, k++) {
                memcpy(bad, good, n);
                memcpy(bad + at, &values[k % 7], k % 2 ? 2 : 4);
                w = SetMetaFileBitsEx(n, bad);
                if (w) {
                    PlayMetaFile(c.dc, w);
                    DeleteMetaFile(w);
                }
                HENHMETAFILE e = SetWinMetaFileBits(n, bad, NULL, NULL);
                if (e)
                    DeleteEnhMetaFile(e);
                tried++;
            }
        }
        drop(&c);
    }
    check("damaged metafiles", tried > 5000);
    HENHMETAFILE m = record(small);
    UINT n = GetEnhMetaFileBits(m, sizeof good, good);
    DeleteEnhMetaFile(m);
    int cut = 0;
    for (UINT k = 0; k < n; k++)
        cut += SetEnhMetaFileBits(k, good) != NULL;
    check("cut short", cut == 0);
}

int main(void) {
    kinds();
    played();
    comments();
    damaged();
    return fails;
}
