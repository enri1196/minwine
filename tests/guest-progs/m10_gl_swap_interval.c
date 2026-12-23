// level: crt
// link: user32 gdi32
//
// M10, D1089, D1091: SwapBuffers at a swap interval of 1 goes at the pace of the
// display. The program swaps a small window through System32's OpenGL (Zink on
// Vulkan) and times it.
//
//   check I-default  a new context's interval is 1
//   check I-even     at interval 1 the frames are evenly spaced: nine in ten
//                    within 25% of the mean, and the mean within 10% of the
//                    display's period, or of that period in whole
//                    milliseconds, which is what a compositor without a
//                    display counts in
//   check I-fast     at interval 0 a frame takes less than half a period
//   check I-again    at 1 again, evenly again; then 0 and 1 once more
//   check I-hidden   while the window is hidden, a second of swaps at the pace of
//                    the display too, and no swap longer than 250 ms
//   check I-shown    shown again, no more swaps in the first second than the
//                    display draws, and evenly again
//   check I-asked    wglGetSwapIntervalEXT gives what the program set
//
// A measurement starts after 300 ms of swaps: a compositor may draw a window
// it has just shown or moved more often. One that fails is made again, four
// times at most: other programs use the machine too. The numbers are
// "observe" lines. Self-checking (D49): "FAIL <what>" for each difference and
// the failure count as the exit code. It needs a Wayland display.
//
// Argument `set-lavapipe`: Zink on a software Vulkan driver, as m10_gl_zink.c.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#define FRAMES 100

typedef PROC(WINAPI *GetProc)(const char *);
typedef HGLRC(WINAPI *CreateContext)(HDC);
typedef BOOL(WINAPI *MakeCurrent)(HDC, HGLRC);
typedef BOOL(WINAPI *DeleteContext)(HGLRC);
typedef const char *(WINAPI *GetString)(unsigned);
typedef void(WINAPI *ClearColor)(float, float, float, float);
typedef void(WINAPI *Clear)(unsigned);
typedef BOOL(WINAPI *SetInterval)(int);
typedef int(WINAPI *GetInterval)(void);

static int fails;
static HWND window;
static HDC dc;
static ClearColor clear_color;
static Clear clear;
static SetInterval set_interval;
static GetInterval get_interval;
static double period; // of the display, in milliseconds
static int swaps, failed;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

static double now(void) {
    LARGE_INTEGER t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return t.QuadPart * 1000.0 / f.QuadPart;
}

static void frame(void) {
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE))
        DispatchMessageA(&msg);
    clear_color((float)(swaps & 1), 0, 1, 1);
    clear(0x4000); // GL_COLOR_BUFFER_BIT
    swaps++;
    if (!SwapBuffers(dc))
        failed++;
}

static double distance(double a, double b) {
    return a > b ? a - b : b - a;
}

/// Times FRAMES swaps after 300 ms of them.
static void measure(double *mean, int *within) {
    static double took[FRAMES];
    for (double t = now(); now() - t < 300;)
        frame();
    double last = now(), start = last;
    for (int i = 0; i < FRAMES; i++) {
        frame();
        double t = now();
        took[i] = t - last;
        last = t;
    }
    *mean = (last - start) / FRAMES;
    *within = 0;
    for (int i = 0; i < FRAMES; i++)
        *within += distance(took[i], *mean) <= *mean / 4;
}

static void even(const char *what) {
    for (int attempt = 0; attempt < 5; attempt++) {
        double mean;
        int within;
        measure(&mean, &within);
        printf("observe %s: %.2f ms a frame, %d of %d near it\n", what, mean, within, FRAMES);
        double whole = (int)period;
        int paced = distance(mean, period) <= period / 10 || distance(mean, whole) <= whole / 10;
        if (paced && within * 10 >= FRAMES * 9)
            return;
    }
    check(what, 0);
}

static void fast(const char *what) {
    for (int attempt = 0; attempt < 5; attempt++) {
        double mean;
        int within;
        measure(&mean, &within);
        printf("observe %s: %.2f ms a frame\n", what, mean);
        if (mean < period / 2)
            return;
    }
    check(what, 0);
}

