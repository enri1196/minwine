// Evidence, not a guest program: tests/guest-progs/m10_gl_contexts.c cut down to its
// resize-while-drawing check (zink-lost-first-frame.md). Build it beside m10_gl.h.
//
// level: crt
// link: user32 gdi32
//
// M10, docs/zink-plan.md slice 7: OpenGL contexts as programs use them, through
// System32's opengl32.dll (Mesa's Zink, D1087).
//
//   check C-dummy    a context on a hidden window gives the WGL extensions;
//                    with them another window gets its pixel format and a core
//                    4.6 context, and the hidden window goes away
//   check C-second   two contexts on one window: each keeps its own state, and
//                    draws and swaps
//   check C-windows  one context on two windows by turns; it goes on after one
//                    of them is destroyed
//   check C-share    wglShareLists: a texture filled on another thread is read
//                    on this one
//   check C-thread   a thread renders 200 frames while this one, whose window it
//                    is, resizes it and dispatches messages; then the context
//                    comes back
//   check C-destroy  a window destroyed with its context current: no crash, and
//                    the context goes on on a new window
//   check C-many     40 contexts made, used and deleted, one after another
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure count
// as the exit code. It needs a Wayland display. Argument `set-lavapipe`: Zink
// on a software Vulkan driver, as m10_gl_zink.c.
#include "m10_gl.h"

typedef struct {
    HDC dc;
    HGLRC context;
    unsigned texture;
    int frames, swapped, right;
} Job;

