// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310): paths and curves on an off-screen DIB: the points
// GetPath gives, and what stroking and filling a path draws. The last errors
// differ between Windows, WoW64 and Wine 11.23: m11_b_p10_checks has them.
#include "m11_b_p10.h"

/// One call's value alone.
#define VALUE(e) printf("%s = %lld\n", #e, (long long)(e))

static void path(const char *name) {
    static POINT p[400];
    static BYTE t[400];
    int n = GetPath(dc, p, t, 400);
    printf("%s: %d", name, n);
    for (int i = 0; i < n && i < 40; i++)
        printf(" %c%s%ld,%ld", t[i] == PT_MOVETO ? 'M' : (t[i] & ~1) == PT_LINETO ? 'L' : (t[i] & ~1) == PT_BEZIERTO ? 'B' : '?',
               t[i] & PT_CLOSEFIGURE && t[i] != PT_MOVETO ? "*" : "", p[i].x, p[i].y);
    printf("\n");
}

static void errors(void) {
    VALUE(EndPath(dc));
    VALUE(CloseFigure(dc));
    VALUE(StrokePath(dc));
    VALUE(FillPath(dc));
    VALUE(StrokeAndFillPath(dc));
    VALUE(FlattenPath(dc));
    VALUE(WidenPath(dc));
    VALUE(PathToRegion(dc) != NULL);
    VALUE(SelectClipPath(dc, RGN_COPY));
    VALUE(GetPath(dc, NULL, NULL, 0));
    CALL(AbortPath(dc));
    CALL(BeginPath(NULL));
    CALL(EndPath(NULL));
    CALL(AbortPath(NULL));
    CALL(BeginPath(dc));
    VALUE(GetPath(dc, NULL, NULL, 0));
    VALUE(StrokePath(dc));
    CALL(BeginPath(dc));
    VALUE(EndPath(dc));
    VALUE(GetPath(dc, NULL, NULL, 0));
    VALUE(EndPath(dc));
    CALL(AbortPath(dc));
    VALUE(GetPath(dc, NULL, NULL, 0));
}

static void figures(void) {
    POINT line[] = {{1, 1}, {5, 1}, {5, 5}}, curve[] = {{8, 8}, {9, 4}, {12, 4}, {13, 8}};
    POINT polys[] = {{0, 0}, {3, 0}, {3, 3}, {6, 6}, {9, 6}, {9, 9}};
    INT counts[] = {3, 3};
    POINT p;
    BeginPath(dc);
    MoveToEx(dc, 1, 2, NULL);
    LineTo(dc, 5, 2);
    LineTo(dc, 5, 6);
    CloseFigure(dc);
    LineTo(dc, 9, 9);
    MoveToEx(dc, 3, 3, NULL);
    MoveToEx(dc, 4, 4, NULL);
    LineTo(dc, 4, 8);
    EndPath(dc);
    path("lines");
    BeginPath(dc);
    MoveToEx(dc, 0, 0, NULL);
    CALL(Polyline(dc, line, 3));
    CALL(PolylineTo(dc, line, 3));
    CALL(PolyBezierTo(dc, curve + 1, 3));
    CALL(PolyBezier(dc, curve, 4));
    CALL(Polygon(dc, line, 3));
    EndPath(dc);
    path("polylines and curves");
    GetCurrentPositionEx(dc, &p);
    printf("position %ld,%ld\n", p.x, p.y);
    BeginPath(dc);
    CALL(PolyPolygon(dc, polys, counts, 2));
    CALL(PolyPolyline(dc, polys, (DWORD *)counts, 2));
    Rectangle(dc, 2, 3, 12, 9);
    EndPath(dc);
    path("many and a rectangle");
    VALUE(PolyBezier(dc, curve, 3));
    VALUE(PolyBezierTo(dc, curve, 4));
    BYTE types[] = {PT_MOVETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE};
    MoveToEx(dc, 0, 0, NULL);
    BeginPath(dc);
    CALL(PolyDraw(dc, line, types, 3));
    EndPath(dc);
    path("PolyDraw");
    types[0] = 9;
    VALUE(PolyDraw(dc, line, types, 3));
    POINT got;
    BYTE kind;
    VALUE(GetPath(dc, &got, &kind, 1));
    VALUE(GetPath(dc, NULL, NULL, 0));
}

/// Whether the pixels are those of the cubic through `c`: each within a
/// pixel of it, and one within a pixel of each of its points.
static BOOL is_curve(const POINT *c) {
    static BOOL near_it[H][W];
    BOOL whole = TRUE;
    memset(near_it, 0, sizeof near_it);
    for (int k = 0; k <= 1000; k++) {
        double t = k / 1000.0, u = 1 - t, a = u * u * u, b = 3 * u * u * t, d = 3 * u * t * t, e = t * t * t;
        double px = a * c[0].x + b * c[1].x + d * c[2].x + e * c[3].x;
        double py = a * c[0].y + b * c[1].y + d * c[2].y + e * c[3].y;
        BOOL drawn = FALSE;
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++)
                if ((x - px) * (x - px) + (y - py) * (y - py) <= 1.0) {
                    near_it[y][x] = TRUE;
                    drawn |= at(x, y);
                }
        whole &= drawn;
    }
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            whole &= !at(x, y) || near_it[y][x];
    return whole;
}

