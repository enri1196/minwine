// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// OpenGL through Mesa's Zink on Vulkan (D546, D1087). Under minwine Mesa's
// opengl32.dll and libgallium_wgl.dll are System32's, minwine sets
// GALLIUM_DRIVER, and the program sets nothing.
//
// On native Windows the pinned mesa-dist-win build is next to the exe. With an
// opengl32.dll there, the program sets GALLIUM_DRIVER=zink unless it is set,
// as minwine does. If lvp_icd.x86_64.json (Mesa's lavapipe
// Vulkan driver, from the same archive) is next to the exe, the Vulkan
// loader is pointed at it alone (VK_DRIVER_FILES), for a host without a GPU
// such as the Windows runner, and LIBGL_ALWAYS_SOFTWARE=1 lets Zink take
// that CPU device. Everything is loaded at run time, so the
// program starts whether or not the DLLs are there.
//
// Arguments: `llvmpipe` expects Mesa's llvmpipe instead of Zink, as after a
// fallback or an override from outside; `set-llvmpipe` also asks for it, with
// SetEnvironmentVariable before opengl32.dll loads, as a program may.
// `set-lavapipe` asks for Zink on a software Vulkan driver in the same way,
// with GALLIUM_DRIVER=zink and LIBGL_ALWAYS_SOFTWARE=1, and expects it.
//
//   check G-load        opengl32.dll loads, from the exe's directory when one
//                       is there, else from System32
//   check G-pixelformat ChoosePixelFormat and SetPixelFormat (gdi32) for a
//                       double-buffered RGBA window
//   check G-context     wglCreateContext and wglMakeCurrent
//   check G-zink        GL_RENDERER names zink; G-llvmpipe with an llvmpipe
//                       argument: it names llvmpipe and not zink; G-lavapipe
//                       with set-lavapipe: it names both
//   check G-version     GL_VERSION is 3.3 or more
//   check G-core33      wglCreateContextAttribsARB makes a 3.3 core context,
//                       and glGenBuffers is found through wglGetProcAddress
//   check G-clear       glClear to a fixed colour reads back that colour
//   check G-swap        SwapBuffers (gdi32) succeeds
//
// "observe" lines give GALLIUM_DRIVER as the program found it, the GL strings
// and the paths of opengl32.dll,
// libgallium_wgl.dll and vulkan-1.dll as loaded. It exits with its failure
// count.

#include "m9probe.h"

typedef void *HGLRC_;
typedef const unsigned char *(WINAPI *glGetString_t)(unsigned);
typedef void(WINAPI *glClearColor_t)(float, float, float, float);
typedef void(WINAPI *glClear_t)(unsigned);
typedef void(WINAPI *glReadPixels_t)(int, int, int, int, unsigned, unsigned, void *);
typedef void(WINAPI *glReadBuffer_t)(unsigned);
typedef void(WINAPI *glFinish_t)(void);
typedef void(WINAPI *glGenBuffers_t)(int, unsigned *);
typedef HGLRC_(WINAPI *wglCreateContext_t)(HDC);
typedef BOOL(WINAPI *wglMakeCurrent_t)(HDC, HGLRC_);
typedef BOOL(WINAPI *wglDeleteContext_t)(HGLRC_);
typedef PROC(WINAPI *wglGetProcAddress_t)(const char *);
typedef HGLRC_(WINAPI *wglCreateContextAttribsARB_t)(HDC, HGLRC_, const int *);
typedef int(WINAPI *ChoosePixelFormat_t)(HDC, const PIXELFORMATDESCRIPTOR *);
typedef BOOL(WINAPI *SetPixelFormat_t)(HDC, int, const PIXELFORMATDESCRIPTOR *);
typedef BOOL(WINAPI *SwapBuffers_t)(HDC);

#define GL_VENDOR 0x1F00
#define GL_RENDERER 0x1F01
#define GL_VERSION 0x1F02
#define GL_COLOR_BUFFER_BIT 0x4000
#define GL_RGBA 0x1908
#define GL_UNSIGNED_BYTE 0x1401
#define GL_BACK 0x0405
#define WGL_CONTEXT_MAJOR_VERSION_ARB 0x2091
#define WGL_CONTEXT_MINOR_VERSION_ARB 0x2092
#define WGL_CONTEXT_PROFILE_MASK_ARB 0x9126
#define WGL_CONTEXT_CORE_PROFILE_BIT_ARB 1

