// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310): region objects and a DC's clip, meta and system
// regions: values, errors and rectangles. IntersectClipRect's value, which
// Wine 11.23 gives otherwise than Windows, is in m11_b_p10_checks (D1404).
#include "m11_b_p10.h"

static void create(void) {
    POINT tri[] = {{2, 2}, {12, 2}, {2, 12}};
    POINT star[] = {{10, 0}, {16, 18}, {0, 7}, {20, 7}, {4, 18}};
    POINT two[] = {{0, 0}, {10, 0}, {10, 10}, {0, 10}, {3, 3}, {7, 3}, {7, 7}, {3, 7}};
    INT counts[] = {4, 4};
    RECT rc = {1, 2, 9, 8};
    HRGN r = CreatePolygonRgn(tri, 3, ALTERNATE);
    region("triangle", r);
    DeleteObject(r);
    r = CreatePolygonRgn(star, 5, WINDING);
    HRGN a = CreatePolygonRgn(star, 5, ALTERNATE);
    printf("star: winding holds its middle %d, alternate %d\n", PtInRegion(r, 10, 10), PtInRegion(a, 10, 10));
    DeleteObject(r);
    DeleteObject(a);
    r = CreatePolyPolygonRgn(two, counts, 2, ALTERNATE);
    region("squares, alternate", r);
    DeleteObject(r);
    r = CreatePolyPolygonRgn(two, counts, 2, WINDING);
    region("squares, winding", r);
    DeleteObject(r);
    r = CreateEllipticRgnIndirect(&rc);
    a = CreateEllipticRgn(1, 2, 9, 8);
    CALL(EqualRgn(r, a));
    RECT b;
    CALL(GetRgnBox(r, &b));
    printf("ellipse holds 5,5 %d, 1,2 %d, 8,7 %d\n", PtInRegion(r, 5, 5), PtInRegion(r, 1, 2), PtInRegion(r, 8, 7));
    DeleteObject(r);
    DeleteObject(a);
}

static void change(void) {
    HRGN r = CreateRectRgn(0, 0, 4, 4), o = CreateRectRgn(2, 3, 12, 9);
    CALL(SetRectRgn(r, 12, 9, 2, 3));
    region("SetRectRgn, corners turned", r);
    CALL(EqualRgn(r, o));
    CALL(OffsetRgn(r, -5, 4));
    region("OffsetRgn", r);
    CALL(EqualRgn(r, o));
    CALL(SetRectRgn(r, 3, 3, 3, 9));
    region("SetRectRgn, empty", r);
    CALL(OffsetRgn(r, 1, 1));
    CALL(EqualRgn(r, r));
    HRGN ring = CreateRectRgn(0, 0, 12, 12);
    CombineRgn(ring, ring, o, RGN_DIFF);
    region("rectangle less another", ring);
    CALL(OffsetRgn(ring, 100, 0));
    region("moved", ring);
    RECT in = {105, 4, 107, 6}, over = {101, 4, 104, 6}, turned = {104, 6, 101, 4};
    CALL(RectInRegion(ring, &in));
    CALL(RectInRegion(ring, &over));
    CALL(RectInRegion(ring, &turned));
    DeleteObject(r);
    DeleteObject(o);
    DeleteObject(ring);
}

static void data(void) {
    struct {
        RGNDATAHEADER h;
        RECT r[3];
    } d = {{sizeof(RGNDATAHEADER), RDH_RECTANGLES, 3, 0, {0, 0, 20, 20}}, {{0, 0, 4, 4}, {10, 0, 14, 4}, {0, 4, 4, 8}}};
    HRGN r = ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d);
    region("ExtCreateRegion", r);
    DeleteObject(r);
    XFORM x = {2, 0, 0, 3, 1, -1};
    r = ExtCreateRegion(&x, sizeof d, (RGNDATA *)&d);
    region("ExtCreateRegion, scaled", r);
    BYTE small[40];
    memset(small, 0x5A, sizeof small);
    CALL(GetRegionData(r, 0, NULL));
    printf("GetRegionData into too little = %lu, buffer kept %d\n", GetRegionData(r, sizeof small, (RGNDATA *)small),
           small[0] == 0x5A);
    DeleteObject(r);
    d.h.nCount = 0;
    r = ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d);
    region("ExtCreateRegion of nothing", r);
    DeleteObject(r);
}

static void clip(void) {
    HRGN r = CreateRectRgn(0, 0, 0, 0);
    CALL(GetRandomRgn(dc, r, 1));
    CALL(GetRandomRgn(dc, r, 2));
    CALL(GetRandomRgn(dc, r, 3));
    CALL(GetRandomRgn(dc, r, 4));
    region("a memory DC's system region", r);
    CALL(GetMetaRgn(dc, r));
    IntersectClipRect(dc, 2, 2, 10, 10);
    CALL(OffsetClipRgn(dc, 3, -1));
    CALL(GetRandomRgn(dc, r, 1));
    region("clip", r);
    CALL(SetMetaRgn(dc));
    CALL(GetClipRgn(dc, r));
    CALL(GetMetaRgn(dc, r));
    region("meta", r);
    clear();
    PatBlt(dc, 0, 0, W, H, BLACKNESS);
    printf("pixels in the metaregion %d\n", dark());
    IntersectClipRect(dc, 0, 0, 8, 5);
    clear();
    CALL(GetRandomRgn(dc, r, 1));
    region("clip in the metaregion", r);
    CALL(GetRandomRgn(dc, r, 3));
    region("both", r);
    RECT b;
    CALL(GetClipBox(dc, &b));
    printf("clip box %ld,%ld,%ld,%ld\n", b.left, b.top, b.right, b.bottom);
    CALL(SetMetaRgn(dc));
    CALL(GetMetaRgn(dc, r));
    region("meta again", r);
    CALL(SaveDC(dc));
    IntersectClipRect(dc, 5, 1, 6, 2);
    CALL(SetMetaRgn(dc));
    CALL(RestoreDC(dc, -1));
    CALL(GetMetaRgn(dc, r));
    region("meta after RestoreDC", r);
    DeleteObject(r);
    CALL(SetMetaRgn(NULL));
    CALL(OffsetClipRgn(NULL, 0, 0));
}

int main(void) {
    start();
    create();
    change();
    data();
    clip();
    return fails;
}
