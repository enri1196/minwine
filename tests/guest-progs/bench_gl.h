// The OpenGL workloads (docs/zink-plan.md slice 8): a shown window with a
// double-buffered format, a context, a swap interval of 0 and the functions
// the programs call. opengl32.dll is loaded at run time and the rest is found
// through wglGetProcAddress, as engines do. Plain OpenGL 3.3: every engine
// runs the same calls.
//
// A frame is drawn, then swapped; the last timed one is not swapped but
// finished (glFinish), so that the batch ends with the work done, and is then
// read back and checked. renderer.txt in the current directory gets the
// GL_RENDERER and GL_VERSION, which `cargo xtask bench` records: a time says
// little without the driver it was taken on.
//
// No CRT: structures and buffers are statics.

#include "bench.h"

#define GL_TRIANGLES 4
#define GL_DEPTH_BUFFER_BIT 0x100
#define GL_COLOR_BUFFER_BIT 0x4000
#define GL_LEQUAL 0x203
#define GL_BACK 0x405
#define GL_CULL_FACE 0xB44
#define GL_DEPTH_TEST 0xB71
#define GL_BLEND 0xBE2
#define GL_TEXTURE_2D 0xDE1
#define GL_UNSIGNED_BYTE 0x1401
#define GL_UNSIGNED_SHORT 0x1403
#define GL_FLOAT 0x1406
#define GL_RGBA 0x1908
#define GL_RENDERER 0x1F01
#define GL_VERSION 0x1F02
#define GL_NEAREST 0x2600
#define GL_LINEAR 0x2601
#define GL_LINEAR_MIPMAP_LINEAR 0x2703
#define GL_TEXTURE_MAG_FILTER 0x2800
#define GL_TEXTURE_MIN_FILTER 0x2801
#define GL_RGBA8 0x8058
#define GL_DEPTH_COMPONENT24 0x81A6
#define GL_TEXTURE0 0x84C0
#define GL_RGBA16F 0x881A
#define GL_ARRAY_BUFFER 0x8892
#define GL_ELEMENT_ARRAY_BUFFER 0x8893
#define GL_STATIC_DRAW 0x88E4
#define GL_FRAGMENT_SHADER 0x8B30
#define GL_VERTEX_SHADER 0x8B31
#define GL_LINK_STATUS 0x8B82
#define GL_FRAMEBUFFER_COMPLETE 0x8CD5
#define GL_COLOR_ATTACHMENT0 0x8CE0
#define GL_DEPTH_ATTACHMENT 0x8D00
#define GL_FRAMEBUFFER 0x8D40
#define GL_RENDERBUFFER 0x8D41

typedef unsigned GLuint;
typedef float GLfloat;