static int failures;

static void verdict(const char *id, int ok, const char *detail) {
    out("check ");
    out(id);
    out(ok ? " pass\n" : " fail ");
    if (!ok) {
        out(detail);
        out("\n");
        failures++;
    }
}

/// The checks after `from` (an index into `ids`) fail with `why`: each
/// listed check is always reported.
static const char *ids[] = {"G-load", "G-pixelformat", "G-context", "G-zink", "G-version", "G-core33", "G-clear", "G-swap"};
static void rest_fail(int from, const char *why) {
    for (int i = from; i < (int)(sizeof ids / sizeof ids[0]); i++)
        verdict(ids[i], 0, why);
}

static void observe_str(const char *what, const char *s) {
    out("observe ");
    out(what);
    out(" ");
    out(s ? s : "(null)");
    out("\n");
}

static void observe_module(const char *what, const WCHAR *name) {
    static WCHAR w[MAX_PATH];
    static char a[MAX_PATH];
    HMODULE m = GetModuleHandleW(name);
    DWORD n = m ? GetModuleFileNameW(m, w, MAX_PATH) : 0;
    for (DWORD i = 0; i <= n && i < MAX_PATH - 1; i++)
        a[i] = w[i] < 128 ? (char)w[i] : '?';
    a[n < MAX_PATH ? n : MAX_PATH - 1] = 0;
    observe_str(what, m ? a : "(not loaded)");
}

/// Does `s` contain `w`, ignoring ASCII case?
static int contains(const char *s, const char *w) {
    for (; s && *s; s++) {
        const char *a = s, *b = w;
        while (*a && *b && ((*a | 32) == (*b | 32)))
            a++, b++;
        if (!*b)
            return 1;
    }
    return 0;
}

/// The "major.minor" at the start of GL_VERSION (after any "OpenGL ES ").
static int version_at_least(const char *v, int major, int minor) {
    if (!v)
        return 0;
    while (*v && (*v < '0' || *v > '9'))
        v++;
    int ma = 0, mi = 0;
    while (*v >= '0' && *v <= '9')
        ma = ma * 10 + (*v++ - '0');
    if (*v++ != '.')
        return 0;
    while (*v >= '0' && *v <= '9')
        mi = mi * 10 + (*v++ - '0');
    return ma > major || (ma == major && mi >= minor);
}

static int close_to(int a, int b) {
    return a - b <= 1 && b - a <= 1;
}

/// The exe's directory, with a trailing backslash.
static WCHAR exe_dir[MAX_PATH];
static void find_exe_dir(void) {
    DWORD n = GetModuleFileNameW(0, exe_dir, MAX_PATH);
    while (n && exe_dir[n - 1] != '\\')
        n--;
    exe_dir[n] = 0;
}

/// The native run's environment, for the DLLs beside the exe.
static void set_environment(void) {
    static WCHAR v[8];
    if (!GetEnvironmentVariableW(L"GALLIUM_DRIVER", v, 8))
        SetEnvironmentVariableW(L"GALLIUM_DRIVER", L"zink");
    static WCHAR icd[MAX_PATH + 32];
    wput(wput(icd, exe_dir), L"lvp_icd.x86_64.json");
    if (GetFileAttributesW(icd) != INVALID_FILE_ATTRIBUTES) {
        SetEnvironmentVariableW(L"VK_DRIVER_FILES", icd);
        SetEnvironmentVariableW(L"VK_ICD_FILENAMES", icd);
        // Zink takes a CPU device only when asked (run r2: "ZINK: failed to
        // choose pdev" with lavapipe alone).
        SetEnvironmentVariableW(L"LIBGL_ALWAYS_SOFTWARE", L"1");
        out("observe vulkan-driver lavapipe (lvp_icd.x86_64.json beside the exe)\n");
    } else {
        out("observe vulkan-driver the host's\n");
    }
}

