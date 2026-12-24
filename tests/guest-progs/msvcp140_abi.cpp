// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx msvcp140_cxx ucrtbase_stdio
//
// M8b Task 14 (D166, D169): our msvcp140.dll driven through the Microsoft
// C++ ABI, as a program built against Microsoft's STL calls it. clang emits
// the calls from the declarations below: the hidden "most derived" flag of
// constructors with a virtual base, `this` adjusted to the virtual base for
// their destructors, results through the hidden pointer, vtordisps, the
// reversed order of overloaded virtual functions. The declarations are this
// file's own, written from the field tables of docs/abi.md (no STL code);
// `static_assert`s hold them to those sizes. Checked by the program itself
// (D49): each line is `label yes|no`, and the exit code is the number of
// `no` lines.
// - Insertions into a stream over the program's own stream buffer
//   ([ostream.inserters.arithmetic], [facet.num.put.virtuals]): integers,
//   bases, `showbase`, `showpos`, `uppercase`, width, fill and adjustment,
//   `bool`, floats in each `floatfield`, `put`, `write`, manipulators,
//   `setw`, `width(0)` after an insertion, `badbit` from a failing buffer.
// - A derived stream (as an inlined `ofstream` is): the virtual base built
//   by the program, then the stream's constructor with flag 0, and both
//   destructors.
// - Extraction of a `double` ([istream.formatted.arithmetic]), white space,
//   `failbit` and `eofbit`, `read`, `seekg` and `tellg` through the
//   buffer's `seekoff`.
// - `basic_iostream`: one virtual base for both streams.
// - The standard objects: `cout` writes, `cerr` is tied to `cout` and
//   unit-buffered, `cin` is tied to `cout`.
// - The classic locale: `classic()`, the global `_Locimp`, the `codecvt`
//   facet at its `id`, `_Getcat`, `always_noconv`, `in`, `out`, `unshift`,
//   and the buffer's `getloc()`.
// - Exceptions thrown by msvcp140 and caught here by type (D165, D169):
//   `length_error`, `out_of_range`, `bad_alloc`, `bad_function_call`,
//   `system_error` from `_Throw_Cpp_error` with its category's messages,
//   and `ios_base::failure` from `clear` when `exceptions()` asks for it.
// - `_Lockit` nesting, `_Mtx_lock`/`_Mtx_unlock` on plain and recursive
//   mutexes, `_Thrd_id`, `_Thrd_join`, `_Syserror_map`, `_Winerror_map`,
//   `_Fiopen`'s modes (with ucrtbase's FILE).
//
// m11_wow64_msvcp140_abi.cpp builds it for x86 (D1176).

#include "msvc_abi.h"

extern "C" {
__declspec(dllimport) int __stdcall DeleteFileA(const char *);
__declspec(dllimport) void *__std_exception_destroy(void *);
struct _iobuf;
__declspec(dllimport) __SIZE_TYPE__ fwrite(const void *, __SIZE_TYPE__, __SIZE_TYPE__, _iobuf *);
__declspec(dllimport) __SIZE_TYPE__ fread(void *, __SIZE_TYPE__, __SIZE_TYPE__, _iobuf *);
__declspec(dllimport) int fclose(_iobuf *);
}

struct _Mbstatet {
    unsigned long _Wchar;
    unsigned short _Byte, _State;
};

namespace stdext {
class exception;
}

