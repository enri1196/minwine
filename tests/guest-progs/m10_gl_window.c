// level: crt
// link: user32 gdi32
//
// M10, docs/zink-plan.md slice 7: an OpenGL window that changes its size, its
// style and the display mode, through System32's opengl32.dll (Mesa's Zink,
// D1087).
//
//   check W-resize    SetWindowPos to five sizes: once GetClientRect has the
//                     size, the back buffer has it too within ten frames; its
//                     four corners read back in their own colours
//   check W-minimize  frames of a minimized window end; restored, it has its
//                     size and colours again
//   check W-hidden    hidden and shown again, likewise
//   check W-full      a borderless window of the display's size, and back
//   check W-mode      ChangeDisplaySettingsA to another mode, full screen, and
//                     back; an "observe" line when the display has no other mode
//                     or refuses it, as a virtual one may
//   check W-colours   red is red and blue is blue after each change, read as
//                     RGBA and as BGRA (Mesa 26.1.1 swapped them after a mode
//                     change; docs/zink-plan.md section 4)
//   check W-swap      every SwapBuffers succeeded, and no OpenGL error is left
//
// A size is waited for, never a time: a compositor gives it when it likes.
// "Within ten frames" because Mesa learns of a size as messages arrive, one or
// two frames later. Self-checking (D49): "FAIL <what>" for each difference and
// the failure count as the exit code. It needs a Wayland display. Argument
// `set-lavapipe`: Zink on a software Vulkan driver, as m10_gl_zink.c.
#include "m10_gl.h"

static HWND window;
static HDC dc;
static int swaps, swapped;

static void swap(void) {
    swaps++;
    swapped += SwapBuffers(dc) != 0;
}

static void corner(int x, int y, unsigned rgb) {
    gl.scissor(x, y, 8, 8);
    fill(rgb);
}

/// A frame of `cx` by `cy`: is every corner of the back buffer its colour?
static int frame(int cx, int cy) {
    static const unsigned colours[] = {0xff0000, 0x0000ff, 0xff8000, 0x00ff40};
    const int at[4][2] = {{0, 0}, {cx - 8, 0}, {0, cy - 8}, {cx - 8, cy - 8}};
    int right = 1;
    gl.viewport(0, 0, cx, cy);
    gl.disable(GL_SCISSOR_TEST);
    fill(0x303030);
    gl.enable(GL_SCISSOR_TEST);
    for (int i = 0; i < 4; i++)
        corner(at[i][0], at[i][1], colours[i]);
    for (int i = 0; i < 4; i++) {
        // The outermost pixel of each corner.
        int x = at[i][0] ? cx - 1 : 0, y = at[i][1] ? cy - 1 : 0;
        right &= same(pixel(x, y, GL_RGBA), colours[i]) && same(pixel(x, y, GL_BGRA), colours[i]);
    }
    right &= same(pixel(cx / 2, cy / 2, GL_RGBA), 0x303030);
    swap();
    return right;
}

/// Wait for the client size to be `cx` by `cy` (0: any), then draw it.
static void sized(const char *what, int cx, int cy) {
    char text[80];
    RECT r = {0};
    double start = now();
    do {
        pump(5);
        GetClientRect(window, &r);
    } while (cx && (r.right != cx || r.bottom != cy) && now() - start < 5000);
    sprintf(text, "%s the size %d x %d", what, cx, cy);
    if (cx && (r.right != cx || r.bottom != cy)) {
        printf("observe %s: the window is %ld x %ld\n", text, r.right, r.bottom);
        check(text, 0);
        return;
    }
    int n = 1;
    while (n <= 10 && !frame(r.right, r.bottom)) {
        pump(5);
        n++;
    }
    printf("observe %s %ld x %ld: right from frame %d on\n", what, r.right, r.bottom, n);
    sprintf(text, "%s the back buffer", what);
    check(text, n <= 10);
    // And it stays right.
    for (int i = 0; i < 3; i++) {
        pump(5);
        check("W-colours the next frames", frame(r.right, r.bottom));
    }
}

