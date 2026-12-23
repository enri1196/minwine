// What the OpenGL programs m10_gl_contexts.c, m10_gl_window.c, m10_gl_no_driver.c
// and m10_gl_probe.c share: opengl32.dll loaded at run time, windows, the
// message loop, and a clear read back.
//
// On native Windows Mesa's opengl32.dll may be beside the exe (workflow
// m9-inherit-windows, input `mesa`). gl_environment() then sets what minwine
// sets, GALLIUM_DRIVER=zink, and what lets Zink take lavapipe on a host
// without a graphics card, as m10_gl_zink.c does.
#ifndef M10_GL_H
#define M10_GL_H

#include <stdio.h>
#include <string.h>
#include <windows.h>

#define GL_VENDOR 0x1F00
#define GL_RENDERER 0x1F01
#define GL_VERSION 0x1F02
#define GL_EXTENSIONS 0x1F03
#define GL_COLOR_BUFFER_BIT 0x4000
#define GL_COLOR_CLEAR_VALUE 0x0C22
#define GL_SCISSOR_TEST 0x0C11
#define GL_TEXTURE_2D 0x0DE1
#define GL_RGBA 0x1908
#define GL_BGRA 0x80E1
#define GL_UNSIGNED_BYTE 0x1401
#define GL_BACK 0x0405

#define UNUSED __attribute__((unused))

typedef HGLRC(WINAPI *AttribsFn)(HDC, HGLRC, const int *);
typedef BOOL(WINAPI *ChooseArbFn)(HDC, const int *, const float *, UINT, int *, UINT *);
typedef BOOL(WINAPI *IntervalFn)(int);

// The functions of opengl32.dll the programs call.
static struct {
    HMODULE dll;
    HGLRC(WINAPI *create)(HDC);
    BOOL(WINAPI *make)(HDC, HGLRC);
    BOOL(WINAPI *destroy)(HGLRC);
    BOOL(WINAPI *share)(HGLRC, HGLRC);
    HGLRC(WINAPI *context)(void);
    HDC(WINAPI *dc)(void);
    PROC(WINAPI *proc)(const char *);
    const char *(WINAPI *string)(unsigned);
    void(WINAPI *clear_color)(float, float, float, float);
    void(WINAPI *clear)(unsigned);
    void(WINAPI *get_floats)(unsigned, float *);
    void(WINAPI *viewport)(int, int, int, int);
    void(WINAPI *scissor)(int, int, int, int);
    void(WINAPI *enable)(unsigned);
    void(WINAPI *disable)(unsigned);
    void(WINAPI *read_buffer)(unsigned);
    void(WINAPI *read_pixels)(int, int, int, int, unsigned, unsigned, void *);
    void(WINAPI *finish)(void);
    unsigned(WINAPI *error)(void);
    void(WINAPI *gen_textures)(int, unsigned *);
    void(WINAPI *bind_texture)(unsigned, unsigned);
    void(WINAPI *tex_image)(unsigned, int, int, int, int, int, unsigned, unsigned, const void *);
    void(WINAPI *get_tex_image)(unsigned, int, unsigned, unsigned, void *);
} gl;

static int fails UNUSED;

UNUSED static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

/// Is `name` beside the exe? Its path goes to `path` (MAX_PATH).
UNUSED static int beside_exe(const char *name, char *path) {
    DWORD n = GetModuleFileNameA(NULL, path, MAX_PATH);
    while (n && path[n - 1] != '\\')
        n--;
    if (n + strlen(name) >= MAX_PATH)
        return 0;
    strcpy(path + n, name);
    return GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES;
}

/// What `minwine run` sets, for a Mesa beside the exe on native Windows.
UNUSED static void gl_environment(int lavapipe) {
    char path[MAX_PATH];
    if (beside_exe("opengl32.dll", path)) {
        SetEnvironmentVariableA("GALLIUM_DRIVER", "zink");
        lavapipe |= beside_exe("lvp_icd.x86_64.json", path);
    }
    if (lavapipe) {
        SetEnvironmentVariableA("GALLIUM_DRIVER", "zink");
        SetEnvironmentVariableA("LIBGL_ALWAYS_SOFTWARE", "1");
    }
}

