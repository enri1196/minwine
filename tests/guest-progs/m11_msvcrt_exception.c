// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11: what Batman's d3dx9_43.dll and d3dx11_43.dll import from msvcrt.dll
// besides the C library: the class `exception`, and the descriptor table
// `__pioinfo` with `__badioinfo`. m11_wow64_msvcrt_exception builds it for x86.
//
// Self-checking against how the compiler uses the class and how programs
// declare the table (D1230). It finds the size of an `ioinfo` from its block,
// as such programs do, and prints it.

#define WIN32_LEAN_AND_MEAN
#include <stddef.h>
#include <windows.h>

// memcpy and memset, in both widths.
#include "nocrt32.h"

#ifdef __i386__
#define MEMBER __thiscall
#define DEFAULT "??0exception@@QAE@XZ"
#define TEXT_COPY "??0exception@@QAE@ABQBD@Z"
#define TEXT_SHARED "??0exception@@QAE@ABQBDH@Z"
#define COPY "??0exception@@QAE@ABV0@@Z"
#define ASSIGN "??4exception@@QAEAAV0@ABV0@@Z"
#define DESTROY "??1exception@@UAE@XZ"
#define WHAT "?what@exception@@UBEPBDXZ"
#else
#define MEMBER
#define DEFAULT "??0exception@@QEAA@XZ"
#define TEXT_COPY "??0exception@@QEAA@AEBQEBD@Z"
#define TEXT_SHARED "??0exception@@QEAA@AEBQEBDH@Z"
#define COPY "??0exception@@QEAA@AEBV0@@Z"
#define ASSIGN "??4exception@@QEAAAEAV0@AEBV0@@Z"
#define DESTROY "??1exception@@UEAA@XZ"
#define WHAT "?what@exception@@UEBAPEBDXZ"
#endif

typedef struct exception {
    const struct vftable *vftable;
    const char *what;
    int do_free;
} exception;

typedef struct vftable {
    void *(MEMBER *delete)(exception *, unsigned);
    const char *(MEMBER *what)(const exception *);
} vftable;

typedef struct {
    intptr_t osfhnd;
    char osfile;
    char pipech;
} ioinfo;

static HANDLE out;
static HMODULE crt;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void *proc(const char *name) {
    void *p = (void *)GetProcAddress(crt, name);

    if (!p) {
        put("missing: ");
        put(name);
        put("\r\n");
        ExitProcess(99);
    }
    return p;
}

#define GET(ret, name, args) ret(__cdecl *name) args = (ret(__cdecl *) args)proc(#name)

static void members(void) {
    exception *(MEMBER *construct)(exception *) = proc(DEFAULT);
    exception *(MEMBER *from_text)(exception *, const char *const *) = proc(TEXT_COPY);
    exception *(MEMBER *from_static)(exception *, const char *const *, int) = proc(TEXT_SHARED);
    exception *(MEMBER *copy)(exception *, const exception *) = proc(COPY);
    exception *(MEMBER *assign)(exception *, const exception *) = proc(ASSIGN);
    void(MEMBER * destroy)(exception *) = proc(DESTROY);
    const char *(MEMBER *what)(const exception *) = proc(WHAT);
    const vftable *vt = proc("??_7exception@@6B@");
    GET(void *, malloc, (size_t));
    const char *text = "a text";
    exception a, b, c, d, *p;
    size_t *array;

    memset(&a, 0xCC, sizeof a);
    check("default constructor", construct(&a) == &a && a.vftable == vt && !a.what && !a.do_free);
    check("what without a text", !lstrcmpA(what(&a), "Unknown exception"));
    memset(&b, 0xCC, sizeof b);
    check("from a text", from_text(&b, &text) == &b && b.vftable == vt && b.what != text && b.do_free &&
                             !lstrcmpA(what(&b), text));
    memset(&c, 0xCC, sizeof c);
    check("from a static text", from_static(&c, &text, 1) == &c && c.vftable == vt && c.what == text && !c.do_free);
    check("what", what(&c) == text);

    memset(&d, 0xCC, sizeof d);
    check("copy of its own text", copy(&d, &b) == &d && d.vftable == vt && d.what != b.what && d.do_free &&
                                      !lstrcmpA(d.what, text));
    check("assignment", assign(&d, &c) == &d && d.what == text && !d.do_free);
    check("assignment of its own text", assign(&d, &b) == &d && d.what != b.what && d.do_free &&
                                            !lstrcmpA(d.what, text));
    check("assignment to itself", assign(&d, &d) == &d && !lstrcmpA(d.what, text));
    memset(&a, 0xCC, sizeof a);
    check("copy of a static text", copy(&a, &c) == &a && a.what == text && !a.do_free);
    destroy(&b);
    check("the copy outlives it", !lstrcmpA(d.what, text));
    destroy(&d);
    destroy(&c);
    destroy(&a);

    check("vftable: what", vt->what(from_static(&a, &text, 1)) == text);
    p = malloc(sizeof *p);
    from_text(p, &text);
    check("vftable: delete", vt->delete(p, 1) == p);
    from_text(&a, &text);
    check("vftable: destroy", vt->delete(&a, 0) == &a);
    array = malloc(sizeof *array + 2 * sizeof *p);
    array[0] = 2;
    p = (exception *)(array + 1);
    from_text(p, &text);
    from_text(p + 1, &text);
    check("vftable: delete[]", vt->delete(p, 3) == array);
}

