// level: crt
// cflags: -fms-extensions
// link: user32 gdi32
//
// M10 native observation (docs/zink-plan.md, slice 7): what the pixel-format
// functions, SwapBuffers and the WGL context functions answer, with Windows' own
// opengl32.dll and with Mesa's.
//
//   formats.*   the formats DescribePixelFormat lists, ChoosePixelFormat for
//               several descriptors, and SetPixelFormat a first and a second
//               time: the same format, another one, a bad one; with and without
//               a context on the window; what GetPixelFormat says after each
//   driver.*    the answers of whatever OpenGL is there: strings, extensions, a
//               clear read back, SwapBuffers and the window's pixel after it
//   dc.*        every function on a NULL, bad, memory, screen, released and
//               destroyed DC, and on windows without a pixel format
//   make.*      wglMakeCurrent on a DC of another format or none, and with a bad
//               context; the state after each failure
//   busy_*.*    a context current on another thread: made current, shared, deleted
//   delete.*    wglDeleteContext of the current context, a deleted one, none
//   destroyed.* a current context whose window is destroyed, and a new window
//   hidden.*    SwapBuffers at intervals 0 and 1 of wglSwapIntervalEXT, if there
//               is one, while the window is shown, hidden, covered, minimized
//               and shown again: how many in a second, and the longest
//
// The first part of a line is whose opengl32.dll answered: `system` runs the
// groups from a copy of the exe in an empty directory; `beside` runs them where
// the exe is, if an opengl32.dll is there (Mesa's, with lavapipe: m10_gl.h).
// Each group is a process of its own. Under minwine there is only `system`,
// which is Mesa's too.
//
// Observation only (m10_probe.h).
#include "m10_gl.h"
#include "m10_probe.h"

static PIXELFORMATDESCRIPTOR p;

/// A format like the usual one but not `not_this`: 0 when there is none.
static int another_format(HDC dc, int not_this) {
    int n = DescribePixelFormat(dc, 1, sizeof p, &p);
    for (int i = 1; i <= n; i++) {
        DescribePixelFormat(dc, i, sizeof p, &p);
        DWORD want = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
        if (i != not_this && (p.dwFlags & want) == want && p.iPixelType == PFD_TYPE_RGBA && p.cColorBits >= 24)
            return i;
    }
    return 0;
}

static int usual_format(HDC dc) {
    p = descriptor();
    return ChoosePixelFormat(dc, &p);
}

static HWND shown_window(HDC *dc) {
    HWND w = make_window(WS_POPUP, NULL, 200, 160);
    ShowWindow(w, SW_SHOWNOACTIVATE);
    pump(100);
    *dc = GetDC(w);
    return w;
}

static void where(void) {
    char path[MAX_PATH] = "", system[MAX_PATH];
    UINT n = GetSystemDirectoryA(system, sizeof system);
    HMODULE m = GetModuleHandleA("opengl32.dll");
    GetModuleFileNameA(m, path, sizeof path);
    SAY("opengl32: %s", !m ? "not loaded" : _strnicmp(path, system, n) ? "beside the exe" : "the system's");
}

// ---------------------------------------------------------------- formats.*

static void get(HDC dc, const char *after) {
    char name[64];
    snprintf(name, sizeof name, "get.after_%s", after);
    CALL(name, GetPixelFormat(dc));
}