// name, result, parameters
#define GL_FUNCTIONS(F)                                                                                               \
    F(glGetString, const char *, (unsigned))                                                                          \
    F(glGetError, unsigned, (void))                                                                                   \
    F(glViewport, void, (int, int, int, int))                                                                         \
    F(glClearColor, void, (GLfloat, GLfloat, GLfloat, GLfloat))                                                       \
    F(glClear, void, (unsigned))                                                                                      \
    F(glEnable, void, (unsigned))                                                                                     \
    F(glDisable, void, (unsigned))                                                                                    \
    F(glBlendFunc, void, (unsigned, unsigned))                                                                        \
    F(glDepthFunc, void, (unsigned))                                                                                  \
    F(glFinish, void, (void))                                                                                         \
    F(glReadBuffer, void, (unsigned))                                                                                 \
    F(glReadPixels, void, (int, int, int, int, unsigned, unsigned, void *))                                           \
    F(glGenTextures, void, (int, GLuint *))                                                                           \
    F(glBindTexture, void, (unsigned, GLuint))                                                                        \
    F(glTexImage2D, void, (unsigned, int, int, int, int, int, unsigned, unsigned, const void *))                      \
    F(glTexParameteri, void, (unsigned, unsigned, int))                                                               \
    F(glDrawArrays, void, (unsigned, int, int))                                                                       \
    F(glDrawElements, void, (unsigned, int, unsigned, const void *))                                                  \
    F(glActiveTexture, void, (unsigned))                                                                              \
    F(glGenerateMipmap, void, (unsigned))                                                                             \
    F(glCreateShader, GLuint, (unsigned))                                                                             \
    F(glShaderSource, void, (GLuint, int, const char *const *, const int *))                                          \
    F(glCompileShader, void, (GLuint))                                                                                \
    F(glCreateProgram, GLuint, (void))                                                                                \
    F(glAttachShader, void, (GLuint, GLuint))                                                                         \
    F(glLinkProgram, void, (GLuint))                                                                                  \
    F(glGetProgramiv, void, (GLuint, unsigned, int *))                                                                \
    F(glUseProgram, void, (GLuint))                                                                                   \
    F(glGetUniformLocation, int, (GLuint, const char *))                                                              \
    F(glUniform1i, void, (int, int))                                                                                  \
    F(glUniform4f, void, (int, GLfloat, GLfloat, GLfloat, GLfloat))                                                   \
    F(glGenBuffers, void, (int, GLuint *))                                                                            \
    F(glBindBuffer, void, (unsigned, GLuint))                                                                         \
    F(glBufferData, void, (unsigned, LONG_PTR, const void *, unsigned))                                               \
    F(glGenVertexArrays, void, (int, GLuint *))                                                                       \
    F(glBindVertexArray, void, (GLuint))                                                                              \
    F(glEnableVertexAttribArray, void, (GLuint))                                                                      \
    F(glVertexAttribPointer, void, (GLuint, int, unsigned, unsigned char, int, const void *))                         \
    F(glGenFramebuffers, void, (int, GLuint *))                                                                       \
    F(glBindFramebuffer, void, (unsigned, GLuint))                                                                    \
    F(glFramebufferTexture2D, void, (unsigned, unsigned, unsigned, GLuint, int))                                      \
    F(glCheckFramebufferStatus, unsigned, (unsigned))                                                                 \
    F(glGenRenderbuffers, void, (int, GLuint *))                                                                      \
    F(glBindRenderbuffer, void, (unsigned, GLuint))                                                                   \
    F(glRenderbufferStorage, void, (unsigned, unsigned, int, int))                                                    \
    F(glFramebufferRenderbuffer, void, (unsigned, unsigned, unsigned, GLuint))

#define F(name, result, parameters) __attribute__((unused)) static result(WINAPI *name) parameters;
GL_FUNCTIONS(F)
#undef F

static HWND gl_window;
static HDC gl_dc;

static LRESULT CALLBACK gl_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

/// Dispatch whatever is queued, as a game does once a frame.
static void gl_drain(void) {
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
        DispatchMessageW(&msg);
}

static void gl_swap(void) {
    if (!SwapBuffers(gl_dc))
        bench_fail("SwapBuffers");
    gl_drain();
}