static DWORD WINAPI upload(void *arg) {
    Job *j = arg;
    static unsigned char texels[16 * 16 * 4];
    memset(texels, 0x5a, sizeof texels);
    if (!gl.make(j->dc, j->context))
        return 0;
    gl.gen_textures(1, &j->texture);
    gl.bind_texture(GL_TEXTURE_2D, j->texture);
    gl.tex_image(GL_TEXTURE_2D, 0, GL_RGBA, 16, 16, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
    gl.finish();
    return gl.make(NULL, NULL);
}

static DWORD WINAPI render(void *arg) {
    Job *j = arg;
    if (!gl.make(j->dc, j->context))
        return 0;
    for (int i = 0; i < j->frames; i++) {
        RECT a, b;
        GetClientRect(WindowFromDC(j->dc), &a);
        int ok = drawn(i & 1 ? 0x20c040 : 0x4020c0, 3, 3);
        GetClientRect(WindowFromDC(j->dc), &b);
        int moved = a.right != b.right || a.bottom != b.bottom;
        static int resized, excused;
        resized += moved;
        if (!ok) printf("observe frame %d wrong, client %ldx%ld then %ldx%ld\n", i, a.right, a.bottom, b.right, b.bottom);
        excused += !ok && moved;
        j->right += ok || moved;
        if (i == j->frames - 1) printf("observe resized %d excused %d\n", resized, excused);
        j->swapped += SwapBuffers(j->dc) != 0;
    }
    return gl.make(NULL, NULL);
}

static DWORD run_thread(LPTHREAD_START_ROUTINE f, Job *j, HWND resized) {
    DWORD result = 0;
    HANDLE t = CreateThread(NULL, 0, f, j, 0, NULL);
    double start = now();
    for (int k = 0; WaitForSingleObject(t, 0) == WAIT_TIMEOUT && now() - start < 60000; k++) {
        if (resized && k % 2 == 0)
            SetWindowPos(resized, NULL, 0, 0, 300 + k % 200, 200 + k % 150, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        pump(1);
    }
    check("a thread ends", GetExitCodeThread(t, &result) && result != STILL_ACTIVE);
    CloseHandle(t);
    return result;
}

static HWND shown(int cx, int cy, HDC *dc) {
    HWND w = make_window(WS_OVERLAPPEDWINDOW, NULL, cx, cy);
    ShowWindow(w, SW_SHOWNOACTIVATE);
    pump(50);
    *dc = GetDC(w);
    return w;
}

static void dummy(void) {
    HWND hidden = make_window(WS_OVERLAPPEDWINDOW, NULL, 16, 16);
    HDC hidden_dc = GetDC(hidden), dc;
    check("C-dummy a pixel format", set_format(hidden_dc));
    HGLRC first = gl.create(hidden_dc);
    check("C-dummy a context", first && gl.make(hidden_dc, first));
    printf("observe renderer %s\n", gl.string(GL_RENDERER));
    printf("observe version %s\n", gl.string(GL_VERSION));
    AttribsFn attribs = (AttribsFn)(void *)gl.proc("wglCreateContextAttribsARB");
    ChooseArbFn choose = (ChooseArbFn)(void *)gl.proc("wglChoosePixelFormatARB");
    check("C-dummy the extensions", attribs && choose);
    if (!attribs || !choose)
        return;

    HWND w = shown(320, 240, &dc);
    // DRAW_TO_WINDOW, SUPPORT_OPENGL, DOUBLE_BUFFER, PIXEL_TYPE RGBA, COLOR_BITS, DEPTH_BITS, STENCIL_BITS.
    static const int want[] = {0x2001, 1, 0x2010, 1, 0x2011, 1, 0x2013, 0x202B, 0x2014, 24, 0x2022, 24, 0x2023, 8, 0};
    int format = 0;
    UINT n = 0;
    PIXELFORMATDESCRIPTOR p;
    check("C-dummy wglChoosePixelFormatARB", choose(dc, want, NULL, 1, &format, &n) && n > 0);
    check("C-dummy DescribePixelFormat", DescribePixelFormat(dc, format, sizeof p, &p) >= format);
    check("C-dummy SetPixelFormat", SetPixelFormat(dc, format, &p) && GetPixelFormat(dc) == format);
    static const int core[] = {0x2091, 4, 0x2092, 6, 0x9126, 1, 0};
    HGLRC c = attribs(dc, NULL, core);
    check("C-dummy a core 4.6 context", c && gl.make(dc, c));
    check("C-dummy the first context goes", gl.destroy(first));
    ReleaseDC(hidden, hidden_dc);
    check("C-dummy its window goes", DestroyWindow(hidden));
    check("C-dummy it is current", gl.context() == c && gl.dc() == dc);
    check("C-dummy it is 4.6", strncmp(gl.string(GL_VERSION), "4.6", 3) == 0);
    check("C-dummy it draws", drawn(0xc02040, 5, 5) && SwapBuffers(dc) && gl.error() == 0);
    gl.make(NULL, NULL);
    check("C-dummy no context", gl.context() == NULL);
    check("C-dummy it is deleted", gl.destroy(c));
    DestroyWindow(w);
}

static void second(HDC dc, HGLRC a) {
    float colour[4] = {0};
    HGLRC b = gl.create(dc);
    check("C-second a context", b != NULL);
    check("C-second the first draws", gl.make(dc, a) && drawn(0xff0000, 5, 5));
    check("C-second the second draws", gl.make(dc, b) && drawn(0x0000ff, 5, 5) && SwapBuffers(dc));
    check("C-second the first again", gl.make(dc, a));
    gl.get_floats(GL_COLOR_CLEAR_VALUE, colour);
    check("C-second it kept its state", colour[0] == 1 && colour[2] == 0);
    check("C-second it draws again", drawn(0x00ff00, 5, 5) && SwapBuffers(dc));
    check("C-second the second is deleted", gl.destroy(b));
    check("C-second the first goes on", drawn(0x408020, 5, 5) && SwapBuffers(dc) && gl.error() == 0);
}

static void windows(HDC dc, HGLRC c) {
    HDC other_dc;
    HWND other = shown(200, 160, &other_dc);
    check("C-windows a pixel format", set_format(other_dc));
    for (int i = 0; i < 3; i++) {
        check("C-windows the other", gl.make(other_dc, c) && drawn(0x2040c0, 5, 5) && SwapBuffers(other_dc));
        check("C-windows the first", gl.make(dc, c) && drawn(0xc08020, 5, 5) && SwapBuffers(dc));
    }
    check("C-windows the other is destroyed", DestroyWindow(other));
    check("C-windows the first goes on", drawn(0x208040, 5, 5) && SwapBuffers(dc) && gl.error() == 0);
}

static void share(HDC dc, HGLRC c) {
    static unsigned char texels[16 * 16 * 4];
    Job j = {dc, gl.create(dc)};
    check("C-share wglShareLists", j.context && gl.share(c, j.context));
    check("C-share the upload", run_thread(upload, &j, NULL) && j.texture != 0);
    gl.bind_texture(GL_TEXTURE_2D, j.texture);
    gl.get_tex_image(GL_TEXTURE_2D, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
    check("C-share the texels", texels[0] == 0x5a && texels[sizeof texels - 1] == 0x5a && gl.error() == 0);
    check("C-share the other is deleted", gl.destroy(j.context));
    memset(texels, 0, sizeof texels);
    gl.get_tex_image(GL_TEXTURE_2D, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
    check("C-share the texture stays", texels[77] == 0x5a);
}

static void thread(HWND w, HDC dc, HGLRC c) {
    Job j = {dc, c};
    j.frames = 5000;
    gl.make(NULL, NULL);
    check("C-thread it ran", run_thread(render, &j, w));
    printf("observe C-thread: %d frames, %d swapped, %d right\n", j.frames, j.swapped, j.right);
    check("C-thread every frame", j.swapped == j.frames && j.right == j.frames);
    check("C-thread the context comes back", gl.make(dc, c) && drawn(0x802080, 5, 5) && SwapBuffers(dc));
}

static void destroyed(HWND w, HGLRC c) {
    HDC dc;
    check("C-destroy the window", DestroyWindow(w));
    fill(0x00ff00);
    gl.finish();
    w = shown(240, 200, &dc);
    check("C-destroy a new window", set_format(dc) && gl.make(dc, c));
    check("C-destroy the context goes on", drawn(0x8040c0, 5, 5) && SwapBuffers(dc));

    int good = 0;
    for (int i = 0; i < 40; i++) {
        HGLRC t = gl.create(dc);
        good += t && gl.make(dc, t) && drawn(0x101010 * (i % 15), 5, 5) && SwapBuffers(dc) && gl.make(NULL, NULL) &&
                gl.destroy(t);
    }
    check("C-many 40 contexts", good == 40);
    gl.make(NULL, NULL);
    check("C-destroy the context is deleted", gl.destroy(c));
    DestroyWindow(w);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    gl_environment(argc > 1 && strcmp(argv[1], "set-lavapipe") == 0);
    check("opengl32.dll loads", gl_load());
    if (fails)
        return verdict("m10_gl_contexts");
    HDC dc;
    HWND w = shown(320, 240, &dc);
    check("a pixel format", set_format(dc));
    HGLRC c = gl.create(dc);
    check("a context", c && gl.make(dc, c));
    if (fails)
        return verdict("m10_gl_contexts");
    thread(w, dc, c);
    return verdict("m10_gl_contexts");
}
