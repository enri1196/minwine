// level: crt
// link: user32 gdi32 d3d11 dxgi
// cflags: -fms-extensions -fasynchronous-unwind-tables
//
// M10, D1089: what gdi32's SwapBuffers does to the swap interval of
// opengl32.dll. That DLL is m10_gl_fake.c's, copied beside the program: it
// says the interval each swap started with. Its frames are a D3D11 swap
// chain's, Present(0), so that a Vulkan swapchain presents the window as one
// does under a real OpenGL over Vulkan.
//
//   check B-plain      without a swapchain on the window a swap has the
//                      program's interval: OpenGL's own wait stays
//   check B-paced      with one, the first swap has it and the next ones have
//                      0, with the program's 1 back after each; each takes
//                      50 ms at most
//   check B-other      intervals 0, 2 and 3 are not touched; 1 is again
//   check B-window     a child window's and no device context: not touched
//   check B-fails      a swap that fails: FALSE, its last error, and the 1 back
//   check B-raises     an exception reaches the program's handler, with the 1
//                      back
//   check B-meanwhile  an interval set during the swap stays
//   check B-threads    of two swaps at once the first to end leaves the 0 to
//                      the other, and the second gives the 1 back
//   check B-lookups    the two functions are looked up once
//   check B-reload     opengl32.dll unloaded and loaded again
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. It needs a Wayland display and a Vulkan driver.
#define COBJMACROS
#include <initguid.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

#include <d3d11.h>

#include "m10_gl_fake.h"

#define RAISED 0xE0001089
#ifdef _WIN64
#define FAKE_DLL "m10_gl_fake.dll"
#else
#define FAKE_DLL "m11_wow64_gl_fake.dll"
#endif

static int fails;
static struct fake_state *gl;
static IDXGISwapChain *chain;
static HRESULT presented;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

/// A swap of `dc`: it succeeds, starts with interval `seen` and leaves
/// `after`.
static void swap(const char *what, HDC dc, int seen, int after) {
    int before = gl->swaps;
    BOOL r = SwapBuffers(dc);
    if (!r || gl->swaps != before + 1 || gl->seen != seen || gl->interval != after) {
        printf("FAIL %s: SwapBuffers %d, %d swaps, interval %d then %d, expected %d then %d\n", what, r,
               gl->swaps - before, gl->seen, gl->interval, seen, after);
        fails++;
    }
}

static BOOL present(HDC dc) {
    (void)dc;
    HRESULT r = IDXGISwapChain_Present(chain, 0, DXGI_PRESENT_ALLOW_TEARING);
    if (FAILED(r))
        presented = r;
    return TRUE;
}

static BOOL failing(HDC dc) {
    (void)dc;
    SetLastError(4321);
    return FALSE;
}

static BOOL raising(HDC dc) {
    (void)dc;
    RaiseException(RAISED, 0, 0, NULL);
    return TRUE;
}

/// The exception a swap of `dc` raises, 0 for none.
#ifdef _WIN64
static DWORD swap_caught(HDC dc) {
    DWORD code = 0;
    __try {
        SwapBuffers(dc);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
}
#else
// The compiler has no `__try` for x86 MinGW: a registration on the FS:[0]
// chain by hand, whose handler unwinds the frames below with longjmp.
static jmp_buf caught;
static volatile DWORD caught_code;

static EXCEPTION_DISPOSITION __cdecl catching(EXCEPTION_RECORD *record, void *frame, CONTEXT *context, void *dc) {
    (void)frame, (void)context, (void)dc;
    if (record->ExceptionFlags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND))
        return ExceptionContinueSearch;
    caught_code = record->ExceptionCode;
    longjmp(caught, 1);
}

static __attribute__((noinline)) DWORD swap_caught(HDC dc) {
    volatile struct {
        DWORD next;
        void *handler;
    } registration = {__readfsdword(0), (void *)catching};
    caught_code = 0;
    __writefsdword(0, (DWORD)&registration);
    if (!setjmp(caught))
        SwapBuffers(dc);
    __writefsdword(0, registration.next);
    return caught_code;
}
#endif

static BOOL changing(HDC dc) {
    gl->interval = 2;
    return present(dc);
}

static HANDLE inside[2], go[2];
static DWORD first;

/// A swap that says it is under way and ends when it is told to.
static BOOL waiting(HDC dc) {
    (void)dc;
    int i = GetCurrentThreadId() != first;
    SetEvent(inside[i]);
    WaitForSingleObject(go[i], 10000);
    return TRUE;
}

static DWORD WINAPI swapping(void *dc) {
    return SwapBuffers((HDC)dc);
}

static HWND make_window(HWND parent) {
    DWORD style = parent ? WS_CHILD : WS_POPUP;
    HWND w = CreateWindowA("m10_gl_swap_bracket", "m10_gl_swap_bracket", style | WS_VISIBLE, 40, 40, 320, 240, parent,
                           NULL, GetModuleHandleA(NULL), NULL);
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE))
        DispatchMessageA(&msg);
    return w;
}

static HMODULE load(void) {
    HMODULE m = LoadLibraryA("opengl32.dll");
    struct fake_state *(*state)(void) = (void *)(m ? GetProcAddress(m, "fake_state") : NULL);
    check("opengl32.dll is the fake", state != NULL);
    if (state)
        gl = state();
    return m;
}

