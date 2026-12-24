// level: crt
//
// M11 (D906): the msvcp140 names Clair Obscur: Expedition 33 imports that
// D906 implements, found by name in msvcp140.dll at run time (a missing
// export is a FAIL line, not a load failure) and called with the Microsoft
// x64 member-function convention: `this` first, then the hidden result
// pointer, then the arguments.
//
//   vt.*      the eight vftables exported as data
//   ws.*      basic_streambuf<wchar_t>, basic_ios<wchar_t> and
//             basic_ostream<wchar_t> writing to a buffer
//   cvt.*     codecvt<wchar_t, char, _Mbstatet> in the "C" locale
//   ext.*     basic_istream<char>'s extractors, manipulators, getline, the
//             virtual-base destructor; ios_base::operator!
//   sb.*/os.* basic_streambuf<char>'s overflow, sgetn and swap; ostream's
//             void * inserter, tellp and seekp; basic_iostream::swap
//   ct.*      ctype<char>'s do_* members
//   loc.*     _New_Locimp, _Locimp_Addfac, the _Locimp deleting destructor
//   li.*      _Locinfo_ctor and _Locinfo_dtor, _Getcoll, _Getctype,
//             _Strcoll, _Strxfrm
//   ep.*      exception_ptr: create, copy, assign, destroy, to-bool,
//             make (CopyException), rethrow, a null rethrow,
//             current_exception with none, _Rethrow_future_exception
//   x.*       _Throw_future_error, _Xregex_error, _XGetLastError
//   th.*      _Execute_once, _Cnd_register/unregister_at_thread_exit with
//             _Cnd_do_broadcast_at_thread_exit, the shared_ptr spin lock
//
// A thrown exception is seen by a vectored handler on a worker thread,
// which records it and ends the thread. "check" lines are the C++
// standard's rules, the STL's protocols and D906's choices; "observe"
// lines print what D906 marks inferred. No native run yet.
//
// m11_wow64_msvcp_clair_gaps.c builds it for x86 (D1176): msvcp_call.h
// makes the calls there.
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <stdint.h>

#include "msvcp_call.h"

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static HMODULE msvcp, ucrt;

static void *need(const char *name) {
    void *f = msvcp ? msvcp_find(msvcp, name) : NULL;
    if (!f) {
        printf("FAIL missing %s\n", name);
        failures++;
    }
    return f;
}

typedef u64 (*Fn0)(void);
typedef u64 (*Fn1)(void *);
typedef u64 (*Fn2)(void *, u64);
typedef u64 (*Fn3)(void *, u64, u64);
typedef u64 (*Fn4)(void *, u64, u64, u64);
typedef u64 (*Fn5)(void *, u64, u64, u64, u64);
typedef u64 (*Fn8)(void *, u64, u64, u64, u64, u64, u64, u64);

#define SB "?$basic_streambuf@DU?$char_traits@D@std@@@std@@"
#define WSB "?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@"
#define IS "?$basic_istream@DU?$char_traits@D@std@@@std@@"
#define OS "?$basic_ostream@DU?$char_traits@D@std@@@std@@"
#define WOS "?$basic_ostream@_WU?$char_traits@_W@std@@@std@@"
#define WIOS "?$basic_ios@_WU?$char_traits@_W@std@@@std@@"
#define CT "?$ctype@D@std@@"
#define CVTW "?$codecvt@_WDU_Mbstatet@@@std@@"

typedef struct {
    long long off, fpos;
    unsigned state;
    unsigned pad;
} Fpos;

static void *(*c_malloc)(size_t);
static Fn0 classic;
static Fn1 sb_ctor, sb_dtor;
static Fn4 setg;
static Fn3 setp2;
static Fn1 rdstate;
static Fn3 clear;

static void *classic_imp(void) {
    return *(void **)((char *)(uintptr_t)classic() + AT(8, 4));
}

static char *vbase_of(void *obj) {
    return (char *)obj + (*(int **)obj)[1];
}

// ------------------------------------------------------------ exceptions seen on a worker thread

static DWORD watched;
static int seen;
static word seen_object, seen_info, seen_base;
static char seen_type[64], seen_what[256];
static int seen_regex_err, seen_code_value;
static char seen_cat_name[32];
static u64 seen_probe_id;

static LONG CALLBACK veh(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (GetCurrentThreadId() != watched || r->ExceptionCode != 0xE06D7363 || r->NumberParameters != CXX_PARAMETERS)
        return EXCEPTION_CONTINUE_SEARCH;
    seen = 1;
    seen_object = r->ExceptionInformation[1];
    seen_info = r->ExceptionInformation[2];
    seen_base = r->ExceptionInformation[3];
    snprintf(seen_type, sizeof seen_type, "%s", thrown_type_name(seen_info, seen_base));
    if (strncmp(seen_type, ".?AU", 4) == 0) {
        seen_probe_id = ((u64 *)seen_object)[1];
    } else {
        word *vt = *(word **)seen_object;
        snprintf(seen_what, sizeof seen_what, "%s", (const char *)((Fn1)VF(vt[1], "ptr()"))((void *)seen_object));
        seen_regex_err = *(int *)(seen_object + AT(0x18, 0xC));
        seen_code_value = *(int *)(seen_object + AT(0x18, 0xC));
        word cat = *(word *)(seen_object + AT(0x20, 0x10));
        seen_cat_name[0] = 0;
        if (strcmp(seen_type, ".?AVsystem_error@std@@") == 0 && cat)
            snprintf(seen_cat_name, sizeof seen_cat_name, "%s", (const char *)((Fn1)VF((*(word **)cat)[1], "ptr()"))((void *)cat));
    }
    leave_thread(e->ContextRecord);
    return EXCEPTION_CONTINUE_EXECUTION;
}

typedef void (*Job)(void *);
static Job job_fn;
static void *job_arg;

static DWORD WINAPI job_thread(void *unused) {
    (void)unused;
    watched = GetCurrentThreadId();
    job_fn(job_arg);
    return 7;
}

// Run `f(arg)` on a worker; 1 if it threw (and the handler saw it).
static int throws(Job f, void *arg) {
    seen = 0;
    seen_type[0] = seen_what[0] = 0;
    job_fn = f;
    job_arg = arg;
    HANDLE t = CreateThread(NULL, 0, job_thread, NULL, 0, NULL);
    if (!t)
        return 0;
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    watched = 0;
    return seen;
}

