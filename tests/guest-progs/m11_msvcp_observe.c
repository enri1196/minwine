// level: crt
//
// M11 (D1177), observation only: what msvcp140.dll does where minwine's
// answers a question its public declarations leave open. It prints values
// and judges nothing, so it runs with Microsoft's DLL as with minwine's, on
// Windows too. m11_wow64_msvcp_observe.c builds it for x86.
//
//   dll       whose msvcp140.dll answers (its company name)
//   cvt.*     codecvt<wchar_t>: in and out with less room than source, and
//             unshift (result 0 ok, 1 partial, 2 error, 3 noconv)
//   classic.* the classic locale's facets and ctype<char>'s id before and
//             after its first use
//   locimp.*  the copy _New_Locimp makes
//   swap.*    what basic_iostream::swap exchanges
//   tp.*      time_put::put to an iterator that has already failed
//   mbr.*     _Mbrtowc over a UTF-8 character in two calls
//   ctx.*     _CallInContext: how it ends its std::function argument
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "msvcp_call.h"

typedef u64 (*Fn0)(void);
typedef u64 (*Fn1)(void *);
typedef u64 (*Fn2)(void *, u64);
typedef u64 (*Fn3)(void *, u64, u64);
typedef u64 (*Fn4)(void *, u64, u64, u64);
typedef u64 (*Fn5)(void *, u64, u64, u64, u64);
typedef u64 (*Fn8)(void *, u64, u64, u64, u64, u64, u64, u64);

static HMODULE msvcp;

static void *need(const char *name) {
    void *f = msvcp ? msvcp_find(msvcp, name) : NULL;
    if (!f) {
        printf("missing %s\n", name);
        ExitProcess(2);
    }
    return f;
}

#define SB "?$basic_streambuf@DU?$char_traits@D@std@@@std@@"
#define IOS "?$basic_iostream@DU?$char_traits@D@std@@@std@@"
#define CVTW "?$codecvt@_WDU_Mbstatet@@@std@@"
#define TP "?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@@std@@"

static Fn0 classic;

static void whose_dll(void) {
    static char block[8192];
    char path[MAX_PATH];
    void *value;
    unsigned n;
    HMODULE version = LoadLibraryA("version.dll");
    BOOL(WINAPI * info)(const char *, DWORD, DWORD, void *) = (void *)GetProcAddress(version, "GetFileVersionInfoA");
    BOOL(WINAPI * query)(const void *, const char *, void **, unsigned *) = (void *)GetProcAddress(version, "VerQueryValueA");
    GetModuleFileNameA(msvcp, path, sizeof path);
    int ok = info && query && info(path, 0, sizeof block, block) &&
             query(block, "\\StringFileInfo\\040904b0\\CompanyName", &value, &n);
    printf("dll %s\n", ok ? (const char *)value : "without a company name");
}

static void codecvt_w(void) {
    Fn2 ctor = need("??0" CVTW "QEAA@_K@Z");
    Fn8 in = need("?in@" CVTW "QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_W3AEAPEA_W@Z");
    Fn8 out = need("?out@" CVTW "QEBAHAEAU_Mbstatet@@PEB_W1AEAPEB_WPEAD3AEAPEAD@Z");
    word f[8];
    memset(f, 0, sizeof f);
    ctor(f, 1);
    u64 state = 0;
    const char src[] = "abc";
    const wchar_t wsrc[] = L"abc";
    wchar_t dst[4];
    char narrow[4];
    for (int room = 0; room <= 3; room++) {
        const char *mid1 = NULL;
        wchar_t *mid2 = NULL;
        state = 0;
        int r = (int)in(f, P(&state), P(src), P(src + 3), P(&mid1), P(dst), P(dst + room), P(&mid2));
        printf("cvt.in.room-%d result %d read %d wrote %d\n", room, r, (int)(mid1 - src), (int)(mid2 - dst));
        const wchar_t *wmid = NULL;
        char *nmid = NULL;
        state = 0;
        r = (int)out(f, P(&state), P(wsrc), P(wsrc + 3), P(&wmid), P(narrow), P(narrow + room), P(&nmid));
        printf("cvt.out.room-%d result %d read %d wrote %d\n", room, r, (int)(wmid - wsrc), (int)(nmid - narrow));
    }
    char *nmid = NULL;
    state = 0;
    int r = (int)((Fn5)VF((*(word **)f)[8], "int(ptr,ptr,ptr,ptr)"))(f, P(&state), P(narrow), P(narrow + 4), P(&nmid));
    printf("cvt.unshift result %d wrote %d\n", r, (int)(nmid - narrow));
}