static char dir[MAX_PATH], from[MAX_PATH + 32], to[MAX_PATH + 32];

/// The exit code. The fake does not stay beside the program, where every
/// other OpenGL program of the folder would load it.
static int done(void) {
    while (GetModuleHandleA("opengl32.dll") && FreeLibrary(GetModuleHandleA("opengl32.dll")))
        ;
    check("the fake is removed", DeleteFileA(to));
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}

int main(void) {
    GetModuleFileNameA(NULL, dir, MAX_PATH);
    *(strrchr(dir, '\\') + 1) = 0;
    snprintf(from, sizeof from, "%s" FAKE_DLL, dir);
    snprintf(to, sizeof to, "%sopengl32.dll", dir);
    check("the fake is copied", CopyFileA(from, to, FALSE));
    HMODULE module = load();
    if (!gl)
        return done();

    WNDCLASSA wc = {0};
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m10_gl_swap_bracket";
    RegisterClassA(&wc);
    HWND window = make_window(NULL), child = make_window(window);
    HDC dc = GetDC(window), child_dc = GetDC(child);
    check("the windows", dc && child_dc);

    swap("B-plain", dc, 1, 1);
    swap("B-plain again", dc, 1, 1);

    DXGI_SWAP_CHAIN_DESC desc = {0};
    desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 3;
    desc.OutputWindow = window;
    desc.Windowed = TRUE;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    desc.Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING;
    ID3D11Device *device = NULL;
    HRESULT r = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &desc,
                                              &chain, &device, NULL, NULL);
    check("a D3D11 swap chain", SUCCEEDED(r));
    if (FAILED(r))
        return done();
    // The driver's swapchain is there after the first Present.
    present(NULL);
    present(NULL);
    gl->swap = present;
    swap("B-paced the first", dc, 1, 1);
    LARGE_INTEGER start, end, hz;
    QueryPerformanceFrequency(&hz);
    QueryPerformanceCounter(&start);
    for (int i = 0; i < 20; i++)
        swap("B-paced", dc, 0, 1);
    QueryPerformanceCounter(&end);
    check("B-paced in time", (end.QuadPart - start.QuadPart) * 1000 / hz.QuadPart < 20 * 75);

    for (int i = 0; i < 4; i++) {
        static const int intervals[] = {0, 2, 3, 0};
        gl->interval = intervals[i];
        swap("B-other", dc, intervals[i], intervals[i]);
        swap("B-other again", dc, intervals[i], intervals[i]);
    }
    gl->interval = 1;
    swap("B-other back at 1, the first", dc, 1, 1);
    swap("B-other back at 1", dc, 0, 1);

    gl->swap = NULL;
    swap("B-window a child window", child_dc, 1, 1);
    swap("B-window no device context", NULL, 1, 1);
    swap("B-window the window", dc, 0, 1);

    gl->swap = failing;
    SetLastError(0);
    BOOL ok = SwapBuffers(dc);
    DWORD error = GetLastError();
    check("B-fails FALSE and the error", !ok && error == 4321);
    check("B-fails the interval", gl->seen == 0 && gl->interval == 1);

    gl->swap = raising;
    check("B-raises caught", swap_caught(dc) == RAISED);
    check("B-raises the interval", gl->seen == 0 && gl->interval == 1);
    gl->swap = present;
    swap("B-raises the next swap", dc, 0, 1);

    gl->swap = changing;
    swap("B-meanwhile", dc, 0, 2);
    gl->swap = present;
    swap("B-meanwhile the next swap", dc, 2, 2);
    gl->interval = 1;
    swap("B-meanwhile back at 1", dc, 0, 1);

    gl->swap = waiting;
    HANDLE thread[2];
    for (int i = 0; i < 2; i++) {
        inside[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
        go[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
    }
    for (int i = 0; i < 2; i++) {
        DWORD id;
        thread[i] = CreateThread(NULL, 0, swapping, dc, CREATE_SUSPENDED, &id);
        if (i == 0)
            first = id;
        ResumeThread(thread[i]);
        check("B-threads a swap is under way", WaitForSingleObject(inside[i], 10000) == WAIT_OBJECT_0);
        check("B-threads it has 0", gl->seen == 0 && gl->interval == 0);
    }
    SetEvent(go[0]);
    check("B-threads the first ends", WaitForSingleObject(thread[0], 10000) == WAIT_OBJECT_0);
    check("B-threads the other keeps the 0", gl->interval == 0);
    SetEvent(go[1]);
    check("B-threads the second ends", WaitForSingleObject(thread[1], 10000) == WAIT_OBJECT_0);
    check("B-threads the 1 is back", gl->interval == 1);

    check("B-lookups", gl->lookups == 2);
    check("every Present succeeded", SUCCEEDED(presented));

    // This program's reference and gdi32's.
    gl = NULL;
    FreeLibrary(module);
    FreeLibrary(module);
    check("B-reload unloaded", GetModuleHandleA("opengl32.dll") == NULL);
    load();
    if (gl) {
        gl->swap = present;
        swap("B-reload a swap", dc, 0, 1);
        swap("B-reload another", dc, 0, 1);
        check("B-reload no more lookups than needed", gl->lookups <= 2);
    }

    IDXGISwapChain_Release(chain);
    ID3D11Device_Release(device);
    DestroyWindow(window);
    return done();
}