namespace std {
template <class E>
struct char_traits {};

class error_category;
struct error_code {
    int val;
    const error_category *cat;
};
struct error_condition {
    int val;
    const error_category *cat;
};
struct string {
    union {
        char buf[16];
        char *ptr;
    };
    __SIZE_TYPE__ size, res;
    const char *c_str() const { return res > 15 ? ptr : buf; }
};

class error_category {
public:
    virtual ~error_category();
    virtual const char *name() const = 0;
    virtual string message(int) const = 0;
    virtual error_condition default_error_condition(int) const;
    virtual bool equivalent(int, const error_condition &) const;
    virtual bool equivalent(const error_code &, int) const;
    __SIZE_TYPE__ _Addr;
};

class exception {
public:
    virtual ~exception() { __std_exception_destroy(&what_); }
    virtual const char *what() const { return what_.what ? what_.what : "Unknown exception"; }
    struct {
        const char *what;
        bool do_free;
    } what_;
};
class bad_alloc : public exception {};
class bad_function_call : public exception {};
class logic_error : public exception {};
class length_error : public logic_error {};
class out_of_range : public logic_error {};
class runtime_error : public exception {};
class _System_error : public runtime_error {
public:
    error_code code;
};
class system_error : public _System_error {};

class locale {
public:
    class facet {
    public:
        virtual ~facet();
        virtual void _Incref();
        virtual facet *_Decref();
        unsigned long _Myrefs;
    };
    class _Locimp : public facet {
    public:
        facet **_Facetvec;
        __SIZE_TYPE__ _Facetcount;
        int _Catmask;
        bool _Xparent;
        const char *_Name;
        char _Nul;
    };
    class id {
    public:
        __SIZE_TYPE__ _Id;
        __declspec(dllimport) operator __SIZE_TYPE__();