/// Load opengl32.dll and its functions.
UNUSED static int gl_load(void) {
    static const struct {
        const char *name;
        void *at;
    } names[] = {
        {"wglCreateContext", &gl.create},
        {"wglMakeCurrent", &gl.make},
        {"wglDeleteContext", &gl.destroy},
        {"wglShareLists", &gl.share},
        {"wglGetCurrentContext", &gl.context},
        {"wglGetCurrentDC", &gl.dc},
        {"wglGetProcAddress", &gl.proc},
        {"glGetString", &gl.string},
        {"glClearColor", &gl.clear_color},
        {"glClear", &gl.clear},
        {"glGetFloatv", &gl.get_floats},
        {"glViewport", &gl.viewport},
        {"glScissor", &gl.scissor},
        {"glEnable", &gl.enable},
        {"glDisable", &gl.disable},
        {"glReadBuffer", &gl.read_buffer},
        {"glReadPixels", &gl.read_pixels},
        {"glFinish", &gl.finish},
        {"glGetError", &gl.error},
        {"glGenTextures", &gl.gen_textures},
        {"glBindTexture", &gl.bind_texture},
        {"glTexImage2D", &gl.tex_image},
        {"glGetTexImage", &gl.get_tex_image},
    };
    gl.dll = LoadLibraryA("opengl32.dll");
    int ok = gl.dll != NULL;
    for (unsigned i = 0; ok && i < sizeof names / sizeof names[0]; i++) {
        FARPROC f = GetProcAddress(gl.dll, names[i].name);
        memcpy(names[i].at, &f, sizeof f);
        ok = f != NULL;
    }
    return ok;
}

UNUSED static double now(void) {
    LARGE_INTEGER t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return t.QuadPart * 1000.0 / f.QuadPart;
}

/// Dispatch the thread's messages, for `ms` milliseconds.
UNUSED static void pump(double ms) {
    MSG m;
    double start = now();
    do {
        while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE))
            DispatchMessageA(&m);
        if (ms > 0)
            Sleep(1);
    } while (now() - start < ms);
}

/// A window of `cx` by `cy` client pixels, not shown.
UNUSED static HWND make_window(DWORD style, HWND parent, int cx, int cy) {
    static int registered;
    if (!registered) {
        WNDCLASSA wc = {0};
        wc.style = CS_OWNDC;
        wc.lpfnWndProc = DefWindowProcA;
        wc.hInstance = GetModuleHandleA(NULL);
        wc.lpszClassName = "m10_gl";
        registered = RegisterClassA(&wc) != 0;
    }
    RECT r = {0, 0, cx, cy};
    AdjustWindowRect(&r, style, FALSE);
    return CreateWindowExA(0, "m10_gl", "m10_gl", style, 40, 40, r.right - r.left, r.bottom - r.top, parent, NULL,
                           GetModuleHandleA(NULL), NULL);
}

UNUSED static PIXELFORMATDESCRIPTOR descriptor(void) {
    PIXELFORMATDESCRIPTOR p = {sizeof p, 1, PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER, PFD_TYPE_RGBA,
                               32};
    p.cDepthBits = 24;
    p.cStencilBits = 8;
    return p;
}

/// The usual double-buffered format for `dc`.
UNUSED static int set_format(HDC dc) {
    PIXELFORMATDESCRIPTOR p = descriptor();
    int i = ChoosePixelFormat(dc, &p);
    return i > 0 && SetPixelFormat(dc, i, &p);
}

/// Clear the back buffer to `rgb` (0xRRGGBB).
UNUSED static void fill(unsigned rgb) {
    gl.clear_color((rgb >> 16 & 255) / 255.0f, (rgb >> 8 & 255) / 255.0f, (rgb & 255) / 255.0f, 1);
    gl.clear(GL_COLOR_BUFFER_BIT);
}

/// The back buffer's pixel as 0xRRGGBB, read in `format`.
UNUSED static unsigned pixel(int x, int y, unsigned format) {
    unsigned char c[4] = {1, 2, 3, 4};
    gl.read_buffer(GL_BACK);
    gl.read_pixels(x, y, 1, 1, format, GL_UNSIGNED_BYTE, c);
    int r = format == GL_BGRA ? 2 : 0;
    return (unsigned)c[r] << 16 | (unsigned)c[1] << 8 | c[2 - r];
}

/// Is `a` the colour `b`, each channel within one?
UNUSED static int same(unsigned a, unsigned b) {
    for (int s = 0; s < 24; s += 8) {
        int d = (int)(a >> s & 255) - (int)(b >> s & 255);
        if (d < -1 || d > 1)
            return 0;
    }
    return 1;
}

/// Fill with `rgb` and read it back at `x`, `y`.
UNUSED static int drawn(unsigned rgb, int x, int y) {
    fill(rgb);
    unsigned got = pixel(x, y, GL_RGBA);
    if (!same(got, rgb))
        printf("observe pixel %d,%d is %06x, drawn %06x\n", x, y, got, rgb);
    return same(got, rgb);
}

UNUSED static int verdict(const char *name) {
    printf("%s: %s, %d failure(s)\n", name, fails ? "FAIL" : "ok", fails);
    return fails;
}

#endif