/// The swaps in a second, and the longest.
static int second(double *longest) {
    int n = 0;
    *longest = 0;
    for (double start = now(), last = start; last - start < 1000; n++) {
        frame();
        double t = now();
        *longest = t - last > *longest ? t - last : *longest;
        last = t;
    }
    return n;
}

static void ask(int interval) {
    check("I-asked wglSwapIntervalEXT", set_interval(interval));
    check("I-asked at once", get_interval() == interval);
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "set-lavapipe") == 0) {
        SetEnvironmentVariableA("GALLIUM_DRIVER", "zink");
        SetEnvironmentVariableA("LIBGL_ALWAYS_SOFTWARE", "1");
    }
    HMODULE gl = LoadLibraryA("opengl32.dll");
    check("opengl32.dll loads", gl != NULL);
    if (!gl)
        return fails;
    WNDCLASSA wc = {0};
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m10_gl_swap_interval";
    RegisterClassA(&wc);
    window = CreateWindowA("m10_gl_swap_interval", "m10_gl_swap_interval", WS_POPUP | WS_VISIBLE, 40, 40, 320, 240, NULL,
                           NULL, wc.hInstance, NULL);
    dc = GetDC(window);
    PIXELFORMATDESCRIPTOR pfd = {sizeof pfd, 1, PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                                 PFD_TYPE_RGBA, 32};
    int format = ChoosePixelFormat(dc, &pfd);
    check("a pixel format", format > 0 && SetPixelFormat(dc, format, &pfd));
    HGLRC context = ((CreateContext)(void *)GetProcAddress(gl, "wglCreateContext"))(dc);
    MakeCurrent make = (MakeCurrent)(void *)GetProcAddress(gl, "wglMakeCurrent");
    check("a context", context && make(dc, context));
    if (fails)
        return fails;
    const char *renderer = ((GetString)(void *)GetProcAddress(gl, "glGetString"))(0x1F01); // GL_RENDERER
    printf("observe gl-renderer %s\n", renderer);
    check("the renderer is Zink", strncmp(renderer, "zink", 4) == 0);
    clear_color = (ClearColor)(void *)GetProcAddress(gl, "glClearColor");
    clear = (Clear)(void *)GetProcAddress(gl, "glClear");
    GetProc get = (GetProc)(void *)GetProcAddress(gl, "wglGetProcAddress");
    set_interval = (SetInterval)(void *)get("wglSwapIntervalEXT");
    get_interval = (GetInterval)(void *)get("wglGetSwapIntervalEXT");
    check("WGL_EXT_swap_control", set_interval && get_interval);
    if (fails)
        return fails;

    DEVMODEA mode = {0};
    mode.dmSize = sizeof mode;
    EnumDisplaySettingsA(NULL, ENUM_CURRENT_SETTINGS, &mode);
    int hz = mode.dmDisplayFrequency > 1 ? (int)mode.dmDisplayFrequency : 60;
    period = 1000.0 / hz;
    printf("observe refresh %d Hz\n", hz);
    // A display may count in whole milliseconds.
    int most = 1000 / (int)period * 11 / 10 + 5;

    check("I-default the interval is 1", get_interval() == 1);
    even("I-even");
    check("I-default it still is", get_interval() == 1);
    ask(0);
    fast("I-fast");
    ask(1);
    even("I-again");
    ask(0);
    fast("I-again at 0");
    ask(1);
    even("I-again at 1");

    double longest;
    ShowWindow(window, SW_HIDE);
    int n = second(&longest);
    printf("observe hidden: %d swaps in a second, the longest %.0f ms\n", n, longest);
    check("I-hidden no swap hangs", longest < 250);
    check("I-hidden the pace of the display", n >= hz * 3 / 4 && n <= most);
    ShowWindow(window, SW_SHOWNA);
    n = second(&longest);
    printf("observe shown again: %d swaps in a second, the longest %.0f ms\n", n, longest);
    check("I-shown no faster than the display", n <= most);
    even("I-shown");
    check("I-asked at the end", get_interval() == 1);
    check("every SwapBuffers succeeded", failed == 0);

    make(NULL, NULL);
    ((DeleteContext)(void *)GetProcAddress(gl, "wglDeleteContext"))(context);
    DestroyWindow(window);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