    private:
        __declspec(dllimport) static int _Id_cnt;
        friend struct Probe;
    };
    __declspec(dllimport) static const locale &classic();
    ~locale() {
        if (_Ptr) {
            facet *f = _Ptr->_Decref();
            if (f)
                f->~facet();
        }
    }
    void *_Empty_bases;
    _Locimp *_Ptr;

private:
    __declspec(dllimport) static _Locimp *_Getgloballocale();
    friend struct Probe;
};

class codecvt_base : public locale::facet {
public:
    __declspec(dllimport) bool always_noconv() const;
};
template <class E, class B, class S>
class codecvt : public codecvt_base {
public:
    __declspec(dllimport) int in(S &, const B *, const B *, const B *&, E *, E *, E *&) const;
    __declspec(dllimport) int out(S &, const E *, const E *, const E *&, B *, B *, B *&) const;
    __declspec(dllimport) int unshift(S &, B *, B *, B *&) const;
    __declspec(dllimport) static __SIZE_TYPE__ _Getcat(const locale::facet ** = 0, const locale * = 0);
    __declspec(dllimport) static locale::id id;
};
extern template class codecvt<char, char, _Mbstatet>;

template <class S>
class fpos {
public:
    long long _Myoff;
    long long _Fpos;
    S _Mystate;
};

class ios_base {
public:
    class failure : public system_error {};
    __declspec(dllimport) int flags() const;
    __declspec(dllimport) int flags(int);
    __declspec(dllimport) int setf(int, int);
    __declspec(dllimport) bool good() const;
    __declspec(dllimport) long long precision() const;
    __declspec(dllimport) long long precision(long long);
    __declspec(dllimport) long long width() const;
    __declspec(dllimport) long long width(long long);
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
    __declspec(dllimport) void clear(int, bool);
    __declspec(dllimport) void setstate(int, bool);
    __declspec(dllimport) E fill() const;
    __declspec(dllimport) E fill(E);
    __declspec(dllimport) basic_streambuf<E, T> *rdbuf() const;
    __declspec(dllimport) basic_ostream<E, T> *tie() const;
    __declspec(dllimport) E widen(char) const;
    __declspec(dllimport) locale imbue(const locale &);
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
    __declspec(dllimport) locale getloc() const;
    __declspec(dllimport) int sbumpc();
    __declspec(dllimport) int sgetc();
    __declspec(dllimport) int sputc(E);
    __declspec(dllimport) long long sputn(const E *, long long);

protected:
    __declspec(dllimport) E *eback() const;
    __declspec(dllimport) E *gptr() const;
    __declspec(dllimport) E *egptr() const;
    __declspec(dllimport) E *pbase() const;
    __declspec(dllimport) E *pptr() const;
    __declspec(dllimport) E *epptr() const;
    __declspec(dllimport) E *_Gninc();
    __declspec(dllimport) E *_Pninc();
    __declspec(dllimport) void _Init();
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
    __declspec(dllimport) basic_ostream &operator<<(bool);
    __declspec(dllimport) basic_ostream &operator<<(unsigned short);
    __declspec(dllimport) basic_ostream &operator<<(int);
    __declspec(dllimport) basic_ostream &operator<<(unsigned int);
    __declspec(dllimport) basic_ostream &operator<<(long long);
    __declspec(dllimport) basic_ostream &operator<<(unsigned long long);
    __declspec(dllimport) basic_ostream &operator<<(float);
    __declspec(dllimport) basic_ostream &operator<<(double);
    __declspec(dllimport) basic_ostream &operator<<(basic_ostream &(*)(basic_ostream &));
    __declspec(dllimport) basic_ostream &operator<<(ios_base &(*)(ios_base &));
    __declspec(dllimport) basic_ostream &flush();
    __declspec(dllimport) basic_ostream &put(E);
    __declspec(dllimport) basic_ostream &write(const E *, long long);
    __declspec(dllimport) void _Osfx();
};

template <class E, class T = char_traits<E>>
class basic_istream : virtual public basic_ios<E, T> {
public:
    __declspec(dllimport) basic_istream(basic_streambuf<E, T> *, bool = false);
    __declspec(dllimport) virtual ~basic_istream();
    __declspec(dllimport) basic_istream &operator>>(double &);
    __declspec(dllimport) basic_istream &read(E *, long long);
    __declspec(dllimport) basic_istream &seekg(long long, int);
    __declspec(dllimport) fpos<_Mbstatet> tellg();
    long long _Chcount;
};
#pragma vtordisp(pop)

template <class E, class T = char_traits<E>>
class basic_iostream : public basic_istream<E, T>, public basic_ostream<E, T> {
public:
    __declspec(dllimport) explicit basic_iostream(basic_streambuf<E, T> *);
    __declspec(dllimport) virtual ~basic_iostream();
};

template <class A>
struct _Smanip {
    void(__cdecl *_Pfun)(ios_base &, A);
    A _Manarg;
};

class _Lockit {
public:
    __declspec(dllimport) explicit _Lockit(int);
    __declspec(dllimport) ~_Lockit();
    int _Locktype;
};

using ostream = basic_ostream<char>;
using istream = basic_istream<char>;
using iostream = basic_iostream<char>;
using streambuf = basic_streambuf<char>;

__declspec(dllimport) extern ostream cout;
__declspec(dllimport) extern ostream cerr;
__declspec(dllimport) extern istream cin;
__declspec(dllimport) extern void(__cdecl *_Raise_handler)(const stdext::exception &);

[[noreturn]] __declspec(dllimport) void _Xbad_alloc();
[[noreturn]] __declspec(dllimport) void _Xbad_function_call();
[[noreturn]] __declspec(dllimport) void _Xlength_error(const char *);
[[noreturn]] __declspec(dllimport) void _Xout_of_range(const char *);
[[noreturn]] __declspec(dllimport) void _Throw_Cpp_error(int);
__declspec(dllimport) const char *_Syserror_map(int);
__declspec(dllimport) int _Winerror_map(int);
__declspec(dllimport) _Smanip<long long> setw(long long);
__declspec(dllimport) _iobuf *_Fiopen(const char *, int, int);

struct Probe {
    static int id_cnt() { return locale::id::_Id_cnt; }
    static locale::_Locimp *global() { return locale::_Getgloballocale(); }
};
} // namespace std

