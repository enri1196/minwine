// level: kernel32-only
// cflags: -fno-builtin -O1 -fms-extensions
//
// What a function of the C runtime holds when the program's pointer is bad (D1464).
// A thread makes the call and catches the exception, as a program does whose own code
// goes on after it. Then another thread does something with the same stream, table or
// setting: it must not wait for the first. With ucrtbase.dll and with msvcrt.dll, both
// loaded by name. Checked by the program itself (D49): each line is `label yes|no`, and
// the exit code is the number of `no` lines.
#include <windows.h>
#ifdef __i386__
#include "seh32.h"
#endif

typedef void FILE;

static const char *dll;
static HMODULE module;
static int failures;
static char path[300];

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, n, &written, 0);
}

#define F(ret, name, args) ret(__cdecl *name) args = (void *)GetProcAddress(module, #name)

/// Nothing is there.
#define BAD ((void *)0x10)

static FILE *stream;
static int fd;

static int __cdecl nothing(void) { return 0; }
typedef int(__cdecl *Function)(void);

// ------------------------------------------------------------------- the calls

static void with_fputs(void) {
    F(int, fputs, (const char *, FILE *));
    fputs(BAD, stream);
}
static void with_fputws(void) {
    F(int, fputws, (const WCHAR *, FILE *));
    fputws(BAD, stream);
}
static void with_fwrite(void) {
    F(size_t, fwrite, (const void *, size_t, size_t, FILE *));
    fwrite(BAD, 1, 10000, stream);
}
static void with_fread(void) {
    F(size_t, fread, (void *, size_t, size_t, FILE *));
    F(void, rewind, (FILE *));
    rewind(stream);
    fread(BAD, 1, 3, stream);
}
static void with_fgets(void) {
    F(char *, fgets, (char *, int, FILE *));
    F(void, rewind, (FILE *));
    rewind(stream);
    fgets(BAD, 3, stream);
}
static void with_fgetws(void) {
    F(WCHAR *, fgetws, (WCHAR *, int, FILE *));
    F(void, rewind, (FILE *));
    rewind(stream);
    fgetws(BAD, 3, stream);
}
static void with_fsetpos(void) {
    F(int, fsetpos, (FILE *, const long long *));
    fsetpos(stream, BAD);
}
static void with_fgetpos(void) {
    F(int, fgetpos, (FILE *, long long *));
    fgetpos(stream, BAD);
}
static void with_freopen(void) {
    F(FILE *, freopen, (const char *, const char *, FILE *));
    freopen(BAD, "r", stream);
}
static void with_freopen_mode(void) {
    F(FILE *, freopen, (const char *, const char *, FILE *));
    freopen(path, BAD, stream);
}
static void with_vfprintf(void) {
    if (dll[0] == 'm') {
        F(int, vfprintf, (FILE *, const char *, va_list));
        void *args[2] = {BAD, BAD};
        vfprintf(stream, "%s", (va_list)args);
    } else {
        F(int, __stdio_common_vfprintf, (unsigned long long, FILE *, const char *, void *, va_list));
        void *args[2] = {BAD, BAD};
        __stdio_common_vfprintf(0, stream, "%s", 0, (va_list)args);
    }
}
static void with_vfprintf_format(void) {
    if (dll[0] == 'm') {
        F(int, vfprintf, (FILE *, const char *, va_list));
        vfprintf(stream, BAD, 0);
    } else {
        F(int, __stdio_common_vfprintf, (unsigned long long, FILE *, const char *, void *, va_list));
        __stdio_common_vfprintf(0, stream, BAD, 0, 0);
    }
}
static void with_write(void) {
    F(int, _write, (int, const void *, unsigned));
    _write(fd, BAD, 5);
}
static void with_read(void) {
    F(int, _read, (int, void *, unsigned));
    F(long, _lseek, (int, long, int));
    _lseek(fd, 0, 0);
    _read(fd, BAD, 2);
}
static void with_text(void (*call)(void)) {
    F(int, _setmode, (int, int));
    _setmode(fd, 0x4000);
    call();
}
static void with_write_text(void) { with_text(with_write); }
static void with_read_text(void) { with_text(with_read); }
static void with_setlocale(void) {
    F(char *, setlocale, (int, const char *));
    setlocale(0, BAD);
}
static void with_wsetlocale(void) {
    F(WCHAR *, _wsetlocale, (int, const WCHAR *));
    _wsetlocale(0, BAD);
}
static void with_putenv(void) {
    F(int, _putenv, (const char *));
    _putenv(BAD);
}
static void with_getenv(void) {
    F(char *, getenv, (const char *));
    getenv(BAD);
}
static void with_getenv_s(void) {
    F(int, getenv_s, (size_t *, char *, size_t, const char *));
    size_t n;
    getenv_s(&n, BAD, 5, "PATH");
}
static void with_dllonexit(void) {
    if (dll[0] == 'm') {
        F(void *, __dllonexit, (Function, void *, void *));
        __dllonexit(nothing, BAD, BAD);
    } else {
        F(int, _register_onexit_function, (void *, Function));
        _register_onexit_function(BAD, nothing);
    }
}
static int __cdecl faults(void) { return *(volatile int *)BAD; }
static void with_cexit(void) {
    F(void, _cexit, (void));
    F(void *, _onexit, (Function));
    F(int, _crt_atexit, (Function));
    if (_onexit)
        _onexit(faults);
    else
        _crt_atexit(faults);
    _cexit();
}
static void with_tmpnam(void) {
    F(char *, tmpnam, (char *));
    tmpnam(BAD);
}
static void with_searchenv(void) {
    F(void, _searchenv, (const char *, const char *, char *));
    _searchenv("kernel32.dll", BAD, BAD);
}