static void formats(void) {
    HDC dc;
    HWND w = shown_window(&dc);
    where();
    CALL("get.first", GetPixelFormat(dc));
    int usual = usual_format(dc);
    where();
    int n = DescribePixelFormat(dc, 1, sizeof p, &p);
    SAY("count: %d", n);
    for (int i = 1; i <= n && i <= 48; i++) {
        DescribePixelFormat(dc, i, sizeof p, &p);
        SAY("format.%d: flags=%lx type=%u color=%u alpha=%u depth=%u stencil=%u accum=%u aux=%u", i, p.dwFlags,
            p.iPixelType, p.cColorBits, p.cAlphaBits, p.cDepthBits, p.cStencilBits, p.cAccumBits, p.cAuxBuffers);
    }
    CALL("describe.count_only", DescribePixelFormat(dc, 1, 0, NULL));
    CALL("describe.zero", DescribePixelFormat(dc, 0, sizeof p, &p));
    CALL("describe.minus_one", DescribePixelFormat(dc, -1, sizeof p, &p));
    CALL("describe.past_the_end", DescribePixelFormat(dc, n + 1, sizeof p, &p));
    CALL("describe.null", DescribePixelFormat(dc, 1, sizeof p, NULL));
    memset(&p, 0xcc, sizeof p);
    CALL("describe.eight_bytes", DescribePixelFormat(dc, 1, 8, &p));
    SAY("describe.eight_bytes.size: %u", p.nSize);

    CALL("choose.usual", usual_format(dc));
    p = descriptor(), p.dwFlags &= ~(DWORD)PFD_DOUBLEBUFFER;
    CALL("choose.single_buffer", ChoosePixelFormat(dc, &p));
    p = descriptor(), p.cColorBits = 16, p.cDepthBits = 16, p.cStencilBits = 0;
    CALL("choose.16_bits", ChoosePixelFormat(dc, &p));
    p = descriptor(), p.iPixelType = PFD_TYPE_COLORINDEX, p.cColorBits = 8;
    CALL("choose.color_index", ChoosePixelFormat(dc, &p));
    p = descriptor(), p.dwFlags = PFD_DRAW_TO_BITMAP | PFD_SUPPORT_OPENGL;
    CALL("choose.bitmap", ChoosePixelFormat(dc, &p));
    p = descriptor(), p.dwFlags |= PFD_STEREO;
    CALL("choose.stereo", ChoosePixelFormat(dc, &p));
    p = descriptor(), p.dwFlags = 0;
    CALL("choose.no_flags", ChoosePixelFormat(dc, &p));
    memset(&p, 0, sizeof p);
    CALL("choose.all_zero", ChoosePixelFormat(dc, &p));
    p = descriptor(), p.nVersion = 9;
    CALL("choose.version_9", ChoosePixelFormat(dc, &p));
    CALL("choose.null", ChoosePixelFormat(dc, NULL));

    get(dc, "choose");
    p = descriptor();
    CALL("set.zero", SetPixelFormat(dc, 0, &p));
    CALL("set.minus_one", SetPixelFormat(dc, -1, &p));
    CALL("set.past_the_end", SetPixelFormat(dc, n + 1, &p));
    get(dc, "bad_sets");
    CALL("set.first", SetPixelFormat(dc, usual, &p) ? 1 : 0);
    SAY("get.is_the_format: %d", GetPixelFormat(dc) == usual);
    CALL("set.same", SetPixelFormat(dc, usual, &p));
    CALL("set.same.null_descriptor", SetPixelFormat(dc, usual, NULL));
    CALL("set.same.past_the_end", SetPixelFormat(dc, n + 1, &p));
    int other = another_format(dc, usual);
    SAY("other_format: %d", other != 0);
    CALL("set.other", SetPixelFormat(dc, other, &p));
    SAY("get.after_other: %s", GetPixelFormat(dc) == usual ? "the first" : GetPixelFormat(dc) == other ? "the other"
                                                                                                      : "neither");
    CALL("set.other_again", SetPixelFormat(dc, other, &p));
    HDC second = GetDCEx(w, NULL, DCX_CACHE);
    SAY("second_dc: %s", second == dc ? "the same" : second ? "another" : "none");
    SAY("second_dc.get_is_the_same: %d", GetPixelFormat(second) == GetPixelFormat(dc));
    CALL("second_dc.set_same", SetPixelFormat(second, GetPixelFormat(dc), &p));
    ReleaseDC(w, second);

    gl_load();
    HGLRC c = gl.create(dc);
    SAY("context: %d", c != NULL);
    CALL("set.same.with_context", SetPixelFormat(dc, usual, &p));
    CALL("make", gl.make(dc, c));
    CALL("set.same.current", SetPixelFormat(dc, usual, &p));
    CALL("set.other.current", SetPixelFormat(dc, other, &p));
    SAY("get.after_current: %s", GetPixelFormat(dc) == usual ? "the first" : "not the first");
    CALL("swap", SwapBuffers(dc));
    gl.make(NULL, NULL);
    gl.destroy(c);
    CALL("set.same.context_gone", SetPixelFormat(dc, usual, &p));
    DestroyWindow(w);

    // opengl32's own functions, which gdi32 calls.
    int(WINAPI * wgl_get)(HDC) = (void *)GetProcAddress(gl.dll, "wglGetPixelFormat");
    BOOL(WINAPI * wgl_set)
    (HDC, int, const PIXELFORMATDESCRIPTOR *) = (void *)GetProcAddress(gl.dll, "wglSetPixelFormat");
    w = shown_window(&dc);
    p = descriptor();
    if (wgl_get && wgl_set) {
        CALL("wgl.set.first", wgl_set(dc, usual, &p));
        CALL("wgl.set.same", wgl_set(dc, usual, &p));
        CALL("wgl.set.other", wgl_set(dc, other, &p));
        SAY("wgl.get: %s", wgl_get(dc) == usual ? "the first" : "not the first");
    }
    DestroyWindow(w);
    // A descriptor that is not the format's, or none.
    w = shown_window(&dc);
    memset(&p, 0, sizeof p);
    CALL("set.first.zero_descriptor", SetPixelFormat(dc, usual, &p));
    DestroyWindow(w);
    w = shown_window(&dc);
    CALL("set.first.null_descriptor", SetPixelFormat(dc, usual, NULL));
    SAY("set.first.null_descriptor.get: %d", GetPixelFormat(dc) == usual);
    DestroyWindow(w);
}

