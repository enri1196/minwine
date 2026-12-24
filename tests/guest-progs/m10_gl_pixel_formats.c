// level: crt
// cflags: -fms-extensions
// link: user32 gdi32
//
// M10, D1092: what gdi32's pixel-format functions and SwapBuffers answer besides
// a format: values and last errors, by native run 51442191743 (the lines
// "system." of m10_gl_probe, Windows' own opengl32).
//
//   check P-index    a format that does not exist is 87, for DescribePixelFormat
//                    and SetPixelFormat alike, also on a window that has one
//   check P-get      a window without a format is 0, with an error (2000) once
//                    the program called SetPixelFormat
//   check P-again    a window's format once more is TRUE, another is FALSE with
//                    2000 and changes nothing
//   check P-memory   a memory DC has formats, takes none, and has nothing to swap
//   check P-swap     a swap of a window without a format is FALSE with 6
//   check P-none     NULL, no handle, a deleted, a released DC and one of a
//                    destroyed window are 0 with 6 for each function; Windows
//                    has 50 at times for a deleted or destroyed one (D1097)
//   observe          a format and another one without opengl32.dll loaded
//
// The program has opengl32.dll loaded, as each one that draws with OpenGL does. In
// run 51456555842 it had not, and Windows then forgot a window's format after each
// call (D1095); the group formats of m10_gl_probe had kept it loaded by accident.
//
// These are the rules of Windows' opengl32.dll: with Mesa's beside the exe Windows
// passes Mesa's answers on. So on Windows a run beside one goes on as a copy in a
// folder of its own. Self-checking (D49): "FAIL <what>" for each difference and
// the failure count as the exit code. It needs a display.
#include "m10_probe.h"

static int fails;

// The result and the last error of one call; an error of -1 is one left alone.
#define WANT(what, expr, result, code) WANT2(what, expr, result, code, code)
#define WANT2(what, expr, result, code, other)                                                                         \
    do {                                                                                                               \
        SetLastError(UNTOUCHED);                                                                                       \
        long long r_ = (long long)(expr);                                                                              \
        long e_ = (long)GetLastError();                                                                                \
        e_ = e_ == UNTOUCHED ? -1 : e_;                                                                                \
        if (r_ != (long long)(result) || (e_ != (code) && e_ != (other))) {                                            \
            printf("FAIL %s: %lld error %ld, not %lld error %ld\n", what, r_, e_, (long long)(result), (long)(code));  \
            fails++;                                                                                                   \
        }                                                                                                              \
    } while (0)

static PIXELFORMATDESCRIPTOR p;

static void descriptor(void) {
    memset(&p, 0, sizeof p);
    p.nSize = sizeof p, p.nVersion = 1;
    p.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    p.iPixelType = PFD_TYPE_RGBA, p.cColorBits = 32, p.cDepthBits = 24, p.cStencilBits = 8;
}

static HWND make(const char *class) {
    return CreateWindowA(class, "", WS_POPUP | WS_VISIBLE, 40, 40, 64, 48, NULL, NULL, GetModuleHandleA(NULL), NULL);
}

/// Every function for a DC that is none, once SetPixelFormat was called.
/// `gone`: it was one, for which Windows' error is 50 in some runs.
static void none(const char *what, HDC dc, int gone) {
    long other = gone ? ERROR_NOT_SUPPORTED : ERROR_INVALID_HANDLE;
    char name[64];
#define NAME(f) (snprintf(name, sizeof name, "P-none %s, %s", what, f), name)
    descriptor();
    WANT2(NAME("ChoosePixelFormat"), ChoosePixelFormat(dc, &p), 0, ERROR_INVALID_HANDLE, other);
    WANT2(NAME("DescribePixelFormat"), DescribePixelFormat(dc, 1, sizeof p, &p), 0, ERROR_INVALID_HANDLE, other);
    WANT2(NAME("SetPixelFormat"), SetPixelFormat(dc, 1, &p), 0, ERROR_INVALID_HANDLE, other);
    WANT(NAME("GetPixelFormat"), GetPixelFormat(dc), 0, ERROR_INVALID_PIXEL_FORMAT);
    WANT(NAME("SwapBuffers"), SwapBuffers(dc), 0, ERROR_INVALID_HANDLE);
#undef NAME
}

