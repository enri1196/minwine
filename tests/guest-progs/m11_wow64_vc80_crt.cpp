// arch: x86
// level: kernel32-only
// abi: msvc
// link: msvcr80_cxx msvcp80_cxx
// rc: m11_wow64_vc80_crt.rc
//
// M11, D1637: a 32-bit program of Visual C++ 2005: it names the assembly
// Microsoft.VC80.CRT in its manifest and imports msvcr80.dll and msvcp80.dll. The
// compiler makes the calls, as Visual C++'s does. The layout of std::string is
// the one that nvtt.dll of Batman: Arkham City has inlined.
//
// It passes over minwine's own runtime and over Microsoft's, when one is
// installed. "runtime:" says which of the two it has.
#include "msvc_abi.h"

extern "C" {
__declspec(dllimport) unsigned long __stdcall GetModuleFileNameA(void *, char *, unsigned long);
__declspec(dllimport) void *__stdcall GetModuleHandleA(const char *);
__declspec(dllimport) unsigned long __stdcall GetTempPathA(unsigned long, char *);
__declspec(dllimport) int __stdcall SetCurrentDirectoryA(const char *);
__declspec(dllimport) int __stdcall DeleteFileA(const char *);
#define CRT __declspec(dllimport)
CRT void *__cdecl malloc(unsigned);
CRT void __cdecl free(void *);
CRT void *__cdecl realloc(void *, unsigned);
CRT void *__cdecl _aligned_malloc(unsigned, unsigned);
CRT void __cdecl _aligned_free(void *);
CRT int __cdecl fopen_s(void **, const char *, const char *);
CRT unsigned __cdecl fwrite(const void *, unsigned, unsigned, void *);
CRT unsigned __cdecl fread(void *, unsigned, unsigned, void *);
CRT int __cdecl fseek(void *, long, int);
CRT long __cdecl ftell(void *);
CRT int __cdecl fclose(void *);
CRT int __cdecl feof(void *);
CRT int *__cdecl _errno(void);
CRT void *__cdecl _encode_pointer(void *);
CRT void *__cdecl _decode_pointer(void *);
CRT void *__cdecl _encoded_null(void);
CRT int __cdecl strcpy_s(char *, unsigned, const char *);
}
extern "C" __declspec(dllimport) void __cdecl terminate_import(void) __asm__("?terminate@@YAXXZ");
extern "C" void __cdecl vc80_terminate(void) { terminate_import(); }
#pragma comment(linker, "/alternatename:___std_terminate=_vc80_terminate")

void __cdecl operator delete(void *p, unsigned) noexcept { free(p); }

namespace std {
class __declspec(dllimport) exception {
  public:
    exception();
    exception(const char *const &);
    exception(const exception &);
    virtual ~exception();
    virtual const char *what() const;

  private:
    const char *text;
    int own;
};
template <class T> struct char_traits {};
template <class T> class allocator {};
template <class C, class T, class A> class basic_string {
  public:
    __declspec(dllimport) basic_string(const char *);
    __declspec(dllimport) basic_string(const basic_string &);
    __declspec(dllimport) ~basic_string();
    // As Visual C++ 2005 inlines them.
    const char *c_str() const { return capacity < 16 ? inside : pointer; }
    unsigned allocator_word;
    union {
        char inside[16];
        char *pointer;
    };
    unsigned size, capacity;
};
typedef basic_string<char, char_traits<char>, allocator<char>> string;
} // namespace std

static int is(const char *a, const char *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

static void strings() {
    static const char longer[] = "a text of more than fifteen characters";
    check("the size of a string", sizeof(std::string) == 28);
    std::string a("fifteen letters"), b(longer), c("sixteen letters!");
    check("a text in the object", is(a.c_str(), "fifteen letters") && a.size == 15 && a.capacity == 15);
    check("a text in a block", is(b.c_str(), longer) && b.size == sizeof longer - 1 && b.capacity == 47);
    check("sixteen characters", is(c.c_str(), "sixteen letters!") && c.size == 16 && c.capacity == 31);
    {
        std::string d(a), e(b);
        check("a copy of each", is(d.c_str(), a.c_str()) && d.capacity == 15 && is(e.c_str(), longer) &&
                                    e.c_str() != b.c_str() && e.size == b.size);
        e.pointer[0] = 'A';
    }
    check("the copied string stays", is(b.c_str(), longer));
}

struct Failure : std::exception {
    std::string text;
    explicit Failure(const std::string &t) : text(t) {}
    const char *what() const override { return text.c_str(); }
};

static void fail(int how) {
    const char *text = "the runtime's own exception";
    if (how == 0) throw std::exception(text);
    if (how == 1) throw std::exception();
    throw Failure("an exception of the program with a string in it");
}

static void exceptions() {
    static const char *const texts[] = {"the runtime's own exception", "Unknown exception",
                                        "an exception of the program with a string in it"};
    for (int how = 0; how < 3; how++) {
        int right = 0;
        try {
            fail(how);
        } catch (const std::exception &e) {
            right = is(e.what(), texts[how]);
        }
        check(texts[how], right);
    }
    int copied = 0;
    try {
        fail(0);
    } catch (std::exception e) {
        copied = is(e.what(), texts[0]);
    }
    check("caught by value", copied);
}

static void files() {
    char dir[260], b[32] = "";
    void *f = nullptr;
    GetTempPathA(sizeof dir, dir);
    SetCurrentDirectoryA(dir);
    check("a file that is not there", fopen_s(&f, "minwine-vc80-none", "rb") == 2 && !f && *_errno() == 2);
    check("a new file", !fopen_s(&f, "minwine-vc80.tmp", "w+b") && f);
    check("written", fwrite("0123456789", 1, 10, f) == 10 && ftell(f) == 10);
    check("read", !fseek(f, 4, 0) && fread(b, 1, sizeof b, f) == 6 && is(b, "456789") && feof(f));
    check("closed", !fclose(f) && DeleteFileA("minwine-vc80.tmp"));
}

static void memory() {
    char *p = (char *)malloc(10);
    check("strcpy_s", !strcpy_s(p, 10, "a block"));
    p = (char *)realloc(p, 100000);
    check("a larger block", p && is(p, "a block"));
    free(p);
    void *a = _aligned_malloc(100, 64);
    check("an aligned block", a && (unsigned)a % 64 == 0);
    _aligned_free(a);
}

static void pointers() {
    void *p = &p, *e = _encode_pointer(p);
    check("an encoded pointer", e != p && _decode_pointer(e) == p);
    check("an encoded NULL", _encoded_null() == _encode_pointer(nullptr) && !_decode_pointer(_encoded_null()));
}

extern "C" void entry() {
    char path[260];
    const char *kind = "none";
    if (GetModuleFileNameA(GetModuleHandleA("msvcr80.dll"), path, sizeof path)) {
        kind = "built in";
        for (const char *p = path; *p; p++)
            if ((p[0] | 32) == 'w' && (p[1] | 32) == 'i' && (p[2] | 32) == 'n' && (p[3] | 32) == 's' && (p[4] | 32) == 'x')
                kind = "installed";
    }
    out("runtime: ");
    out(kind);
    out("\n");
    strings();
    exceptions();
    files();
    memory();
    pointers();
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}