static void classic_locale(void) {
    char *imp = *(char **)((char *)(uintptr_t)classic() + AT(8, 4));
    Fn1 index = need("??Bid@locale@std@@QEAA_KXZ");
    static const char *const ids[2][2] = {
        {"ctype", "?id@?$ctype@D@std@@2V0locale@2@A"},
        {"codecvt-w", "?id@?$codecvt@_WDU_Mbstatet@@@std@@2V0locale@2@A"},
    };
    word count = *(word *)(imp + AT(0x18, 0xC));
    void **vec = *(void ***)(imp + AT(0x10, 8));
    printf("classic.facets %d\n", (int)count);
    for (int i = 0; i < 2; i++) {
        word *id = need(ids[i][1]);
        int before = *id != 0;
        word n = (word)index(id);
        printf("classic.%s stamped-at-load %s held %s\n", ids[i][0], before ? "yes" : "no",
               n < count && vec[n] ? "yes" : "no");
    }
    char *n = (char *)(uintptr_t)((Fn1)need("?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z"))(imp);
    printf("locimp.copy references %u same-count %s own-vector %s null-vector %s same-categories %s name %s\n",
           *(unsigned *)(n + AT(8, 4)), *(word *)(n + AT(0x18, 0xC)) == count ? "yes" : "no",
           *(void ***)(n + AT(0x10, 8)) != vec ? "yes" : "no", *(void ***)(n + AT(0x10, 8)) ? "no" : "yes",
           *(int *)(n + AT(0x20, 0x10)) == *(int *)(imp + AT(0x20, 0x10)) ? "yes" : "no",
           *(const char **)(n + AT(0x28, 0x18)) ? *(const char **)(n + AT(0x28, 0x18)) : "null");
}

