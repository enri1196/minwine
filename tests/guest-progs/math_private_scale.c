// level: crt
// cflags: -fms-extensions -fno-builtin
// D156 typed DLL/state replay; independent Fraction acceptance is host-only.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>
#include <excpt.h>
typedef short (__cdecl *Scale)(void *,int);
typedef short (__cdecl *Unscale)(void *,void *);
typedef short (__cdecl *Integer)(void *,short);
typedef double (__cdecl *Scale64)(double,int);
typedef float (__cdecl *Scale32)(float,int);
typedef double (__cdecl *Unscale64)(double,int *);
typedef struct { const char *name;unsigned single,scale,os;FARPROC function; } Exposure;
static int *app_error,*os_error,*legacy_error;
static unsigned long *app_dos;
static int (__cdecl *get_os_dos)(unsigned long *),(__cdecl *set_os_dos)(unsigned long);
static Scale64 scale64;static Scale32 scale32;
static Unscale64 unscale64;
static unsigned short original_cw,original_sw;
static uint64_t count;
static unsigned short cw87(void) { unsigned short v;__asm__ volatile("fnstcw %0":"=m"(v));return v; }
static unsigned short sw87(void) { unsigned short v;__asm__ volatile("fnstsw %0":"=m"(v));return v; }
static uint64_t next(uint64_t *state) {
    uint64_t z=(*state+=UINT64_C(0x9e3779b97f4a7c15));
    z=(z^(z>>30))*UINT64_C(0xbf58476d1ce4e5b9);
    z=(z^(z>>27))*UINT64_C(0x94d049bb133111eb);
    return z^(z>>31);
}
static short classify(uint64_t bits,unsigned single) {
    unsigned fraction=single?23:52,exponent_bits=single?8:11;
    unsigned exponent=(unsigned)(bits>>fraction)&((1u<<exponent_bits)-1);
    uint64_t trailing=bits&((UINT64_C(1)<<fraction)-1);
    return exponent==((1u<<exponent_bits)-1)?(trailing?2:1):!exponent?(trailing?-2:0):-1;
}
static int failure(Exposure *e,const char *why,uint64_t bits,int exponent,uint64_t got,uint64_t expected) {
    _mm_setcsr(0x1f80);
    printf("math_private_scale %s %s input=%016llx exponent=%d got=%016llx expected=%016llx\n",
           e->name,why,(unsigned long long)bits,exponent,(unsigned long long)got,(unsigned long long)expected);
    return 1;
}
static int check(Exposure *e,uint64_t bits,int exponent,unsigned raw) {
    unsigned width=e->single?4:8;
    uint64_t sign=UINT64_C(1)<<(e->single?31:63),infinity=e->single?UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
    uint64_t magnitude=bits&(sign-1),expected;
    int expected_exponent=0x5b6e,expected_error=71;
    unsigned expected_raw=raw;
    *app_error=71;_mm_setcsr(raw);
    if(e->scale==2) {
        // Independent encoded-bit model of the D158 candidate interpretation.
        // Host Fraction acceptance separately checks the actual rational value.
        unsigned fraction=e->single?23:52,bias=e->single?127:1023;
        unsigned field=(unsigned)(magnitude>>fraction);
        int cut=(int)(short)exponent-(int)(field?field:1)+(int)bias+(int)fraction;
        if(magnitude>=infinity||magnitude==0||cut<=0)expected=bits;
        else if(cut>(int)fraction)expected=bits&sign;
        else expected=bits&~((UINT64_C(1)<<cut)-1);
    } else if(!e->scale&&(magnitude==0||magnitude>=infinity)) {
        // Explicit D156 project policy for unspecified secondary outputs.
        expected=bits;
    } else if(e->single) {
        union { uint32_t u;float f; } input={.u=(uint32_t)bits},output;
        if(e->scale)output.f=scale32(input.f,exponent);
        else {
            // Integer model of frexpf: independent of DAZ/FTZ, unlike a double round trip.
            uint32_t u=input.u,field=(u>>23)&0xff,fraction=u&0x7fffff;
            if(field) { expected_exponent=(int)field-126;output.u=(u&0x80000000u)|(126u<<23)|fraction; }
            else {
                int top=31-__builtin_clz(fraction);
                expected_exponent=top-148;
                output.u=(u&0x80000000u)|(126u<<23)|((fraction<<(23-top))&0x7fffffu);
            }
        }
        expected=output.u;expected_raw=_mm_getcsr();expected_error=*app_error;
    } else {
        union { uint64_t u;double d; } input={.u=bits},output;
        output.d=e->scale?scale64(input.d,exponent):unscale64(input.d,&expected_exponent);
        expected=output.u;expected_raw=_mm_getcsr();expected_error=*app_error;
    }
    unsigned char value[10],power[4]={0xa5,0x6e,0x5b,0x5a};
    for(unsigned i=0;i<10;++i)value[i]=0x93;
    for(unsigned i=0;i<width;++i)value[i+1]=(unsigned char)(bits>>(8*i));
    *app_error=71;*os_error=74;*legacy_error=73;*app_dos=72;set_os_dos(75);SetLastError(76);_mm_setcsr(raw);
    short answer=e->scale==2?((Integer)(void *)e->function)(value+1,(short)exponent):
        e->scale?((Scale)(void *)e->function)(value+1,exponent):((Unscale)(void *)e->function)(power+1,value+1);
    uint64_t got=0;for(unsigned i=0;i<width;++i)got|=(uint64_t)value[i+1]<<(8*i);
    if(got!=expected)return failure(e,"value mutation/ABI",bits,exponent,got,expected);
    if(answer!=classify(expected,e->single))return failure(e,"class return",bits,exponent,answer,classify(expected,e->single));
    if(!e->scale&&(int16_t)((unsigned)power[1]|((unsigned)power[2]<<8))!=expected_exponent)
        return failure(e,"short exponent",bits,exponent,(unsigned)power[1]|((unsigned)power[2]<<8),expected_exponent);
    for(unsigned i=0;i<10;++i)if((i==0||i>width)&&value[i]!=0x93)return failure(e,"value canary",bits,exponent,value[i],0x93);
    if(power[0]!=0xa5||power[3]!=0x5a)return failure(e,"exponent canary",bits,exponent,0,1);
    if(_mm_getcsr()!=expected_raw)return failure(e,"FP state",bits,exponent,_mm_getcsr(),expected_raw);
    if(*app_error!=(e->os?71:expected_error))return failure(e,"app errno",bits,exponent,*app_error,e->os?71:expected_error);
    int expected_os=e->os?(expected_error==71?74:expected_error):74;
    if(*os_error!=expected_os)return failure(e,"OS errno",bits,exponent,*os_error,expected_os);
    unsigned long os_dos=0;get_os_dos(&os_dos);
    if(*legacy_error!=73||*app_dos!=72||os_dos!=75||GetLastError()!=76)return failure(e,"state isolation",bits,exponent,0,1);
    if(cw87()!=original_cw||sw87()!=original_sw)return failure(e,"x87 preservation",bits,exponent,cw87(),original_cw);
    ++count;return 0;
}
static int filter(EXCEPTION_POINTERS *p) {
    return p->ExceptionRecord->ExceptionCode==EXCEPTION_ACCESS_VIOLATION?EXCEPTION_EXECUTE_HANDLER:EXCEPTION_CONTINUE_SEARCH;
}
int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");if(!u||!m)return 2;
    int *(__cdecl *app)(void)=(void *)GetProcAddress(u,"_errno"),*(__cdecl *os)(void)=(void *)GetProcAddress(u,"_o__errno");
    int *(__cdecl *legacy)(void)=(void *)GetProcAddress(m,"_errno");
    unsigned long *(__cdecl *dos)(void)=(void *)GetProcAddress(u,"__doserrno");
    get_os_dos=(void *)GetProcAddress(u,"_o__get_doserrno");set_os_dos=(void *)GetProcAddress(u,"_o__set_doserrno");
    if(!app||!os||!legacy||!dos||!get_os_dos||!set_os_dos)return 3;
    app_error=app();os_error=os();legacy_error=legacy();app_dos=dos();
    scale64=(void *)GetProcAddress(u,"scalbn");scale32=(void *)GetProcAddress(u,"scalbnf");
    unscale64=(void *)GetProcAddress(u,"frexp");
    if(!scale64||!scale32||!unscale64)return 4;
    Exposure exposures[]={
        {"_dscale",0,1,0,0},{"_ldscale",0,1,0,0},{"_fdscale",1,1,0,0},
        {"_dunscale",0,0,0,0},{"_ldunscale",0,0,0,0},{"_fdunscale",1,0,0,0},
        {"_o__dscale",0,1,1,0},{"_o__ldscale",0,1,1,0},{"_o__fdscale",1,1,1,0},
        {"_o__dunscale",0,0,1,0},{"_o__ldunscale",0,0,1,0}
        ,{"_d_int",0,2,0,0},{"_ld_int",0,2,0,0},{"_fd_int",1,2,0,0},
        {"_o__d_int",0,2,1,0},{"_o__ld_int",0,2,1,0},{"_o__fd_int",1,2,1,0}
    };
    int exponents[]={INT32_MIN,INT32_MAX,-32768,32767,-4096,-2099,-1075,-1074,-1022,-150,-149,-126,-53,-52,-24,-23,-1,0,1,23,24,52,53,127,128,1023,1024,2099,4096};
    unsigned saved=_mm_getcsr();original_cw=cw87();original_sw=sw87();
    struct __attribute__((aligned(16))) { unsigned char bytes[512]; } fx;__asm__ volatile("fxsave %0":"=m"(fx));
    unsigned supported=*(const unsigned *)(const void *)(fx.bytes+28);if(!supported)supported=0xffbf;
    for(unsigned index=0;index<sizeof(exposures)/sizeof(exposures[0]);++index) {
        Exposure *entry=&exposures[index];entry->function=GetProcAddress(u,entry->name);if(!entry->function)return 5;
        unsigned fraction=entry->single?23:52,bias=entry->single?127:1023;
        uint64_t sign=UINT64_C(1)<<(entry->single?31:63),infinity=((uint64_t)(2*bias+1))<<fraction;
        uint64_t edges[]={0,sign,1,sign|1,(UINT64_C(1)<<fraction)-1,UINT64_C(1)<<fraction,
            ((uint64_t)bias)<<fraction,infinity-1,infinity,infinity|sign,infinity|1,infinity|(UINT64_C(1)<<(fraction-1))|123};
        for(unsigned mode=0;mode<4;++mode) {
            uint64_t raw_rng=entry->single?UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);
            uint64_t strat_rng=UINT64_C(0x424f554e44415259),state_rng=UINT64_C(0x454e565f41424921);
            for(unsigned n=0;n<100000;++n) {
                uint64_t bits=next(&raw_rng)&((sign-1)|sign),random=next(&strat_rng),state=next(&state_rng);
                uint64_t strat=(random&(sign|((UINT64_C(1)<<fraction)-1)))|((uint64_t)(n%(2*bias+2))<<fraction);
                unsigned raw=0x1f80|(mode<<13)|((unsigned)state&63)|(((unsigned)state&0x8040)&supported);
                int exponent=n%4==0?(int)(uint32_t)state:exponents[(n/4)%(sizeof(exponents)/sizeof(exponents[0]))];
                if(entry->scale==2)exponent=(short)exponent;
                if(check(entry,bits,exponent,raw)||check(entry,strat,exponent,raw))return 1;
            }
            for(unsigned e=0;e<sizeof(edges)/sizeof(edges[0]);++e)for(unsigned p=0;p<sizeof(exponents)/sizeof(exponents[0]);++p)
                for(unsigned state=0;state<256;++state) {
                    unsigned raw=0x1f80|(mode<<13)|(state&63)|((((state&64)?0x40:0)|((state&128)?0x8000:0))&supported);
                    if(check(entry,edges[e],exponents[p],raw))return 1;
                }
        }
        _mm_setcsr(0x1f80);unsigned fault=0;
        __try {
            if(entry->scale==2)((Integer)(void *)entry->function)((void *)(uintptr_t)1,0);
            else if(entry->scale)((Scale)(void *)entry->function)((void *)(uintptr_t)1,0);
            else ((Unscale)(void *)entry->function)((void *)(uintptr_t)1,(void *)(uintptr_t)1);
        } __except(filter(GetExceptionInformation())) { fault=1; }
        if(!fault)return failure(entry,"bad value pointer fault",0,0,0,1);
        // Delivering the deliberate fault resets the x87 control word in this runtime
        // (observed 0x37f -> 0x27f); that is exception delivery, not a math export.
        // Re-baseline so each exposure still checks x87 preservation across its own calls.
        original_cw=cw87();original_sw=sw87();
        if(!entry->scale) {
            union { uint64_t u;double d; } value={.u=entry->single?UINT64_C(0x3f800000):UINT64_C(0x3ff0000000000000)};
            fault=0;
            __try { ((Unscale)(void *)entry->function)((void *)(uintptr_t)1,&value); }
            __except(filter(GetExceptionInformation())) { fault=1; }
            if(!fault)return failure(entry,"bad exponent pointer fault",0,0,0,1);
        }
    }
    _mm_setcsr(saved);printf("math_private_scale: ok (%llu calls)\n",(unsigned long long)count);return 0;
}