// ---------------------------------------------------------------- driver.*

static void has(const char *name) { SAY("proc.%s: %d", name, gl.proc(name) != NULL); }

static void driver(void) {
    HDC dc;
    shown_window(&dc);
    CALL("load", gl_load());
    CALL("string.no_context", gl.string(GL_VERSION) != NULL);
    MADE("proc.no_context", gl.proc("wglSwapIntervalEXT"));
    int i = 0;
    CALL("choose", i = usual_format(dc));
    where();
    CALL("describe", DescribePixelFormat(dc, i, sizeof p, &p));
    SAY("flags: %lx generic=%d generic_accelerated=%d", p.dwFlags, (p.dwFlags & PFD_GENERIC_FORMAT) != 0,
        (p.dwFlags & PFD_GENERIC_ACCELERATED) != 0);
    CALL("set", SetPixelFormat(dc, i, &p));
    HGLRC c = NULL;
    MADE("create", c = gl.create(dc));
    CALL("make", gl.make(dc, c));
    if (!gl.context())
        return;
    SAY("vendor: %s", gl.string(GL_VENDOR));
    SAY("renderer: %s", gl.string(GL_RENDERER));
    SAY("version: %s", gl.string(GL_VERSION));
    const char *e = gl.string(GL_EXTENSIONS);
    SAY("extensions: %d characters", e ? (int)strlen(e) : -1);
    if (e && strlen(e) < 200)
        SAY("extensions.all: %s", e);
    has("wglGetExtensionsStringARB");
    has("wglCreateContextAttribsARB");
    has("wglSwapIntervalEXT");
    has("glGenBuffers");
    has("glClear");
    has("glNoSuchFunction");
    MADE("proc.none", gl.proc("glNoSuchFunction"));
    SAY("pixel: %d", drawn(0x4080c0, 5, 5));
    CALL("swap", SwapBuffers(dc));
    pump(100);
    SAY("GetPixel after the swap: %06lx", GetPixel(dc, 10, 10));
    SAY("glGetError: %x", gl.error());
}

// ---------------------------------------------------------------- dc.*

static void one_dc(HDC dc) {
    int i = 0;
    HGLRC c = NULL;
    CALL("get", GetPixelFormat(dc));
    CALL("describe_count", DescribePixelFormat(dc, 1, 0, NULL));
    CALL("describe", DescribePixelFormat(dc, 1, sizeof p, &p));
    p = descriptor();
    CALL("choose", i = ChoosePixelFormat(dc, &p));
    CALL("swap", SwapBuffers(dc));
    MADE("create", c = gl.create(dc));
    if (c)
        gl.destroy(c);
    CALL("make_none", gl.make(dc, NULL));
    CALL("set", SetPixelFormat(dc, i > 0 ? i : 1, &p));
    CALL("get_after", GetPixelFormat(dc) != 0);
    CALL("swap_after", SwapBuffers(dc));
    c = NULL;
    MADE("create_after", c = gl.create(dc));
    CALL("make_after", gl.make(dc, c));
    gl.make(NULL, NULL);
    if (c)
        gl.destroy(c);
}

/// A memory DC with a 64 by 64 bitmap of 32 bits.
static HDC dib_dc(void **bits) {
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 64, 64, 1, 32, BI_RGB}};
    HDC m = CreateCompatibleDC(NULL);
    SelectObject(m, CreateDIBSection(NULL, &info, DIB_RGB_COLORS, bits, NULL, 0));
    return m;
}

static void dc_null(void) { one_dc(NULL); }

static void dc_bad(void) { one_dc((HDC)(ULONG_PTR)0x7ffe4321); }

static void dc_memory(void) { one_dc(CreateCompatibleDC(NULL)); }

