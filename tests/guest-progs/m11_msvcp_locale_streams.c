// level: crt
//
// M11 (D881): msvcp140 names an application's modules import that D881
// implements, found by name in msvcp140.dll at run time (a missing export
// is a FAIL line, not a load failure) and called with the Microsoft x64
// member-function convention: `this` first, then the hidden result
// pointer, then the arguments.
//
//   id.*      the seven locale::id data objects: exported, stamped by
//             operator size_t, distinct
//   ctype.*   ctype<char>: _Getcat, tolower, the class table, the vftable
//   facet.*   locale::facet's constructor, destructor, _Incref, _Decref
//   locale.*  locale::_Init
//   locinfo.* _Locinfo("C"), _Getfalse, _Gettrue, _Getlconv; _Yarn<char>
//   sb.*      basic_streambuf<char>'s protected and public members
//   is.*      basic_istream<char>: get, peek, putback, readsome, _Ipfx,
//             seekg(pos_type); ios_base's state queries
//   os.*      operator<< for short, long, unsigned long, long double;
//             setprecision, setiosflags
//   tp.*      time_put<char>: _Getcat, put, put with a pattern
//   rd.*      _Random_device
//
// "check" lines are the C++ standard's rules, the header's protocols and
// D881's choices; "observe" lines print what D881 marks inferred (Windows
// not observed) without failing. No native run yet.
//
// m11_wow64_msvcp_locale_streams.c builds it for x86 (D1176): msvcp_call.h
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

static HMODULE msvcp;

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
typedef u64 (*Fn7)(void *, u64, u64, u64, u64, u64, u64);
typedef u64 (*Fn8)(void *, u64, u64, u64, u64, u64, u64, u64);

#define ID_TAIL "@std@@2V0locale@2@A"
static const char *const ids[7] = {
    "?id@?$ctype@D" ID_TAIL,
    "?id@?$codecvt@_WDU_Mbstatet@@" ID_TAIL,
    "?id@?$collate@D" ID_TAIL,
    "?id@?$ctype@_W" ID_TAIL,
    "?id@?$numpunct@D" ID_TAIL,
    "?id@?$numpunct@_W" ID_TAIL,
    "?id@?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@" ID_TAIL,
};
static const char *const id_names[7] = {"ctype", "codecvt-w", "collate", "ctype-w", "numpunct", "numpunct-w", "time-put"};

#define SB "?$basic_streambuf@DU?$char_traits@D@std@@@std@@"
#define IS "?$basic_istream@DU?$char_traits@D@std@@@std@@"
#define OS "?$basic_ostream@DU?$char_traits@D@std@@@std@@"
#define TP "?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@@std@@"
#define OSB_IT "V?$ostreambuf_iterator@DU?$char_traits@D@std@@@2@"

static Fn1 id_index, incref, decref;
static Fn0 classic;

static void *classic_imp(void) {
    return *(void **)((char *)(uintptr_t)classic() + AT(8, 4));
}

static u64 ctype_index;

static void id_objects(void) {
    u64 seen[7];
    char what[64];
    int distinct = 1;
    word *ctype_id = need(ids[0]);
    printf("observe id.ctype.stamped-at-load %s\n", ctype_id && *ctype_id ? "yes" : "no");
    for (int i = 0; i < 7; i++) {
        word *id = need(ids[i]);
        seen[i] = 0;
        if (!id || !id_index)
            continue;
        u64 v = id_index(id);
        snprintf(what, sizeof what, "id.%s.stamped", id_names[i]);
        check(v != 0 && *id == v && id_index(id) == v, what);
        seen[i] = v;
        for (int j = 0; j < i; j++)
            if (seen[j] == v)
                distinct = 0;
    }
    check(distinct, "id.distinct");
    ctype_index = seen[0];
}