// ------------------------------------------------- what another thread does after

static void use_stream(void) {
    F(int, fflush, (FILE *));
    F(void, clearerr, (FILE *));
    clearerr(stream), fflush(stream);
}
static void use_streams(void) {
    F(FILE *, fopen, (const char *, const char *));
    F(int, fclose, (FILE *));
    F(int, _flushall, (void));
    FILE *f = fopen("NUL", "r");
    if (f)
        fclose(f);
    _flushall();
}
static void use_descriptor(void) {
    F(long, _lseek, (int, long, int));
    F(int, _dup, (int));
    F(int, _close, (int));
    _lseek(fd, 0, 0), _close(_dup(fd));
}
static void use_locale(void) {
    F(char *, setlocale, (int, const char *));
    setlocale(0, "C");
}
static void use_environment(void) {
    F(int, _putenv, (const char *));
    F(char *, getenv, (const char *));
    _putenv("M11_HELD=1"), getenv("M11_HELD");
}
static void use_exit(void) {
    F(void *, _onexit, (Function));
    F(int, _crt_atexit, (Function));
    if (_onexit)
        _onexit(nothing);
    else
        _crt_atexit(nothing);
}

static const struct {
    const char *label;
    void (*call)(void);
    void (*after)(void);
} cases[] = {
    {"fputs", with_fputs, use_stream},
    {"fputws", with_fputws, use_stream},
    {"fwrite", with_fwrite, use_stream},
    {"fread", with_fread, use_stream},
    {"fgets", with_fgets, use_stream},
    {"fgetws", with_fgetws, use_stream},
    {"fgetpos", with_fgetpos, use_stream},
    {"fsetpos", with_fsetpos, use_stream},
    {"printf of a bad text", with_vfprintf, use_stream},
    {"printf of a bad format", with_vfprintf_format, use_stream},
    {"_write", with_write, use_descriptor},
    {"_read", with_read, use_descriptor},
    {"_write in text mode", with_write_text, use_descriptor},
    {"_read in text mode", with_read_text, use_descriptor},
    {"setlocale", with_setlocale, use_locale},
    {"_wsetlocale", with_wsetlocale, use_locale},
    {"_putenv", with_putenv, use_environment},
    {"getenv", with_getenv, use_environment},
    {"getenv_s", with_getenv_s, use_environment},
    {"_searchenv", with_searchenv, use_environment},
    {"an exit function for a bad table", with_dllonexit, use_exit},
    {"tmpnam", with_tmpnam, use_streams},
    {"freopen of a bad name", with_freopen, use_stream},
    {"freopen in a bad mode", with_freopen_mode, use_stream},
    {"all streams", with_freopen, use_streams},
    {"an exit function that faults", with_cexit, use_exit},
};

static void __cdecl quiet(const void *a, const void *b, const void *c, unsigned d, ULONG_PTR e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
}

static DWORD __stdcall guarded(void *call) {
#ifdef __i386__
    struct frame32 f;
    if (GUARD32(f))
        ((void (*)(void))call)();
    unguard32(&f);
#else
    __try {
        ((void (*)(void))call)();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
#endif
    return 0;
}

static DWORD __stdcall plain(void *call) {
    ((void (*)(void))call)();
    return 0;
}

static int ends(DWORD(__stdcall *f)(void *), void *arg) {
    HANDLE thread = CreateThread(0, 0, f, arg, 0, 0);
    int ended = WaitForSingleObject(thread, 3000) == WAIT_OBJECT_0;
    CloseHandle(thread);
    return ended;
}

static void with(const char *name) {
    dll = name, module = LoadLibraryA(name);
    F(void *, _set_invalid_parameter_handler, (void *));
    F(FILE *, fopen, (const char *, const char *));
    F(int, _open, (const char *, int, int));
    F(int, _write, (int, const void *, unsigned));
    if (_set_invalid_parameter_handler)
        _set_invalid_parameter_handler(quiet);
    fd = _open(path, 0x8302, 0600);
    _write(fd, "abcdef\r\n", 8);
    for (int i = 0; i < (int)(sizeof cases / sizeof *cases); i++) {
        // A stream of its own: what one call left held does not count for the next.
        stream = fopen(path, "r+");
        int ok = ends(guarded, (void *)cases[i].call) && ends(plain, (void *)cases[i].after);
        out(dll), out(" "), out(cases[i].label), out(ok ? " yes\n" : " no\n");
        failures += !ok;
    }
}

void entry(void) {
    static const char name[] = "m11_crt_held.tmp";
    DWORD n = GetTempPathA(260, path);
    for (int i = 0; i < (int)sizeof name; i++)
        path[n + i] = name[i];
    with("ucrtbase.dll");
    with("msvcrt.dll");
    DeleteFileA(path);
    ExitProcess((unsigned)failures);
}