static void dc_memory_deleted(void) {
    HDC m = CreateCompatibleDC(NULL);
    DeleteDC(m);
    one_dc(m);
}

static void dc_dib(void) {
    void *bits;
    one_dc(dib_dc(&bits));
}

/// As a program that draws OpenGL into a bitmap asks.
static void dc_dib_bitmap_format(void) {
    void *bits;
    HDC m = dib_dc(&bits);
    int i = 0;
    HGLRC c = NULL;
    p = descriptor(), p.dwFlags = PFD_DRAW_TO_BITMAP | PFD_SUPPORT_OPENGL;
    CALL("choose", i = ChoosePixelFormat(m, &p));
    CALL("set", SetPixelFormat(m, i, &p));
    MADE("create", c = gl.create(m));
    CALL("make", gl.make(m, c));
    if (gl.context()) {
        fill(0x4080c0);
        gl.finish();
        GdiFlush();
        SAY("bits: %06x", *(unsigned *)bits & 0xffffff);
    }
}

static void dc_screen(void) { one_dc(GetDC(NULL)); }

static void dc_window(void) {
    HDC dc;
    shown_window(&dc);
    one_dc(dc);
}

static void dc_window_destroyed(void) {
    HDC dc;
    HWND w = shown_window(&dc);
    SAY("set_first: %d", set_format(dc));
    DestroyWindow(w);
    one_dc(dc);
}

static void dc_window_never_shown(void) { one_dc(GetDC(make_window(WS_POPUP, NULL, 200, 160))); }

static void dc_child_window(void) {
    HDC dc;
    one_dc(GetDC(make_window(WS_CHILD | WS_VISIBLE, shown_window(&dc), 50, 50)));
}

static void dc_message_window(void) {
    one_dc(GetDC(CreateWindowExA(0, "STATIC", "m10", WS_POPUP, 0, 0, 100, 100, HWND_MESSAGE, NULL, NULL, NULL)));
}

// STATIC has no DC of its own.
static HWND static_window(void) {
    return CreateWindowExA(0, "STATIC", "m10", WS_POPUP | WS_VISIBLE, 40, 40, 100, 100, NULL, NULL, NULL, NULL);
}

static void dc_released(void) {
    HWND w = static_window();
    HDC dc = GetDC(w);
    ReleaseDC(w, dc);
    one_dc(dc);
}

static void dc_whole_window(void) { one_dc(GetWindowDC(static_window())); }

// ---------------------------------------------------------------- contexts.*

static HANDLE ready, go;
static HDC thread_dc;
static HGLRC thread_context;

static DWORD WINAPI holder(void *arg) {
    (void)arg;
    CALL("thread.make", gl.make(thread_dc, thread_context));
    SetEvent(ready);
    WaitForSingleObject(go, 20000);
    SAY("thread.still_current: %d", gl.context() == thread_context);
    CALL("thread.error_after", gl.error());
    CALL("thread.swap_after", SwapBuffers(thread_dc));
    CALL("thread.make_none", gl.make(NULL, NULL));
    return 0;
}

static void current(const char *after, HGLRC c) {
    HGLRC now_current = gl.context();
    SAY("current.after_%s: %s", after, !now_current ? "none" : now_current == c ? "the same" : "another");
}

static void make(void) {
    HDC dc, other_dc, plain_dc;
    shown_window(&dc), shown_window(&other_dc), shown_window(&plain_dc);
    int usual = usual_format(dc), another = another_format(dc, usual);
    p = descriptor();
    SAY("formats: %d %d", SetPixelFormat(dc, usual, &p), another ? SetPixelFormat(other_dc, another, &p) : -1);
    CALL("make.none_none", gl.make(NULL, NULL));
    CALL("make.bad_context", gl.make(dc, (HGLRC)(ULONG_PTR)0x7ffe4321));
    HGLRC c = NULL;
    MADE("create", c = gl.create(dc));

    CALL("make", gl.make(dc, c));
    CALL("make.again", gl.make(dc, c));
    CALL("make.other_format", gl.make(other_dc, c));
    current("other_format", c);
    CALL("make.back", gl.make(dc, c));
    CALL("make.no_format", gl.make(plain_dc, c));
    current("no_format", c);
    CALL("make.back", gl.make(dc, c));
    CALL("make.null_dc", gl.make(NULL, c));
    current("null_dc", c);
    CALL("make.back", gl.make(dc, c));
    CALL("make.bad_context", gl.make(dc, (HGLRC)(ULONG_PTR)0x7ffe4321));
    current("bad_context", c);
    CALL("make.back", gl.make(dc, c));
    HDC m = CreateCompatibleDC(NULL);
    CALL("make.memory_dc", gl.make(m, c));
    current("memory_dc", c);
    DeleteDC(m);
    CALL("make.dc_none", gl.make(dc, NULL));
    current("dc_none", c);
}