/// Are the paths `a` and `b` the same, ignoring ASCII case?
static int same_path(const WCHAR *a, const WCHAR *b) {
    for (;; a++, b++) {
        WCHAR x = *a >= 'A' && *a <= 'Z' ? *a + 32 : *a, y = *b >= 'A' && *b <= 'Z' ? *b + 32 : *b;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

static LRESULT CALLBACK wnd_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    typedef LRESULT(WINAPI * def_t)(HWND, UINT, WPARAM, LPARAM);
    static def_t def;
    if (!def)
        def = (def_t)(void *)resolve(GetModuleHandleW(L"user32.dll"), "DefWindowProcW");
    return def(h, msg, wp, lp);
}

static void run(void) {
    int set_llvmpipe = arg_at("set-llvmpipe") != 0;
    int llvmpipe = set_llvmpipe || arg_at("llvmpipe");
    int lavapipe = arg_at("set-lavapipe") != 0;
    if (llvmpipe || lavapipe)
        ids[3] = llvmpipe ? "G-llvmpipe" : "G-lavapipe";
    static char driver[32];
    DWORD given = GetEnvironmentVariableA("GALLIUM_DRIVER", driver, sizeof driver);
    observe_str("gallium-driver", given && given < sizeof driver ? driver : "(not set)");

    find_exe_dir();
    static WCHAR path[MAX_PATH + 32];
    wput(wput(path, exe_dir), L"opengl32.dll");
    int beside = GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES;
    if (beside) {
        set_environment();
    } else {
        static WCHAR system32[MAX_PATH];
        GetSystemDirectoryW(system32, MAX_PATH);
        wput(wput(path, system32), L"\\opengl32.dll");
    }
    if (set_llvmpipe)
        SetEnvironmentVariableW(L"GALLIUM_DRIVER", L"llvmpipe");
    if (lavapipe) {
        SetEnvironmentVariableW(L"GALLIUM_DRIVER", L"zink");
        SetEnvironmentVariableW(L"LIBGL_ALWAYS_SOFTWARE", L"1");
    }
    HMODULE gl = LoadLibraryW(L"opengl32.dll");
    static WCHAR loaded[MAX_PATH];
    int expected = gl && GetModuleFileNameW(gl, loaded, MAX_PATH) && same_path(loaded, path);
    verdict("G-load", expected,
            !gl      ? "opengl32.dll did not load"
            : beside ? "opengl32.dll is not the one beside the exe"
                     : "opengl32.dll is not System32's");
    observe_module("opengl32", L"opengl32.dll");
    if (!gl)
        return rest_fail(1, "no opengl32.dll");

    HMODULE user32 = LoadLibraryW(L"user32.dll");
    HMODULE gdi32 = LoadLibraryW(L"gdi32.dll");
    typedef ATOM(WINAPI * reg_t)(const WNDCLASSW *);
    typedef HWND(WINAPI * cw_t)(DWORD, LPCWSTR, LPCWSTR, DWORD, int, int, int, int, HWND, HMENU, HINSTANCE, LPVOID);
    typedef HDC(WINAPI * getdc_t)(HWND);
    typedef BOOL(WINAPI * show_t)(HWND, int);
    WNDCLASSW wc;
    zero(&wc, sizeof wc);
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = wnd_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"m10-gl-zink";
    ((reg_t)(void *)resolve(user32, "RegisterClassW"))(&wc);
    HWND w = ((cw_t)(void *)resolve(user32, "CreateWindowExW"))(0, L"m10-gl-zink", L"m10 gl zink", WS_OVERLAPPEDWINDOW,
                                                                0, 0, 64, 64, 0, 0, GetModuleHandleW(0), 0);
    HDC dc = w ? ((getdc_t)(void *)resolve(user32, "GetDC"))(w) : 0;
    if (!dc)
        return rest_fail(1, "no window or DC");
    ((show_t)(void *)resolve(user32, "ShowWindow"))(w, SW_SHOWNOACTIVATE);

    PIXELFORMATDESCRIPTOR pfd;
    zero(&pfd, sizeof pfd);
    pfd.nSize = sizeof pfd;
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cDepthBits = 24;
    pfd.iLayerType = PFD_MAIN_PLANE;
    int pf = ((ChoosePixelFormat_t)(void *)resolve(gdi32, "ChoosePixelFormat"))(dc, &pfd);
    BOOL set = pf > 0 && ((SetPixelFormat_t)(void *)resolve(gdi32, "SetPixelFormat"))(dc, pf, &pfd);
    verdict("G-pixelformat", set, pf > 0 ? "SetPixelFormat failed" : "ChoosePixelFormat found none");
    if (!set)
        return rest_fail(2, "no pixel format");

    wglCreateContext_t create = (wglCreateContext_t)(void *)resolve(gl, "wglCreateContext");
    wglMakeCurrent_t make = (wglMakeCurrent_t)(void *)resolve(gl, "wglMakeCurrent");
    wglDeleteContext_t del = (wglDeleteContext_t)(void *)resolve(gl, "wglDeleteContext");
    wglGetProcAddress_t gpa = (wglGetProcAddress_t)(void *)resolve(gl, "wglGetProcAddress");
    HGLRC_ ctx = create(dc);
    BOOL current = ctx && make(dc, ctx);
    verdict("G-context", current, ctx ? "wglMakeCurrent failed" : "wglCreateContext failed");
    observe_module("libgallium_wgl", L"libgallium_wgl.dll");
    observe_module("vulkan-1", L"vulkan-1.dll");
    if (!current)
        return rest_fail(3, "no context");

    glGetString_t str = (glGetString_t)(void *)resolve(gl, "glGetString");
    const char *renderer = (const char *)str(GL_RENDERER);
    const char *version = (const char *)str(GL_VERSION);
    observe_str("gl-vendor", (const char *)str(GL_VENDOR));
    observe_str("gl-renderer", renderer);
    observe_str("gl-version", version);
    int zink = contains(renderer, "zink");
    if (llvmpipe)
        verdict(ids[3], contains(renderer, "llvmpipe") && !zink, "GL_RENDERER is not plain llvmpipe");
    else if (lavapipe)
        verdict(ids[3], zink && contains(renderer, "llvmpipe"), "GL_RENDERER is not zink on llvmpipe");
    else
        verdict(ids[3], zink, "GL_RENDERER does not name zink");
    verdict("G-version", version_at_least(version, 3, 3), "GL_VERSION is below 3.3");

    wglCreateContextAttribsARB_t attribs =
        (wglCreateContextAttribsARB_t)(void *)gpa("wglCreateContextAttribsARB");
    int want[] = {WGL_CONTEXT_MAJOR_VERSION_ARB, 3, WGL_CONTEXT_MINOR_VERSION_ARB, 3, WGL_CONTEXT_PROFILE_MASK_ARB,
                  WGL_CONTEXT_CORE_PROFILE_BIT_ARB, 0};
    HGLRC_ core = attribs ? attribs(dc, 0, want) : 0;
    BOOL core_current = core && make(dc, core);
    glGenBuffers_t gen = core_current ? (glGenBuffers_t)(void *)gpa("glGenBuffers") : 0;
    unsigned buffer = 0;
    if (gen)
        gen(1, &buffer);
    verdict("G-core33", core_current && gen && buffer != 0,
            !attribs ? "no wglCreateContextAttribsARB"
            : !core_current ? "no 3.3 core context"
            : !gen ? "no glGenBuffers"
                   : "glGenBuffers gave no name");
    if (core_current)
        observe_str("gl-core-version", (const char *)str(GL_VERSION));
    else
        make(dc, ctx);

    ((glClearColor_t)(void *)resolve(gl, "glClearColor"))(0.25f, 0.5f, 0.75f, 1.0f);
    ((glClear_t)(void *)resolve(gl, "glClear"))(GL_COLOR_BUFFER_BIT);
    ((glFinish_t)(void *)resolve(gl, "glFinish"))();
    ((glReadBuffer_t)(void *)resolve(gl, "glReadBuffer"))(GL_BACK);
    unsigned char px[4] = {0, 0, 0, 0};
    ((glReadPixels_t)(void *)resolve(gl, "glReadPixels"))(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px);
    out("observe gl-clear-pixel ");
    out(num(px[0]));
    out(" ");
    out(num(px[1]));
    out(" ");
    out(num(px[2]));
    out(" ");
    out(num(px[3]));
    out("\n");
    verdict("G-clear", close_to(px[0], 64) && close_to(px[1], 128) && close_to(px[2], 191) && px[3] == 255,
            "the pixel read back is not the clear colour");

    BOOL swapped = ((SwapBuffers_t)(void *)resolve(gdi32, "SwapBuffers"))(dc);
    verdict("G-swap", swapped, "SwapBuffers failed");

    make(0, 0);
    if (core)
        del(core);
    del(ctx);
}

void entry(void) {
    run();
    out(failures ? "m10 gl zink: fail\n" : "m10 gl zink: pass\n");
    ExitProcess((UINT)failures);
}