/// A path between BeginPath and EndPath with nothing in it.
static void empty(void) {
    RECT b;
    IntersectClipRect(dc, 3, 3, 9, 9);
    BeginPath(dc);
    EndPath(dc);
    VALUE(PathToRegion(dc) != NULL);
    VALUE(GetPath(dc, NULL, NULL, 0));
    BeginPath(dc);
    EndPath(dc);
    VALUE(SelectClipPath(dc, RGN_COPY));
    VALUE(GetPath(dc, NULL, NULL, 0));
    CALL(GetClipBox(dc, &b));
    printf("clip box %ld,%ld,%ld,%ld\n", b.left, b.top, b.right, b.bottom);
    BeginPath(dc);
    EndPath(dc);
    VALUE(StrokeAndFillPath(dc));
    SelectClipRgn(dc, NULL);
}

static void directions(void) {
    printf("counterclockwise: quarters %d\n", quarters(4, 4, 20, 20));
    SetArcDirection(dc, AD_CLOCKWISE);
    printf("clockwise: quarters %d\n", quarters(4, 4, 20, 20));
    SetArcDirection(dc, AD_COUNTERCLOCKWISE);
}

static void draw(void) {
    HGDIOBJ brush = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    clear();
    BeginPath(dc);
    MoveToEx(dc, 2, 2, NULL);
    LineTo(dc, 14, 2);
    LineTo(dc, 14, 10);
    LineTo(dc, 2, 10);
    EndPath(dc);
    printf("while a path is open nothing is drawn: %d\n", dark());
    VALUE(StrokePath(dc));
    show("StrokePath");
    VALUE(StrokePath(dc));
    clear();
    BeginPath(dc);
    Rectangle(dc, 2, 2, 12, 8);
    EndPath(dc);
    VALUE(FillPath(dc));
    show("FillPath");
    clear();
    BeginPath(dc);
    Rectangle(dc, 2, 2, 12, 8);
    EndPath(dc);
    VALUE(StrokeAndFillPath(dc));
    show("StrokeAndFillPath");
    BeginPath(dc);
    MoveToEx(dc, 2, 2, NULL);
    LineTo(dc, 10, 2);
    LineTo(dc, 10, 10);
    LineTo(dc, 2, 10);
    EndPath(dc);
    HRGN r = PathToRegion(dc);
    region("PathToRegion", r);
    DeleteObject(r);
    VALUE(GetPath(dc, NULL, NULL, 0));
    BeginPath(dc);
    Rectangle(dc, 4, 4, 9, 9);
    EndPath(dc);
    VALUE(SelectClipPath(dc, RGN_COPY));
    RECT b;
    CALL(GetClipBox(dc, &b));
    printf("clip box %ld,%ld,%ld,%ld\n", b.left, b.top, b.right, b.bottom);
    SelectClipRgn(dc, NULL);
    clear();
    POINT curve[] = {{1, 20}, {1, 2}, {22, 2}, {22, 20}};
    CALL(PolyBezier(dc, curve, 4));
    printf("it is the curve: %d\n", is_curve(curve));
    clear();
    Polyline(dc, curve, 4);
    printf("the lines through its control points are: %d\n", is_curve(curve));
    clear();
    MoveToEx(dc, 0, 12, NULL);
    CALL(ArcTo(dc, 4, 4, 20, 20, 0, 12, 12, 0));
    POINT p;
    GetCurrentPositionEx(dc, &p);
    printf("ArcTo ends near %d,%d\n", p.x >= 11 && p.x <= 12, p.y >= 19 || p.y <= 4);
    MoveToEx(dc, 12, 12, NULL);
    clear();
    CALL(AngleArc(dc, 12, 12, 8, 0, 90));
    GetCurrentPositionEx(dc, &p);
    printf("AngleArc ends at %ld,%ld; arc %d, other side %d\n", p.x, p.y, at(17, 6) || at(18, 7), at(6, 6));
    SelectObject(dc, brush);
}

static void state(void) {
    float f = -1;
    CALL(GetArcDirection(dc));
    CALL(SetArcDirection(dc, AD_CLOCKWISE));
    CALL(GetArcDirection(dc));
    VALUE(SetArcDirection(dc, 3));
    CALL(SetArcDirection(dc, AD_COUNTERCLOCKWISE));
    VALUE(GetArcDirection(NULL));
    CALL(GetMiterLimit(dc, &f));
    printf("miter limit %d\n", (int)f);
    CALL(SetMiterLimit(dc, 2.5f, &f));
    printf("the one before %d\n", (int)f);
    CALL(GetMiterLimit(dc, &f));
    printf("miter limit in tenths %d\n", (int)(f * 10));
    CALL(SetMiterLimit(dc, 10, NULL));
}

int main(void) {
    start();
    errors();
    figures();
    draw();
    empty();
    directions();
    state();
    return fails;
}