/// A context current on another thread. `what`: 0 make it current here too, 1
/// share with it, 2 delete it.
static void busy(int what) {
    HDC dc;
    shown_window(&dc);
    SAY("format: %d", set_format(dc));
    HGLRC c = gl.create(dc), d = gl.create(dc);
    ready = CreateEventA(NULL, FALSE, FALSE, NULL), go = CreateEventA(NULL, FALSE, FALSE, NULL);
    thread_dc = dc, thread_context = c;
    HANDLE t = CreateThread(NULL, 0, holder, NULL, 0, NULL);
    WaitForSingleObject(ready, 20000);
    if (what == 0) {
        CALL("make", gl.make(dc, c));
        current("make", c);
        gl.make(NULL, NULL);
    } else if (what == 1) {
        CALL("share", gl.share(c, d));
        CALL("share_from", gl.share(d, c));
    } else {
        CALL("delete", gl.destroy(c));
    }
    SetEvent(go);
    WaitForSingleObject(t, 20000);
    CALL("make_after", gl.make(dc, c));
    current("make_after", c);
}

static void busy_make(void) { busy(0); }
static void busy_share(void) { busy(1); }
static void busy_delete(void) { busy(2); }

static void delete(void) {
    HDC dc;
    shown_window(&dc);
    SAY("format: %d", set_format(dc));
    HGLRC d = gl.create(dc);
    HGLRC e = NULL;
    MADE("create", e = gl.create(dc));
    CALL("make", gl.make(dc, e));
    CALL("current", gl.destroy(e));
    current("delete_current", e);
    CALL("string.after_delete", gl.string(GL_VERSION) != NULL);
    CALL("swap.after_delete", SwapBuffers(dc));
    CALL("again", gl.destroy(e));
    CALL("make.deleted", gl.make(dc, e));
    CALL("null", gl.destroy(NULL));
    CALL("bad", gl.destroy((HGLRC)(ULONG_PTR)0x7ffe4321));
    CALL("share.self", gl.share(d, d));
    CALL("share.null", gl.share(d, NULL));
    CALL("share.deleted", gl.share(d, e));
}

/// The window destroyed under a current context.
static void destroyed(void) {
    HDC dc;
    HWND w = shown_window(&dc);
    int usual = usual_format(dc);
    SAY("format: %d", set_format(dc));
    HGLRC f = NULL;
    MADE("create", f = gl.create(dc));
    CALL("make", gl.make(dc, f));
    SAY("draws: %d", drawn(0x4080c0, 5, 5));
    SAY("destroy: %d", DestroyWindow(w));
    current("destroy", f);
    SAY("dc.after_destroy: %s", !gl.dc() ? "none" : gl.dc() == dc ? "the same" : "another");
    CALL("get", GetPixelFormat(dc) != 0);
    CALL("swap", SwapBuffers(dc));
    fill(0x80c040);
    gl.finish();
    SAY("glGetError: %x", gl.error());
    CALL("string", gl.string(GL_VERSION) != NULL);
    CALL("make_after", gl.make(dc, f));
    current("make_after", f);
    HDC new_dc;
    HWND renewed = shown_window(&new_dc);
    p = descriptor();
    CALL("renewed.set", SetPixelFormat(new_dc, usual, &p));
    CALL("renewed.make", gl.make(new_dc, f));
    if (gl.context()) {
        SAY("renewed.draws: %d", drawn(0xc04080, 5, 5));
        CALL("renewed.swap", SwapBuffers(new_dc));
    }
    CALL("renewed.make_none", gl.make(NULL, NULL));
    CALL("renewed.delete", gl.destroy(f));
    DestroyWindow(renewed);
}

// ---------------------------------------------------------------- hidden.*

static void swaps(const char *what, HDC dc) {
    int n = 0, failed = 0;
    DWORD error = 0;
    double longest = 0, start = now();
    while (now() - start < 1000) {
        pump(0);
        fill(n & 1 ? 0x4080c0 : 0xc08040);
        double t = now();
        SetLastError(UNTOUCHED);
        if (!SwapBuffers(dc))
            failed++, error = GetLastError();
        t = now() - t;
        longest = t > longest ? t : longest;
        n++;
    }
    SAY("%s: %d swaps in %.0f ms, longest %.0f ms, %d failed, last error %lu", what, n, now() - start, longest, failed,
        error);
}