static void place(int cx, int cy, DWORD style) {
    RECT r = {0, 0, cx, cy};
    AdjustWindowRect(&r, style, FALSE);
    SetWindowPos(window, HWND_TOP, 0, 0, r.right - r.left, r.bottom - r.top,
                 (style == WS_POPUP ? 0 : SWP_NOMOVE) | SWP_NOACTIVATE | SWP_FRAMECHANGED);
}

static void style_and_size(DWORD style, int cx, int cy) {
    SetWindowLongA(window, GWL_STYLE, (LONG)(style | WS_VISIBLE));
    place(cx, cy, style);
}

static void mode(void) {
    DEVMODEA current = {0}, m = {0}, found = {0};
    current.dmSize = m.dmSize = sizeof m;
    EnumDisplaySettingsA(NULL, ENUM_CURRENT_SETTINGS, &current);
    // The largest mode below the current one.
    for (DWORD i = 0; EnumDisplaySettingsA(NULL, i, &m); i++)
        if (m.dmPelsWidth < current.dmPelsWidth && m.dmPelsHeight < current.dmPelsHeight &&
            m.dmBitsPerPel == current.dmBitsPerPel && m.dmPelsWidth > found.dmPelsWidth)
            found = m;
    found.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    LONG r = found.dmPelsWidth ? ChangeDisplaySettingsA(&found, CDS_FULLSCREEN) : DISP_CHANGE_BADMODE;
    if (r != DISP_CHANGE_SUCCESSFUL) {
        printf("observe W-mode: no other mode (%ld)\n", r);
        return;
    }
    check("W-mode the metrics", GetSystemMetrics(SM_CXSCREEN) == (int)found.dmPelsWidth);
    style_and_size(WS_POPUP, (int)found.dmPelsWidth, (int)found.dmPelsHeight);
    sized("W-mode", (int)found.dmPelsWidth, (int)found.dmPelsHeight);
    check("W-mode back", ChangeDisplaySettingsA(NULL, 0) == DISP_CHANGE_SUCCESSFUL);
    check("W-mode the metrics are back", GetSystemMetrics(SM_CXSCREEN) == (int)current.dmPelsWidth);
}

int main(int argc, char **argv) {
    const DWORD normal = WS_OVERLAPPEDWINDOW;
    setvbuf(stdout, NULL, _IONBF, 0);
    gl_environment(argc > 1 && strcmp(argv[1], "set-lavapipe") == 0);
    check("opengl32.dll loads", gl_load());
    if (fails)
        return verdict("m10_gl_window");
    window = make_window(normal, NULL, 320, 240);
    dc = GetDC(window);
    ShowWindow(window, SW_SHOWNOACTIVATE);
    check("a pixel format", set_format(dc));
    HGLRC c = gl.create(dc);
    check("a context", c && gl.make(dc, c));
    if (fails)
        return verdict("m10_gl_window");
    printf("observe renderer %s\n", gl.string(GL_RENDERER));

    sized("W-resize first", 0, 0);
    static const int sizes[][2] = {{640, 480}, {200, 150}, {701, 503}, {160, 520}, {320, 240}};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        place(sizes[i][0], sizes[i][1], normal);
        sized("W-resize", sizes[i][0], sizes[i][1]);
    }

    ShowWindow(window, SW_MINIMIZE);
    for (int i = 0; i < 5; i++) {
        pump(10);
        fill(0x8080ff);
        swap();
    }
    ShowWindow(window, SW_RESTORE);
    sized("W-minimize", 320, 240);
    ShowWindow(window, SW_HIDE);
    for (int i = 0; i < 5; i++) {
        pump(10);
        fill(0x8080ff);
        swap();
    }
    ShowWindow(window, SW_SHOWNOACTIVATE);
    sized("W-hidden", 320, 240);

    int cx = GetSystemMetrics(SM_CXSCREEN), cy = GetSystemMetrics(SM_CYSCREEN);
    style_and_size(WS_POPUP, cx, cy);
    sized("W-full", cx, cy);
    mode();
    style_and_size(normal, 400, 300);
    sized("W-full back", 400, 300);

    check("W-swap no error", gl.error() == 0);
    printf("observe W-swap: %d of %d\n", swapped, swaps);
    check("W-swap every swap", swapped == swaps);
    gl.make(NULL, NULL);
    check("the context is deleted", gl.destroy(c));
    DestroyWindow(window);
    return verdict("m10_gl_window");
}
