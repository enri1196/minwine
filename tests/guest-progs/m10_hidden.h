// What m10_present_hidden.c and m10_vulkan_fifo_hidden.c share (M10, D1090): a
// window whose thread presents at interval 1 and dispatches its messages in
// turn, while the window is hidden, shown, covered and closed.
//
//   check H-start     a window that was never shown: the presents go on
//   check H-shown     shown, its frames go at the pace of the display
//   check H-hidden    hidden, the presents and the timer messages go on, and
//                     no present takes a second
//   check H-again     shown again, the pace of the display again
//   check H-covered   under another window that hides all of it, as hidden;
//                     how fast is an "observe" line, since a compositor may
//                     draw a covered window
//   check H-uncovered the pace of the display once more
//   check H-close     hidden, WM_CLOSE is seen and the window destroyed; one
//                     more present returns
//   check H-present   every present before that gave a success
//
// "At the pace of the display" is a mean within 25% of its period, or of that
// period in whole milliseconds, which is what a compositor without a display
// counts in; measured after 1.5 seconds of presents, because a compositor may
// draw a window it has just shown more often, and made again up to four times.
#include <stdio.h>
#include <windows.h>

#define PHASE_MS 1500

static int fails;
static HWND window;
static int ticks, quit, bad;
static double period; // of the display, in milliseconds

/// One present at interval 1 of the program: whether it succeeded.
static int present(void);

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

static LRESULT CALLBACK window_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_TIMER:
        ticks++;
        return 0;
    case WM_CLOSE:
        DestroyWindow(hwnd);
        return 0;
    case WM_DESTROY:
        if (hwnd == window)
            PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static void dispatch(void) {
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT)
            quit = 1;
        DispatchMessageA(&msg);
    }
}

/// Presents for `ms` milliseconds; the number of presents, and the longest.
static int run(double ms, double *longest) {
    int n = 0;
    *longest = 0;
    for (double start = now(); now() - start < ms && !quit; n++) {
        dispatch();
        if (quit)
            break;
        double t = now();
        bad += !present();
        t = now() - t;
        *longest = t > *longest ? t : *longest;
    }
    return n;
}

static double distance(double a, double b) {
    return a > b ? a - b : b - a;
}

static void at_display_pace(const char *what) {
    double longest, whole = (int)period;
    run(PHASE_MS, &longest);
    printf("observe %s: the longest present %.0f ms\n", what, longest);
    check(what, longest < 1000);
    for (int attempt = 0; attempt < 5; attempt++) {
        double start = now();
        int n = run(PHASE_MS / 2, &longest);
        double mean = (now() - start) / n;
        printf("observe %s: %.2f ms a frame\n", what, mean);
        if (distance(mean, period) <= period / 4 || distance(mean, whole) <= whole / 4)
            return;
    }
    check(what, 0);
}

static void goes_on(const char *what) {
    double longest;
    int before = ticks, n = run(PHASE_MS, &longest);
    printf("observe %s: %d presents, the longest %.0f ms, %d timer messages\n", what, n, longest, ticks - before);
    check(what, longest < 1000 && n >= 10 && ticks - before >= 5);
}

/// The program's window, not shown yet.
static void make_window(const char *name) {
    setvbuf(stdout, NULL, _IONBF, 0); // a run that hangs shows where
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = window_proc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)GetStockObject(GRAY_BRUSH);
    check("register the window class", RegisterClassA(&wc) != 0);
    window = CreateWindowA(name, name, WS_POPUP, 40, 40, 320, 240, NULL, NULL, wc.hInstance, NULL);
    check("a window", window != NULL && SetTimer(window, 1, 50, NULL) != 0);
    DEVMODEA mode = {0};
    mode.dmSize = sizeof mode;
    EnumDisplaySettingsA(NULL, ENUM_CURRENT_SETTINGS, &mode);
    int hz = mode.dmDisplayFrequency > 1 ? (int)mode.dmDisplayFrequency : 60;
    period = 1000.0 / hz;
    printf("observe refresh %d Hz\n", hz);
}

static void phases(const char *name) {
    goes_on("H-start");
    ShowWindow(window, SW_SHOW);
    at_display_pace("H-shown");
    ShowWindow(window, SW_HIDE);
    goes_on("H-hidden");
    ShowWindow(window, SW_SHOWNA);
    at_display_pace("H-again");

    HWND cover = CreateWindowExA(WS_EX_TOPMOST, name, "cover", WS_POPUP | WS_VISIBLE, 0, 0,
                                 GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), NULL, NULL,
                                 GetModuleHandleA(NULL), NULL);
    check("H-covered a window over it", cover != NULL && UpdateWindow(cover));
    goes_on("H-covered");
    goes_on("H-covered");
    DestroyWindow(cover);
    at_display_pace("H-uncovered");
    check("H-present every present", bad == 0);

    ShowWindow(window, SW_HIDE);
    goes_on("H-hidden");
    PostMessageA(window, WM_CLOSE, 0, 0);
    double t = now();
    dispatch();
    check("H-close the window is gone", quit && !IsWindow(window));
    int ok = present();
    printf("observe H-close: a present after it %s\n", ok ? "succeeds" : "fails");
    check("H-close in time", now() - t < 1000);
}
