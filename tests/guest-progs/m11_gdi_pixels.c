// level: crt
// link: user32 gdi32
//
// M11, D1028: known GDI pixels on screen for `m9-check`'s capture step, so
// two builds' presentation can be compared pixel for pixel (the wl_shm
// presenter against the SDL texture path it replaced). Three phases, each
// held still for three seconds while the case's `capture` lines grab the
// nested compositor's output:
//
//   phase opaque   a 640x400 top-level window painted with a pattern
//                  computed from each pixel's client coordinates (colour
//                  ramps, a checkerboard, one-pixel grid lines)
//   phase layered  a 320x200 layered window over it: a colour key
//                  (SetLayeredWindowAttributes LWA_COLORKEY, D376) cuts a
//                  band and a square out of it, with a constant alpha of
//                  200 (LWA_ALPHA) over the rest
//   phase fit      an emulated 800x600 mode (ChangeDisplaySettings, D342)
//                  and a window covering it: fullscreen, the frame scaled
//                  to the output keeping its aspect, centred on black
//
// The pattern depends on client coordinates only, so a window the
// compositor sizes otherwise still shows the same pixels for the same
// size. The program checks only that its calls succeed (self-checking,
// D49: "FAIL <what>" lines and the failure count as the exit code); the
// pixels are judged by `m9-check --reference` against an earlier run.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

/// Dispatches the thread's messages for about `ms` milliseconds.
static void pump(DWORD ms) {
    DWORD start = GetTickCount();
    do {
        MSG msg;
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
        Sleep(10);
    } while (GetTickCount() - start < ms);
}

/// The pattern's colour at client pixel (x, y), as 0x00RRGGBB.
static DWORD pattern(int x, int y) {
    if (x % 32 == 0 || y % 32 == 0) {
        return 0xFFFFFF;
    }
    DWORD r = (DWORD)(x * 255 / 1279) & 0xFF;
    DWORD g = (DWORD)(y * 255 / 799) & 0xFF;
    DWORD b = ((x / 8) ^ (y / 8)) & 1 ? 0xC0 : 0x20;
    return (r << 16) | (g << 8) | b;
}

/// A top-down 32 bpp DIB section of `w` x `h`; its bits in `*bits`.
static HBITMAP section(int w, int h, DWORD **bits) {
    BITMAPINFO info;
    memset(&info, 0, sizeof info);
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    *bits = NULL;
    return CreateDIBSection(NULL, &info, DIB_RGB_COLORS, (void **)bits, NULL, 0);
}

static LRESULT CALLBACK pattern_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        RECT r;
        GetClientRect(hwnd, &r);
        DWORD *bits;
        HBITMAP b = section(r.right, r.bottom, &bits);
        if (b && bits) {
            for (int y = 0; y < r.bottom; y++) {
                for (int x = 0; x < r.right; x++) {
                    bits[y * r.right + x] = pattern(x, y);
                }
            }
            HDC mem = CreateCompatibleDC(dc);
            HGDIOBJ old = SelectObject(mem, b);
            check("BitBlt the pattern", BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY) != 0);
            SelectObject(mem, old);
            DeleteDC(mem);
            DeleteObject(b);
        } else {
            check("CreateDIBSection for the pattern", 0);
        }
        EndPaint(hwnd, &ps);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

/// The layered window's colour key.
#define KEY RGB(255, 0, 255)

static LRESULT CALLBACK layered_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        RECT all = {0, 0, 320, 200}, band = {0, 120, 320, 150}, square = {40, 30, 100, 90};
        HBRUSH orange = CreateSolidBrush(RGB(255, 128, 16)), key = CreateSolidBrush(KEY);
        FillRect(dc, &all, orange);
        FillRect(dc, &band, key);
        FillRect(dc, &square, key);
        DeleteObject(orange);
        DeleteObject(key);
        EndPaint(hwnd, &ps);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

int main(void) {
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = pattern_proc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m11_gdi_pixels";
    wc.hbrBackground = (HBRUSH)GetStockObject(BLACK_BRUSH);
    check("register the pattern class", RegisterClassA(&wc) != 0);
    WNDCLASSA lc = {0};
    lc.lpfnWndProc = layered_proc;
    lc.hInstance = GetModuleHandleA(NULL);
    lc.lpszClassName = "m11_gdi_pixels_layered";
    check("register the layered class", RegisterClassA(&lc) != 0);

    // phase opaque
    HWND opaque = CreateWindowExA(0, "m11_gdi_pixels", "m11_gdi_pixels", WS_POPUP | WS_VISIBLE, 100, 100, 640, 400,
                                  NULL, NULL, GetModuleHandleA(NULL), NULL);
    check("phase opaque: CreateWindowExA", opaque != NULL);
    if (!opaque) {
        return fails;
    }
    UpdateWindow(opaque);
    pump(3000);

    // phase layered
    HWND layered = CreateWindowExA(WS_EX_LAYERED | WS_EX_TOPMOST, "m11_gdi_pixels_layered", "m11_gdi_pixels layered",
                                   WS_POPUP, 260, 200, 320, 200, NULL, NULL, GetModuleHandleA(NULL), NULL);
    check("phase layered: CreateWindowExA", layered != NULL);
    if (layered) {
        check("phase layered: SetLayeredWindowAttributes",
              SetLayeredWindowAttributes(layered, KEY, 200, LWA_COLORKEY | LWA_ALPHA) != 0);
        ShowWindow(layered, SW_SHOW);
        pump(3000);
        DestroyWindow(layered);
    }
    DestroyWindow(opaque);
    pump(200);

    // phase fit
    DEVMODEW mode;
    memset(&mode, 0, sizeof mode);
    mode.dmSize = sizeof mode;
    mode.dmPelsWidth = 800;
    mode.dmPelsHeight = 600;
    mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
    LONG changed = ChangeDisplaySettingsW(&mode, CDS_FULLSCREEN);
    check("phase fit: ChangeDisplaySettingsW 800x600", changed == DISP_CHANGE_SUCCESSFUL);
    HWND fit = CreateWindowExA(0, "m11_gdi_pixels", "m11_gdi_pixels fit", WS_POPUP | WS_VISIBLE, 0, 0, 800, 600, NULL,
                               NULL, GetModuleHandleA(NULL), NULL);
    check("phase fit: CreateWindowExA", fit != NULL);
    if (fit) {
        UpdateWindow(fit);
        pump(3000);
        DestroyWindow(fit);
    }
    if (changed == DISP_CHANGE_SUCCESSFUL) {
        check("phase fit: back to the output's mode", ChangeDisplaySettingsW(NULL, 0) == DISP_CHANGE_SUCCESSFUL);
    }
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