static void gl_write_renderer(void) {
    HANDLE f = CreateFileA("renderer.txt", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        bench_fail("renderer.txt");
    for (int i = 0; i < 2; i++) {
        const char *s = glGetString(i ? GL_VERSION : GL_RENDERER);
        DWORD n = 0, w;
        while (s && s[n])
            n++;
        if (!n || !WriteFile(f, s, n, &w, 0) || !WriteFile(f, "\n", 1, &w, 0))
            bench_fail("GL_RENDERER");
    }
    CloseHandle(f);
}

/// A shown window of `cx` by `cy` pixels with a current context.
static void gl_start(int cx, int cy) {
    static WNDCLASSW wc;
    static PIXELFORMATDESCRIPTOR pfd;
    HMODULE dll = LoadLibraryA("opengl32.dll");
    if (!dll)
        bench_fail("opengl32.dll");
    HGLRC(WINAPI * create)(HDC) = (void *)GetProcAddress(dll, "wglCreateContext");
    BOOL(WINAPI * make)(HDC, HGLRC) = (void *)GetProcAddress(dll, "wglMakeCurrent");
    PROC(WINAPI * lookup)(const char *) = (void *)GetProcAddress(dll, "wglGetProcAddress");
    if (!create || !make || !lookup)
        bench_fail("the wgl functions");

    wc.style = CS_OWNDC;
    wc.lpfnWndProc = gl_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"MinwineBenchGl";
    if (!RegisterClassW(&wc))
        bench_fail("RegisterClassW");
    gl_window = CreateWindowExW(0, wc.lpszClassName, L"minwine bench", WS_POPUP | WS_VISIBLE, 0, 0, cx, cy, 0, 0,
                                wc.hInstance, 0);
    if (!gl_window || !(gl_dc = GetDC(gl_window)))
        bench_fail("the window (a display is needed)");
    // The show, the activation and the compositor's first configure.
    for (int i = 0; i < 10; i++) {
        gl_drain();
        Sleep(10);
    }
    RECT r;
    if (!GetClientRect(gl_window, &r) || r.right != cx || r.bottom != cy)
        bench_fail("the window's size");

    pfd.nSize = sizeof pfd;
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cDepthBits = 24;
    pfd.cStencilBits = 8;
    int format = ChoosePixelFormat(gl_dc, &pfd);
    if (!format || !SetPixelFormat(gl_dc, format, &pfd))
        bench_fail("the pixel format");
    HGLRC context = create(gl_dc);
    if (!context || !make(gl_dc, context))
        bench_fail("the context");
#define F(name, result, parameters)                                                                                   \
    name = (void *)lookup(#name);                                                                                     \
    if (!name)                                                                                                        \
        name = (void *)GetProcAddress(dll, #name);                                                                    \
    if (!name)                                                                                                        \
        bench_fail(#name);
    GL_FUNCTIONS(F)
#undef F
    BOOL(WINAPI * interval)(int) = (void *)lookup("wglSwapIntervalEXT");
    if (!interval || !interval(0))
        bench_fail("a swap interval of 0");
    gl_write_renderer();
    glViewport(0, 0, cx, cy);
}

static GLuint gl_program(const char *vertex, const char *fragment) {
    GLuint p = glCreateProgram();
    for (int i = 0; i < 2; i++) {
        const char *source = i ? fragment : vertex;
        GLuint s = glCreateShader(i ? GL_FRAGMENT_SHADER : GL_VERTEX_SHADER);
        glShaderSource(s, 1, &source, 0);
        glCompileShader(s);
        glAttachShader(p, s);
    }
    glLinkProgram(p);
    int ok = 0;
    glGetProgramiv(p, GL_LINK_STATUS, &ok);
    if (!ok)
        bench_fail("a shader program");
    return p;
}

/// A bound vertex array of `floats`-component positions at location 0, and
/// its 16-bit indices.
static GLuint gl_mesh(const GLfloat *vertices, int vertex_bytes, int floats, const unsigned short *indices,
                      int index_bytes) {
    GLuint a, b[2];
    glGenVertexArrays(1, &a);
    glBindVertexArray(a);
    glGenBuffers(2, b);
    glBindBuffer(GL_ARRAY_BUFFER, b[0]);
    glBufferData(GL_ARRAY_BUFFER, vertex_bytes, vertices, GL_STATIC_DRAW);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b[1]);
    glBufferData(GL_ELEMENT_ARRAY_BUFFER, index_bytes, indices, GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0, floats, GL_FLOAT, 0, 0, 0);
    return a;
}

/// Is each channel of `got` within `d` of `want`?
static int gl_near(const unsigned char *got, const int *want, int d) {
    for (int i = 0; i < 3; i++)
        if (got[i] < want[i] - d || got[i] > want[i] + d)
            return 0;
    return 1;
}

/// Draw `frames` frames, each swapped, before the timing: the driver compiles
/// what it needs, some of it on threads of its own, which get time to end.
static void gl_warm(void (*draw)(int), int frames) {
    for (int i = 0; i < frames; i++) {
        draw(i);
        gl_swap();
        if (i == frames / 2) {
            glFinish();
            Sleep(200);
        }
    }
    glFinish();
}

/// `frames` timed frames, the last finished and not swapped.
static void gl_time(void (*draw)(int), int frames, LONGLONG *start, LONGLONG *end) {
    *start = bench_now();
    for (int i = 0; i < frames; i++) {
        draw(i);
        if (i + 1 < frames)
            gl_swap();
    }
    glFinish();
    *end = bench_now();
    if (glGetError())
        bench_fail("glGetError");
}