extern "C" {
using _Thrd_id_t = unsigned int;
struct _Thrd_t {
    void *_Hnd;
    _Thrd_id_t _Id;
};
struct _Mtx_internal_imp_t {
    int _Type;
    union {
        struct {
            void *_Unused;
            void *_M_srw_lock;
        } _Critical_section;
        char _Storage[ABI(64, 36)];
    };
    long _Thread_id;
    int _Count;
};
__declspec(dllimport) int _Thrd_join(_Thrd_t, int *);
__declspec(dllimport) _Thrd_id_t _Thrd_id();
__declspec(dllimport) int _Mtx_lock(_Mtx_internal_imp_t *);
__declspec(dllimport) int _Mtx_unlock(_Mtx_internal_imp_t *);
__declspec(dllimport) void _Cnd_do_broadcast_at_thread_exit();
}

// MSVC's CRT defines `_fltused` for every image that uses floating point;
// this one has no CRT.
extern "C" int _fltused = 0;

// The deleting destructors of the program's classes name these; nothing
// here is allocated with `new`.
void operator delete(void *) noexcept {}
void operator delete(void *, __SIZE_TYPE__) noexcept {}

static_assert(sizeof(std::locale) == ABI(0x10, 8), "locale");
static_assert(sizeof(std::locale::_Locimp) == ABI(0x38, 0x20), "_Locimp");
static_assert(sizeof(std::ios_base) == ABI(0x48, 0x38), "ios_base");
static_assert(sizeof(std::basic_ios<char>) == ABI(0x60, 0x48), "basic_ios");
static_assert(sizeof(std::streambuf) == ABI(0x68, 0x38), "basic_streambuf");
static_assert(sizeof(std::ostream) == ABI(0x70, 0x50), "basic_ostream");
static_assert(sizeof(std::istream) == ABI(0x78, 0x60), "basic_istream");
static_assert(sizeof(std::iostream) == ABI(0x80, 0x68), "basic_iostream");
static_assert(sizeof(std::fpos<_Mbstatet>) == 0x18, "fpos");
static_assert(sizeof(std::system_error) == ABI(0x28, 0x14), "system_error");
static_assert(sizeof(_Mtx_internal_imp_t) == ABI(0x50, 0x30), "_Mtx_internal_imp_t");