static void swap(void) {
    Fn1 sb_ctor = need("??0" SB "IEAA@XZ"), rdstate = need("?rdstate@ios_base@std@@QEBAHXZ");
    Fn3 ctor = need("??0" IOS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z");
    Fn2 swap_ = need("?swap@" IOS "IEAAXAEAV12@@Z");
    Fn3 clear = need("?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z");
    word a[AT(13, 14)], b[AT(13, 14)], x[AT(20, 26)], y[AT(20, 26)];
    memset(x, 0, sizeof x);
    memset(y, 0, sizeof y);
    sb_ctor(a);
    sb_ctor(b);
    ctor(x, P(a), 1);
    ctor(y, P(b), 1);
    char *xi = (char *)x + (*(int **)x)[1], *yi = (char *)y + (*(int **)y)[1];
    clear(yi, 1, 0);
    ((long long *)x)[1] = 5;
    ((long long *)y)[1] = 9;
    swap_(x, P(y));
    printf("swap.count %d %d (5 9 before)\n", (int)((long long *)x)[1], (int)((long long *)y)[1]);
    printf("swap.state %d %d (0 1 before)\n", (int)rdstate(xi), (int)rdstate(yi));
    printf("swap.rdbuf %s\n", *(word *)(xi + AT(0x48, 0x38)) == (word)a ? "kept" : "exchanged");
}

static void time_put(void) {
    Fn1 sb_ctor = need("??0" SB "IEAA@XZ");
    Fn3 setp = need("?setp@" SB "IEAAXPEAD0@Z"), ctor = need("??0" IOS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z");
    Fn2 getcat = need("?_Getcat@" TP "SA_KPEAPEBVfacet@locale@2@PEBV42@@Z");
    Fn8 put = need("?put@" TP "QEBA?AV?$ostreambuf_iterator@DU?$char_traits@D@std@@@2@V32@AEAVios_base@2@DPEBUtm@@DD@Z");
    word sb[AT(13, 14)], s[AT(20, 26)];
    char out[32] = {0};
    memset(s, 0, sizeof s);
    sb_ctor(sb);
    setp(sb, P(out), P(out + 31));
    ctor(s, P(sb), 1);
    void *f = NULL;
    getcat(&f, P(classic()));
    struct {
        unsigned char failed;
        void *sb;
    } it = {1, sb}, ret = {0, NULL};
    int tm[9] = {7, 5, 9, 14, 11, 126, 1, 347, 0};
    put(f, P(&ret), P(&it), P((char *)s + (*(int **)s)[1]), ' ', P(tm), 'Y', 0);
    printf("tp.failed-iterator wrote \"%s\" returned failed %d\n", out, ret.failed);
}

static void mbrtowc_split(void) {
    struct {
        unsigned page, mbcurmax;
        int isclocale;
        unsigned char lead[32];
    } cvt = {65001, 4, 0, {0}};
    int (*mbr)(wchar_t *, const char *, size_t, void *, const void *) = need("_Mbrtowc");
    static const char two[] = "\xC3\xA9", three[] = "\xE2\x82\xAC";
    u64 state = 0;
    wchar_t w = 0x55;
    int r1 = mbr(&w, two, 1, &state, &cvt);
    int kept = state != 0;
    int r2 = mbr(&w, two + 1, 1, &state, &cvt);
    printf("mbr.two-bytes %d state %s then %d char %x\n", r1, kept ? "kept" : "clear", r2, (unsigned)w);
    state = 0;
    w = 0x55;
    r1 = mbr(&w, three, 2, &state, &cvt);
    kept = state != 0;
    r2 = mbr(&w, three + 2, 1, &state, &cvt);
    printf("mbr.three-bytes %d state %s then %d char %x\n", r1, kept ? "kept" : "clear", r2, (unsigned)w);
    state = 0;
    w = 0x55;
    r1 = mbr(&w, two, 2, &state, &cvt);
    printf("mbr.whole %d char %x\n", r1, (unsigned)w);
}

static int calls, deletes, deleted_heap;
static void MEMBER fn_unused(void *self) {
    (void)self;
    printf("ctx.unexpected-slot\n");
}
static void MEMBER fn_call(void *self) {
    (void)self;
    calls++;
}
static void MEMBER fn_delete(void *self, unsigned char heap) {
    (void)self;
    deletes++;
    deleted_heap = heap;
}

static void call_in_context(void) {
    static void *const vtable[6] = {(void *)fn_unused, (void *)fn_unused, (void *)fn_call,
                                     (void *)fn_unused, (void *)fn_delete, (void *)fn_unused};
    Fn3 call = need("?_CallInContext@_ContextCallback@details@Concurrency@@QEBAXV?$function@$$A6AXXZ@std@@_N@Z");
    struct {
        word storage[AT(7, 9)];
        void *impl;
    } f;
    word ctx[2] = {0, 0};
    memset(&f, 0, sizeof f);
    f.storage[0] = (word)vtable;
    f.impl = &f;
    call(ctx, P(&f), 1);
    printf("ctx.local calls %d deletes %d heap %d\n", calls, deletes, deleted_heap);
    void *const *heap = vtable;
    f.impl = &heap;
    call(ctx, P(&f), 0);
    printf("ctx.heap calls %d deletes %d heap %d\n", calls, deletes, deleted_heap);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    msvcp = LoadLibraryA("msvcp140.dll");
    if (!msvcp) {
        printf("no msvcp140.dll\n");
        return 2;
    }
    whose_dll();
    classic = (Fn0)need("?classic@locale@std@@SAAEBV12@XZ");
    codecvt_w();
    classic_locale();
    swap();
    time_put();
    mbrtowc_split();
    call_in_context();
    printf("bad pops %d\n", msvcp_bad_pops);
    return 0;
}
