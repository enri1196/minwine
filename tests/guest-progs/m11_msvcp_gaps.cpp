// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx msvcp140_cxx
//
// M11 (D796): the msvcp140 functions God of War (2018) and God of War
// Ragnarok import that minwine lacked, called as a program built against
// Microsoft's STL calls them, with the declarations of docs/abi.md (no
// Microsoft/STL headers or code):
//
// - `operator<<(basic_streambuf *)` ([ostream.inserters]): characters move
//   until the source's end; none moved is failbit; a null buffer is
//   badbit; a failing insertion is badbit and leaves its character in the
//   source.
// - `locale::id::operator size_t`: an unstamped id gets `_Id_cnt + 1`, the
//   same index on every later use.
// - `uncaught_exception()` (Learn): true in a destructor run by a throw,
//   in an intermediate frame and in the catching frame; false outside a
//   throw and in the catch block. `get_new_handler()`: none set is NULL.
// - `_Locinfo::_W_Getdays` and `_W_Getmonths`: the "C" names as
//   `:Sun:Sunday:...`, kept in the object's `_W_Days` and `_W_Months`.
// - `_Locinfo::_Getcvt`: the current (startup "C") locale's code page and
//   `MB_CUR_MAX`, as ucrtbase reports them, and no lead bytes.
// - `_Mbrtowc`: `mbrtowc`'s results under a `_Cvtvec`'s code page ("C",
//   1252, UTF-8 with a character split across two calls, an invalid byte).
// - `_MP_Mul`, `_MP_Add`, `_MP_Rem`, `_MP_Get`: (a * b + c) mod m, as the
//   linear congruential engines use them, against 128-bit results.
//
// Self-check (D49): `label yes|no` lines, the number of `no` lines as the
// exit code. Expected to pass against Microsoft's runtime too; not run
// there (no Windows host).
//
// m11_wow64_msvcp_gaps.cpp builds it for x86 (D1176).
#include "msvc_abi.h"

extern "C" {
__declspec(dllimport) void *__stdcall GetModuleHandleA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(void *, const char *);
}

struct _Mbstatet {
    unsigned long _Wchar;
    unsigned short _Byte, _State;
};

struct _Cvtvec {
    unsigned int _Page;
    unsigned int _Mbcurmax;
    int _Isclocale;
    unsigned char _Isleadbyte[32];
};

extern "C" __declspec(dllimport) int _Mbrtowc(wchar_t *, const char *, __SIZE_TYPE__, _Mbstatet *,
                                              const _Cvtvec *);

namespace std {
template <class E>
struct char_traits {};
template <class S>
class fpos {
public:
    long long _Myoff, _Fpos;
    S _Mystate;
};

class locale {
public:
    class id {
    public:
        __declspec(dllimport) operator __SIZE_TYPE__();
        __SIZE_TYPE__ _Id;

