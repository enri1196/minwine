// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11: what Batman's d3dx9_43.dll and d3dx11_43.dll import from msvcrt.dll
// besides the C library: the class `exception`, and the descriptor table
// `__pioinfo` with `__badioinfo`. m11_wow64_msvcrt_exception builds it for x86.
//
// Self-checking against how the compiler uses the class and how programs
// declare the table (D1230). It finds the size of an `ioinfo` from where two
// descriptors have their handles, and prints it and the fields ("observe").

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

// "<name>: <v>", in decimal.
static void number(const char *name, unsigned v) {
    char digits[11];
    int at = 10;

    digits[at] = 0;
    do
        digits[--at] = (char)('0' + v % 10);
    while (v /= 10);
    put(name);
    put(": ");
    put(digits + at);
    put("\r\n");
}

// An entry's fields, no address or handle among them.
static void show(const char *name, const ioinfo *e, intptr_t handle) {
    put("observe ");
    put(name);
    put(e->osfhnd == handle ? ": its handle" : e->osfhnd == -1 ? ": handle -1" : e->osfhnd == -2 ? ": handle -2"
                                           : e->osfhnd ? ": another handle" : ": handle 0");
    number(", osfile", (BYTE)e->osfile);
    number("  pipech", (BYTE)e->pipech);
    number("  lockinitflag", *(const unsigned *)((const char *)(&e->osfhnd + 1) + 4));
}

// The size of an entry: the distance at which two descriptors in a row have
// their handles in the first block. Native run 51756426351 showed that the
// block's HeapSize does not tell it. 0 if there is none below 512.
static size_t find_stride(const char *block, int fd, HANDLE one, HANDLE two) {
    MEMORY_BASIC_INFORMATION m;
    const char *end;

    if (!block || !VirtualQuery(block, &m, sizeof m) || m.State != MEM_COMMIT)
        return 0;
    end = (const char *)m.BaseAddress + m.RegionSize;
    for (size_t s = sizeof(ioinfo); s < 512; s += sizeof(int))
        if (block + (fd + 1) * s + sizeof(ioinfo) <= end && *(HANDLE *)(block + fd * s) == one &&
            *(HANDLE *)(block + (fd + 1) * s) == two)
            return s;
    // No table of such entries: does the handle stand anywhere?
    for (const char *p = block; p + sizeof one <= end && p < block + 0x4000; p += sizeof(int))
        if (*(HANDLE *)p == one || *(HANDLE *)p == two)
            number(*(HANDLE *)p == one ? "observe first handle at" : "observe second handle at", (unsigned)(p - block));
    return 0;
}

// A handle of this program's own file: _open_osfhandle takes no event (native run C11, D1464).
static HANDLE own_file(void) {
    WCHAR name[MAX_PATH];

    GetModuleFileNameW(NULL, name, MAX_PATH);
    return CreateFileW(name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
}

static void descriptors(void) {
    ioinfo **table = proc("__pioinfo"), *bad = proc("__badioinfo");
    GET(int *, _errno, (void));
    GET(int, _open_osfhandle, (intptr_t, int));
    GET(intptr_t, _get_osfhandle, (int));
    GET(int, _setmode, (int, int));
    GET(int, _close, (int));
    HANDLE one = own_file(), two = own_file(), three = own_file();
    DWORD flags;
    int fd, second, last, next;

    show("__badioinfo", bad, -1);
    fd = _open_osfhandle((intptr_t)one, 0x8000);
    second = _open_osfhandle((intptr_t)two, 0x8000);
    number("observe first descriptor", fd);
    check("two descriptors in a row", fd > 2 && fd < 31 && second == fd + 1);
    if (fd < 0 || second != fd + 1)
        return;
    number("observe HeapSize of a block", table[0] ? (unsigned)HeapSize(GetProcessHeap(), 0, table[0]) : 0);
    stride = find_stride((const char *)table[0], fd, one, two);
    number("size of an ioinfo", (unsigned)stride);
    check("a block of the table", stride != 0);
    // In text mode: native run C32.
    check("__badioinfo", bad->osfhnd == -1 && (bad->osfile & 0xFF) == 0x80 && bad->pipech == 10);
    if (stride) {
        show("open descriptor", info(fd), (intptr_t)one);
        show("free descriptor", info(second + 1), -1);
        check("a descriptor's entry", info(fd)->osfhnd == (intptr_t)one && info(fd)->osfile == 1 &&
                                          info(fd)->pipech == 10);
        _setmode(fd, 0x4000);
        show("descriptor in text mode", info(fd), (intptr_t)one);
        check("its text mode", (info(fd)->osfile & 0xFF) == 0x81);
        info(fd)->osfhnd = (intptr_t)three;
        check("a handle a program stores", _get_osfhandle(fd) == (intptr_t)three);
        check("closed", !_close(fd) && info(fd)->osfhnd == -1 && !(info(fd)->osfile & 1));
        show("closed descriptor", info(fd), -1);
        check("with its handle", !GetHandleInformation(three, &flags) && GetHandleInformation(one, &flags));
    } else {
        one = three;
    }

    for (last = -1; (next = _open_osfhandle((intptr_t)one, 0x8000)) >= 0; last = next)
        ;
    number("observe last descriptor", last);
    number("observe errno then", *_errno());
    check("2048 descriptors", last == 2047 && *_errno() == 24);
    if (stride && last == 2047)
        check("the last one's entry", table[63] && info(last)->osfhnd == (intptr_t)one);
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
