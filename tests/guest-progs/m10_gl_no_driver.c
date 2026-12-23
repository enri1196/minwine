// level: crt
// link: user32 gdi32
//
// M10, docs/zink-plan.md slice 7: a program that asks for Zink itself on a host
// where Zink finds no Vulkan device. (Without that wish minwine gives such a
// host llvmpipe: case m10_gl_fallback, D1087.) Every step fails as a program
// can handle it, and the window goes on without OpenGL.
//
//   check N-format   ChoosePixelFormat 0, DescribePixelFormat 0, GetPixelFormat
//                    0, SetPixelFormat FALSE
//   check N-context  wglCreateContext NULL, wglMakeCurrent FALSE for none
//   check N-swap     SwapBuffers FALSE
//   check N-gdi      GDI draws the window, and a pixel reads back
//
// The last errors are "observe" lines. The program sets GALLIUM_DRIVER=zink and
// clears LIBGL_ALWAYS_SOFTWARE, so on native Windows with Mesa beside the exe
// and no graphics card it is in the same place: Zink takes a CPU device only when
// asked. Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. It needs a Wayland display.
#include "m10_gl.h"

static void said(const char *what, long long r) {
    printf("observe %s: %lld, last error %lu\n", what, r, GetLastError());
    SetLastError(0);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    SetEnvironmentVariableA("GALLIUM_DRIVER", "zink");
    SetEnvironmentVariableA("LIBGL_ALWAYS_SOFTWARE", NULL);
    check("opengl32.dll loads", gl_load());
    if (fails)
        return verdict("m10_gl_no_driver");
    HWND w = make_window(WS_OVERLAPPEDWINDOW, NULL, 320, 240);
    ShowWindow(w, SW_SHOWNOACTIVATE);
    pump(50);
    HDC dc = GetDC(w);
    PIXELFORMATDESCRIPTOR p = descriptor();

    SetLastError(0);
    int i = ChoosePixelFormat(dc, &p);
    said("ChoosePixelFormat", i);
    check("N-format ChoosePixelFormat", i == 0);
    i = DescribePixelFormat(dc, 1, sizeof p, &p);
    said("DescribePixelFormat", i);
    check("N-format DescribePixelFormat", i == 0);
    p = descriptor();
    i = SetPixelFormat(dc, 1, &p);
    said("SetPixelFormat", i);
    check("N-format SetPixelFormat", i == 0);
    i = GetPixelFormat(dc);
    said("GetPixelFormat", i);
    check("N-format GetPixelFormat", i == 0);
    HGLRC c = gl.create(dc);
    said("wglCreateContext", c != NULL);
    check("N-context wglCreateContext", c == NULL);
    i = gl.make(dc, c);
    said("wglMakeCurrent of no context", i);
    check("N-context none is current", gl.context() == NULL);
    i = SwapBuffers(dc);
    said("SwapBuffers", i);
    check("N-swap SwapBuffers", i == 0);

    RECT r;
    GetClientRect(w, &r);
    HBRUSH b = CreateSolidBrush(RGB(0x20, 0x80, 0xc0));
    check("N-gdi FillRect", FillRect(dc, &r, b));
    DeleteObject(b);
    pump(50);
    check("N-gdi the pixel", GetPixel(dc, 10, 10) == RGB(0x20, 0x80, 0xc0));
    check("N-gdi the window goes", DestroyWindow(w));
    return verdict("m10_gl_no_driver");
}
