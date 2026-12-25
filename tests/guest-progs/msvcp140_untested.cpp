// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx msvcp140_cxx
// D208 / D169: direct imported calls, with original ABI declarations from
// docs/abi.md, as in msvcp140_abi.cpp. No Microsoft/STL headers or code.
// Standard checks: [streambuf.cons], [streambuf.get.area],
// [streambuf.put.area], [streambuf.virt.get], [streambuf.virt.buffer],
// [streambuf.pub.get], [narrow.stream.objects], [istream.formatted.arithmetic].
// _Gninc, _Pninc, _Init are Microsoft extensions, NOT standard members:
// their D169 ABI checks are labelled separately from standard guarantees.
#include "msvc_abi.h"

struct _Mbstatet {
    unsigned long _Wchar;
    unsigned short _Byte, _State;
};
namespace std {
template <class E> struct char_traits {};
class locale;
template <class S> class fpos {
public:
    long long _Myoff, _Fpos;
    S _Mystate;
};
template <class E, class T = char_traits<E>> class basic_streambuf;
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
template <class E, class T = char_traits<E>> class basic_ios : public ios_base {
public:
    __declspec(dllimport) virtual ~basic_ios();
    basic_streambuf<E, T> *_Mystrbuf;
    void *_Tiestr;
    E _Fillch;
};
#pragma vtordisp(push, 2)
template <class E, class T = char_traits<E>> class basic_istream : virtual public basic_ios<E, T> {
public:
    __declspec(dllimport) virtual ~basic_istream();
    __declspec(dllimport) basic_istream &operator>>(double &);
    long long _Chcount;
};
#pragma vtordisp(pop)
using streambuf = basic_streambuf<char>;
using istream = basic_istream<char>;
__declspec(dllimport) extern istream cin;
} // namespace std

extern "C" int _fltused = 0;
void operator delete(void *) noexcept {}
void operator delete(void *, __SIZE_TYPE__) noexcept {}
static_assert(sizeof(std::streambuf) == ABI(0x68, 0x38), "streambuf ABI");
static_assert(sizeof(std::istream) == ABI(0x78, 0x60), "istream ABI");

class ProbeBuf : public std::streambuf {
public:
    using std::streambuf::eback;
    using std::streambuf::gptr;
    using std::streambuf::egptr;
    using std::streambuf::pbase;
    using std::streambuf::pptr;
    using std::streambuf::epptr;
    using std::streambuf::_Gninc;
    using std::streambuf::_Pninc;
    using std::streambuf::_Init;
    using std::streambuf::setg;
    using std::streambuf::setp;
    long long base_showmanyc() { return std::streambuf::showmanyc(); }
    std::streambuf *base_setbuf(char *p, long long n) { return std::streambuf::setbuf(p, n); }
    bool empty_areas() const {
        return !eback() && !gptr() && !egptr() && !pbase() && !pptr() && !epptr();
    }
};

class RefillBuf : public ProbeBuf {
public:
    int calls = 0;
protected:
    int uflow() override { return ++calls == 1 ? '#' : -1; }
};

static void areas_and_defaults() {
    ProbeBuf b;
    check("[streambuf.cons] six null pointers", b.empty_areas());
    char get[] = "abc", put[4] = {};
    b.setg(get, get + 1, get + 3);
    b.setp(put, put + 4);
    check("eback [streambuf.get.area]", b.eback() == get);
    check("gptr [streambuf.get.area]", b.gptr() == get + 1);
    check("egptr [streambuf.get.area]", b.egptr() == get + 3);
    check("pbase [streambuf.put.area]", b.pbase() == put);
    check("pptr [streambuf.put.area]", b.pptr() == put);
    check("epptr [streambuf.put.area]", b.epptr() == put + 4);
    check("showmanyc base returns zero [streambuf.virt.get]", b.base_showmanyc() == 0);
    char unused[8] = {};
    check("setbuf base returns this [streambuf.virt.buffer]", b.base_setbuf(unused, 8) == &b);
    check("setbuf base has no effects [streambuf.virt.buffer]",
          b.eback() == get && b.gptr() == get + 1 && b.egptr() == get + 3 &&
          b.pbase() == put && b.pptr() == put && b.epptr() == put + 4);
    check("setbuf null/zero base returns this", b.base_setbuf(0, 0) == &b);
    check("setbuf null/zero base has no effects",
          b.gptr() == get + 1 && b.pptr() == put && b.egptr() == get + 3 && b.epptr() == put + 4);
    // ABI extensions: their cursor effects are the standard gbump(1) /
    // pbump(1) effects, but the old-pointer return is D169, not ISO C++.
    char *oldg = b._Gninc();
    check("_Gninc D169: old pointer and get advance [streambuf.get.area] effects",
          oldg == get + 1 && b.gptr() == get + 2 && b.eback() == get && b.egptr() == get + 3);
    char *oldp = b._Pninc();
    *oldp = 'x';
    check("_Pninc D169: old pointer and put advance [streambuf.put.area] effects",
          oldp == put && put[0] == 'x' && b.pptr() == put + 1 && b.pbase() == put && b.epptr() == put + 4);
    b._Init();
    check("_Init D169: restore [streambuf.cons] area postconditions", b.empty_areas());
    // An observable follow-up proves the reset leaves usable area links.
    b.setg(get, get, get + 3);
    b.setp(put, put + 4);
    check("_Init D169: reuse with new areas", b.sbumpc() == 'a' && b.gptr() == get + 1 &&
          b.sputc('y') == 'y' && put[0] == 'y' && b.pptr() == put + 1);
}

static void bump_and_refill() {
    ProbeBuf b;
    char data[] = {'A', (char)0xff};
    b.setg(data, data, data + 2);
    check("sbumpc consumes buffered character [streambuf.pub.get]",
          b.sbumpc() == 'A' && b.gptr() == data + 1 && b.eback() == data && b.egptr() == data + 2);
    check("sbumpc char_traits unsigned conversion [streambuf.pub.get]",
          b.sbumpc() == 255 && b.gptr() == data + 2);
    check("sbumpc exhausted base is eof [streambuf.pub.get]", b.sbumpc() == -1 && b.gptr() == data + 2);
    RefillBuf refill;
    check("sbumpc calls virtual uflow when empty [streambuf.pub.get]",
          refill.sbumpc() == '#' && refill.calls == 1);
    check("sbumpc propagates uflow eof [streambuf.pub.get]",
          refill.sbumpc() == -1 && refill.calls == 2);
}

extern "C" void entry() {
    areas_and_defaults();
    bump_and_refill();
    // Real stdin, not a replaced rdbuf. operator>>(int&) is not exported
    // in the D166 subset; record that gap rather than fake it via a cast.
    double value = 0;
    std::cin >> value;
    check("cin reads stdin [narrow.stream.objects], [istream.formatted.arithmetic]",
          value == 314 && std::cin.good());
    check("cin leaves the numeric delimiter unread", std::cin._Mystrbuf->sgetc() == '!');
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}
