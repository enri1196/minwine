// level: crt
// cflags: -fms-extensions -fno-builtin
// D125: dynamic Win64 ABI, raw-bit replay, error ownership and exact models.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <xmmintrin.h>

typedef union { uint64_t bits; double value; } D;
typedef union { uint32_t bits; float value; } F;
typedef struct { const char *name; int single, kind; } Entry;
enum { SCALE, EXPONENT, SIGN, FINITE, NAN_TEST };
static const Entry entries[] = {
    {"scalbn",0,SCALE},{"scalbnf",1,SCALE},
    {"scalbln",0,SCALE},{"scalblnf",1,SCALE},
    {"_scalb",0,SCALE},{"_scalbf",1,SCALE},
    {"logb",0,EXPONENT},{"logbf",1,EXPONENT},
    {"_logb",0,EXPONENT},{"_logbf",1,EXPONENT},
    {"_chgsign",0,SIGN},{"_chgsignf",1,SIGN},
    {"_finite",0,FINITE},{"_finitef",1,FINITE},
    {"_isnan",0,NAN_TEST},{"_isnanf",1,NAN_TEST}
};
static int failures;
static void expect(const char *name, int yes) { if (!yes) { printf("FAIL %s\n",name); ++failures; } }
static uint64_t random_bits(uint64_t *state) {
    uint64_t x=(*state+=UINT64_C(0x9e3779b97f4a7c15));
    x=(x^(x>>30))*UINT64_C(0xbf58476d1ce4e5b9);
    x=(x^(x>>27))*UINT64_C(0x94d049bb133111eb);
    return x^(x>>31);
}
static uint64_t call(FARPROC proc, const Entry *e, uint64_t bits, int exponent) {
    if (e->single) {
        F x={.bits=(uint32_t)bits}, result;
        if (e->kind>=FINITE) return ((int(*)(float))proc)(x.value)!=0;
        if (e->kind==SCALE) result.value=((float(*)(float,int))proc)(x.value,exponent);
        else result.value=((float(*)(float))proc)(x.value);
        return result.bits;
    }
    D x={.bits=bits}, result;
    if (e->kind>=FINITE) return ((int(*)(double))proc)(x.value)!=0;
    if (e->kind==SCALE) result.value=((double(*)(double,int))proc)(x.value,exponent);
    else result.value=((double(*)(double))proc)(x.value);
    return result.bits;
}
static uint64_t integer_bits(int value, int single) {
    if (single) { F result={.value=(float)value}; return result.bits; }
    D result={.value=(double)value}; return result.bits;
}
static uint64_t exponent_model(uint64_t bits, int single) {
    int fraction=single ? 23:52, bias=single ? 127:1023;
    uint64_t sign=UINT64_C(1)<<(single ? 31:63), magnitude=bits&(sign-1);
    uint64_t infinity=(uint64_t)(2*bias+1)<<fraction;
    if (!magnitude) return sign|infinity;
    if (magnitude==infinity) return infinity;
    if (magnitude>infinity) return bits|(UINT64_C(1)<<(fraction-1));
    int field=(int)(magnitude>>fraction), exponent=field-bias;
    if (!field) {
        exponent=1-bias;
        while (magnitude<(UINT64_C(1)<<fraction)) { magnitude*=2; --exponent; }
    }
    return integer_bits(exponent,single);
}
static void replay(HMODULE dll, const Entry *e) {
    FARPROC proc=GetProcAddress(dll,e->name);
    expect(e->name,proc!=NULL); if (!proc) return;
    int *error=((int*(*)(void))GetProcAddress(dll,"_errno"))();
    unsigned long *dos=((unsigned long*(*)(void))GetProcAddress(dll,"__doserrno"))();
    HMODULE legacy=LoadLibraryA("msvcrt.dll");
    int *legacy_error=((int*(*)(void))GetProcAddress(legacy,"_errno"))();
    const uint64_t anchors64[]={0,1,UINT64_C(0x000fffffffffffff),UINT64_C(0x0010000000000000),UINT64_C(0x001fffffffffffff),UINT64_C(0x3ff0000000000000),UINT64_C(0x7fefffffffffffff),UINT64_C(0x7ff0000000000000),UINT64_C(0x7ff0000000000123),UINT64_C(0x7ff8000000000123)};
    const uint64_t anchors32[]={0,1,0x007fffff,0x00800000,0x00ffffff,0x3f800000,0x7f7fffff,0x7f800000,0x7f800123,0x7fc00123};
    unsigned saved=_mm_getcsr();
    for (unsigned mode=0;mode<4;++mode) {
        uint64_t state=e->single ? UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);
        uint64_t sign=UINT64_C(1)<<(e->single ? 31:63);
        uint64_t infinity=e->single ? 0x7f800000:UINT64_C(0x7ff0000000000000);
        for (unsigned i=0;i<100000+660;++i) {
            uint64_t bits; int n;
            if (i<100000) {
                bits=random_bits(&state); n=e->kind==SCALE ? (int)random_bits(&state):0;
                if (e->single) bits&=UINT64_C(0xffffffff);
            } else {
                unsigned at=i-100000, a=at/66;
                int delta=(int)(at%33)-16;
                uint64_t anchor=e->single ? anchors32[a]:anchors64[a];
                if (delta<0 && anchor<(uint64_t)-delta) continue;
                if (anchor>=infinity && delta) continue;
                bits=anchor+delta;
                if (anchor<infinity && bits>=infinity) continue;
                if ((at/33)&1) bits|=sign;
                static const int powers[]={(-2147483647-1),-2099,-1075,-150,-1,0,1,128,1024,2099,2147483647};
                n=powers[at%11];
            }
            unsigned controls=0x1f80|(mode<<13), old=4;
            if (e->kind>=SIGN) controls|=((i&1) ? 0x8000:0)|((i&2) ? 0x40:0);
            uint64_t magnitude=bits&(sign-1), expected=0;
            unsigned expected_flags=old;
            if (e->kind==SIGN) expected=bits^sign;
            if (e->kind==FINITE) expected=magnitude<infinity;
            if (e->kind==NAN_TEST) expected=magnitude>infinity;
            if (e->kind==EXPONENT) {
                expected=exponent_model(bits,e->single);
                if (!magnitude) expected_flags|=4;
                if (magnitude>infinity && !(bits&(sign>> (e->single ? 9:12)))) expected_flags|=1;
            }
            if (e->kind==SCALE) {
                Entry canonical={"",e->single,SCALE};
                FARPROC base=GetProcAddress(dll,e->single ? "scalbnf":"ldexp");
                expect("scaling replay base",base!=NULL); if (!base) return;
                _mm_setcsr(controls|old);
                expected=call(base,&canonical,bits,n);
                expected_flags=_mm_getcsr()&0x3f;
            }
            _mm_setcsr(controls|old);
            *error=71;*dos=73;*legacy_error=72;
            uint64_t got=call(proc,e,bits,n); unsigned after=_mm_getcsr();
            // Providers may report denormal-operand independently; none of
            // the representation helpers execute arithmetic on an operand.
            unsigned mask=e->kind>=SIGN ? 0x3f:0x3d;
            int expected_error=71;
            if (e->kind==EXPONENT && !magnitude) expected_error=34;
            else if (e->kind==EXPONENT && magnitude>infinity) expected_error=33;
            else if (e->kind==SCALE && (expected_flags&0x18)) expected_error=34;
            if (got!=expected || (after&mask)!=(expected_flags&mask) || (after&~0x3f)!=controls ||
                *error!=expected_error || *dos!=73 || *legacy_error!=72) {
                printf("FAIL %s mode=%u bits=%llx n=%d got=%llx want=%llx flags=%x want=%x\n",e->name,mode,(unsigned long long)bits,n,(unsigned long long)got,(unsigned long long)expected,after,expected_flags);
                ++failures;break;
            }
        }
    }
    _mm_setcsr(saved);
}
typedef struct { int kind; const char *name; double a,b,result; } Exception;
static int callbacks, expected_kind;
static double argument, power;
static int __cdecl handler(Exception *e) {
    ++callbacks; expect("callback kind",e->kind==expected_kind);
    expect("callback name",e->name && e->name[0]);
    expect("callback arguments",e->a==argument && e->b==power);
    expect("scratch flags restored before callback",(_mm_getcsr()&0x3f)==0x20);
    e->result=42;return 1;
}
static void effects(HMODULE dll) {
    int *errno_u=((int*(*)(void))GetProcAddress(dll,"_errno"))();
    unsigned long *dos=((unsigned long*(*)(void))GetProcAddress(dll,"__doserrno"))();
    HMODULE m=LoadLibraryA("msvcrt.dll");
    int *errno_m=((int*(*)(void))GetProcAddress(m,"_errno"))();
    void (*set)(void*)=(void*)GetProcAddress(dll,"__setusermatherr");
    double (*logarithm)(double)=(void*)GetProcAddress(dll,"logb");
    double (*scale)(double,int)=(void*)GetProcAddress(dll,"scalbln");
    unsigned saved=_mm_getcsr();
    set(NULL);*errno_u=71;*errno_m=72;*dos=73;_mm_setcsr(0x1f80);
    D pole={.value=logarithm(-0.0)};
    expect("pole result and errno",pole.bits==UINT64_C(0xfff0000000000000) && *errno_u==34 && (_mm_getcsr()&4));
    D qnan={.bits=UINT64_C(0x7ff8000000000123)};*errno_u=71;_mm_setcsr(0x1f80);
    D quiet={.value=logarithm(qnan.value)};
    expect("quiet NaN domain without invalid",quiet.bits==qnan.bits && *errno_u==33 && !(_mm_getcsr()&1));
    expect("CRT state ownership",*errno_m==72 && *dos==73);
    set(handler);expected_kind=2;argument=0;power=0;*errno_u=71;_mm_setcsr(0x1fa0);
    expect("pole handler override",logarithm(0)==42 && callbacks==1 && *errno_u==71);
    expected_kind=3;argument=1;power=2147483647;_mm_setcsr(0x1fa0);
    expect("Windows long exponent and handler override",scale(1,2147483647)==42 && callbacks==2 && *errno_u==71);
    set(NULL);*errno_u=71;_mm_setcsr(0x1f80);
    expect("successful exponent leaves errno",logarithm(8)==3 && *errno_u==71 && *errno_m==72 && *dos==73);
    _mm_setcsr(saved);
}
int main(void) {
    HMODULE dll=LoadLibraryA("ucrtbase.dll");expect("load UCRT",dll!=NULL);if (!dll) return 1;
    for (unsigned i=0;i<sizeof(entries)/sizeof(entries[0]);++i) replay(dll,&entries[i]);
    effects(dll);
    return failures ? 1:0;
}