static int test(void) {
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "shared dc";
    RegisterClassA(&wc);
    wc.style = CS_OWNDC, wc.lpszClassName = "own dc";
    RegisterClassA(&wc);

    HMODULE gl = LoadLibraryA("opengl32.dll");
    HWND w = make("own dc");
    HDC dc = GetDC(w);
    WANT("P-get before any call", GetPixelFormat(dc), 0, -1);
    descriptor();
    // The first use of opengl32 leaves an error behind though it succeeds.
    int usual = ChoosePixelFormat(dc, &p), count = DescribePixelFormat(dc, 1, sizeof p, &p);
    printf("observe a format: %d of more than one: %d\n", usual > 0, count > 1);
    if (usual <= 0 || count <= 1)
        return ++fails;
    WANT("P-get after ChoosePixelFormat", GetPixelFormat(dc), 0, -1);
    WANT("P-swap before a format", SwapBuffers(dc), 0, ERROR_INVALID_HANDLE);

    const int bad[] = {0, -1, count + 1};
    for (int i = 0; i < 3; i++) {
        WANT("P-index DescribePixelFormat", DescribePixelFormat(dc, bad[i], sizeof p, &p), 0, ERROR_INVALID_PARAMETER);
        descriptor();
        WANT("P-index SetPixelFormat", SetPixelFormat(dc, bad[i], &p), 0, ERROR_INVALID_PARAMETER);
    }
    WANT("P-get after SetPixelFormat failed", GetPixelFormat(dc), 0, ERROR_INVALID_PIXEL_FORMAT);

    int other = usual == 1 ? 2 : 1;
    WANT("P-again the first", SetPixelFormat(dc, usual, &p) != 0, 1, -1);
    WANT("P-again the same", SetPixelFormat(dc, usual, &p), 1, -1);
    WANT("P-again the same without a descriptor", SetPixelFormat(dc, usual, NULL), 1, -1);
    WANT("P-again another", SetPixelFormat(dc, other, &p), 0, ERROR_INVALID_PIXEL_FORMAT);
    WANT("P-again another once more", SetPixelFormat(dc, other, &p), 0, ERROR_INVALID_PIXEL_FORMAT);
    WANT("P-again the format stays", GetPixelFormat(dc), usual, -1);
    WANT("P-index on a window with a format", SetPixelFormat(dc, count + 1, &p), 0, ERROR_INVALID_PARAMETER);

    HDC memory = CreateCompatibleDC(NULL);
    WANT("P-memory a format", DescribePixelFormat(memory, 1, sizeof p, &p) > 1, 1, -1);
    descriptor();
    WANT("P-memory ChoosePixelFormat", ChoosePixelFormat(memory, &p) > 0, 1, -1);
    WANT("P-memory SetPixelFormat", SetPixelFormat(memory, usual, &p), 0, -1);
    WANT("P-memory GetPixelFormat", GetPixelFormat(memory), 0, ERROR_INVALID_PIXEL_FORMAT);
    WANT("P-memory SwapBuffers", SwapBuffers(memory), 1, -1);

    none("NULL", NULL, 0);
    none("no handle", (HDC)(ULONG_PTR)0x7ffe4321, 0);
    DeleteDC(memory);
    none("a deleted DC", memory, 1);
    DestroyWindow(w);
    none("a destroyed window's", dc, 1);
    w = make("shared dc");
    dc = GetDC(w);
    ReleaseDC(w, dc);
    none("a released DC", dc, 0);
    DestroyWindow(w);

    FreeLibrary(gl);
    int before = GetModuleHandleA("opengl32.dll") != NULL;
    w = make("own dc");
    dc = GetDC(w);
    descriptor();
    int first = SetPixelFormat(dc, usual, &p), get = GetPixelFormat(dc), second = SetPixelFormat(dc, other, &p);
    printf("observe after FreeLibrary: loaded %d, a format %d, GetPixelFormat has it %d, another format %d, loaded %d\n",
           before, first, get == usual, second, GetModuleHandleA("opengl32.dll") != NULL);
    DestroyWindow(w);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}

int main(int argc, char **argv) {
    static char exe[MAX_PATH], dll[MAX_PATH + 16], folder[MAX_PATH + 16], copy[MAX_PATH + 32];
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && strcmp(argv[1], "test") == 0)
        return test();
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(copy, sizeof copy, "%s", exe);
    strrchr(copy, '\\')[1] = 0;
    snprintf(dll, sizeof dll, "%sopengl32.dll", copy);
    if (GetFileAttributesA(dll) == INVALID_FILE_ATTRIBUTES)
        return test();
    snprintf(folder, sizeof folder, "%spixel_formats", copy);
    snprintf(copy, sizeof copy, "%s\\m10_gl_pixel_formats.exe", folder);
    CreateDirectoryA(folder, NULL);
    if (!CopyFileA(exe, copy, FALSE)) {
        printf("FAIL a copy of its own: error %lu\n", GetLastError());
        return 1;
    }
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    char line[sizeof copy + 16];
    snprintf(line, sizeof line, "\"%s\" test", copy);
    if (CreateProcessA(copy, line, NULL, NULL, TRUE, 0, NULL, folder, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, 60000);
        GetExitCodeProcess(pi.hProcess, &code);
    }
    DeleteFileA(copy);
    RemoveDirectoryA(folder);
    return (int)code;
}