    private:
        __declspec(dllimport) static int _Id_cnt;
        friend struct Probe;
    };
    void *_Empty_bases;
    void *_Ptr;
};

struct Probe {
    static int id_cnt() { return locale::id::_Id_cnt; }
};

template <class E>
struct _Yarn {
    E *_Myptr;
    E _Nul;
};

class _Lockit {
public:
    int _Locktype;
};

class _Locinfo {
public:
    __declspec(dllimport) _Cvtvec _Getcvt() const;
    __declspec(dllimport) const unsigned short *_W_Getdays() const;
    __declspec(dllimport) const unsigned short *_W_Getmonths() const;
    _Lockit _Lock;
    _Yarn<char> _Days, _Months;
    _Yarn<wchar_t> _W_Days, _W_Months;
    _Yarn<char> _Oldlocname, _Newlocname;
};

typedef unsigned long long _MP_arr[5];
__declspec(dllimport) unsigned long long _MP_Get(_MP_arr);
__declspec(dllimport) void _MP_Add(_MP_arr, unsigned long long);
__declspec(dllimport) void _MP_Mul(_MP_arr, unsigned long long, unsigned long long);
__declspec(dllimport) void _MP_Rem(_MP_arr, unsigned long long);

typedef void (*new_handler)();
__declspec(dllimport) new_handler get_new_handler();
__declspec(dllimport) bool uncaught_exception();

class ios_base {
public:
    __declspec(dllimport) bool good() const;
    virtual ~ios_base();
    __SIZE_TYPE__ _Stdstr;
    int _Mystate, _Except, _Fmtfl;
    long long _Prec, _Wide;
    void *_Arr, *_Calls;
    locale *_Ploc;
};

template <class E, class T = char_traits<E>>
class basic_streambuf;
template <class E, class T = char_traits<E>>
class basic_ostream;

template <class E, class T = char_traits<E>>
class basic_ios : public ios_base {
public:
    __declspec(dllimport) virtual ~basic_ios();

protected:
    __declspec(dllimport) basic_ios();

public:
    basic_streambuf<E, T> *_Mystrbuf;
    basic_ostream<E, T> *_Tiestr;
    E _Fillch;
};

template <class E, class T>
class basic_streambuf {
protected:
    __declspec(dllimport) basic_streambuf();

public:
    __declspec(dllimport) virtual ~basic_streambuf();
    __declspec(dllimport) virtual void _Lock();
    __declspec(dllimport) virtual void _Unlock();

protected:
    virtual int overflow(int = -1) { return -1; }
    virtual int pbackfail(int = -1) { return -1; }
    __declspec(dllimport) virtual long long showmanyc();
    virtual int underflow() { return -1; }
    __declspec(dllimport) virtual int uflow();
    __declspec(dllimport) virtual long long xsgetn(E *, long long);
    __declspec(dllimport) virtual long long xsputn(const E *, long long);
    virtual fpos<_Mbstatet> seekoff(long long, int, int = 3) { return fpos<_Mbstatet>{-1, 0, {}}; }
    virtual fpos<_Mbstatet> seekpos(fpos<_Mbstatet>, int = 3) { return fpos<_Mbstatet>{-1, 0, {}}; }
    __declspec(dllimport) virtual basic_streambuf *setbuf(E *, long long);
    __declspec(dllimport) virtual int sync();
    __declspec(dllimport) virtual void imbue(const locale &);

public:
    __declspec(dllimport) int sgetc();

protected:
    void setg(E *f, E *n, E *l) {
        *_IGfirst = f;
        *_IGnext = n;
        *_IGcount = (int)(l - n);
    }
    void setp(E *f, E *l) {
        *_IPfirst = f;
        *_IPnext = f;
        *_IPcount = (int)(l - f);
    }

public:
    E *_Gfirst, *_Pfirst;
    E **_IGfirst, **_IPfirst;
    E *_Gnext, *_Pnext;
    E **_IGnext, **_IPnext;
    int _Gcount, _Pcount;
    int *_IGcount, *_IPcount;
    locale *_Plocale;
};

#pragma vtordisp(push, 2)
template <class E, class T>
class basic_ostream : virtual public basic_ios<E, T> {
public:
    __declspec(dllimport) basic_ostream(basic_streambuf<E, T> *, bool = false);
    __declspec(dllimport) virtual ~basic_ostream();
    __declspec(dllimport) basic_ostream &operator<<(basic_streambuf<E, T> *);
};
#pragma vtordisp(pop)

using ostream = basic_ostream<char>;
using streambuf = basic_streambuf<char>;
} // namespace std

void operator delete(void *) noexcept {}
void operator delete(void *, __SIZE_TYPE__) noexcept {}

static_assert(sizeof(_Cvtvec) == 0x2C, "_Cvtvec");
static_assert(sizeof(std::_Yarn<wchar_t>) == ABI(0x10, 8), "_Yarn<wchar_t>");
static_assert(sizeof(std::_Locinfo) == ABI(0x68, 0x34), "_Locinfo");
static_assert(sizeof(std::streambuf) == ABI(0x68, 0x38), "basic_streambuf");
static_assert(sizeof(std::ostream) == ABI(0x70, 0x50), "basic_ostream");

