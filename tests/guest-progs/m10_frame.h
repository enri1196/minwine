// M10 slice 4 (D762): what the Direct3D triangle programs share: the frame
// they expect and the comparison of a frame read back with it, and a plain
// top-level window for the windowed runs.
//
// The triangle has a red, a green and a blue corner, at (W/4, 3H/4),
// (W/2, H/4) and (3W/4, 3H/4) in pixels, clockwise on the screen, over a
// dark blue clear colour. A pixel is sampled at (x + off, y + off): off is
// 0.5 for Direct3D 10 and 11 (pixel centres) and 0 for Direct3D 9 (its
// integer pixel centres). Its expected colour is the corners' colours
// weighted by its barycentric coordinates; pixels within EDGE of an edge are
// not compared (coverage and rounding there are the rasterizer's).
#ifndef M10_FRAME_H
#define M10_FRAME_H

#include <stdint.h>
#include <stdio.h>
#include <windows.h>

#define FRAME_EDGE 0.04
#define FRAME_TOLERANCE 3

static const float frame_clear[4] = {0.0f, 0.0f, 0.25f, 1.0f};
static const float frame_corner_rgb[3][3] = {{1, 0, 0}, {0, 1, 0}, {0, 0, 1}};

// Corner i of the triangle, in pixels.
static void frame_corner(int w, int h, int i, double *x, double *y) {
    static const double fx[3] = {0.25, 0.5, 0.75}, fy[3] = {0.75, 0.25, 0.75};
    *x = fx[i] * w;
    *y = fy[i] * h;
}

static int frame_byte(double v) {
    int b = (int)(v * 255.0 + 0.5);
    return b < 0 ? 0 : b > 255 ? 255 : b;
}

// The expected R, G, B of pixel (x, y); 0 when it is too near an edge to
// compare.
static int frame_expect(int w, int h, double off, int x, int y, int rgb[3]) {
    double px[3], py[3];
    for (int i = 0; i < 3; i++)
        frame_corner(w, h, i, &px[i], &py[i]);
    double sx = x + off, sy = y + off;
    double area = (px[1] - px[0]) * (py[2] - py[0]) - (px[2] - px[0]) * (py[1] - py[0]);
    double l0 = ((px[1] - sx) * (py[2] - sy) - (px[2] - sx) * (py[1] - sy)) / area;
    double l1 = ((px[2] - sx) * (py[0] - sy) - (px[0] - sx) * (py[2] - sy)) / area;
    double l2 = 1.0 - l0 - l1;
    double lo = l0 < l1 ? (l0 < l2 ? l0 : l2) : (l1 < l2 ? l1 : l2);
    if (lo > FRAME_EDGE) {
        for (int c = 0; c < 3; c++)
            rgb[c] = frame_byte(l0 * frame_corner_rgb[0][c] + l1 * frame_corner_rgb[1][c] + l2 * frame_corner_rgb[2][c]);
        return 1;
    }
    if (lo < -FRAME_EDGE) {
        for (int c = 0; c < 3; c++)
            rgb[c] = frame_byte(frame_clear[c]);
        return 1;
    }
    return 0;
}

// Compare a frame of 32-bit pixels at `bits` (`pitch` bytes a row), the
// byte of red at `r`, green at `g`, blue at `b`. Prints a FAIL line (the
// first few differences) under `what` and returns the failures (0 or 1).
static int frame_check(const char *what, const uint8_t *bits, int pitch, int w, int h, double off, int r, int g,
                       int b) {
    int compared = 0, wrong = 0, shown = 0, inside = 0;
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            int want[3];
            if (!frame_expect(w, h, off, x, y, want))
                continue;
            compared++;
            const uint8_t *p = bits + (size_t)y * pitch + 4 * x;
            int got[3] = {p[r], p[g], p[b]};
            if (want[2] != frame_byte(frame_clear[2]) || want[0] || want[1])
                inside++;
            int bad = 0;
            for (int c = 0; c < 3; c++)
                if (got[c] - want[c] > FRAME_TOLERANCE || want[c] - got[c] > FRAME_TOLERANCE)
                    bad = 1;
            if (bad) {
                wrong++;
                if (shown++ < 4)
                    printf("FAIL %s: pixel (%d,%d) is %d,%d,%d, expected %d,%d,%d\n", what, x, y, got[0], got[1],
                           got[2], want[0], want[1], want[2]);
            }
        }
    }
    if (wrong) {
        printf("FAIL %s: %d of %d pixels differ\n", what, wrong, compared);
        return 1;
    }
    printf("check %s: %d pixels as expected (%d inside the triangle)\n", what, compared, inside);
    return 0;
}

static LRESULT CALLBACK frame_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    return DefWindowProcW(hwnd, msg, wp, lp);
}

// A visible top-level window with a client area of w x h, or NULL.
static HWND frame_window(const wchar_t *title, int w, int h) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = frame_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m10_frame";
    RegisterClassW(&wc);
    RECT rc = {0, 0, w, h};
    AdjustWindowRect(&rc, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowExW(0, L"m10_frame", title, WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT,
                                rc.right - rc.left, rc.bottom - rc.top, NULL, NULL, wc.hInstance, NULL);
    return hwnd;
}

static void frame_pump(void) {
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

#endif