static void hidden(void) {
    HDC dc;
    HWND w = shown_window(&dc);
    set_format(dc);
    HGLRC c = gl.create(dc);
    if (!c || !gl.make(dc, c)) {
        SAY("no context");
        return;
    }
    IntervalFn interval = (IntervalFn)(void *)gl.proc("wglSwapIntervalEXT");
    SAY("wglSwapIntervalEXT: %d", interval != NULL);
    for (int i = 0; i < 2; i++) {
        char prefix[sizeof prefix_];
        strcpy(prefix, prefix_);
        snprintf(prefix_ + strlen(prefix_), sizeof prefix_ - strlen(prefix_), ".interval_%s",
                 !interval ? "none" : i ? "0" : "1");
        if (interval)
            CALL("set", interval(1 - i));
        swaps("shown", dc);
        ShowWindow(w, SW_HIDE);
        swaps("hidden", dc);
        ShowWindow(w, SW_SHOWNOACTIVATE);
        swaps("shown_again", dc);
        HWND cover = CreateWindowExA(WS_EX_TOPMOST, "STATIC", "cover", WS_POPUP | WS_VISIBLE, 0, 0,
                                     GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), NULL, NULL, NULL,
                                     NULL);
        UpdateWindow(cover);
        pump(200);
        swaps("covered", dc);
        DestroyWindow(cover);
        ShowWindow(w, SW_MINIMIZE);
        swaps("minimized", dc);
        ShowWindow(w, SW_RESTORE);
        swaps("restored", dc);
        strcpy(prefix_, prefix);
        if (!interval)
            break;
    }
}

static const struct {
    const char *name;
    void (*run)(void);
} groups[] = {{"formats", formats},
              {"driver", driver},
              {"dc.null", dc_null},
              {"dc.bad", dc_bad},
              {"dc.memory", dc_memory},
              {"dc.memory_deleted", dc_memory_deleted},
              {"dc.dib", dc_dib},
              {"dc.dib_bitmap_format", dc_dib_bitmap_format},
              {"dc.screen", dc_screen},
              {"dc.window", dc_window},
              {"dc.window_destroyed", dc_window_destroyed},
              {"dc.window_never_shown", dc_window_never_shown},
              {"dc.child_window", dc_child_window},
              {"dc.message_window", dc_message_window},
              {"dc.released", dc_released},
              {"dc.whole_window", dc_whole_window},
              {"make", make},
              {"busy_make", busy_make},
              {"busy_share", busy_share},
              {"busy_delete", busy_delete},
              {"delete", delete},
              {"destroyed", destroyed},
              {"hidden", hidden}};

static void variant(const char *name, const char *exe, const char *dir) {
    for (unsigned i = 0; i < sizeof groups / sizeof groups[0]; i++) {
        char args[64], label[64];
        snprintf(args, sizeof args, "%s %s", name, groups[i].name);
        snprintf(label, sizeof label, "%s.%s.end", name, groups[i].name);
        child(exe, args, dir, label);
    }
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 2) {
        snprintf(prefix_, sizeof prefix_, "%s.%s", argv[1], argv[2]);
        for (unsigned i = 0; i < sizeof groups / sizeof groups[0]; i++)
            if (strcmp(argv[2], groups[i].name) == 0) {
                // Its own steps say when opengl32.dll is there.
                if (i > 1)
                    gl_load();
                groups[i].run();
            }
        return 0;
    }
    char self[MAX_PATH], path[MAX_PATH], dir[MAX_PATH];
    GetModuleFileNameA(NULL, self, sizeof self);
    // An empty directory: no opengl32.dll but the system's is found there.
    GetCurrentDirectoryA(sizeof dir - 16, dir);
    strcat(dir, "\\alone");
    CreateDirectoryA(dir, NULL);
    snprintf(path, sizeof path, "%s\\m10_gl_probe.exe", dir);
    if (CopyFileA(self, path, FALSE))
        variant("system", path, dir);
    else
        printf("system: the copy failed, error=%lu\n", GetLastError());
    if (beside_exe("opengl32.dll", path)) {
        gl_environment(0);
        variant("beside", self, NULL);
    } else {
        printf("beside: no opengl32.dll beside the exe\n");
    }
    return 0;
}