// ------------------------------------------------------------ a thrown type of this image

typedef struct {
    u64 magic, id;
} Probe;
static int probe_copies, probe_dtors;

Probe *MEMBER probe_copy(Probe *dst, const Probe *src) {
    *dst = *src;
    probe_copies++;
    return dst;
}

void MEMBER probe_dtor(Probe *p) {
    probe_dtors++;
    p->magic = 0xDEAD;
}

extern const char probe_throwinfo[];
#ifdef _WIN64
__asm__(".section .rdata,\"dr\"\n"
        ".p2align 2\n"
        ".globl probe_throwinfo\n"
        "probe_throwinfo:\n"
        "  .long 0\n"
        "  .rva probe_dtor\n"
        "  .long 0\n"
        "  .rva probe_cta\n"
        "probe_cta:\n"
        "  .long 1\n"
        "  .rva probe_ct\n"
        "probe_ct:\n"
        "  .long 0\n"
        "  .rva probe_td\n"
        "  .long 0, -1, 0, 16\n"
        "  .rva probe_copy\n"
        ".data\n"
        ".p2align 3\n"
        "probe_td:\n"
        "  .quad 0, 0\n"
        "  .asciz \".?AUprobe@@\"\n"
        ".text\n");
#else
// The x86 records hold addresses.
__asm__(".section .rdata,\"dr\"\n"
        ".p2align 2\n"
        ".globl _probe_throwinfo\n"
        "_probe_throwinfo:\n"
        "  .long 0, _probe_dtor, 0, probe_cta\n"
        "probe_cta:\n"
        "  .long 1, probe_ct\n"
        "probe_ct:\n"
        "  .long 0, probe_td, 0, -1, 0, 16, _probe_copy\n"
        ".data\n"
        ".p2align 2\n"
        "probe_td:\n"
        "  .long 0, 0\n"
        "  .asciz \".?AUprobe@@\"\n"
        ".text\n");
#endif

// ------------------------------------------------------------ vftables

