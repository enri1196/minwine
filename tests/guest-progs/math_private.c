// level: crt
// cflags: -fno-builtin
// D153 DLL ABI/state replay; mathematical acceptance is independently MPFR-gated.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>
#include "math_private_boundaries.h"

typedef double (__cdecl *Unary64)(double);
typedef float (__cdecl *Unary32)(float);
typedef double (__cdecl *PrivateLog64)(double,int);
typedef float (__cdecl *PrivateLog32)(float,int);
typedef double (__cdecl *PrivateSin64)(double,unsigned);
typedef float (__cdecl *PrivateSin32)(float,unsigned);
typedef struct { const char *name;unsigned single,logarithm;FARPROC function; } Exposure;
static int *error,*other_error;
static unsigned long *dos_error;
static Unary64 public64[4];
static Unary32 public32[4];
static unsigned short original_cw,original_sw;
static uint64_t count;

static uint64_t next(uint64_t *state) {
    uint64_t z=(*state+=UINT64_C(0x9e3779b97f4a7c15));
    z=(z^(z>>30))*UINT64_C(0xbf58476d1ce4e5b9);
    z=(z^(z>>27))*UINT64_C(0x94d049bb133111eb);
    return z^(z>>31);
}
static unsigned short cw87(void) { unsigned short v;__asm__ volatile("fnstcw %0":"=m"(v));return v; }
static unsigned short sw87(void) { unsigned short v;__asm__ volatile("fnstsw %0":"=m"(v));return v; }
static int fail(Exposure *e,const char *kind,uint64_t input,unsigned selector,uint64_t got,uint64_t expected) {
    _mm_setcsr(0x1f80);
    printf("math_private %s %s input=%016llx selector=%08x got=%016llx expected=%016llx\n",e->name,kind,
           (unsigned long long)input,selector,(unsigned long long)got,(unsigned long long)expected);
    return 1;
}
static int check(Exposure *e,uint64_t bits,unsigned selector,unsigned raw) {
    uint64_t sign=e->single?UINT64_C(0x80000000):UINT64_C(0x8000000000000000);
    uint64_t infinity=e->single?UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
    unsigned negative=!e->logarithm&&(selector&2);
    unsigned rounding=(raw>>13)&3,opposite=rounding;
    if(negative&&(rounding==1||rounding==2))opposite=3-rounding;
    unsigned function=e->logarithm?(selector?1:0):((selector&1)?3:2);
    *error=71;*other_error=73;*dos_error=72;SetLastError(74);
    _mm_setcsr((raw&~0x6000u)|(opposite<<13));
    uint64_t wanted;
    if(e->single) {
        union { uint32_t u;float f; } input={.u=(uint32_t)bits},result;
        result.f=public32[function](input.f);wanted=result.u;
    } else {
        union { uint64_t u;double d; } input={.u=bits},result;
        result.d=public64[function](input.d);wanted=result.u;
    }
    if(negative&&(wanted&(sign-1))<=infinity)wanted^=sign;
    unsigned flags=_mm_getcsr()&63;
    int expected_error=*error;
    // D153 private NaN outcome follows D122 arithmetic propagation; the public
    // log-only Windows adapter has a separate documented errno override.
    if(e->logarithm&&(bits&(sign-1))>infinity)expected_error=71;
    *error=71;*other_error=73;*dos_error=72;SetLastError(74);_mm_setcsr(raw);
    uint64_t got;
    if(e->single) {
        union { uint32_t u;float f; } input={.u=(uint32_t)bits},result;
        if(e->logarithm)result.f=((PrivateLog32)(void *)e->function)(input.f,(int)selector);
        else result.f=((PrivateSin32)(void *)e->function)(input.f,selector);
        got=result.u;
    } else {
        union { uint64_t u;double d; } input={.u=bits},result;
        if(e->logarithm)result.d=((PrivateLog64)(void *)e->function)(input.d,(int)selector);
        else result.d=((PrivateSin64)(void *)e->function)(input.d,selector);
        got=result.u;
    }
    if(got!=wanted)return fail(e,"numeric/ABI",bits,selector,got,wanted);
    if(_mm_getcsr()!=((raw&~63u)|flags))return fail(e,"FP state",bits,selector,_mm_getcsr(),(raw&~63u)|flags);
    if(*error!=expected_error)return fail(e,"candidate errno",bits,selector,*error,expected_error);
    if(*other_error!=73||*dos_error!=72||GetLastError()!=74)return fail(e,"CRT/last-error isolation",bits,selector,0,1);
    if(cw87()!=original_cw||sw87()!=original_sw)return fail(e,"x87 preservation",bits,selector,cw87(),original_cw);
    ++count;return 0;
}
int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");if(!u||!m)return 2;
    int *(__cdecl *get_error)(void)=(void *)GetProcAddress(u,"_errno");
    int *(__cdecl *get_other)(void)=(void *)GetProcAddress(m,"_errno");
    unsigned long *(__cdecl *get_dos)(void)=(void *)GetProcAddress(u,"__doserrno");
    if(!get_error||!get_other||!get_dos)return 3;
    error=get_error();other_error=get_other();dos_error=get_dos();
    const char *names[]={"log","log10","sin","cos"};
    const char *names32[]={"logf","log10f","sinf","cosf"};
    for(unsigned i=0;i<4;++i) {
        public64[i]=(void *)GetProcAddress(u,names[i]);public32[i]=(void *)GetProcAddress(u,names32[i]);
        if(!public64[i]||!public32[i])return 4;
    }
    Exposure exposures[]={ {"_dlog",0,1,0},{"_ldlog",0,1,0},{"_fdlog",1,1,0},
                           {"_dsin",0,0,0},{"_ldsin",0,0,0},{"_fdsin",1,0,0} };
    unsigned saved=_mm_getcsr();original_cw=cw87();original_sw=sw87();
    struct __attribute__((aligned(16))) { unsigned char bytes[512]; } fx;
    __asm__ volatile("fxsave %0":"=m"(fx));
    unsigned supported=*(const unsigned *)(const void *)(fx.bytes+28);if(!supported)supported=0xffbf;
    for(unsigned e=0;e<6;++e) {
        Exposure *entry=&exposures[e];entry->function=GetProcAddress(u,entry->name);if(!entry->function)return 5;
        unsigned fraction=entry->single?23:52,bias=entry->single?127:1023;
        uint64_t sign=UINT64_C(1)<<(entry->single?31:63),mask=sign-1,infinity=((uint64_t)(2*bias+1))<<fraction;
        unsigned selectors_log[]={0,1,0xffffffff,0x80000000},selectors_sin[]={0,1,2,3,0xffffffff,0x80000002};
        unsigned *selectors=entry->logarithm?selectors_log:selectors_sin,selector_count=entry->logarithm?4:6;
        for(unsigned mode=0;mode<4;++mode) {
            uint64_t raw_rng=entry->single?UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);
            uint64_t strat_rng=UINT64_C(0x424f554e44415259),state_rng=UINT64_C(0x454e565f41424921);
            for(unsigned n=0;n<100000;++n) {
                uint64_t random=next(&strat_rng),bits=next(&raw_rng)&(mask|sign);
                uint64_t stratified=(random&(sign|((UINT64_C(1)<<fraction)-1)))|((uint64_t)(n%(2*bias+2))<<fraction);
                unsigned state=(unsigned)next(&state_rng),raw=0x1f80|(mode<<13)|(state&63)|((state&0x8040)&supported);
                unsigned selector=selectors[n%selector_count];
                if(check(entry,bits,selector,raw)||check(entry,stratified,selector,raw))return 1;
                if(entry->logarithm&&check(entry,((bits&mask)%(infinity-1))+1,selector,raw))return 1;
            }
            for(unsigned i=0;i<sizeof(private_boundaries)/sizeof(private_boundaries[0]);++i) {
                if(private_boundaries[i].precision!=(entry->single?32u:64u)||private_boundaries[i].family!=!entry->logarithm)continue;
                uint64_t anchor=private_boundaries[i].bits,absolute=anchor&mask;
                for(int delta=-private_boundaries[i].radius;delta<=private_boundaries[i].radius;++delta) {
                    if(delta<0&&absolute<(uint64_t)-delta)continue;
                    uint64_t shifted=absolute+delta;
                    if(private_boundaries[i].radius&&shifted>=infinity)continue;
                    for(unsigned selector=0;selector<selector_count;++selector)
                        if(check(entry,shifted|(anchor&sign),selectors[selector],0x1fa1|(mode<<13)))return 1;
                }
            }
        }
    }
    _mm_setcsr(saved);printf("math_private: ok (%llu calls)\n",(unsigned long long)count);return 0;
}