// The decorated name in the type descriptor the word before the vftable
// leads to.
static void type_name(void) {
    void *const *vt = proc("??_7exception@@6B@");
    const DWORD *locator = vt[-1];
    const char *type;

    if (!locator) {
        check("run-time type", FALSE);
        return;
    }
#ifdef __i386__
    type = (const char *)locator[3];
#else
    type = (const char *)locator - locator[5] + locator[3];
#endif
    check("run-time type", !lstrcmpA(type + 2 * sizeof(void *), ".?AVexception@@"));
}

static size_t stride;

static ioinfo *info(int fd) {
    ioinfo **table = proc("__pioinfo");
    return (ioinfo *)((char *)table[fd / 32] + (fd % 32) * stride);
}

static void descriptors(void) {
    ioinfo **table = proc("__pioinfo"), *bad = proc("__badioinfo");
    GET(int *, _errno, (void));
    GET(int, _open_osfhandle, (intptr_t, int));
    GET(intptr_t, _get_osfhandle, (int));
    GET(int, _setmode, (int, int));
    GET(int, _close, (int));
    HANDLE one = CreateEventW(NULL, FALSE, FALSE, NULL), two = CreateEventW(NULL, FALSE, FALSE, NULL);
    char line[40];
    int fd, last, next;

    stride = table[0] ? HeapSize(GetProcessHeap(), 0, table[0]) / 32 : 0;
    lstrcpyA(line, "size of an ioinfo: 00\r\n");
    line[19] += stride / 10 % 10;
    line[20] += stride % 10;
    put(line);
    if (!stride || stride == (size_t)-1 / 32) {
        check("a block of the table", FALSE);
        return;
    }
    check("__badioinfo", bad->osfhnd == -1 && !bad->osfile && bad->pipech == 10);
    fd = _open_osfhandle((intptr_t)one, 0x8000);
    check("a descriptor's entry", fd > 2 && info(fd)->osfhnd == (intptr_t)one && info(fd)->osfile == 1 &&
                                      info(fd)->pipech == 10);
    _setmode(fd, 0x4000);
    check("its text mode", (info(fd)->osfile & 0xFF) == 0x81);
    info(fd)->osfhnd = (intptr_t)two;
    check("a handle a program stores", _get_osfhandle(fd) == (intptr_t)two);
    check("closed", !_close(fd) && info(fd)->osfhnd == -1 && !(info(fd)->osfile & 1));
    check("with its handle", !SetEvent(two) && SetEvent(one));

    for (last = -1; (next = _open_osfhandle((intptr_t)one, 0x8000)) >= 0; last = next)
        ;
    check("2048 descriptors", last == 2047 && *_errno() == 24);
    check("the last one's entry", last == 2047 && table[63] && info(last)->osfhnd == (intptr_t)one);
}

static void run(void) {
    GET(unsigned long, _getdrives, (void));

    members();
    type_name();
    descriptors();
    check("_getdrives", _getdrives() == GetLogicalDrives());
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    crt = LoadLibraryA("msvcrt.dll");
    if (!crt)
        ExitProcess(98);
    run();
    ExitProcess(fails);
}
