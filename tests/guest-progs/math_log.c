// level: crt
// cflags: -fms-extensions -fno-builtin
// D126 host-core ABI replay; numeric accuracy is a separate host reference gate.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <xmmintrin.h>
#include <excpt.h>
#include "math_log_boundaries.h"
#include "math_log_replay.h"

typedef union { uint64_t bits; double value; } D;
typedef union { uint32_t bits; float value; } F;
typedef struct { const char *dll, *name; int function, single; } Entry;
static const Entry entries[] = {
    {"ucrtbase.dll","log",0,0},{"ucrtbase.dll","logf",0,1},
    {"ucrtbase.dll","log2",1,0},{"ucrtbase.dll","log2f",1,1},
    {"ucrtbase.dll","log10",2,0},{"ucrtbase.dll","log10f",2,1},
    {"ucrtbase.dll","log1p",3,0},{"ucrtbase.dll","log1pf",3,1},
    {"ntdll.dll","log",0,0},{"msvcrt.dll","log10",2,0}
};
static int failures;
static int *error_u, *error_m;
static unsigned long *dos_u, *dos_m;
static void expect(const char *name,int yes) { if (!yes) { printf("FAIL %s\n",name); ++failures; } }
static uint64_t random_bits(uint64_t *state) {
    uint64_t x=(*state+=UINT64_C(0x9e3779b97f4a7c15));
    x=(x^(x>>30))*UINT64_C(0xbf58476d1ce4e5b9);
    x=(x^(x>>27))*UINT64_C(0x94d049bb133111eb);
    return x^(x>>31);
}
static uint64_t call(FARPROC proc,int single,uint64_t bits) {
    if (single) { F x={.bits=(uint32_t)bits}, y; y.value=((float(*)(float))proc)(x.value); return y.bits; }
    D x={.bits=bits},y; y.value=((double(*)(double))proc)(x.value);return y.bits;
}
static void mix(uint64_t *hash,uint64_t word) { *hash=(*hash^word)*UINT64_C(0x100000001b3); }
static void replay_one(FARPROC proc,const Entry *e,uint64_t bits,unsigned mode,unsigned index,uint64_t *hash) {
    unsigned controls=0x1f80|(mode<<13),old=(index&1) ? 4:0;
    unsigned short cw_before,cw_after,sw_before,sw_after;
    __asm__ volatile("fnstcw %0" : "=m"(cw_before));
    __asm__ volatile("fnstsw %0" : "=m"(sw_before));
    *error_u=71;*error_m=72;*dos_u=73;*dos_m=74;
    _mm_setcsr(controls|old);
    uint64_t got=call(proc,e->single,bits);unsigned after=_mm_getcsr();
    __asm__ volatile("fnstcw %0" : "=m"(cw_after));
    __asm__ volatile("fnstsw %0" : "=m"(sw_after));
    mix(hash,got);mix(hash,after&0x3d);
    uint64_t sign=UINT64_C(1)<<(e->single ? 31:63),magnitude=bits&(sign-1);
    int fraction=e->single ? 23:52,bias=e->single ? 127:1023;
    uint64_t one=(uint64_t)bias<<fraction,infinity=(uint64_t)(2*bias+1)<<fraction;
    int error=0;
    // A NaN is no error in ucrtbase, and one in msvcrt (native run 51923981536, D1329).
    if (magnitude>infinity) { if (e->dll[0]=='m') error=33; }
    else if ((e->function!=3 && !magnitude) || (e->function==3 && bits==(one|sign))) error=34;
    else if ((bits&sign) && (e->function!=3 || magnitude>one)) error=33;
    else if ((after&0x10) && !(e->function==3 && magnitude && magnitude<(UINT64_C(1)<<fraction))) error=34;
    int expected_u=71,expected_m=72;
    if (e->dll[0]=='u' && error) expected_u=error;
    if (e->dll[0]=='m' && error) expected_m=error;
    if ((after&~0x3f)!=controls || (after&old)!=old || cw_after!=cw_before || sw_after!=sw_before ||
        *error_u!=expected_u || *error_m!=expected_m || *dos_u!=73 || *dos_m!=74) {
        printf("FAIL %s %s mode=%u bits=%llx errno=%d/%d want=%d/%d flags=%x\n",e->dll,e->name,mode,(unsigned long long)bits,*error_u,*error_m,expected_u,expected_m,after);
        ++failures;
    }
}
static void replay(const Entry *e) {
    HMODULE dll=LoadLibraryA(e->dll);FARPROC proc=dll ? GetProcAddress(dll,e->name):NULL;
    expect(e->name,proc!=NULL);if (!proc) return;
    unsigned saved=_mm_getcsr();
    for (unsigned mode=0;mode<4;++mode) {
        uint64_t state=e->single ? UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);
        uint64_t hash=UINT64_C(0xcbf29ce484222325),sign=UINT64_C(1)<<(e->single ? 31:63);
        uint64_t infinity=e->single ? UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
        unsigned count=0;
        for (unsigned i=0;i<100000;++i) {
            uint64_t bits=random_bits(&state);if(e->single)bits&=UINT64_C(0xffffffff);
            replay_one(proc,e,bits,mode,count++,&hash);
            if(failures)break;
        }
        for (unsigned i=0;i<sizeof(log_boundaries)/sizeof(log_boundaries[0]) && !failures;++i) {
            if(log_boundaries[i].precision!=(e->single ? 32:64))continue;
            uint64_t anchor=log_boundaries[i].bits,magnitude=anchor&(sign-1);
            for(int delta=-log_boundaries[i].radius;delta<=log_boundaries[i].radius;++delta) {
                if(delta<0 && magnitude<(uint64_t)-delta)continue;
                uint64_t value=magnitude+delta;
                if(log_boundaries[i].radius && value>=infinity)continue;
                replay_one(proc,e,value|(anchor&sign),mode,count++,&hash);
                if(failures)break;
            }
        }
        unsigned at=e->function*8+e->single*4+mode;
        if(hash!=log_replay[at].hash || count!=log_replay[at].count) {
            printf("FAIL fingerprint %s %s mode=%u hash=%llx want=%llx count=%u want=%u\n",e->dll,e->name,mode,(unsigned long long)hash,(unsigned long long)log_replay[at].hash,count,log_replay[at].count);++failures;
        }
        if(failures)break;
    }
    _mm_setcsr(saved);
}
typedef struct { int kind;const char *name;double a,b,result; } Exception;
static int calls_u,calls_m;
static int handler_u(Exception *e) {
    ++calls_u;expect("UCRT callback domain",e->kind==1 && e->a==-1 && e->b==0 && !strcmp(e->name,"log"));
    expect("callback original controls/flags",_mm_getcsr()==0x3fa0);e->result=42;return 1;
}
static int handler_m(Exception *e) {
    ++calls_m;expect("msvcrt callback domain",e->kind==1 && e->a==-1 && e->b==0 && !strcmp(e->name,"log10"));
    expect("callback original controls/flags",_mm_getcsr()==0x3fa0);e->result=43;return 1;
}
static void owners(HMODULE u,HMODULE m) {
    void(*set_u)(void*)=(void*)GetProcAddress(u,"__setusermatherr");
    void(*set_m)(void*)=(void*)GetProcAddress(m,"__setusermatherr");
    FARPROC log_u=GetProcAddress(u,"log"),log_m=GetProcAddress(m,"log10");
    FARPROC log_nt=GetProcAddress(GetModuleHandleA("ntdll.dll"),"log");
    D minus_one={.value=-1},result;
    unsigned saved=_mm_getcsr();set_u(handler_u);set_m(handler_m);
    *error_u=71;*error_m=72;_mm_setcsr(0x3fa0);result.bits=call(log_u,0,minus_one.bits);
    expect("UCRT handler owns result",result.value==42 && calls_u==1 && !calls_m && *error_u==71 && *error_m==72);
    _mm_setcsr(0x3fa0);result.bits=call(log_m,0,minus_one.bits);
    expect("msvcrt handler owns result",result.value==43 && calls_u==1 && calls_m==1 && *error_u==71 && *error_m==72);
    _mm_setcsr(0x3fa0);result.bits=call(log_nt,0,minus_one.bits);
    expect("ntdll has no CRT handler or errno",(result.bits&UINT64_C(0x7ff8000000000000))==UINT64_C(0x7ff8000000000000) && calls_u==1 && calls_m==1 && *error_u==71 && *error_m==72);
    set_u(NULL);set_m(NULL);_mm_setcsr(saved);
}
static void modes_and_traps(HMODULE u) {
    FARPROC logarithm=GetProcAddress(u,"log"),plus=GetProcAddress(u,"log1p");
    unsigned saved=_mm_getcsr();
    unsigned char environment[512] __attribute__((aligned(16)));
    unsigned mask;
    __asm__ volatile("fxsave %0" : "=m"(environment));memcpy(&mask,environment+28,4);
    for(unsigned mode=0;mode<4;++mode)for(unsigned ftz=0;ftz<2;++ftz)for(unsigned daz=0;daz<2;++daz) {
        if(daz && !(mask&0x40))continue;
        for(unsigned negative=0;negative<2;++negative) {
            uint64_t sign=negative ? UINT64_C(0x8000000000000000):0;
            unsigned controls=0x1f80|(mode<<13)|(ftz ? 0x8000:0)|(daz ? 0x40:0);
            *error_u=71;*error_m=72;_mm_setcsr(controls|4);
            uint64_t result=call(plus,0,sign|1);unsigned after=_mm_getcsr();
            expect("log1p FTZ/DAZ bits",result==((ftz || daz) ? sign:(sign|1)));
            expect("log1p FTZ/DAZ effects",(after&0x3d)==(daz ? 4:0x34) && (after&~0x3f)==controls);
            expect("log1p FTZ/DAZ errno",*error_u==(!daz && ftz ? 34:71) && *error_m==72);
        }
    }
    volatile int caught=0;
    _mm_setcsr(0x1f00);
    __try { D x={.value=-1};call(logarithm,0,x.bits); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_INVALID_OPERATION; }
    _mm_setcsr(saved);expect("log domain unmasked invalid SEH",caught);
    caught=0;_mm_setcsr(0x1d80);
    __try { call(logarithm,0,0); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_DIVIDE_BY_ZERO; }
    _mm_setcsr(saved);expect("log pole unmasked divide SEH",caught);
}
int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");expect("load CRTs",u && m);if(!u || !m)return 1;
    error_u=((int*(*)(void))GetProcAddress(u,"_errno"))();error_m=((int*(*)(void))GetProcAddress(m,"_errno"))();
    dos_u=((unsigned long*(*)(void))GetProcAddress(u,"__doserrno"))();dos_m=((unsigned long*(*)(void))GetProcAddress(m,"__doserrno"))();
    for(unsigned i=0;i<sizeof(entries)/sizeof(entries[0]) && !failures;++i)replay(&entries[i]);
    if(!failures)owners(u,m);
    if(!failures)modes_and_traps(u);
    return failures ? 1:0;
}