static void vftables(void) {
    static const char *const names[8] = {
        "??_7?$basic_ios@DU?$char_traits@D@std@@@std@@6B@",
        "??_7?$basic_iostream@DU?$char_traits@D@std@@@std@@6B@",
        "??_7?$basic_istream@DU?$char_traits@D@std@@@std@@6B@",
        "??_7?$basic_ostream@DU?$char_traits@D@std@@@std@@6B@",
        "??_7?$basic_streambuf@DU?$char_traits@D@std@@@std@@6B@",
        "??_7?$ctype@D@std@@6B@",
        "??_7_Facet_base@std@@6B@",
        "??_7ios_base@std@@6B@",
    };
    void *vt[8];
    int all = 1;
    for (int i = 0; i < 8; i++) {
        vt[i] = need(names[i]);
        all &= vt[i] != NULL && *(void **)vt[i] != NULL;
    }
    check(all, "vt.exported-with-slot-0");
    if (!vt[4] || !vt[2] || !vt[5] || !sb_ctor || !classic)
        return;
    word sb[AT(13, 14)];
    sb_ctor(sb);
    check(sb[0] == P(vt[4]), "vt.streambuf.is-the-constructed-one");
    sb_dtor(sb);
    Fn4 ctor = need("??0" IS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z");
    Fn1 dtor = need("??1" IS "UEAA@XZ");
    Fn1 ios_dtor = need("??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ");
    Fn2 getcat = need("?_Getcat@?$ctype@D@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    if (ctor && dtor && ios_dtor) {
        word is[AT(16, 24)];
        memset(is, 0, sizeof is);
        sb_ctor(sb);
        ctor(is, P(sb), 0, 1);
        char *ios = vbase_of(is);
        check(*(word *)ios == P(vt[2]), "vt.istream.is-the-constructed-one");
        dtor(ios);
        ios_dtor(ios);
        sb_dtor(sb);
    }
    void *f = NULL;
    if (getcat && getcat(&f, P(classic())) && f)
        check(*(word *)f == P(vt[5]), "vt.ctype.is-the-classic-facets");
}

// ------------------------------------------------------------ wide streams

static void wide_streams(void) {
    Fn1 wsb_ctor = need("??0" WSB "IEAA@XZ");
    Fn1 wsb_dtor = need("??1" WSB "UEAA@XZ");
    Fn2 sputc = need("?sputc@" WSB "QEAAG_W@Z");
    Fn3 sputn = need("?sputn@" WSB "QEAA_JPEB_W_J@Z");
    Fn3 xsputn = need("?xsputn@" WSB "MEAA_JPEB_W_J@Z");
    Fn3 xsgetn = need("?xsgetn@" WSB "MEAA_JPEA_W_J@Z");
    Fn1 uflow = need("?uflow@" WSB "MEAAGXZ");
    Fn1 showmanyc = need("?showmanyc@" WSB "MEAA_JXZ");
    Fn1 sync = need("?sync@" WSB "MEAAHXZ");
    Fn3 setbuf = need("?setbuf@" WSB "MEAAPEAV12@PEA_W_J@Z");
    Fn1 pninc = need("?_Pninc@" WSB "IEAAPEA_WXZ");
    Fn1 lock = need("?_Lock@" WSB "UEAAXXZ");
    Fn1 unlock = need("?_Unlock@" WSB "UEAAXXZ");
    Fn2 imbue = need("?imbue@" WSB "MEAAXAEBVlocale@2@@Z");
    Fn1 wios_ctor = need("??0" WIOS "IEAA@XZ");
    Fn1 wios_dtor = need("??1" WIOS "UEAA@XZ");
    Fn3 wios_setstate = need("?setstate@" WIOS "QEAAXH_N@Z");
    Fn4 wos_ctor = need("??0" WOS "QEAA@PEAV?$basic_streambuf@_WU?$char_traits@_W@std@@@1@_N@Z");
    Fn1 wos_dtor = need("??1" WOS "UEAA@XZ");
    Fn1 wos_flush = need("?flush@" WOS "QEAAAEAV12@XZ");
    Fn1 wos_osfx = need("?_Osfx@" WOS "QEAAXXZ");
    Fn1 ios_base_dtor = need("?_Ios_base_dtor@ios_base@std@@CAXPEAV12@@Z");
    if (!wsb_ctor || !wsb_dtor || !sputc || !sputn || !xsputn || !xsgetn || !uflow || !showmanyc || !sync ||
        !setbuf || !pninc || !lock || !unlock || !imbue || !wios_ctor || !wios_dtor || !wios_setstate || !wos_ctor ||
        !wos_dtor || !wos_flush || !wos_osfx || !ios_base_dtor || !rdstate)
        return;
    word sb[AT(13, 14)];
    memset(sb, 0xCC, sizeof sb);
    wsb_ctor(sb);
    char *s = (char *)sb;
    check(sb[0] != 0 && *(word *)(s + AT(0x20, 0x10)) == P(s + AT(0x10, 8)) && *(word *)(s + AT(0x10, 8)) == 0, "ws.sb.ctor-init");
    // setp(out, out + 8) through the member pointers _Init set up.
    wchar_t out[16];
    memset(out, 0, sizeof out);
    **(wchar_t ***)(s + AT(0x20, 0x10)) = out;
    **(wchar_t ***)(s + AT(0x40, 0x20)) = out;
    **(int **)(s + AT(0x58, 0x30)) = 8;
    check((unsigned short)sputc(sb, L'H') == L'H' && out[0] == L'H', "ws.sputc.stores");
    check(sputn(sb, P(L"ello"), 4) == 4 && wcscmp(out, L"Hello") == 0, "ws.sputn.stores");
    check(pninc(sb) == P(out + 5) && *(word *)(s + AT(0x30, 0x18)) == P(out + 6), "ws.pninc");
    check(xsputn(sb, P(L"abcdef"), 6) == 2 && out[6] == L'a' && out[7] == L'b', "ws.xsputn.stops-at-a-full-area");
    check((unsigned short)sputc(sb, L'z') == 0xFFFF, "ws.sputc.full-is-weof");
    wchar_t in[4] = L"xyz";
    **(wchar_t ***)(s + AT(0x18, 0xC)) = in;
    **(wchar_t ***)(s + AT(0x38, 0x1C)) = in;
    **(int **)(s + AT(0x50, 0x2C)) = 3;
    wchar_t got[4] = {0};
    check(xsgetn(sb, P(got), 4) == 3 && wcscmp(got, L"xyz") == 0, "ws.xsgetn.copies-the-get-area");
    check((unsigned short)uflow(sb) == 0xFFFF, "ws.uflow.base-underflow-is-weof");
    check((long long)showmanyc(sb) == 0 && (int)sync(sb) == 0 && setbuf(sb, 0, 0) == P(sb), "ws.base-virtuals");
    lock(sb);
    unlock(sb);
    word loc[2] = {0, (word)classic_imp()};
    imbue(sb, P(loc));
    check(1, "ws.lock-unlock-imbue.return");

    // basic_ios<wchar_t>
    word wios[AT(12, 18)];
    memset(wios, 0xCC, sizeof wios);
    wios_ctor(wios);
    check(wios[0] != 0, "ws.ios.ctor-vftable");
    wios_dtor(wios);
    memset(wios, 0xCC, sizeof wios);
    wios_ctor(wios);
    ios_base_dtor(wios);
    check(1, "ws.ios.ios-base-dtor.returns");

    // basic_ostream<wchar_t> over the buffer
    word os[AT(14, 20)];
    memset(os, 0, sizeof os);
    memset(out, 0, sizeof out);
    **(wchar_t ***)(s + AT(0x20, 0x10)) = out;
    **(wchar_t ***)(s + AT(0x40, 0x20)) = out;
    **(int **)(s + AT(0x58, 0x30)) = 15;
    wos_ctor(os, P(sb), 0, 1);
    char *ios = vbase_of(os);
    check(*(word *)(ios + AT(0x48, 0x38)) == P(sb) && *(unsigned short *)(ios + AT(0x58, 0x40)) == L' ' && (int)rdstate(ios) == 0,
          "ws.os.ctor-rdbuf-fill-state");
    sputn(sb, P(L"wide out"), 8);
    check(wos_flush(os) == P(os) && wcscmp(out, L"wide out") == 0 && (int)rdstate(ios) == 0, "ws.os.flush");
    wos_osfx(os);
    check((int)rdstate(ios) == 0, "ws.os.osfx");
    wios_setstate(ios, 4, 0);
    check((int)rdstate(ios) == 4, "ws.ios.setstate");
    wos_dtor(ios);
    wios_dtor(ios);
    wsb_dtor(sb);
}

// ------------------------------------------------------------ codecvt<wchar_t>

static void codecvt_w(void) {
    Fn2 ctor = need("??0" CVTW "QEAA@_K@Z");
    Fn1 dtor = need("??1" CVTW "MEAA@XZ");
    Fn8 in = need("?in@" CVTW "QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_W3AEAPEA_W@Z");
    if (!ctor || !dtor || !in || !c_malloc)
        return;
    char *f = c_malloc(0x40);
    memset(f, 0xCC, 0x40);
    check(ctor(f, 0) == P(f) && *(unsigned *)(f + AT(8, 4)) == 0 && *(int *)(f + AT(0x18, 0x10)) == 1, "cvt.ctor.c-locale");
    word *vt = *(word **)f;
    u64 state = 0;
    const char src[] = "ab\xe9";
    wchar_t dst[8] = {0};
    const char *mid1 = NULL;
    wchar_t *mid2 = NULL;
    int r = (int)in(f, P(&state), P(src), P(src + 3), P(&mid1), P(dst), P(dst + 8), P(&mid2));
    check(r == 0 && mid1 == src + 3 && mid2 == dst + 3 && dst[0] == L'a' && dst[2] == 0xE9, "cvt.in.c-locale");
    r = (int)in(f, P(&state), P(src), P(src + 3), P(&mid1), P(dst), P(dst + 1), P(&mid2));
    check(r == 1 && mid1 == src + 1 && mid2 == dst + 1, "cvt.in.partial-when-the-room-ends");
    char narrow[8] = {0};
    const wchar_t wsrc[] = L"h\xe9\x263a";
    const wchar_t *wmid = NULL;
    char *nmid = NULL;
    r = (int)((Fn8)VF(vt[7], "int(ptr,ptr,ptr,ptr,ptr,ptr,ptr)"))(f, P(&state), P(wsrc), P(wsrc + 3), P(&wmid), P(narrow), P(narrow + 8), P(&nmid));
    check(r == 2 && wmid == wsrc + 2 && nmid == narrow + 2 && narrow[0] == 'h' && (unsigned char)narrow[1] == 0xE9,
          "cvt.out.c-locale-stops-above-ff");
    check((int)((Fn1)VF(vt[3], "byte()"))(f) == 0, "cvt.always-noconv.false");
    check((int)((Fn1)VF(vt[4], "int()"))(f) == 1, "cvt.max-length.c-locale");
    printf("observe cvt.encoding %d\n", (int)((Fn1)VF(vt[5], "int()"))(f));
    check((int)((Fn5)VF(vt[9], "int(ptr,ptr,ptr,ptr)"))(f, P(&state), P(src), P(src + 3), 2) == 2, "cvt.length.counts");
    check((int)((Fn5)VF(vt[8], "int(ptr,ptr,ptr,ptr)"))(f, P(&state), P(narrow), P(narrow + 8), P(&nmid)) == 0 && nmid == narrow,
          "cvt.unshift.ok");
    dtor(f);
    ((Fn2)VF(vt[0], "ptr(uint)"))(f, 1);
}

// ------------------------------------------------------------ istream extractors

static u64 manip_seen;
static void *manip_is(void *is) {
    manip_seen = P(is);
    return is;
}
static void *manip_ios(void *ios) {
    manip_seen = P(ios);
    return ios;
}

static void extractors(void) {
    Fn4 ctor = need("??0" IS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z");
    Fn1 dtor = need("??1" IS "UEAA@XZ");
    Fn1 ios_dtor = need("??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ");
    Fn1 vbase_dtor = need("??_D" IS "QEAAXXZ");
    Fn2 ex_short = need("??5" IS "QEAAAEAV01@AEAF@Z");
    Fn2 ex_ushort = need("??5" IS "QEAAAEAV01@AEAG@Z");
    Fn2 ex_int = need("??5" IS "QEAAAEAV01@AEAH@Z");
    Fn2 ex_uint = need("??5" IS "QEAAAEAV01@AEAI@Z");
    Fn2 ex_u64 = need("??5" IS "QEAAAEAV01@AEA_K@Z");
    Fn2 ex_float = need("??5" IS "QEAAAEAV01@AEAM@Z");
    Fn2 ex_bool = need("??5" IS "QEAAAEAV01@AEA_N@Z");
    Fn2 ex_manip = need("??5" IS "QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z");
    Fn2 ex_iosmanip = need("??5" IS "QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z");
    Fn3 getline = need("?getline@" IS "QEAAAEAV12@PEAD_J@Z");
    Fn1 gcount = need("?gcount@" IS "QEBA_JXZ");
    Fn1 opnot = need("??7ios_base@std@@QEBA_NXZ");
    Fn3 setf2 = need("?setf@ios_base@std@@QEAAHHH@Z");
    if (!ctor || !dtor || !ios_dtor || !vbase_dtor || !ex_short || !ex_ushort || !ex_int || !ex_uint || !ex_u64 ||
        !ex_float || !ex_bool || !ex_manip || !ex_iosmanip || !getline || !gcount || !opnot || !setf2 || !sb_ctor ||
        !setg || !clear || !rdstate)
        return;
    word sb[AT(13, 14)];
    sb_ctor(sb);
    word is[AT(16, 24)];
    memset(is, 0, sizeof is);
    ctor(is, P(sb), 0, 1);
    char *ios = vbase_of(is);
    static char text[] = " -12 65535 70000 -2147483648 4000000000 18446744073709551615 2.5 1e40 1 0 2";
    setg(sb, P(text), P(text), P(text + strlen(text)));
    short sv = 0;
    unsigned short us = 0;
    int iv = 0;
    unsigned uv = 0;
    u64 lv = 0;
    float fv = 0;
    unsigned char bv = 9;
    check(ex_short(is, P(&sv)) == P(is) && sv == -12 && (int)rdstate(ios) == 0, "ext.short");
    check(ex_ushort(is, P(&us)) == P(is) && us == 65535 && (int)rdstate(ios) == 0, "ext.ushort");
    ex_short(is, P(&sv));
    check(sv == 32767 && (int)rdstate(ios) == 2, "ext.short.out-of-range-fails-at-max");
    check((unsigned char)opnot(ios) == 1, "ios.operator-not.failed");
    clear(ios, 0, 0);
    check((unsigned char)opnot(ios) == 0, "ios.operator-not.good");
    check(ex_int(is, P(&iv)) == P(is) && iv == (-2147483647 - 1) && (int)rdstate(ios) == 0, "ext.int");
    check(ex_uint(is, P(&uv)) == P(is) && uv == 4000000000u && (int)rdstate(ios) == 0, "ext.uint");
    check(ex_u64(is, P(&lv)) == P(is) && lv == 18446744073709551615ull && (int)rdstate(ios) == 0, "ext.u64");
    check(ex_float(is, P(&fv)) == P(is) && fv == 2.5f && (int)rdstate(ios) == 0, "ext.float");
    ex_float(is, P(&fv));
    check((int)rdstate(ios) == 2, "ext.float.overflow-fails");
    printf("observe ext.float.overflow-value-is-inf %s\n", fv > 3.4e38f ? "yes" : "no");
    clear(ios, 0, 0);
    check(ex_bool(is, P(&bv)) == P(is) && bv == 1 && (int)rdstate(ios) == 0, "ext.bool.one");
    ex_bool(is, P(&bv));
    check(bv == 0 && (int)rdstate(ios) == 0, "ext.bool.zero");
    ex_bool(is, P(&bv));
    check(bv == 1 && (int)rdstate(ios) == 3, "ext.bool.two-fails-true-at-end");
    clear(ios, 0, 0);
    static char alpha[] = "true fals";
    setg(sb, P(alpha), P(alpha), P(alpha + strlen(alpha)));
    setf2(ios, 0x4000, 0x4000);
    check(ex_bool(is, P(&bv)) == P(is) && bv == 1 && (int)rdstate(ios) == 0, "ext.bool.boolalpha-true");
    ex_bool(is, P(&bv));
    check(bv == 0 && ((int)rdstate(ios) & 2), "ext.bool.boolalpha-partial-fails");
    clear(ios, 0, 0);
    setf2(ios, 0, 0x4000);
    static char hex[] = "ff 0x1F 017";
    setg(sb, P(hex), P(hex), P(hex + strlen(hex)));
    setf2(ios, 0x0800, 0x0E00);
    ex_int(is, P(&iv));
    check(iv == 255, "ext.int.hex");
    ex_int(is, P(&iv));
    check(iv == 31, "ext.int.hex-prefix");
    setf2(ios, 0, 0x0E00);
    ex_int(is, P(&iv));
    check(iv == 15 && (int)rdstate(ios) == 1, "ext.int.base-zero-octal-at-end");
    clear(ios, 0, 0);
    ex_int(is, P(&iv));
    check((int)rdstate(ios) == 3, "ext.int.nothing-left");
    setf2(ios, 0x0200, 0x0E00);
    clear(ios, 0, 0);

    check(ex_manip(is, P(manip_is)) == P(is) && manip_seen == P(is), "ext.manip.istream");
    check(ex_iosmanip(is, P(manip_ios)) == P(is) && manip_seen == P(ios), "ext.manip.ios-base");

    static char lines[] = "ab\ncdefgh\n\nx";
    setg(sb, P(lines), P(lines), P(lines + strlen(lines)));
    char buf[8];
    memset(buf, 0x55, sizeof buf);
    check(getline(is, P(buf), 4) == P(is) && strcmp(buf, "ab") == 0 && gcount(is) == 3 && (int)rdstate(ios) == 0,
          "ext.getline.delimiter");
    getline(is, P(buf), 4);
    check(strcmp(buf, "cde") == 0 && gcount(is) == 3 && (int)rdstate(ios) == 2, "ext.getline.full-fails");
    clear(ios, 0, 0);
    getline(is, P(buf), 8);
    check(strcmp(buf, "fgh") == 0 && gcount(is) == 4 && (int)rdstate(ios) == 0, "ext.getline.rest");
    getline(is, P(buf), 8);
    check(buf[0] == 0 && gcount(is) == 1 && (int)rdstate(ios) == 0, "ext.getline.empty-line");
    getline(is, P(buf), 8);
    check(strcmp(buf, "x") == 0 && gcount(is) == 1 && (int)rdstate(ios) == 1, "ext.getline.eof");
    getline(is, P(buf), 8);
    check(buf[0] == 0 && gcount(is) == 0 && (int)rdstate(ios) == 3, "ext.getline.nothing");
    vbase_dtor(is);
    check(1, "ext.vbase-dtor.returns");
    sb_dtor(sb);
}

// ------------------------------------------------------------ streambuf<char>, ostream, iostream

static void streams(void) {
    Fn2 overflow = need("?overflow@" SB "MEAAHH@Z");
    Fn3 sgetn = need("?sgetn@" SB "QEAA_JPEAD_J@Z");
    Fn2 swap = need("?swap@" SB "IEAAXAEAV12@@Z");
    Fn1 gptr = need("?gptr@" SB "IEBAPEADXZ");
    Fn1 pptr = need("?pptr@" SB "IEBAPEADXZ");
    Fn4 os_ctor = need("??0" OS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z");
    Fn1 os_dtor = need("??1" OS "UEAA@XZ");
    Fn1 ios_dtor = need("??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ");
    Fn2 ins_ptr = need("??6" OS "QEAAAEAV01@PEBX@Z");
    Fn2 tellp = need("?tellp@" OS "QEAA?AV?$fpos@U_Mbstatet@@@2@XZ");
    Fn2 seekp = need("?seekp@" OS "QEAAAEAV12@V?$fpos@U_Mbstatet@@@2@@Z");
    Fn3 ios_ctor = need("??0?$basic_iostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z");
    Fn1 ios2_dtor = need("??1?$basic_iostream@DU?$char_traits@D@std@@@std@@UEAA@XZ");
    Fn2 ios2_swap = need("?swap@?$basic_iostream@DU?$char_traits@D@std@@@std@@IEAAXAEAV12@@Z");
    if (!overflow || !sgetn || !swap || !gptr || !pptr || !os_ctor || !os_dtor || !ios_dtor || !ins_ptr || !tellp ||
        !seekp || !ios_ctor || !ios2_dtor || !ios2_swap || !sb_ctor || !setg || !setp2 || !rdstate || !clear)
        return;
    word a[AT(13, 14)], b[AT(13, 14)];
    sb_ctor(a);
    sb_ctor(b);
    check((int)overflow(a, 'x') == -1, "sb.overflow.base-eof");
    static char hello[] = "hello";
    setg(a, P(hello), P(hello), P(hello + 5));
    char buf[8] = {0};
    check(sgetn(a, P(buf), 3) == 3 && strcmp(buf, "hel") == 0, "sb.sgetn");
    char out[40];
    setp2(b, P(out), P(out + 40));
    swap(a, P(b));
    check(gptr(b) == P(hello + 3) && pptr(a) == P(out) && gptr(a) == 0 && pptr(b) == 0, "sb.swap");

    word os[AT(14, 20)];
    memset(os, 0, sizeof os);
    memset(out, 0, sizeof out);
    os_ctor(os, P(a), 0, 1);
    char *ios = vbase_of(os);
    check(ins_ptr(os, 0x1234) == P(os) && strcmp(out, AT("0000000000001234", "00001234")) == 0, "os.insert.pointer");
    Fpos r;
    memset(&r, 0x55, sizeof r);
    check(tellp(os, P(&r)) == P(&r) && r.off == -1 && (int)rdstate(ios) == 0, "os.tellp.base-fails-quietly");
    Fpos pos = {3, 0, 0, 0};
    check(seekp(os, P(&pos)) == P(os) && (int)rdstate(ios) == 2, "os.seekp.base-fails");
    clear(ios, 0, 0);
    os_dtor(ios);
    ios_dtor(ios);

    word x[AT(20, 26)], y[AT(20, 26)];
    memset(x, 0, sizeof x);
    memset(y, 0, sizeof y);
    ios_ctor(x, P(a), 1);
    ios_ctor(y, P(b), 1);
    char *xi = vbase_of(x), *yi = vbase_of(y);
    clear(yi, 1, 0);
    // _Chcount, at 8 on both.
    long long *xn = (long long *)x + 1, *yn = (long long *)y + 1;
    *xn = 5;
    *yn = 9;
    ios2_swap(x, P(y));
    check(*xn == 5 && *yn == 9 && (int)rdstate(xi) == 1 && (int)rdstate(yi) == 0, "iostream.swap.state-not-count");
    check(*(word *)(xi + AT(0x48, 0x38)) == P(a) && *(word *)(yi + AT(0x48, 0x38)) == P(b), "iostream.swap.keeps-rdbuf");
    ios2_dtor(xi);
    ios_dtor(xi);
    ios2_dtor(yi);
    ios_dtor(yi);
    sb_dtor(a);
    sb_dtor(b);
}

// ------------------------------------------------------------ ctype<char>

static void ctype_members(void) {
    Fn2 getcat = need("?_Getcat@?$ctype@D@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    Fn2 tolower1 = need("?do_tolower@" CT "MEBADD@Z");
    Fn3 tolowerr = need("?do_tolower@" CT "MEBAPEBDPEADPEBD@Z");
    Fn2 toupper1 = need("?do_toupper@" CT "MEBADD@Z");
    Fn3 toupperr = need("?do_toupper@" CT "MEBAPEBDPEADPEBD@Z");
    Fn2 widen1 = need("?do_widen@" CT "MEBADD@Z");
    Fn4 widenr = need("?do_widen@" CT "MEBAPEBDPEBD0PEAD@Z");
    Fn3 narrow1 = need("?do_narrow@" CT "MEBADDD@Z");
    Fn5 narrowr = need("?do_narrow@" CT "MEBAPEBDPEBD0DPEAD@Z");
    if (!getcat || !tolower1 || !tolowerr || !toupper1 || !toupperr || !widen1 || !widenr || !narrow1 || !narrowr ||
        !classic)
        return;
    void *f = NULL;
    getcat(&f, P(classic()));
    if (!f)
        return;
    check((unsigned char)tolower1(f, 'Q') == 'q' && (unsigned char)toupper1(f, 'q') == 'Q' &&
              (unsigned char)toupper1(f, '!') == '!',
          "ct.do-tolower-toupper.char");
    char s[] = "MiXeD 1";
    check(toupperr(f, P(s), P(s + 7)) == P(s + 7) && strcmp(s, "MIXED 1") == 0, "ct.do-toupper.range");
    check(tolowerr(f, P(s), P(s + 7)) == P(s + 7) && strcmp(s, "mixed 1") == 0, "ct.do-tolower.range");
    char d[8] = {0};
    static const char abc[] = "abc", xyz[] = "xyz";
    check((unsigned char)widen1(f, 'w') == 'w' && widenr(f, P(abc), P(abc + 3), P(d)) == P(abc + 3) &&
              strcmp(d, "abc") == 0,
          "ct.do-widen");
    memset(d, 0, sizeof d);
    check((unsigned char)narrow1(f, 'n', '?') == 'n' && narrowr(f, P(xyz), P(xyz + 3), '?', P(d)) == P(xyz + 3) &&
              strcmp(d, "xyz") == 0,
          "ct.do-narrow");
}

// ------------------------------------------------------------ locale building

static void locimp(void) {
    Fn1 new_locimp = need("?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z");
    Fn3 addfac = need("?_Locimp_Addfac@_Locimp@locale@std@@CAXPEAV123@PEAVfacet@23@_K@Z");
    Fn2 facet_ctor = need("??0facet@locale@std@@IEAA@_K@Z");
    if (!new_locimp || !addfac || !facet_ctor || !classic || !c_malloc)
        return;
    char *c = classic_imp();
    u64 cc = *(word *)(c + AT(0x18, 0xC));
    char *n = (char *)(uintptr_t)new_locimp(c);
    check(n && *(unsigned *)(n + AT(8, 4)) == 1 && *(word *)(n + AT(0x18, 0xC)) >= cc &&
              *(word *)(n + AT(0x10, 8)) != *(word *)(c + AT(0x10, 8)) &&
              *(int *)(n + AT(0x20, 0x10)) == *(int *)(c + AT(0x20, 0x10)),
          "loc.new-locimp.copies");
    if (!n)
        return;
    const char *name = *(const char **)(n + AT(0x28, 0x18));
    check(name && strcmp(name, "C") == 0, "loc.new-locimp.name");
    char *fac = c_malloc(0x10);
    facet_ctor(fac, 0);
    addfac(n, P(fac), 50);
    u64 count = *(word *)(n + AT(0x18, 0xC));
    void **vec = *(void ***)(n + AT(0x10, 8));
    check(count >= 51 && vec[50] == fac && *(unsigned *)(fac + AT(8, 4)) == 1 && (cc > 49 || vec[49] == NULL),
          "loc.addfac.grows");
    printf("observe loc.addfac.count %llu\n", count);
    ((Fn2)VF((*(word **)fac)[1], "void()"))(fac, 0);
    addfac(n, P(fac), 50);
    check(*(unsigned *)(fac + AT(8, 4)) == 2 && vec == *(void ***)(n + AT(0x10, 8)), "loc.addfac.same-facet-again");
    ((Fn2)VF((*(word **)n)[0], "ptr(uint)"))(n, 1);
    check(*(unsigned *)(fac + AT(8, 4)) == 1, "loc.locimp-delete.releases-facets");
    ((Fn2)VF((*(word **)fac)[0], "ptr(uint)"))(fac, 1);
}

// ------------------------------------------------------------ _Locinfo and collation

static void locinfo(void) {
    Fn2 ctor = need("?_Locinfo_ctor@_Locinfo@std@@SAXPEAV12@PEBD@Z");
    Fn1 dtor = need("?_Locinfo_dtor@_Locinfo@std@@SAXPEAV12@@Z");
    Fn2 getcoll = need("?_Getcoll@_Locinfo@std@@QEBA?AU_Collvec@@XZ");
    Fn1 getctype = CF(need("_Getctype"), "ptr(ptr)");
    Fn5 strcoll_ = CF(need("_Strcoll"), "int(ptr,ptr,ptr,ptr,ptr)");
    Fn5 strxfrm_ = CF(need("_Strxfrm"), "ptr(ptr,ptr,ptr,ptr,ptr)");
    if (!ctor || !dtor || !getcoll || !getctype || !strcoll_ || !strxfrm_)
        return;
    word li[13];
    memset(li, 0, sizeof li);
    ctor(li, P("C"));
    const char *old = (const char *)li[9], *nw = (const char *)li[11];
    check(old && nw && strcmp(old, "C") == 0 && strcmp(nw, "C") == 0, "li.ctor.names");
    dtor(li);
    memset(li, 0, sizeof li);
    ctor(li, P("no-such-locale"));
    nw = (const char *)li[11];
    check(nw && strcmp(nw, "*") == 0, "li.ctor.refused-is-star");
    dtor(li);
    struct {
        unsigned page;
        word name;
    } coll;
    memset(&coll, 0x55, sizeof coll);
    check(getcoll(li, P(&coll)) == P(&coll) && coll.name == 0, "li.getcoll.c-locale");
    printf("observe li.getcoll.page %u\n", coll.page);
    struct {
        unsigned page;
        const short *table;
        int delfl;
        word name;
    } ct;
    memset(&ct, 0x55, sizeof ct);
    check(getctype(&ct) == P(&ct) && ct.table && (ct.table['A'] & 0x101) == 0x101 && (ct.table[' '] & 8) &&
              ct.delfl == 1 && ct.name == 0,
          "li.getctype.c-locale");
    static const char a[] = "abc", b[] = "abd", c[] = "ab";
    check((int)strcoll_((void *)a, P(a + 3), P(b), P(b + 3), P(&coll)) < 0 &&
              (int)strcoll_((void *)b, P(b + 3), P(a), P(a + 3), P(&coll)) > 0 &&
              (int)strcoll_((void *)a, P(a + 3), P(a), P(a + 3), 0) == 0 &&
              (int)strcoll_((void *)c, P(c + 2), P(a), P(a + 3), 0) < 0,
          "li.strcoll.c-locale");
    char x[8] = {0};
    check(strxfrm_(x, P(x + 8), P(a), P(a + 3), 0) == 3 && memcmp(x, "abc", 3) == 0 &&
              strxfrm_(x, P(x + 2), P(b), P(b + 3), 0) == 3 && memcmp(x, "abc", 3) == 0,
          "li.strxfrm.c-locale");
}

// ------------------------------------------------------------ exception_ptr

static Fn1 ep_create, ep_destroy, ep_tobool, ep_current;
static Fn2 ep_copy, ep_assign;
static Fn3 ep_make;
static Fn1 ep_rethrow, ep_rethrow_future;

static void job_rethrow(void *p) {
    ep_rethrow(p);
}
static void job_rethrow_future(void *p) {
    ep_rethrow_future(p);
}

static void exception_ptr(void) {
    ep_create = need("?__ExceptionPtrCreate@@YAXPEAX@Z");
    ep_destroy = need("?__ExceptionPtrDestroy@@YAXPEAX@Z");
    ep_tobool = need("?__ExceptionPtrToBool@@YA_NPEBX@Z");
    ep_current = need("?__ExceptionPtrCurrentException@@YAXPEAX@Z");
    ep_copy = need("?__ExceptionPtrCopy@@YAXPEAXPEBX@Z");
    ep_assign = need("?__ExceptionPtrAssign@@YAXPEAXPEBX@Z");
    ep_make = need("?__ExceptionPtrCopyException@@YAXPEAXPEBX1@Z");
    ep_rethrow = need("?__ExceptionPtrRethrow@@YAXPEBX@Z");
    ep_rethrow_future = need("?_Rethrow_future_exception@std@@YAXVexception_ptr@1@@Z");
    if (!ep_create || !ep_destroy || !ep_tobool || !ep_current || !ep_copy || !ep_assign || !ep_make || !ep_rethrow ||
        !ep_rethrow_future)
        return;
    word a[2] = {1, 1}, b[2], c[2];
    ep_create(a);
    check(a[0] == 0 && a[1] == 0 && (unsigned char)ep_tobool(a) == 0, "ep.create.null");
    ep_current(a);
    check(a[0] == 0 && (unsigned char)ep_tobool(a) == 0, "ep.current.none-stays-null");
    Probe obj = {0x50524F42, 42};
    probe_copies = probe_dtors = 0;
    ep_make(a, P(&obj), P(probe_throwinfo));
    EXCEPTION_RECORD *r = (EXCEPTION_RECORD *)(uintptr_t)a[0];
    check((unsigned char)ep_tobool(a) == 1 && r && r->ExceptionCode == 0xE06D7363 && r->NumberParameters == CXX_PARAMETERS &&
              r->ExceptionInformation[0] == 0x19930520,
          "ep.make.record");
    if (!r)
        return;
    Probe *copy = (Probe *)(uintptr_t)r->ExceptionInformation[1];
    check(copy != &obj && copy->id == 42 && probe_copies == 1, "ep.make.copies-the-object");
    check(r->ExceptionInformation[2] == P(probe_throwinfo) && 
              (sizeof(void *) == 4 || r->ExceptionInformation[3] == P(GetModuleHandleA(NULL))),
          "ep.make.throwinfo-and-image");
    ep_copy(b, P(a));
    ep_create(c);
    ep_assign(c, P(a));
    check(b[0] == a[0] && c[0] == a[0] && b[1] == a[1], "ep.copy-assign.share");
    ep_destroy(b);
    ep_destroy(c);
    check(probe_dtors == 0, "ep.destroy.not-last");
    check(throws(job_rethrow, a) && strcmp(seen_type, ".?AUprobe@@") == 0 && seen_object != P(copy) &&
              seen_probe_id == 42 && probe_copies == 2,
          "ep.rethrow.copies-and-raises");
    ep_copy(b, P(a));
    check(throws(job_rethrow_future, b) && seen_probe_id == 42 && probe_dtors == 0, "ep.rethrow-future.raises");
    ep_destroy(a);
    // Microsoft's DLL drops its reference while the exception unwinds, which
    // the thread that `throws` ends never does.
    printf("observe ep.rethrow-future.references-left %d\n", 1 - probe_dtors);
    ep_create(c);
    check(throws(job_rethrow, c) && strcmp(seen_type, ".?AVbad_exception@std@@") == 0 &&
              strcmp(seen_what, "bad exception") == 0,
          "ep.rethrow.null-is-bad-exception");
}

// ------------------------------------------------------------ thrown errors

static void (*x_future)(void *);
static void (*x_regex)(int);
static void (*x_lasterror)(void);

static void job_future(void *code) {
    x_future(code);
}
static void job_regex(void *code) {
    x_regex((int)(intptr_t)code);
}
static void job_lasterror(void *unused) {
    (void)unused;
    SetLastError(ERROR_ACCESS_DENIED);
    x_lasterror();
}

static void thrown_errors(void) {
    x_future = need("?_Throw_future_error@std@@YAXAEBVerror_code@1@@Z");
    x_regex = need("?_Xregex_error@std@@YAXW4error_type@regex_constants@1@@Z");
    x_lasterror = need("?_XGetLastError@std@@YAXXZ");
    if (!x_future || !x_regex || !x_lasterror)
        return;
    struct {
        int val;
        word cat;
    } code = {2, 0};
    check(throws(job_future, &code) && strcmp(seen_type, ".?AVfuture_error@std@@") == 0 &&
              strcmp(seen_what, "future already retrieved") == 0 && seen_code_value == 2,
          "x.future-error");
    check(throws(job_regex, (void *)(intptr_t)4) && strcmp(seen_type, ".?AVregex_error@std@@") == 0 &&
              strcmp(seen_what, "regex_error(error_brack): The expression contained mismatched [ and ].") == 0 &&
              seen_regex_err == 4,
          "x.regex-error");
    check(throws(job_regex, (void *)(intptr_t)99) && strcmp(seen_what, "regex_error") == 0, "x.regex-error.unknown");
    check(throws(job_lasterror, NULL) && strcmp(seen_type, ".?AVsystem_error@std@@") == 0 && seen_code_value == 5 &&
              strcmp(seen_cat_name, "system") == 0,
          "x.get-last-error");
    printf("observe x.get-last-error.what %s\n", seen_what);
}

// ------------------------------------------------------------ threads

static int once_runs;
static BOOL WINAPI once_cb(void *once, void *param, void **ctx) {
    (void)once;
    (void)ctx;
    once_runs++;
    return param != NULL;
}

static void threads(void) {
    Fn3 exec_once = need("?_Execute_once@std@@YAHAEAUonce_flag@1@P6AHPEAX1PEAPEAX@Z1@Z");
    Fn3 reg = CF(need("_Cnd_register_at_thread_exit"), "void(ptr,ptr,ptr)");
    Fn1 unreg = need("_Cnd_unregister_at_thread_exit");
    Fn0 broadcast = need("_Cnd_do_broadcast_at_thread_exit");
    Fn0 sp_lock = need("_Lock_shared_ptr_spin_lock");
    Fn0 sp_unlock = need("_Unlock_shared_ptr_spin_lock");
    Fn2 mtx_init = need("_Mtx_init_in_situ");
    Fn1 mtx_lock = need("_Mtx_lock");
    Fn1 mtx_destroy = need("_Mtx_destroy_in_situ");
    Fn1 cnd_init = need("_Cnd_init_in_situ");
    Fn1 cnd_destroy = need("_Cnd_destroy_in_situ");
    if (!exec_once || !reg || !unreg || !broadcast || !sp_lock || !sp_unlock || !mtx_init || !mtx_lock ||
        !mtx_destroy || !cnd_init || !cnd_destroy)
        return;
    u64 flag = 0;
    check((int)exec_once(&flag, P(once_cb), 0) == 0 && once_runs == 1, "th.once.failing-callback");
    check((int)exec_once(&flag, P(once_cb), 1) == 1 && once_runs == 2, "th.once.runs-again-after-failure");
    check((int)exec_once(&flag, P(once_cb), 1) == 1 && once_runs == 2, "th.once.runs-once");

    word mtx[16], cnd[16];
    memset(mtx, 0, sizeof mtx);
    memset(cnd, 0, sizeof cnd);
    mtx_init(mtx, 1);
    cnd_init(cnd);
    int res = 0;
    mtx_lock(mtx);
    reg(cnd, P(mtx), P(&res));
    broadcast();
    check(res == 1, "th.at-exit.broadcast-sets-the-flag");
    res = 0;
    broadcast();
    check(res == 0, "th.at-exit.forgotten-after");
    reg(cnd, P(mtx), P(&res));
    unreg(mtx);
    broadcast();
    check(res == 0, "th.at-exit.unregistered");
    cnd_destroy(cnd);
    mtx_destroy(mtx);

    sp_lock();
    sp_unlock();
    sp_lock();
    sp_unlock();
    check(1, "th.shared-ptr-spin-lock");
}

int main(void) {
    msvcp = LoadLibraryA("msvcp140.dll");
    ucrt = LoadLibraryA("ucrtbase.dll");
    check(msvcp != NULL && ucrt != NULL, "msvcp140.load");
    c_malloc = ucrt ? (void *(*)(size_t))GetProcAddress(ucrt, "malloc") : NULL;
    AddVectoredExceptionHandler(1, veh);
    classic = (Fn0)need("?classic@locale@std@@SAAEBV12@XZ");
    sb_ctor = need("??0" SB "IEAA@XZ");
    sb_dtor = need("??1" SB "UEAA@XZ");
    setg = need("?setg@" SB "IEAAXPEAD00@Z");
    setp2 = need("?setp@" SB "IEAAXPEAD0@Z");
    rdstate = need("?rdstate@ios_base@std@@QEBAHXZ");
    clear = need("?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z");
    vftables();
    wide_streams();
    codecvt_w();
    extractors();
    streams();
    ctype_members();
    locimp();
    locinfo();
    exception_ptr();
    thrown_errors();
    threads();
    failures += msvcp_bad_pops;
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