const int FAILBIT = 2, BADBIT = 4;

static bool same(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static bool same_wide(const unsigned short *a, const char *b) {
    if (!a)
        return false;
    while (*a && *a == (unsigned char)*b)
        a++, b++;
    return *a == (unsigned char)*b;
}

/// A buffer whose get area is `in` and whose put area is `out`; a full
/// put area fails.
class TextBuf : public std::streambuf {
public:
    char out[16];
    char in[16];
    TextBuf(const char *s, int room) {
        int n = 0;
        while (s[n] && n < (int)sizeof in)
            in[n] = s[n], n++;
        setg(in, in, in + n);
        setp(out, out + room);
    }
    const char *text() {
        **_IPnext = 0;
        return out;
    }
};

static void insert_streambuf() {
    TextBuf src("hello", 0), dst("", 15);
    std::ostream os(&dst, false);
    os << &src;
    check("<<(streambuf*) copies to the source's end [ostream.inserters]",
          same(dst.text(), "hello") && os._Mystate == 0 && src.sgetc() == -1);
    os << &src;
    check("<<(streambuf*) nothing to copy sets failbit", os._Mystate == FAILBIT);
    os._Mystate = 0;
    os << (std::streambuf *)0;
    check("<<(streambuf*) null sets badbit", (os._Mystate & BADBIT) != 0);

    TextBuf src2("abc", 0), full("", 2);
    std::ostream os2(&full, false);
    os2 << &src2;
    check("<<(streambuf*) a failed insertion sets badbit, its character stays",
          (os2._Mystate & BADBIT) != 0 && same(full.text(), "ab") && src2.sgetc() == 'c');
}

static void locale_id() {
    std::locale::id a = {0}, b = {0};
    int before = std::Probe::id_cnt();
    __SIZE_TYPE__ ia = a;
    check("locale::id stamps _Id_cnt + 1", ia == (__SIZE_TYPE__)before + 1 && a._Id == ia);
    check("locale::id keeps its index", (__SIZE_TYPE__)a == ia && std::Probe::id_cnt() == before + 1);
    check("locale::id a second id gets the next", (__SIZE_TYPE__)b == ia + 1);
    std::locale::id c = {42};
    check("locale::id a stamped id is returned as is", (__SIZE_TYPE__)c == 42);
}

static bool seen_in_dtor;
struct Watch {
    bool *seen;
    ~Watch() { *seen = std::uncaught_exception(); }
};

__declspec(noinline) static void throws_through(bool *seen) {
    Watch w{seen};
    throw 7;
}

static void uncaught() {
    check("uncaught_exception false outside a throw", !std::uncaught_exception());
    bool plain = true;
    {
        Watch w{&plain};
    }
    check("uncaught_exception false in a destructor run normally", !plain);
    bool in_catch = true;
    seen_in_dtor = false;
    try {
        throws_through(&seen_in_dtor);
    } catch (int) {
        in_catch = std::uncaught_exception();
    }
    check("uncaught_exception true in an intermediate frame's destructor", seen_in_dtor);
    check("uncaught_exception false in the catch block", !in_catch);
    bool here = false;
    try {
        Watch w{&here};
        throw 8;
    } catch (int) {
    }
    check("uncaught_exception true in the catching frame's destructor", here);
    check("uncaught_exception false after the catch", !std::uncaught_exception());
    check("get_new_handler none set is NULL", std::get_new_handler() == 0);
}

typedef void (*free_fn)(void *);
typedef unsigned int (*codepage_fn)();
typedef int (*mbcurmax_fn)();

static void locinfo() {
    void *ucrt = GetModuleHandleA("ucrtbase.dll");
    free_fn crt_free = (free_fn)GetProcAddress(ucrt, "free");
    codepage_fn codepage = (codepage_fn)GetProcAddress(ucrt, "___lc_codepage_func");
    mbcurmax_fn mbcurmax = (mbcurmax_fn)GetProcAddress(ucrt, "___mb_cur_max_func");
    std::_Locinfo li = {};
    const unsigned short *days = li._W_Getdays();
    check("_W_Getdays the C names",
          same_wide(days, ":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday"));
    check("_W_Getdays kept in _W_Days", (const void *)li._W_Days._Myptr == (const void *)days);
    const unsigned short *months = li._W_Getmonths();
    check("_W_Getmonths the C names",
          same_wide(months, ":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August"
                            ":Sep:September:Oct:October:Nov:November:Dec:December"));
    check("_W_Getmonths kept in _W_Months", (const void *)li._W_Months._Myptr == (const void *)months);
    if (crt_free) {
        crt_free(li._W_Days._Myptr);
        crt_free(li._W_Months._Myptr);
    }

    _Cvtvec cvt = li._Getcvt();
    bool none = true;
    for (unsigned char bits : cvt._Isleadbyte)
        none = none && bits == 0;
    check("_Getcvt the C locale at startup", cvt._Isclocale == 1 && none);
    check("_Getcvt the code page and MB_CUR_MAX ucrtbase reports",
          codepage && mbcurmax && cvt._Page == codepage() && (int)cvt._Mbcurmax == mbcurmax());
}

static void mbrtowc() {
    _Cvtvec c = {0, 1, 1, {}};
    _Cvtvec cp1252 = {1252, 1, 0, {}};
    _Cvtvec utf8 = {65001, 4, 0, {}};
    _Mbstatet st = {};
    wchar_t w = 0;
    check("_Mbrtowc C locale: one byte", _Mbrtowc(&w, "A", 1, &st, &c) == 1 && w == L'A');
    check("_Mbrtowc C locale: a high byte is its value", _Mbrtowc(&w, "\xe9", 1, &st, &c) == 1 && w == 0xE9);
    w = 1;
    check("_Mbrtowc the null character is 0", _Mbrtowc(&w, "", 1, &st, &c) == 0 && w == 0);
    check("_Mbrtowc 1252: 0x80 is the euro sign", _Mbrtowc(&w, "\x80", 1, &st, &cp1252) == 1 && w == 0x20AC);
    check("_Mbrtowc UTF-8: two bytes", _Mbrtowc(&w, "\xc3\xa9", 2, &st, &utf8) == 2 && w == 0xE9);
    // Native run 51756426351, m11_msvcp_observe's `mbr.*` lines (D1265).
    w = 0x55;
    int first = _Mbrtowc(&w, "\xe2\x82", 2, &st, &utf8);
    int second = _Mbrtowc(&w, "\xac", 1, &st, &utf8);
    check("_Mbrtowc UTF-8: a split character is -2, then -1", first == -2 && second == -1 && w == 0x55);
    _Mbstatet fresh = {};
    check("_Mbrtowc UTF-8: an invalid byte is -1", _Mbrtowc(&w, "\xff", 1, &fresh, &utf8) == -1);
}

static void multiprecision() {
    unsigned long long w[5];
    std::_MP_Mul(w, 0x0123456789abcdefull, 6364136223846793005ull);
    std::_MP_Add(w, 1442695040888963407ull);
    std::_MP_Rem(w, 0xffffffffffffffc5ull);
    check("_MP_* (a * b + c) mod m", std::_MP_Get(w) == 0x440c02370da6e5feull);
    std::_MP_Mul(w, ~0ull, ~0ull);
    std::_MP_Add(w, ~0ull);
    std::_MP_Rem(w, 0xffffffffffffffc5ull);
    check("_MP_* at the 64-bit limits", std::_MP_Get(w) == 0xd5e);
    std::_MP_Mul(w, 48271, 123456789);
    std::_MP_Rem(w, 2147483647);
    check("_MP_* minstd_rand's step", std::_MP_Get(w) == 115541394);
}

extern "C" void entry() {
    insert_streambuf();
    locale_id();
    uncaught();
    locinfo();
    mbrtowc();
    multiprecision();
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}