static void ctype(void) {
    Fn2 getcat = need("?_Getcat@?$ctype@D@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    Fn2 tolower1 = need("?tolower@?$ctype@D@std@@QEBADD@Z");
    Fn3 tolowerr = need("?tolower@?$ctype@D@std@@QEBAPEBDPEADPEBD@Z");
    if (!getcat || !tolower1 || !tolowerr || !classic || !incref || !decref)
        return;
    char *imp = classic_imp();
    void **vec = *(void ***)(imp + AT(0x10, 8));
    u64 count = *(word *)(imp + AT(0x18, 0xC));
    printf("observe ctype.in-classic-locale %s\n", ctype_index && ctype_index < count && vec[ctype_index] ? "yes" : "no");

    void *f = NULL;
    check(getcat(&f, P(classic())) == 2 && f != NULL, "ctype.getcat.category-ctype");
    if (!f)
        return;
    check(*(unsigned *)((char *)f + AT(8, 4)) == 0, "ctype.getcat.no-references");
    void *keep = f;
    check(getcat(&f, P(classic())) == 2 && f == keep, "ctype.getcat.keeps-a-facet");
    check((unsigned char)tolower1(f, 'A') == 'a' && (unsigned char)tolower1(f, 'z') == 'z' &&
              (unsigned char)tolower1(f, '5') == '5' && (unsigned char)tolower1(f, 0xC4) == 0xC4,
          "ctype.tolower.c-locale");
    char s[] = "HeLLo, W0RLD";
    check(tolowerr(f, P(s), P(s + 12)) == P(s + 12) && strcmp(s, "hello, w0rld") == 0, "ctype.tolower.range");
    const short *t = *(const short **)((char *)f + AT(0x18, 0xC));
    check(t && (t['A'] & 0x101) == 0x101 && (t['a'] & 0x102) == 0x102 && (t['5'] & 0x4) && (t[' '] & 0x8) &&
              (t[','] & 0x10) && t[0xC4] == 0,
          "ctype.table.c-classes");
    word *vt = *(word **)f;
    char w[4] = "ab", d[4] = {0};
    check((unsigned char)((Fn2)VF(vt[6], "byte(byte)"))(f, 'q') == 'Q', "ctype.vftable.toupper");
    check((unsigned char)((Fn2)VF(vt[8], "byte(byte)"))(f, 'x') == 'x' && (unsigned char)((Fn3)VF(vt[10], "byte(byte,byte)"))(f, 'y', '?') == 'y',
          "ctype.vftable.widen-narrow");
    check(((Fn4)VF(vt[7], "ptr(ptr,ptr,ptr)"))(f, P(w), P(w + 2), P(d)) == P(w + 2) && d[0] == 'a' && d[1] == 'b', "ctype.vftable.widen-range");
    char up[] = "mixed";
    check(((Fn3)VF(vt[5], "ptr(ptr,ptr)"))(f, P(up), P(up + 5)) == P(up + 5) && strcmp(up, "MIXED") == 0, "ctype.vftable.toupper-range");

    incref(f);
    incref(f);
    check(*(unsigned *)((char *)f + AT(8, 4)) == 2, "facet.incref");
    check(decref(f) == 0 && decref(f) == P(f), "facet.decref.last-returns-facet");
    ((Fn2)VF(vt[0], "ptr(uint)"))(f, 1);
}

static void facet(void) {
    Fn2 ctor = need("??0facet@locale@std@@IEAA@_K@Z");
    Fn1 dtor = need("??1facet@locale@std@@MEAA@XZ");
    if (!ctor || !dtor || !decref)
        return;
    word buf[2] = {0, 0};
    check(ctor(buf, 7) == P(buf) && buf[0] != 0 && *(unsigned *)&buf[1] == 7, "facet.ctor.references");
    check(decref(buf) == 0 && *(unsigned *)&buf[1] == 6, "facet.decref.counts");
    dtor(buf);
    check(buf[0] != 0, "facet.dtor");
}

static void locale_init(void) {
    Fn1 init = need("?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z");
    if (!init || !classic || !decref)
        return;
    char *imp = classic_imp();
    unsigned before = *(unsigned *)(imp + AT(8, 4));
    check(init(NULL) == P(imp) && *(unsigned *)(imp + AT(8, 4)) == before, "locale.init.global");
    check(init((void *)1) == P(imp) && *(unsigned *)(imp + AT(8, 4)) == before + 1, "locale.init.incref");
    decref(imp);
}

typedef struct {
    char *p;
    char nul;
    char pad[7];
} Yarn;

static void locinfo(void) {
    Fn2 ctor = need("??0_Locinfo@std@@QEAA@PEBD@Z");
    Fn1 dtor = need("??1_Locinfo@std@@QEAA@XZ");
    Fn1 getfalse = need("?_Getfalse@_Locinfo@std@@QEBAPEBDXZ");
    Fn1 gettrue = need("?_Gettrue@_Locinfo@std@@QEBAPEBDXZ");
    Fn1 getlconv = need("?_Getlconv@_Locinfo@std@@QEBAPEBUlconv@@XZ");
    Fn1 c_str = need("?c_str@?$_Yarn@D@std@@QEBAPEBDXZ");
    Fn2 assign = need("??4?$_Yarn@D@std@@QEAAAEAV01@PEBD@Z");
    if (!ctor || !dtor || !getfalse || !gettrue || !getlconv || !c_str || !assign)
        return;
    word li[13];
    memset(li, 0xA5, sizeof li);
    check(ctor(li, P("C")) == P(li), "locinfo.ctor");
    const char *newname = (const char *)c_str((char *)li + AT(0x58, 0x2C));
    check(strcmp(newname, "C") == 0, "locinfo.newlocname");
    printf("observe locinfo.oldlocname %s\n", (const char *)c_str((char *)li + AT(0x48, 0x24)));
    check(strcmp((const char *)getfalse(li), "false") == 0 && strcmp((const char *)gettrue(li), "true") == 0,
          "locinfo.false-true");
    const char *const *lc = (const char *const *)getlconv(li);
    check(lc && strcmp(lc[0], ".") == 0, "locinfo.lconv.decimal-point");
    dtor(li);

    Yarn y;
    memset(&y, 0, sizeof y);
    static const char abc[] = "abc";
    check(assign(&y, P(abc)) == P(&y) && y.p && y.p != abc && strcmp((const char *)c_str(&y), "abc") == 0,
          "yarn.assign.copies");
    char *kept = y.p;
    assign(&y, P(kept));
    check(y.p == kept, "yarn.assign.self-kept");
    assign(&y, 0);
    check(y.p == NULL && c_str(&y) == P(&y.nul) && *(const char *)c_str(&y) == 0, "yarn.assign.null-empties");
}

typedef struct {
    long long off, fpos;
    unsigned long long state;
} Fpos;

static Fn1 sb_ctor, sb_dtor, sb_init0;
static Fn4 setg;
static Fn3 setp2;

static void streambuf(void *sb) {
    Fn2 gbump = need("?gbump@" SB "IEAAXH@Z");
    Fn2 pbump = need("?pbump@" SB "IEAAXH@Z");
    Fn4 setp3 = need("?setp@" SB "IEAAXPEAD00@Z");
    Fn1 gnavail = need("?_Gnavail@" SB "IEBA_JXZ");
    Fn1 pnavail = need("?_Pnavail@" SB "IEBA_JXZ");
    Fn1 gndec = need("?_Gndec@" SB "IEAAPEADXZ");
    Fn1 in_avail = need("?in_avail@" SB "QEAA_JXZ");
    Fn1 pubsync = need("?pubsync@" SB "QEAAHXZ");
    Fn1 snextc = need("?snextc@" SB "QEAAHXZ");
    Fn2 pbackfail = need("?pbackfail@" SB "MEAAHH@Z");
    Fn1 underflow = need("?underflow@" SB "MEAAHXZ");
    Fn5 seekoff = need("?seekoff@" SB "MEAA?AV?$fpos@U_Mbstatet@@@2@_JHH@Z");
    Fn4 seekpos = need("?seekpos@" SB "MEAA?AV?$fpos@U_Mbstatet@@@2@V32@H@Z");
    Fn7 init6 = need("?_Init@" SB "IEAAXPEAPEAD0PEAH001@Z");
    Fn1 gptr = need("?gptr@" SB "IEBAPEADXZ");
    Fn1 pptr = need("?pptr@" SB "IEBAPEADXZ");
    Fn1 pbase = need("?pbase@" SB "IEBAPEADXZ");
    Fn1 epptr = need("?epptr@" SB "IEBAPEADXZ");
    if (!gbump || !pbump || !setp3 || !gnavail || !pnavail || !gndec || !in_avail || !pubsync || !snextc ||
        !pbackfail || !underflow || !seekoff || !seekpos || !init6 || !gptr || !pptr || !pbase || !epptr || !setg ||
        !setp2 || !sb_init0)
        return;
    char g[8] = "abcdef";
    setg(sb, P(g), P(g + 1), P(g + 6));
    check(gnavail(sb) == 5 && in_avail(sb) == 5, "sb.setg.available");
    gbump(sb, 2);
    check(gptr(sb) == P(g + 3), "sb.gbump");
    check((int)snextc(sb) == 'e' && gptr(sb) == P(g + 4), "sb.snextc");
    check(gndec(sb) == P(g + 3) && gnavail(sb) == 3, "sb.gndec");
    setg(sb, P(g), P(g), P(g));
    check(in_avail(sb) == 0, "sb.in-avail.showmanyc");
    char p[8];
    setp2(sb, P(p), P(p + 8));
    check(pnavail(sb) == 8 && pptr(sb) == P(p) && pbase(sb) == P(p), "sb.setp");
    pbump(sb, 3);
    check(pptr(sb) == P(p + 3) && pnavail(sb) == 5, "sb.pbump");
    setp3(sb, P(p), P(p + 2), P(p + 6));
    check(pbase(sb) == P(p) && pptr(sb) == P(p + 2) && epptr(sb) == P(p + 6), "sb.setp-next");
    check((int)pubsync(sb) == 0 && (int)pbackfail(sb, 'x') == -1 && (int)underflow(sb) == -1, "sb.base-virtuals");
    Fpos r, pos = {5, 0, 0};
    check(seekoff(sb, P(&r), 0, 0, 1) == P(&r) && r.off == -1, "sb.seekoff.base-fails");
    check(seekpos(sb, P(&r), P(&pos), 1) == P(&r) && r.off == -1, "sb.seekpos.base-fails");
    char *gf = NULL, *gn = NULL, *pf = NULL, *pn = NULL;
    int gc = -1, pc = -1;
    init6(sb, P(&gf), P(&gn), P(&gc), P(&pf), P(&pn), P(&pc));
    setg(sb, P(g), P(g + 1), P(g + 6));
    setp2(sb, P(p), P(p + 4));
    check(gf == g && gn == g + 1 && gc == 5 && pf == p && pn == p && pc == 4, "sb.init.pointers");
    sb_init0(sb);
}

static void istream_tests(void *sb) {
    Fn4 ctor = need("??0" IS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z");
    Fn1 dtor = need("??1" IS "UEAA@XZ");
    Fn1 ios_dtor = need("??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ");
    Fn1 get = need("?get@" IS "QEAAHXZ");
    Fn2 getc_ = need("?get@" IS "QEAAAEAV12@AEAD@Z");
    Fn1 gcount = need("?gcount@" IS "QEBA_JXZ");
    Fn1 peek = need("?peek@" IS "QEAAHXZ");
    Fn2 putback = need("?putback@" IS "QEAAAEAV12@D@Z");
    Fn3 readsome = need("?readsome@" IS "QEAA_JPEAD_J@Z");
    Fn2 ipfx = need("?_Ipfx@" IS "QEAA_N_N@Z");
    Fn2 seekg = need("?seekg@" IS "QEAAAEAV12@V?$fpos@U_Mbstatet@@@2@@Z");
    Fn1 bad = need("?bad@ios_base@std@@QEBA_NXZ");
    Fn1 eof = need("?eof@ios_base@std@@QEBA_NXZ");
    Fn1 fail = need("?fail@ios_base@std@@QEBA_NXZ");
    Fn1 opbool = need("??Bios_base@std@@QEBA_NXZ");
    Fn1 rdstate = need("?rdstate@ios_base@std@@QEBAHXZ");
    Fn1 exceptions = need("?exceptions@ios_base@std@@QEBAHXZ");
    Fn2 setf1 = need("?setf@ios_base@std@@QEAAHH@Z");
    Fn1 flags = need("?flags@ios_base@std@@QEBAHXZ");
    Fn2 getloc = need("?getloc@ios_base@std@@QEBA?AVlocale@2@XZ");
    Fn3 clear = need("?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z");
    if (!ctor || !dtor || !ios_dtor || !get || !getc_ || !gcount || !peek || !putback || !readsome || !ipfx ||
        !seekg || !bad || !eof || !fail || !opbool || !rdstate || !exceptions || !setf1 || !flags || !getloc ||
        !clear || !setg || !classic || !decref)
        return;
    word is[AT(16, 24)];
    memset(is, 0, sizeof is);
    ctor(is, P(sb), 0, 1);
    char *ios = (char *)is + (*(int **)is)[1];
    char data[4] = "xyz";
    setg(sb, P(data), P(data), P(data + 3));
    check((int)peek(is) == 'x' && gcount(is) == 0, "is.peek");
    check((int)get(is) == 'x' && gcount(is) == 1, "is.get");
    char c = 0;
    check(getc_(is, P(&c)) == P(is) && c == 'y' && gcount(is) == 1, "is.get-char");
    putback(is, 'y');
    check((int)rdstate(ios) == 0 && (int)get(is) == 'y', "is.putback");
    char buf[8] = {0};
    check(readsome(is, P(buf), 8) == 1 && buf[0] == 'z' && gcount(is) == 1, "is.readsome.available");
    check((int)get(is) == -1 && (int)rdstate(ios) == 3, "is.get.at-end");
    check((unsigned char)eof(ios) == 1 && (unsigned char)fail(ios) == 1 && (unsigned char)bad(ios) == 0 && (unsigned char)opbool(ios) == 0, "ios.state-queries");
    check((unsigned char)ipfx(is, 1) == 0, "is.ipfx.bad-state");
    clear(ios, 0, 0);
    check(readsome(is, P(buf), 8) == 0 && (int)rdstate(ios) == 0 && (unsigned char)opbool(ios) == 1, "is.readsome.none");
    check((unsigned char)ipfx(is, 1) == 1, "is.ipfx.good");
    setg(sb, P(data), P(data), P(data + 3));
    putback(is, 'q');
    check((unsigned char)bad(ios) == 1, "is.putback.fails-badbit");
    clear(ios, 0, 0);
    Fpos pos = {1, 0, 0};
    seekg(is, P(&pos));
    check((unsigned char)fail(ios) == 1 && (unsigned char)bad(ios) == 0, "is.seekg-pos.base-fails");
    clear(ios, 0, 0);
    check((int)exceptions(ios) == 0, "ios.exceptions.mask");
    int old = (int)setf1(ios, 0x0800);
    check(((int)flags(ios) & 0x0800) && ((int)flags(ios) & old) == old, "ios.setf.adds");
    word loc[2] = {0, 0};
    check(getloc(ios, P(loc)) == P(loc) && loc[1] == P(classic_imp()), "ios.getloc");
    decref((void *)loc[1]);
    dtor(ios);
    ios_dtor(ios);
}

static void ostream_tests(void *sb) {
    Fn4 ctor = need("??0" OS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z");
    Fn1 dtor = need("??1" OS "UEAA@XZ");
    Fn1 ios_dtor = need("??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ");
    Fn2 ins_short = need("??6" OS "QEAAAEAV01@F@Z");
    Fn2 ins_long = need("??6" OS "QEAAAEAV01@J@Z");
    Fn2 ins_ulong = need("??6" OS "QEAAAEAV01@K@Z");
    void *ins_ld = need("??6" OS "QEAAAEAV01@O@Z");
    Fn2 put = need("?put@" OS "QEAAAEAV12@D@Z");
    Fn3 setf2 = need("?setf@ios_base@std@@QEAAHHH@Z");
    Fn1 precision = need("?precision@ios_base@std@@QEBA_JXZ");
    Fn1 flags = need("?flags@ios_base@std@@QEBAHXZ");
    Fn2 setprecision = need("?setprecision@std@@YA?AU?$_Smanip@_J@1@_J@Z");
    Fn2 setiosflags = need("?setiosflags@std@@YA?AU?$_Smanip@H@1@H@Z");
    Fn2 tp_getcat = need("?_Getcat@" TP "SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    Fn8 tp_put = need("?put@" TP "QEBA?AV?$ostreambuf_iterator@DU?$char_traits@D@std@@@2@V32@AEAVios_base@2@DPEBUtm@@DD@Z");
    Fn8 tp_pattern =
        need("?put@" TP "QEBA?AV?$ostreambuf_iterator@DU?$char_traits@D@std@@@2@V32@AEAVios_base@2@DPEBUtm@@PEBD3@Z");
    if (!ctor || !dtor || !ios_dtor || !ins_short || !ins_long || !ins_ulong || !ins_ld || !put || !setf2 ||
        !precision || !flags || !setprecision || !setiosflags || !tp_getcat || !tp_put || !tp_pattern || !setp2 ||
        !classic)
        return;
    word os[AT(16, 20)];
    memset(os, 0, sizeof os);
    ctor(os, P(sb), 0, 1);
    char *ios = (char *)os + (*(int **)os)[1];
    char out[80];
    memset(out, 0, sizeof out);
    setp2(sb, P(out), P(out + 79));
    ins_short(os, (u64)(unsigned short)(short)-5);
    put(os, ' ');
    ins_long(os, (u64)(unsigned)-7);
    put(os, ' ');
    ins_ulong(os, 4000000000u);
    put(os, ' ');
    ((u64(*)(void *, double))ins_ld)(os, 1.5);
    check(strcmp(out, "-5 -7 4000000000 1.5") == 0, "os.insert.short-long-ulong-longdouble");
    memset(out, 0, sizeof out);
    setp2(sb, P(out), P(out + 79));
    setf2(ios, 0x0800, 0x0E00);
    ins_short(os, (u64)(unsigned short)(short)-1);
    put(os, ' ');
    ins_long(os, (u64)(unsigned)-1);
    check(strcmp(out, "ffff ffffffff") == 0, "os.insert.hex-short-via-unsigned-short");
    setf2(ios, 0x0200, 0x0E00);

    struct {
        void (*f)(void *, long long);
        long long arg;
    } m;
    check(setprecision(&m, 3) == P(&m) && m.arg == 3, "manip.setprecision.object");
    m.f(ios, m.arg);
    check(precision(ios) == 3, "manip.setprecision.applies");
    struct {
        void (*f)(void *, int);
        int arg, pad;
    } mi;
    check(setiosflags(&mi, 0x0020) == P(&mi) && mi.arg == 0x0020, "manip.setiosflags.object");
    mi.f(ios, mi.arg);
    check(((int)flags(ios) & 0x0020) != 0, "manip.setiosflags.applies");

    void *f = NULL;
    check(tp_getcat(&f, P(classic())) == 5 && f && *(unsigned *)((char *)f + AT(8, 4)) == 0, "tp.getcat.category-time");
    if (!f)
        goto done;
    int tm[9] = {7, 5, 9, 14, 11, 126, 1, 347, 0};
    struct {
        unsigned char failed;
        void *sb;
    } it = {0, sb}, ret;
    memset(out, 0, sizeof out);
    setp2(sb, P(out), P(out + 79));
    memset(&ret, 0xEE, sizeof ret);
    check(tp_put(f, P(&ret), P(&it), P(ios), ' ', P(tm), 'Y', 0) == P(&ret) && ret.failed == 0 && ret.sb == sb &&
              strcmp(out, "2026") == 0,
          "tp.put.year");
    memset(out, 0, sizeof out);
    setp2(sb, P(out), P(out + 79));
    static const char pat[] = "%Y-%m-%d %H:%M:%S %%!";
    tp_pattern(f, P(&ret), P(&it), P(ios), ' ', P(tm), P(pat), P(pat + sizeof pat - 1));
    check(strcmp(out, "2026-12-14 09:05:07 %!") == 0 && ret.failed == 0, "tp.put.pattern");
    memset(out, 0, sizeof out);
    setp2(sb, P(out), P(out + 79));
    static const char tail[] = "a%";
    tp_pattern(f, P(&ret), P(&it), P(ios), ' ', P(tm), P(tail), P(tail + 2));
    printf("observe tp.put.trailing-percent %s\n", out);
    memset(out, 0, sizeof out);
    setp2(sb, P(out), P(out + 79));
    it.failed = 1;
    tp_put(f, P(&ret), P(&it), P(ios), ' ', P(tm), 'Y', 0);
    check(strcmp(out, "2026") == 0 && ret.failed == 1, "tp.put.failed-iterator-stays-failed");
    ((Fn2)VF((*(word **)f)[0], "ptr(uint)"))(f, 1);
done:
    dtor(ios);
    ios_dtor(ios);
}

static void random_device(void) {
    Fn0 rd = need("?_Random_device@std@@YAIXZ");
    need("?_Xinvalid_argument@std@@YAXPEBD@Z");
    if (!rd)
        return;
    unsigned a = (unsigned)rd(), b = (unsigned)rd(), c = (unsigned)rd();
    check(1, "rd.returns");
    printf("observe rd.varies %s\n", (a != b || b != c) ? "yes" : "no");
}

int main(void) {
    msvcp = LoadLibraryA("msvcp140.dll");
    check(msvcp != NULL, "msvcp140.load");
    id_index = need("??Bid@locale@std@@QEAA_KXZ");
    classic = (Fn0)need("?classic@locale@std@@SAAEBV12@XZ");
    incref = need("?_Incref@facet@locale@std@@UEAAXXZ");
    decref = need("?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ");
    sb_ctor = need("??0" SB "IEAA@XZ");
    sb_dtor = need("??1" SB "UEAA@XZ");
    sb_init0 = need("?_Init@" SB "IEAAXXZ");
    setg = need("?setg@" SB "IEAAXPEAD00@Z");
    setp2 = need("?setp@" SB "IEAAXPEAD0@Z");
    id_objects();
    ctype();
    facet();
    locale_init();
    locinfo();
    if (sb_ctor && sb_dtor) {
        word sb[AT(13, 14)];
        sb_ctor(sb);
        streambuf(sb);
        istream_tests(sb);
        ostream_tests(sb);
        sb_dtor(sb);
    }
    random_device();
    failures += msvcp_bad_pops;
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
