// level: kernel32-only
// link: user32 gdi32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `gdi-window-present` (D1028): a whole 1280x800 32 bpp
// frame BitBlt from a DIB section to a shown window's DC, then the message
// retrieval that ends the redraw and so asks for the window to be presented,
// as a GDI game or video player puts each frame up. Before each copy one
// source pixel changes; after it GetPixel checks that pixel of the window.
// One operation is one copy and its retrieval. The presentation itself runs
// beside the program (the window system's thread); a run pinned to two CPUs
// shows its cost in the batch's time. An engine without a display (the CI
// smoke, Wine and Proton under `bench`) cannot make the window: the copy
// then goes to a memory DC, and only a run with a display times
// presentation.

#include "bench.h"

#define OPERATIONS 2000
#define W 1280
#define H 800

static BITMAPINFO info;

static HBITMAP section(DWORD **bits) {
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = W;
    info.bmiHeader.biHeight = -H;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    HBITMAP b = CreateDIBSection(0, &info, DIB_RGB_COLORS, (void **)bits, 0, 0);
    if (!b || !*bits)
        bench_fail("CreateDIBSection");
    return b;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

/// Dispatch whatever is queued.
static void drain(void) {
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
        DispatchMessageW(&msg);
}

void entry(void) {
    static WNDCLASSW wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"MinwineBenchPresent";
    if (!RegisterClassW(&wc))
        bench_fail("RegisterClassW");
    HWND h = CreateWindowExW(0, wc.lpszClassName, L"minwine bench", WS_POPUP | WS_VISIBLE, 0, 0, W, H, 0, 0,
                             wc.hInstance, 0);
    DWORD *src, *dst = 0;
    HBITMAP sb = section(&src), db = 0;
    HDC sdc = CreateCompatibleDC(0);
    if (!sdc)
        bench_fail("CreateCompatibleDC");
    HGDIOBJ sold = SelectObject(sdc, sb), dold = 0;
    if (!sold)
        bench_fail("SelectObject");
    HDC ddc;
    if (h) {
        ddc = GetDC(h);
        if (!ddc)
            bench_fail("GetDC");
    } else {
        db = section(&dst);
        ddc = CreateCompatibleDC(0);
        if (!ddc || !(dold = SelectObject(ddc, db)))
            bench_fail("memory DC");
    }
    for (DWORD i = 0; i < W * H; i++)
        src[i] = (i * 2654435761u) & 0xFFFFFF;
    // The show, the activation and the compositor's first configure.
    for (int i = 0; i < 20; i++) {
        drain();
        Sleep(10);
    }
    drain();
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (long long op = 0; op < OPERATIONS; op++) {
        DWORD k = (DWORD)(op * 7919) % (W * H);
        DWORD rgb = (DWORD)(op * 40503) & 0xFFFFFF;
        src[k] = rgb;
        if (!BitBlt(ddc, 0, 0, W, H, sdc, 0, 0, SRCCOPY))
            bench_fail("BitBlt");
        // COLORREF is 0x00BBGGRR; the DIB's pixel 0x00RRGGBB.
        COLORREF c = GetPixel(ddc, (int)(k % W), (int)(k / W));
        if (c != (((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)))
            bench_fail("pixel");
        drain();
        checked++;
    }
    LONGLONG end = bench_now();
    SelectObject(sdc, sold);
    if (!DeleteDC(sdc) || !DeleteObject(sb))
        bench_fail("cleanup");
    if (h) {
        if (!ReleaseDC(h, ddc) || !DestroyWindow(h))
            bench_fail("cleanup");
    } else {
        SelectObject(ddc, dold);
        if (!DeleteDC(ddc) || !DeleteObject(db))
            bench_fail("cleanup");
    }
    bench_report("gdi-window-present", OPERATIONS, frequency, start, end, checked);
}
