// level: crt
// cflags: -fms-extensions -fno-builtin
// D127-D130 dynamic ABI replay. Independent numeric acceptance stays on host.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <float.h>
#include <xmmintrin.h>
#include <excpt.h>
#include "math_common_boundaries.h"
#include "math_elementary_boundaries.h"
#include "math_transcendental_replay.h"
#include "math_integer_replay.h"
_Static_assert(sizeof(long)==4 && sizeof(long long)==8,"Windows integer widths");
typedef union { uint64_t bits;double value; } D;
typedef union { uint32_t bits;float value; } F;
typedef struct { const char *dll,*name;int function,single,kind,arity,width; } Entry;
static const Entry entries[]={
    {"ucrtbase.dll","exp",0,0,0,1,0},
    {"ucrtbase.dll","expf",0,1,0,1,0},
    {"ucrtbase.dll","exp2",1,0,0,1,0},
    {"ucrtbase.dll","exp2f",1,1,0,1,0},
    {"ucrtbase.dll","expm1",2,0,0,1,0},
    {"ucrtbase.dll","expm1f",2,1,0,1,0},
    {"ucrtbase.dll","atan",3,0,0,1,0},
    {"ucrtbase.dll","atanf",3,1,0,1,0},
    {"ucrtbase.dll","atan2",4,0,0,2,0},
    {"ucrtbase.dll","atan2f",4,1,0,2,0},
    {"ucrtbase.dll","asin",5,0,0,1,0},
    {"ucrtbase.dll","asinf",5,1,0,1,0},
    {"ucrtbase.dll","acos",6,0,0,1,0},
    {"ucrtbase.dll","acosf",6,1,0,1,0},
    {"ucrtbase.dll","cbrt",7,0,0,1,0},
    {"ucrtbase.dll","cbrtf",7,1,0,1,0},
    {"ucrtbase.dll","hypot",8,0,0,2,0},
    {"ucrtbase.dll","_hypotf",8,1,0,2,0},
    {"ucrtbase.dll","sinh",9,0,0,1,0},
    {"ucrtbase.dll","sinhf",9,1,0,1,0},
    {"ucrtbase.dll","cosh",10,0,0,1,0},
    {"ucrtbase.dll","coshf",10,1,0,1,0},
    {"ucrtbase.dll","tanh",11,0,0,1,0},
    {"ucrtbase.dll","tanhf",11,1,0,1,0},
    {"ucrtbase.dll","asinh",12,0,0,1,0},
    {"ucrtbase.dll","asinhf",12,1,0,1,0},
    {"ucrtbase.dll","acosh",13,0,0,1,0},
    {"ucrtbase.dll","acoshf",13,1,0,1,0},
    {"ucrtbase.dll","atanh",14,0,0,1,0},
    {"ucrtbase.dll","atanhf",14,1,0,1,0},
    {"ucrtbase.dll","pow",15,0,0,2,0},
    {"ucrtbase.dll","powf",15,1,0,2,0},
    {"ucrtbase.dll","sin",16,0,0,1,0},
    {"ucrtbase.dll","sinf",16,1,0,1,0},
    {"ucrtbase.dll","cos",17,0,0,1,0},
    {"ucrtbase.dll","cosf",17,1,0,1,0},
    {"ucrtbase.dll","tan",18,0,0,1,0},
    {"ucrtbase.dll","tanf",18,1,0,1,0},
    {"ucrtbase.dll","_hypot",8,0,0,2,0},
    {"ntdll.dll","atan",3,0,0,1,0},
    {"ntdll.dll","atan2",4,0,0,2,0},
    {"ntdll.dll","pow",15,0,0,2,0},
    {"ntdll.dll","sin",16,0,0,1,0},
    {"ntdll.dll","cos",17,0,0,1,0},
    {"ntdll.dll","tan",18,0,0,1,0},
    {"msvcrt.dll","asin",5,0,0,1,0},
    {"msvcrt.dll","acos",6,0,0,1,0},
    {"msvcrt.dll","sinh",9,0,0,1,0},
    {"msvcrt.dll","cosh",10,0,0,1,0},
    {"msvcrt.dll","tanh",11,0,0,1,0},
    {"msvcrt.dll","tan",18,0,0,1,0},
    {"ucrtbase.dll","remquo",0,0,1,2,0},
    {"ucrtbase.dll","remquof",0,1,1,2,0},
    {"ucrtbase.dll","ilogb",1,0,2,1,32},
    {"ucrtbase.dll","ilogbf",1,1,2,1,32},
    {"ucrtbase.dll","lrint",2,0,2,1,32},
    {"ucrtbase.dll","lrintf",2,1,2,1,32},
    {"ucrtbase.dll","llrint",3,0,2,1,64},
    {"ucrtbase.dll","llrintf",3,1,2,1,64},
    {"ucrtbase.dll","lround",4,0,2,1,32},
    {"ucrtbase.dll","lroundf",4,1,2,1,32},
    {"ucrtbase.dll","llround",5,0,2,1,64},
    {"ucrtbase.dll","llroundf",5,1,2,1,64},
};
static int failures;
static int *error_u,*error_m;
static unsigned long *dos_u,*dos_m;
static void expect(const char *name,int yes) { if(!yes){printf("FAIL %s\n",name);++failures;} }
static uint64_t random_bits(uint64_t *state) {
    uint64_t x=(*state+=UINT64_C(0x9e3779b97f4a7c15));
    x=(x^(x>>30))*UINT64_C(0xbf58476d1ce4e5b9);x=(x^(x>>27))*UINT64_C(0x94d049bb133111eb);return x^(x>>31);
}
static void mix(uint64_t *hash,uint64_t word) { *hash=(*hash^word)*UINT64_C(0x100000001b3); }
static uint64_t invoke(FARPROC proc,const Entry *e,uint64_t x,uint64_t y,int *quo) {
    if(e->single) {
        F a={.bits=(uint32_t)x},b={.bits=(uint32_t)y},r;
        if(e->kind==2) {
            if(e->width==64)return (uint64_t)((int64_t(*)(float))proc)(a.value);
            return (uint64_t)(int64_t)((int(*)(float))proc)(a.value);
        }
        if(e->kind==1)r.value=((float(*)(float,float,int*))proc)(a.value,b.value,quo);
        else if(e->arity==2)r.value=((float(*)(float,float))proc)(a.value,b.value);
        else r.value=((float(*)(float))proc)(a.value);
        return r.bits;
    }
    D a={.bits=x},b={.bits=y},r;
    if(e->kind==2) {
        if(e->width==64)return (uint64_t)((int64_t(*)(double))proc)(a.value);
        return (uint64_t)(int64_t)((int(*)(double))proc)(a.value);
    }
    if(e->kind==1)r.value=((double(*)(double,double,int*))proc)(a.value,b.value,quo);
    else if(e->arity==2)r.value=((double(*)(double,double))proc)(a.value,b.value);
    else r.value=((double(*)(double))proc)(a.value);
    return r.bits;
}
static void replay_one(FARPROC proc,const Entry *e,uint64_t x,uint64_t y,unsigned mode,unsigned index,uint64_t *hash) {
    unsigned controls=0x1f80|(mode<<13),old=(index&1) ? 4:0;
    struct { unsigned before;int value;unsigned after; } quotient={0x13572468,123,0x89abcdef};
    unsigned short cw,sw,cw_after,sw_after;
    __asm__ volatile("fnstcw %0" : "=m"(cw));__asm__ volatile("fnstsw %0" : "=m"(sw));
    *error_u=71;*error_m=72;*dos_u=73;*dos_m=74;_mm_setcsr(controls|old);
    uint64_t bits=invoke(proc,e,x,y,&quotient.value);unsigned after=_mm_getcsr();
    __asm__ volatile("fnstcw %0" : "=m"(cw_after));__asm__ volatile("fnstsw %0" : "=m"(sw_after));
    mix(hash,bits);mix(hash,after&0x3d);if(e->kind==1)mix(hash,(uint64_t)(int64_t)quotient.value);
    uint64_t sign=UINT64_C(1)<<(e->single ? 31:63),ax=x&(sign-1),ay=y&(sign-1);
    uint64_t infinity=e->single ? UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
    uint64_t one=e->single ? UINT64_C(0x3f800000):UINT64_C(0x3ff0000000000000);
    int any_nan=ax>infinity || (e->arity==2 && ay>infinity),error=0;
    if(e->kind==2) { if(after&1)error=33; }
    else if(e->kind==0 && e->function==0 && ax>=infinity)error=33;
    else if(!any_nan) {
        if(after&1)error=33;
        else if((e->kind==0 && e->function==14 && ax==one) ||
            (e->kind==0 && e->function==15 && !ax && (y&sign) && ay && ay<infinity))error=34;
        else if(after&0x18)error=34;
    }
    int expected_u=71,expected_m=72;
    if(e->dll[0]=='u' && error)expected_u=error;
    if(e->dll[0]=='m' && error)expected_m=error;
    if((after&~0x3f)!=controls || (after&old)!=old || cw!=cw_after || sw!=sw_after ||
       *error_u!=expected_u || *error_m!=expected_m || *dos_u!=73 || *dos_m!=74 ||
       quotient.before!=0x13572468 || quotient.after!=0x89abcdef) {
        printf("FAIL state %s!%s mode=%u x=%llx y=%llx flags=%x errno=%d/%d want=%d/%d\n",e->dll,e->name,mode,(unsigned long long)x,(unsigned long long)y,after,*error_u,*error_m,expected_u,expected_m);++failures;
    }
}
static void replay(const Entry *e) {
    HMODULE dll=LoadLibraryA(e->dll);FARPROC proc=dll ? GetProcAddress(dll,e->name):NULL;
    expect(e->name,proc!=NULL);if(!proc)return;
    unsigned saved=_mm_getcsr();int precision=e->single ? 32:64;
    uint64_t sign=UINT64_C(1)<<(precision-1),infinity=e->single ? UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
    for(unsigned mode=0;mode<4 && !failures;++mode) {
        uint64_t state=e->single ? UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448),hash=UINT64_C(0xcbf29ce484222325);
        unsigned count=0;
        for(unsigned i=0;i<100000 && !failures;++i) {
            uint64_t x=random_bits(&state),y=e->arity==2 ? random_bits(&state):0;
            if(e->single){x&=UINT64_C(0xffffffff);y&=UINT64_C(0xffffffff);}
            replay_one(proc,e,x,y,mode,count++,&hash);
        }
        for(unsigned i=0;i<sizeof(common_boundaries)/sizeof(common_boundaries[0]) && !failures;++i) {
            if(common_boundaries[i].precision!=precision)continue;
            uint64_t x=common_boundaries[i].bits;
            if(e->arity==1)replay_one(proc,e,x,0,mode,count++,&hash);
            else for(unsigned j=0;j<sizeof(common_boundaries)/sizeof(common_boundaries[0]) && !failures;++j) {
                if(common_boundaries[j].precision==precision)replay_one(proc,e,x,common_boundaries[j].bits,mode,count++,&hash);
            }
        }
        if(e->kind==2)for(unsigned width=31;width<=63;width+=32) {
            uint64_t anchor=(uint64_t)((e->single ? 127:1023)+width)<<(e->single ? 23:52);
            for(int delta=-16;delta<=16;++delta)for(unsigned neg=0;neg<2;++neg) {
                replay_one(proc,e,(anchor+delta)|(neg ? sign:0),0,mode,count++,&hash);
            }
        }
        if(e->kind==0)for(unsigned i=0;i<sizeof(elementary_boundaries)/sizeof(elementary_boundaries[0]) && !failures;++i) {
            if(elementary_boundaries[i].precision!=precision)continue;
            uint64_t anchor=elementary_boundaries[i].bits,magnitude=anchor&(sign-1);
            for(int delta=-elementary_boundaries[i].radius;delta<=elementary_boundaries[i].radius && !failures;++delta) {
                if(delta<0 && magnitude<(uint64_t)-delta)continue;
                uint64_t value=magnitude+delta;
                if(elementary_boundaries[i].radius && value>=infinity)continue;
                replay_one(proc,e,value|(anchor&sign),0,mode,count++,&hash);
            }
        }
        unsigned at=e->function*8+e->single*4+mode;
        uint64_t expected=e->kind==0 ? transcendental_replay[at].hash:integer_replay[at].hash;
        unsigned expected_count=e->kind==0 ? transcendental_replay[at].count:integer_replay[at].count;
        if(hash!=expected || count!=expected_count) {
            printf("FAIL fingerprint %s!%s mode=%u got=%llx want=%llx count=%u want=%u\n",e->dll,e->name,mode,(unsigned long long)hash,(unsigned long long)expected,count,expected_count);++failures;
        }
    }
    _mm_setcsr(saved);
}
static int category(uint64_t bits,int single) {
    uint64_t sign=UINT64_C(1)<<(single ? 31:63),magnitude=bits&(sign-1),infinity=single ? UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
    if(magnitude>infinity)return bits&(sign>>(single ? 9:12)) ? _FPCLASS_QNAN:_FPCLASS_SNAN;
    if(magnitude==infinity)return bits&sign ? _FPCLASS_NINF:_FPCLASS_PINF;
    if(!magnitude)return bits&sign ? _FPCLASS_NZ:_FPCLASS_PZ;
    if(magnitude<(single ? UINT64_C(0x00800000):UINT64_C(0x0010000000000000)))return bits&sign ? _FPCLASS_ND:_FPCLASS_PD;
    return bits&sign ? _FPCLASS_NN:_FPCLASS_PN;
}
static void classification_and_nan(HMODULE u) {
    FARPROC classify[2]={GetProcAddress(u,"_fpclass"),GetProcAddress(u,"_fpclassf")};
    FARPROC build[2]={GetProcAddress(u,"nan"),GetProcAddress(u,"nanf")};
    unsigned saved=_mm_getcsr();
    for(unsigned mode=0;mode<4;++mode)for(int single=0;single<2;++single) {
        uint64_t state=single ? UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);
        for(unsigned i=0;i<100000;++i) {
            uint64_t bits=random_bits(&state);if(single)bits&=UINT64_C(0xffffffff);
            unsigned controls=0x1f80|(mode<<13);_mm_setcsr(controls|0x21);*error_u=71;*error_m=72;
            int got;
            if(single){F x={.bits=(uint32_t)bits};got=((int(*)(float))classify[1])(x.value);}
            else {D x={.bits=bits};got=((int(*)(double))classify[0])(x.value);}
            expect("classification code and no effects",got==category(bits,single) && _mm_getcsr()==(controls|0x21) && *error_u==71 && *error_m==72);
            char token[19]="0x0000000000000000";static const char hex[]="0123456789abcdef";
            for(unsigned digit=0;digit<16;++digit)token[2+digit]=hex[(bits>>(60-4*digit))&15];
            uint64_t expected=single ? (UINT64_C(0x7fc00000)|(bits&0x003fffff)):(UINT64_C(0x7ff8000000000000)|(bits&UINT64_C(0x0007ffffffffffff)));
            uint64_t value;
            if(single){F r={.value=((float(*)(const char*))build[1])(token)};value=r.bits;}
            else {D r={.value=((double(*)(const char*))build[0])(token)};value=r.bits;}
            expect("NaN tag policy and no effects",value==expected && _mm_getcsr()==(controls|0x21) && *error_u==71 && *error_m==72);
            if(failures)break;
        }
        for(unsigned i=0;i<sizeof(common_boundaries)/sizeof(common_boundaries[0]) && !failures;++i) {
            if(common_boundaries[i].precision!=(single ? 32:64))continue;
            uint64_t bits=common_boundaries[i].bits;int got;
            _mm_setcsr(0x1f80|(mode<<13)|0x21);
            if(single){F x={.bits=(uint32_t)bits};got=((int(*)(float))classify[1])(x.value);}
            else{D x={.bits=bits};got=((int(*)(double))classify[0])(x.value);}
            expect("classification boundaries",got==category(bits,single));
        }
    }
    _mm_setcsr(saved);
}
typedef struct { int q,r; } Div32;
typedef struct { int64_t q,r; } Div64;
_Static_assert(sizeof(Div32)==8 && sizeof(Div64)==16,"Win64 aggregate return widths");
static void integer_arithmetic(HMODULE u) {
    HMODULE nt=GetModuleHandleA("ntdll.dll");
    const char *abs32[]={"abs","labs"},*abs64[]={"llabs","imaxabs","_abs64"};
    const char *div32[]={"div","ldiv"},*div64[]={"lldiv","imaxdiv"};
    uint64_t state=UINT64_C(0x454e565f41424921);unsigned saved=_mm_getcsr();
    for(unsigned i=0;i<100000 && !failures;++i) {
        int64_t a=(int64_t)random_bits(&state),b=(int64_t)random_bits(&state);
        int x=(int)a,y=(int)b;_mm_setcsr(0x1fa1);*error_u=71;*error_m=72;
        if(x!=INT32_MIN)for(unsigned j=0;j<2;++j) {
            int expected=x<0 ? -x:x;
            expect("UCRT int/long abs",((int(*)(int))GetProcAddress(u,abs32[j]))(x)==expected);
            expect("ntdll int/long abs",((int(*)(int))GetProcAddress(nt,abs32[j]))(x)==expected);
        }
        if(a!=INT64_MIN)for(unsigned j=0;j<3;++j)expect("signed 64-bit abs",((int64_t(*)(int64_t))GetProcAddress(u,abs64[j]))(a)==(a<0 ? -a:a));
        if(y && !(x==INT32_MIN && y==-1))for(unsigned j=0;j<2;++j) {
            Div32 got=((Div32(*)(int,int))GetProcAddress(u,div32[j]))(x,y);
            expect("32-bit aggregate quotient/remainder",got.q==x/y && got.r==x%y);
        }
        if(b && !(a==INT64_MIN && b==-1))for(unsigned j=0;j<2;++j) {
            Div64 got=((Div64(*)(int64_t,int64_t))GetProcAddress(u,div64[j]))(a,b);
            expect("64-bit hidden aggregate return",got.q==a/b && got.r==a%b);
        }
        expect("integer arithmetic preserves FP/CRT state",_mm_getcsr()==0x1fa1 && *error_u==71 && *error_m==72);
    }
    volatile int caught=0;volatile unsigned status=0;Div32(*d32)(int,int)=(void*)GetProcAddress(u,"div");Div64(*d64)(int64_t,int64_t)=(void*)GetProcAddress(u,"lldiv");
    __try { d32(1,0); } __except(EXCEPTION_EXECUTE_HANDLER) {status=GetExceptionCode();caught=status==EXCEPTION_INT_DIVIDE_BY_ZERO;}
    expect("32-bit zero divisor actual SEH",caught);caught=0;
    __try { d32(INT32_MIN,-1); } __except(EXCEPTION_EXECUTE_HANDLER) {status=GetExceptionCode();caught=status==EXCEPTION_INT_OVERFLOW;}
    if(!caught)printf("32-bit overflow status=%08x\n",status);
    expect("32-bit division overflow actual SEH",caught);caught=0;
    __try { d64(INT64_MIN,-1); } __except(EXCEPTION_EXECUTE_HANDLER) {status=GetExceptionCode();caught=status==EXCEPTION_INT_OVERFLOW;}
    if(!caught)printf("64-bit overflow status=%08x\n",status);
    expect("64-bit division overflow actual SEH",caught);
    volatile int *marker=(volatile int*)GetProcAddress(nt,"_fltused");expect("data marker address",marker!=NULL);
    if(marker){int old=*marker;expect("data marker initial value",old==0x9875);*marker=17;expect("data marker writable four bytes",*marker==17);*marker=old;}
    _mm_setcsr(saved);
}
typedef struct { int kind;const char *name;double a,b,result; } Exception;
static int callbacks;
static int handler(Exception *e) {
    ++callbacks;expect("integer callback error/name",e->kind==1 && !strcmp(e->name,"llrint"));
    expect("integer callback original flags",_mm_getcsr()==0x1fa1);expect("integer callback proposed integer result",e->result==0);
    e->result=42.75;return 1;
}
static void callbacks_and_pointers(HMODULE u) {
    unsigned saved=_mm_getcsr();void(*set)(void*)=(void*)GetProcAddress(u,"__setusermatherr");
    int64_t(*integer)(double)=(void*)GetProcAddress(u,"llrint");
    set(handler);_mm_setcsr(0x1fa1);*error_u=71;*error_m=72;
    expect("integer handler return conversion",integer(0x1p63)==42 && callbacks==1 && *error_u==71 && *error_m==72);set(NULL);
    double(*rem)(double,double,int*)=(void*)GetProcAddress(u,"remquo");volatile int caught=0;
    __try { rem(7,3,(int*)(uintptr_t)1); } __except(EXCEPTION_EXECUTE_HANDLER) {caught=GetExceptionCode()==EXCEPTION_ACCESS_VIOLATION;}
    expect("remquo bad output pointer is guest AV",caught);
    _mm_setcsr(saved);
}
int main(int argc,char **argv) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");expect("load owners",u && m);if(!u || !m)return 1;
    error_u=((int*(*)(void))GetProcAddress(u,"_errno"))();error_m=((int*(*)(void))GetProcAddress(m,"_errno"))();
    dos_u=((unsigned long*(*)(void))GetProcAddress(u,"__doserrno"))();dos_m=((unsigned long*(*)(void))GetProcAddress(m,"__doserrno"))();
    if(argc<2 || strcmp(argv[1],"aux-only"))for(unsigned i=0;i<sizeof(entries)/sizeof(entries[0]) && !failures;++i)replay(&entries[i]);
    if(!failures)classification_and_nan(u);
    if(!failures)integer_arithmetic(u);
    if(!failures)callbacks_and_pointers(u);
    return failures ? 1:0;
}