static bool same(const char *a, const char *b) {
    if (!a || !b)
        return false;
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

// ios_base flags.
const int SKIPWS = 0x1, UNITBUF = 0x2, UPPERCASE = 0x4, SHOWBASE = 0x8, SHOWPOINT = 0x10, SHOWPOS = 0x20,
          LEFT = 0x40, INTERNAL = 0x100, DEC = 0x200, HEX = 0x800, SCIENTIFIC = 0x1000, FIXED = 0x2000,
          BOOLALPHA = 0x4000, BASEFIELD = 0xE00, ADJUSTFIELD = 0x1C0, FLOATFIELD = 0x3000;
const int EOFBIT = 1, FAILBIT = 2, BADBIT = 4;

/// The program's stream buffer: its put area is a fixed array, so the
/// inserters write into it directly; a full array is `overflow`, which
/// fails when `limit` says so. Its get area is the text `feed` gives.
class TextBuf : public std::streambuf {
public:
    char out[256];
    char in[64];
    int overflows = 0;
    bool fail_overflow = false;
    long long last_off = 0;
    int last_way = -1, last_which = -1;
    TextBuf() { reset(); }
    void reset() {
        setp(out, out + sizeof out - 1);
        overflows = 0;
    }
    void feed(const char *s) {
        int n = 0;
        while (s[n] && n < (int)sizeof in)
            in[n] = s[n], n++;
        setg(in, in, in + n);
    }
    const char *text() {
        **_IPnext = 0;
        return out;
    }

protected:
    int overflow(int c) override {
        overflows++;
        return fail_overflow ? -1 : c;
    }
    std::fpos<_Mbstatet> seekoff(long long off, int way, int which) override {
        last_off = off;
        last_way = way;
        last_which = which;
        return std::fpos<_Mbstatet>{1234, 0, {}};
    }
};

static std::ios_base &hex(std::ios_base &s) {
    s.setf(HEX, BASEFIELD);
    return s;
}

static std::ios_base &dec(std::ios_base &s) {
    s.setf(DEC, BASEFIELD);
    return s;
}

static std::ostream &marker(std::ostream &s) {
    return s.put('|');
}

static bool shows(TextBuf &b, const char *want) {
    bool ok = same(b.text(), want);
    if (!ok) {
        out("  got \"");
        out(b.text());
        out("\"\n");
    }
    b.reset();
    return ok;
}

static void inserters() {
    TextBuf b;
    std::ostream os(&b, false);
    std::ios_base &ib = os;
    check("ostream: default flags skipws|dec, precision 6, fill ' '",
          ib.flags() == (SKIPWS | DEC) && ib.precision() == 6 && os.fill() == ' ' && os.rdbuf() == &b &&
              os.tie() == 0 && ib.good());
    os << 42 << -7 << 3000000000u << -1234567890123ll << 18446744073709551615ull;
    check("ostream: int, unsigned, long long", shows(b, "42-73000000000-123456789012318446744073709551615"));
    os << hex << 255 << -1 << dec << (unsigned short)65535;
    check("ostream: hex int is its 32-bit pattern", shows(b, "ffffffffff65535"));
    ib.setf(HEX | SHOWBASE | UPPERCASE, BASEFIELD | SHOWBASE | UPPERCASE);
    os << 255 << (long long)-1;
    check("ostream: showbase uppercase hex, long long", shows(b, "0XFF0XFFFFFFFFFFFFFFFF"));
    ib.flags(DEC | SHOWPOS);
    os << 5 << 0u;
    check("ostream: showpos on signed only", shows(b, "+50"));
    ib.flags(DEC);
    ib.width(6);
    os.fill('*');
    os << -42 << 7;
    check("ostream: width pads right, then resets", shows(b, "***-427") && ib.width() == 0);
    ib.setf(LEFT, ADJUSTFIELD);
    ib.width(5);
    os << 9;
    ib.setf(INTERNAL, ADJUSTFIELD);
    ib.width(5);
    os << -9;
    check("ostream: left and internal", shows(b, "9****-***9"));
    ib.flags(DEC);
    os.fill(' ');
    os << true << false;
    ib.setf(BOOLALPHA, BOOLALPHA);
    os << true << false;
    check("ostream: bool", shows(b, "10truefalse"));
    ib.flags(DEC);
    os << 0.1;
    os.put(' ');
    os << 1e21 << 100.0 << 2.5f;
    check("ostream: double and float as %g", shows(b, "0.1 1e+21100" "2.5"));
    ib.setf(FIXED, FLOATFIELD);
    ib.precision(2);
    os << 3.14159;
    ib.setf(SCIENTIFIC, FLOATFIELD);
    os << 1234.5;
    ib.setf(FIXED | SCIENTIFIC, FLOATFIELD);
    os << 1.0;
    ib.flags(DEC | SHOWPOINT);
    ib.precision(6);
    os << 100.0;
    check("ostream: fixed, scientific, hexfloat, showpoint", shows(b, "3.141.23e+030x1.0000000000000p+0100.000"));
    ib.flags(DEC);
    os.write("abc", 3).put('d') << marker;
    os.write("", 0);
    check("ostream: write, put, manipulator", shows(b, "abcd|") && ib.good());
    std::_Smanip<long long> w = std::setw(4);
    w._Pfun(os, w._Manarg);
    os << 1;
    check("setw", shows(b, "   1"));
    os.flush();
    check("flush keeps the state good", ib.good());
    os._Osfx();
    check("_Osfx without unitbuf", ib.good());
    b.fail_overflow = true;
    for (int i = 0; i < 300; i++)
        os.put('x');
    check("ostream: a failing buffer sets badbit", !ib.good() && (ib._Mystate & BADBIT));
    os.clear(0, false);
    check("clear() makes it good again", ib.good());
}

/// A derived stream, as an inlined `ofstream` is: the program builds the
/// virtual base, then calls the stream's constructor with flag 0.
class OwnStream : public std::ostream {
public:
    TextBuf buf;
    OwnStream() : std::basic_ios<char>(), std::ostream(&buf, false) {}
};

static void derived() {
    {
        OwnStream d;
        std::ios_base &ib = d;
        d << 12 << 34;
        check("derived stream: the inserters find the virtual base", same(d.buf.text(), "1234") && ib.good());
        check("derived stream: rdbuf is the member buffer", d.rdbuf() == &d.buf);
    }
    check("derived stream: destroyed", true);
}

static void extractors() {
    TextBuf b;
    std::istream is(&b, false);
    std::ios_base &ib = is;
    double d = -1;
    b.feed("  3.25x");
    is >> d;
    check("istream: double after white space", d == 3.25 && ib.good() && b.sgetc() == 'x');
    b.feed("1e3");
    is >> d;
    check("istream: a field at the end sets eofbit", d == 1000 && ib._Mystate == EOFBIT);
    is.clear(0, false);
    b.feed("abc");
    is >> d;
    check("istream: no number is failbit and zero", d == 0 && ib._Mystate == FAILBIT && b.sgetc() == 'a');
    is.clear(0, false);
    b.feed("hello");
    char got[8] = {};
    is.read(got, 3);
    check("istream: read", same(got, "hel") && is._Chcount == 3 && ib.good());
    is.read(got, 5);
    check("istream: a short read is eofbit|failbit", is._Chcount == 2 && ib._Mystate == (EOFBIT | FAILBIT));
    is.clear(EOFBIT, false);
    is.seekg(5, 1);
    check("istream: seekg clears eofbit and calls seekoff(off, way, in)",
          ib.good() && b.last_off == 5 && b.last_way == 1 && b.last_which == 1);
    std::fpos<_Mbstatet> p = is.tellg();
    check("istream: tellg is seekoff(0, cur, in)", p._Myoff == 1234 && b.last_off == 0 && b.last_way == 1);
    is.setstate(FAILBIT, false);
    p = is.tellg();
    check("istream: tellg after failure is -1", p._Myoff == -1);
}

static void iostreams() {
    TextBuf b;
    std::iostream io(&b);
    std::ios_base &ib = static_cast<std::ostream &>(io);
    std::ios_base &ib2 = static_cast<std::istream &>(io);
    io << 77;
    b.feed("8.5");
    double d = 0;
    io >> d;
    check("iostream: one basic_ios for both", &ib == &ib2 && same(b.text(), "77") && d == 8.5);
}

static void standard_objects() {
    std::ios_base &o = std::cout, &e = std::cerr, &i = std::cin;
    check("cout: a stream buffer, no tie, good", std::cout.rdbuf() != 0 && std::cout.tie() == 0 && o.good());
    check("cerr: tied to cout, unitbuf", std::cerr.tie() == &std::cout && (e.flags() & UNITBUF) != 0);
    check("cin: tied to cout, skipws", std::cin.tie() == &std::cout && (i.flags() & SKIPWS) != 0);
    std::cout.write("cout write\n", 11);
    std::cout << 2026;
    std::cout.put('\n').flush();
    check("cout: written", o.good());
    check("_Raise_handler is null", std::_Raise_handler == 0);
}

static void locales() {
    const std::locale &c = std::locale::classic();
    std::locale::_Locimp *imp = c._Ptr;
    check("classic: a _Locimp, the global one", imp != 0 && imp == std::Probe::global());
    __SIZE_TYPE__ id = std::codecvt<char, char, _Mbstatet>::id;
    check("codecvt id assigned from _Id_cnt", id != 0 && (long long)id <= std::Probe::id_cnt());
    auto *cvt = id < imp->_Facetcount ? (const std::codecvt<char, char, _Mbstatet> *)imp->_Facetvec[id] : nullptr;
    // Microsoft's classic locale holds no facet until `use_facet` asks for
    // one, which `_Getcat` then makes (D1177); minwine's holds it at once.
    if (!cvt)
        std::codecvt<char, char, _Mbstatet>::_Getcat((const std::locale::facet **)&cvt, &c);
    check("the codecvt facet, held or made", cvt != 0 && cvt->always_noconv());
    check("classic: name C, not transparent", same(imp->_Name, "C") && !imp->_Xparent);
    _Mbstatet st = {};
    const char src[] = "ab";
    const char *mid1 = 0;
    char dst[4], *mid2 = 0;
    check("codecvt in: noconv", cvt->in(st, src, src + 2, mid1, dst, dst + 4, mid2) == 3 && mid1 == src && mid2 == dst);
    check("codecvt out: noconv", cvt->out(st, src, src + 2, mid1, dst, dst + 4, mid2) == 3 && mid1 == src);
    check("codecvt unshift: noconv", cvt->unshift(st, dst, dst + 4, mid2) == 3 && mid2 == dst);
    const std::locale::facet *made = 0;
    check("_Getcat: ctype category, a new facet", std::codecvt<char, char, _Mbstatet>::_Getcat(&made, &c) == 2 && made != 0);
    check("  that does not convert", ((const std::codecvt_base *)made)->always_noconv());
    TextBuf b;
    {
        std::locale l = b.getloc();
        check("getloc: the global locale", l._Ptr == imp);
    }
    std::istream is(&b, false);
    {
        std::locale old = is.imbue(c);
        check("imbue returns the old locale", old._Ptr == imp);
    }
    std::_Lockit outer(0);
    {
        std::_Lockit inner(0);
        check("_Lockit nests", inner._Locktype == 0 && outer._Locktype == 0);
    }
}

static void exceptions() {
    bool ok = false;
    try {
        std::_Xlength_error("too long");
    } catch (std::length_error &e) {
        ok = same(e.what(), "too long");
    }
    check("_Xlength_error: length_error with the message", ok);
    ok = false;
    try {
        std::_Xout_of_range("out");
    } catch (std::logic_error &e) {
        ok = same(e.what(), "out");
    }
    check("_Xout_of_range: caught as logic_error", ok);
    ok = false;
    try {
        std::_Xbad_alloc();
    } catch (std::exception e) {
        ok = same(e.what(), "bad allocation");
    }
    check("_Xbad_alloc: caught as exception by value", ok);
    ok = false;
    try {
        std::_Xbad_function_call();
    } catch (std::exception &e) {
        ok = same(e.what(), "bad function call");
    }
    check("_Xbad_function_call", ok);
    ok = false;
    try {
        std::_Throw_Cpp_error(5);
    } catch (std::system_error &e) {
        const std::error_category *cat = e.code.cat;
        std::string m = cat->message(36);
        std::error_condition cond = cat->default_error_condition(36);
        ok = e.code.val == 36 && same(cat->name(), "generic");
        check("_Throw_Cpp_error: what() has the message twice (D1177)",
              same(e.what(), "resource deadlock would occur: resource deadlock would occur"));
        check("  the category's message", same(m.c_str(), "resource deadlock would occur") && m.size == 29);
        check("  default_error_condition", cond.val == 36 && cond.cat == cat);
        check("  equivalent, of a condition and of a code",
              cat->equivalent(36, cond) && cat->equivalent(e.code, 36) && !cat->equivalent(e.code, 35));
    }
    check("_Throw_Cpp_error: system_error, generic category", ok);
    TextBuf b;
    std::ostream os(&b, false);
    std::ios_base &ib = os;
    ib._Except = BADBIT;
    ok = false;
    try {
        os.setstate(BADBIT, false);
    } catch (std::ios_base::failure &e) {
        std::string m = e.code.cat->message(1);
        ok = same(e.what(), "ios_base::badbit set: iostream stream error") && e.code.val == 1 &&
             same(e.code.cat->name(), "iostream") && same(m.c_str(), "iostream stream error") && m.res > 15;
    }
    check("clear: ios_base::failure when exceptions() asks", ok && (ib._Mystate & BADBIT));
    ib._Except = 0;
}

static DWORD __stdcall worker(void *) {
    return 7;
}

static void threads() {
    check("_Thrd_id is the thread id", _Thrd_id() == GetCurrentThreadId());
    DWORD tid = 0;
    HANDLE h = CreateThread(0, 0, worker, 0, 0, &tid);
    int res = -1;
    _Thrd_t t = {h, (unsigned)tid};
    check("_Thrd_join: the exit code", h != 0 && _Thrd_join(t, &res) == 0 && res == 7);
    _Mtx_internal_imp_t m = {};
    m._Type = 0x2;
    m._Thread_id = -1;
    check("_Mtx_lock: plain", _Mtx_lock(&m) == 0 && m._Count == 1 && m._Thread_id == (long)GetCurrentThreadId());
    check("  locked again by its owner: busy", _Mtx_lock(&m) == 3);
    check("_Mtx_unlock: released", _Mtx_unlock(&m) == 0 && m._Count == 0 && m._Thread_id == -1);
    m._Type = 0x102;
    check("_Mtx_lock: recursive", _Mtx_lock(&m) == 0 && _Mtx_lock(&m) == 0 && m._Count == 2);
    _Mtx_unlock(&m);
    _Mtx_unlock(&m);
    check("  released after two unlocks", m._Count == 0 && m._Thread_id == -1);
    _Cnd_do_broadcast_at_thread_exit();
    check("_Syserror_map", same(std::_Syserror_map(2), "no such file or directory") &&
                               same(std::_Syserror_map(9999), "unknown error"));
    check("_Winerror_map", std::_Winerror_map(5) == 13 && std::_Winerror_map(2) == 2 && std::_Winerror_map(0) == 0);
}

static void fiopen() {
    const char *name = "msvcp140_fiopen.tmp";
    const int in = 1, outm = 2, ate = 4, app = 8, trunc = 0x10, binary = 0x20, nocreate = 0x40, noreplace = 0x80;
    DeleteFileA(name);
    check("_Fiopen: in|nocreate of a missing file fails", std::_Fiopen(name, in | nocreate, 0x40) == 0);
    check("  out|nocreate too", std::_Fiopen(name, outm | nocreate, 0x40) == 0);
    check("  an invalid mode fails", std::_Fiopen(name, trunc, 0x40) == 0);
    _iobuf *f = std::_Fiopen(name, outm | trunc | binary, 0x40);
    check("_Fiopen: out|trunc|binary", f != 0 && fwrite("abc", 1, 3, f) == 3 && fclose(f) == 0);
    check("  out|noreplace of an existing file fails", std::_Fiopen(name, outm | noreplace, 0x40) == 0);
    f = std::_Fiopen(name, outm | app | binary, 0x40);
    check("_Fiopen: app", f != 0 && fwrite("de", 1, 2, f) == 2 && fclose(f) == 0);
    char buf[8] = {};
    f = std::_Fiopen(name, in | binary, 0x40);
    check("_Fiopen: in", f != 0 && fread(buf, 1, 8, f) == 5 && same(buf, "abcde") && fclose(f) == 0);
    f = std::_Fiopen(name, in | binary | ate, 0x40);
    check("_Fiopen: ate starts at the end", f != 0 && fread(buf, 1, 8, f) == 0 && fclose(f) == 0);
    DeleteFileA(name);
}

extern "C" void entry() {
    inserters();
    derived();
    extractors();
    iostreams();
    standard_objects();
    locales();
    exceptions();
    threads();
    fiopen();
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}
