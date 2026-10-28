// level: crt
// cflags: -fms-extensions -fno-builtin
// D123: dynamic exports, exact bit checks, and per-DLL state (D49).
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <xmmintrin.h>
#include <excpt.h>

typedef union { uint64_t u; double d; } D;
typedef union { uint32_t u; float f; } F;
typedef struct { const char *dll, *name, *base; int single; } Entry;
static const Entry entries[] = {
    {"ucrtbase.dll","_copysign","copysign",0},
    {"ucrtbase.dll","_copysignf","copysign",1},
    {"ucrtbase.dll","_nextafter","nextafter",0},
    {"ucrtbase.dll","_nextafterf","nextafter",1},
    {"ucrtbase.dll","_o__nextafter","nextafter",0},
    {"ucrtbase.dll","_o__nextafterf","nextafter",1},
    {"ucrtbase.dll","_o_ceil","ceil",0},
    {"ucrtbase.dll","_o_ceilf","ceil",1},
    {"ucrtbase.dll","_o_fabs","fabs",0},
    {"ucrtbase.dll","_o_floor","floor",0},
    {"ucrtbase.dll","_o_floorf","floor",1},
    {"ucrtbase.dll","_o_fma","fma",0},
    {"ucrtbase.dll","_o_fmaf","fma",1},
    {"ucrtbase.dll","_o_fmod","fmod",0},
    {"ucrtbase.dll","_o_fmodf","fmod",1},
    {"ucrtbase.dll","_o_frexp","frexp",0},
    {"ucrtbase.dll","_o_ldexp","ldexp",0},
    {"ucrtbase.dll","_o_modf","modf",0},
    {"ucrtbase.dll","_o_modff","modf",1},
    {"ucrtbase.dll","_o_nearbyint","nearbyint",0},
    {"ucrtbase.dll","_o_nearbyintf","nearbyint",1},
    {"ucrtbase.dll","_o_nextafter","nextafter",0},
    {"ucrtbase.dll","_o_nextafterf","nextafter",1},
    {"ucrtbase.dll","_o_remainder","remainder",0},
    {"ucrtbase.dll","_o_remainderf","remainder",1},
    {"ucrtbase.dll","_o_rint","rint",0},
    {"ucrtbase.dll","_o_rintf","rint",1},
    {"ucrtbase.dll","_o_round","round",0},
    {"ucrtbase.dll","_o_roundf","round",1},
    {"ucrtbase.dll","_o_sqrt","sqrt",0},
    {"ucrtbase.dll","_o_sqrtf","sqrt",1},
    {"ucrtbase.dll","ceil","ceil",0},
    {"ucrtbase.dll","ceilf","ceil",1},
    {"ucrtbase.dll","copysign","copysign",0},
    {"ucrtbase.dll","copysignf","copysign",1},
    {"ucrtbase.dll","fabs","fabs",0},
    {"ucrtbase.dll","fdim","fdim",0},
    {"ucrtbase.dll","fdimf","fdim",1},
    {"ucrtbase.dll","floor","floor",0},
    {"ucrtbase.dll","floorf","floor",1},
    {"ucrtbase.dll","fma","fma",0},
    {"ucrtbase.dll","fmaf","fma",1},
    {"ucrtbase.dll","fmax","fmax",0},
    {"ucrtbase.dll","fmaxf","fmax",1},
    {"ucrtbase.dll","fmin","fmin",0},
    {"ucrtbase.dll","fminf","fmin",1},
    {"ucrtbase.dll","fmod","fmod",0},
    {"ucrtbase.dll","fmodf","fmod",1},
    {"ucrtbase.dll","frexp","frexp",0},
    {"ucrtbase.dll","ldexp","ldexp",0},
    {"ucrtbase.dll","modf","modf",0},
    {"ucrtbase.dll","modff","modf",1},
    {"ucrtbase.dll","nearbyint","nearbyint",0},
    {"ucrtbase.dll","nearbyintf","nearbyint",1},
    {"ucrtbase.dll","nextafter","nextafter",0},
    {"ucrtbase.dll","nextafterf","nextafter",1},
    {"ucrtbase.dll","remainder","remainder",0},
    {"ucrtbase.dll","remainderf","remainder",1},
    {"ucrtbase.dll","rint","rint",0},
    {"ucrtbase.dll","rintf","rint",1},
    {"ucrtbase.dll","round","round",0},
    {"ucrtbase.dll","roundf","round",1},
    {"ucrtbase.dll","sqrt","sqrt",0},
    {"ucrtbase.dll","sqrtf","sqrt",1},
    {"ucrtbase.dll","trunc","trunc",0},
    {"ucrtbase.dll","truncf","trunc",1},
    {"ntdll.dll","ceil","ceil",0},
    {"ntdll.dll","fabs","fabs",0},
    {"ntdll.dll","floor","floor",0},
    {"ntdll.dll","sqrt","sqrt",0},
    {"msvcrt.dll","frexp","frexp",0},
    {"msvcrt.dll","ldexp","ldexp",0},
};
static int failures;
static void expect(const char *s, int yes) { if (!yes) { printf("FAIL %s\n", s); ++failures; } }
static uint64_t encoded(double x, int single) { if (single) { F v = {.f=(float)x}; return v.u; } D v={.d=x}; return v.u; }
static uint64_t signbit_of(int single) { return single ? UINT64_C(0x80000000) : UINT64_C(0x8000000000000000); }

static uint64_t invoke(FARPROC proc, const Entry *e, uint64_t x, uint64_t y, uint64_t z, int n, uint64_t *part, int *exponent) {
    if (e->single) {
        F a={.u=(uint32_t)x}, b={.u=(uint32_t)y}, c={.u=(uint32_t)z}, out, whole;
        if (!strcmp(e->base,"frexp")) out.f=((float(*)(float,int*))proc)(a.f,exponent);
        else if (!strcmp(e->base,"modf")) { out.f=((float(*)(float,float*))proc)(a.f,&whole.f); *part=whole.u; }
        else if (!strcmp(e->base,"ldexp")) out.f=((float(*)(float,int))proc)(a.f,n);
        else if (!strcmp(e->base,"fma")) out.f=((float(*)(float,float,float))proc)(a.f,b.f,c.f);
        else if (!strcmp(e->base,"fmod") || !strcmp(e->base,"remainder") || !strcmp(e->base,"fmin") || !strcmp(e->base,"fmax") || !strcmp(e->base,"fdim") || !strcmp(e->base,"copysign") || !strcmp(e->base,"nextafter")) out.f=((float(*)(float,float))proc)(a.f,b.f);
        else out.f=((float(*)(float))proc)(a.f);
        return out.u;
    }
    D a={.u=x}, b={.u=y}, c={.u=z}, out, whole;
    if (!strcmp(e->base,"frexp")) out.d=((double(*)(double,int*))proc)(a.d,exponent);
    else if (!strcmp(e->base,"modf")) { out.d=((double(*)(double,double*))proc)(a.d,&whole.d); *part=whole.u; }
    else if (!strcmp(e->base,"ldexp")) out.d=((double(*)(double,int))proc)(a.d,n);
    else if (!strcmp(e->base,"fma")) out.d=((double(*)(double,double,double))proc)(a.d,b.d,c.d);
    else if (!strcmp(e->base,"fmod") || !strcmp(e->base,"remainder") || !strcmp(e->base,"fmin") || !strcmp(e->base,"fmax") || !strcmp(e->base,"fdim") || !strcmp(e->base,"copysign") || !strcmp(e->base,"nextafter")) out.d=((double(*)(double,double))proc)(a.d,b.d);
    else out.d=((double(*)(double))proc)(a.d);
    return out.u;
}

static void boundaries(const Entry *e, HMODULE dll, FARPROC proc, unsigned controls) {
    char canonical[32]; strcpy(canonical,e->base); if (e->single) strcat(canonical,"f");
    FARPROC base=GetProcAddress(dll,canonical); expect("canonical boundary entry",base!=NULL); if (!base) return;
    const uint64_t doubles[]={0,1,UINT64_C(0x000fffffffffffff),UINT64_C(0x0010000000000000),UINT64_C(0x001fffffffffffff),UINT64_C(0x3fe0000000000000),UINT64_C(0x3ff0000000000000),UINT64_C(0x3ff8000000000000),UINT64_C(0x4000000000000000),UINT64_C(0x4014000000000000),UINT64_C(0x401c000000000000),UINT64_C(0x4330000000000000),UINT64_C(0x4340000000000000),UINT64_C(0x7fefffffffffffff),UINT64_C(0x7ff0000000000000),UINT64_C(0x7ff0000000000123),UINT64_C(0x7ff8000000000123)};
    const uint64_t singles[]={0,1,0x007fffff,0x00800000,0x00ffffff,0x3f000000,0x3f800000,0x3fc00000,0x40000000,0x40a00000,0x40e00000,0x4b000000,0x4b800000,0x7f7fffff,0x7f800000,0x7f800123,0x7fc00123};
    const uint64_t *values=e->single ? singles:doubles;
    for (int i=0;i<17;++i) for (int neg=0;neg<2;++neg) for (int delta=-16;delta<=16;++delta) {
        uint64_t anchor=values[i], infinity=e->single ? 0x7f800000:UINT64_C(0x7ff0000000000000);
        if ((anchor>=infinity && delta) || (delta<0 && anchor<(uint64_t)-delta)) continue;
        uint64_t a=anchor+delta; if (anchor<infinity && a>=infinity) continue;
        uint64_t x=a | (neg ? signbit_of(e->single):0);
        for (int j=0;j<17;++j) {
            uint64_t y=values[j], z=x^signbit_of(e->single), p1=0,p2=0;
            int n1=0,n2=0, n=(j-8)*128;
            _mm_setcsr(controls); uint64_t expected=invoke(base,e,x,y,z,n,&p1,&n1); unsigned effects=_mm_getcsr()&0x3f;
            _mm_setcsr(controls|4); uint64_t got=invoke(proc,e,x,y,z,n,&p2,&n2); unsigned after=_mm_getcsr();
            if (got!=expected || p1!=p2 || n1!=n2 || (after&0x3f)!=(effects|4) || (after&~0x3f)!=controls) {
                printf("FAIL boundary %s!%s i=%d delta=%d j=%d\n",e->dll,e->name,i,delta,j);++failures;return;
            }
        }
    }
    _mm_setcsr(controls);
}

static void replay(const Entry *e) {
    HMODULE dll=LoadLibraryA(e->dll);
    FARPROC p=dll ? GetProcAddress(dll,e->name) : NULL;
    if (!p) { expect(e->name,0); return; }
    unsigned saved=_mm_getcsr();
    for (int mode=0; mode<4; ++mode) {
        unsigned controls=0x1f80u | ((unsigned)mode<<13);
        _mm_setcsr(controls);
        for (int i=0; i<100000; ++i) {
            int q=i-50000, rem=q%4, n=0, exponent=0, expected_exponent=0;
            double x=q*0.25, y=0.5, z=1.0, want=0;
            uint64_t expected_part=0, part=0;
            int direct=0;
            uint64_t expected=0;
            if (!strcmp(e->base,"sqrt")) { int k=i%4096+1; x=(double)k*k; want=k; }
            else if (!strcmp(e->base,"floor") || !strcmp(e->base,"ceil") || !strcmp(e->base,"trunc") || !strcmp(e->base,"round") || !strcmp(e->base,"rint") || !strcmp(e->base,"nearbyint")) {
                int r=q/4, magnitude=rem<0 ? -rem : rem;
                int direction=mode;
                if (!strcmp(e->base,"floor")) direction=1;
                if (!strcmp(e->base,"ceil")) direction=2;
                if (!strcmp(e->base,"trunc")) direction=3;
                if (!strcmp(e->base,"round")) { if (magnitude>=2) r+=q<0 ? -1:1; }
                else if ((direction==1 && rem<0) || (direction==2 && rem>0) || (direction==0 && (magnitude>2 || (magnitude==2 && (r&1))))) r+=q<0 ? -1:1;
                want=r;
                if (r==0 && q<0) { expected=signbit_of(e->single); direct=1; }
            } else if (!strcmp(e->base,"fmod") || !strcmp(e->base,"remainder")) {
                y=2; int r=q%8;
                if (!strcmp(e->base,"remainder")) { int a=r<0 ? -r:r; if (a>4 || (a==4 && ((q/8)&1))) r-=q<0 ? -8:8; }
                want=r*0.25;
                if (!r && q<0) { expected=signbit_of(e->single); direct=1; }
            } else if (!strcmp(e->base,"frexp")) {
                n=i%128-64; x=1.5; D v={.u=((uint64_t)(1023+n)<<52) | UINT64_C(0x8000000000000)}; x=v.d;
                want=0.75; expected_exponent=n+1;
            } else if (!strcmp(e->base,"ldexp")) {
                x=1.5; n=i%128-64; D v={.u=((uint64_t)(1023+n)<<52) | UINT64_C(0x8000000000000)}; want=v.d;
            } else if (!strcmp(e->base,"modf")) {
                want=rem*0.25; expected_part=encoded(q/4,e->single);
                if (!rem && q<0) { expected=signbit_of(e->single); direct=1; }
                if (q<0 && q/4==0) expected_part=signbit_of(e->single);
            } else if (!strcmp(e->base,"fmin")) want=q<2 ? x:y;
            else if (!strcmp(e->base,"fmax")) want=q>2 ? x:y;
            else if (!strcmp(e->base,"fdim")) want=q>2 ? (q-2)*0.25:0;
            else if (!strcmp(e->base,"copysign")) { y=-1; want=q<0 ? x:-x; if (!q) { expected=signbit_of(e->single); direct=1; } }
            else if (!strcmp(e->base,"nextafter")) { x=1.0+(i%1024)/1024.0; y=(i&1) ? 2.0:0.0; expected=encoded(x,e->single)+((i&1) ? 1:UINT64_MAX); direct=1; }
            else if (!strcmp(e->base,"fabs")) want=q<0 ? -x:x;
            else if (!strcmp(e->base,"fma")) { x=i+1; y=2; z=1; want=2*(i+1)+1; }
            else { expect("missing replay descriptor",0); break; }
            uint64_t result=invoke(p,e,encoded(x,e->single),encoded(y,e->single),encoded(z,e->single),n,&part,&exponent);
            uint64_t target=direct ? expected:encoded(want,e->single);
            if (result!=target || (!strcmp(e->base,"modf") && part!=expected_part) || (!strcmp(e->base,"frexp") && exponent!=expected_exponent)) {
                printf("FAIL %s!%s mode=%d input=%d got=%llx want=%llx\n",e->dll,e->name,mode,i,(unsigned long long)result,(unsigned long long)target); ++failures; break;
            }
            if ((_mm_getcsr() & ~0x3fu)!=controls) { expect("caller controls preserved",0); break; }
        }
        boundaries(e,dll,p,controls);
    }
    _mm_setcsr(saved);
}

typedef struct { int type; const char *name; double a,b,result; } MathError;
static int callbacks;
static int __cdecl handled(MathError *e) { ++callbacks; expect("matherr kind",e->type==1 || e->type==3); expect("matherr name",e->name && e->name[0]); if (e->type==3) expect("matherr ldexp arguments",e->a==1 && e->b==2000); else expect("matherr sqrt argument",e->a==-4 || e->a==-1); e->result=42; return 1; }
static int __cdecl unhandled(MathError *e) { ++callbacks; (void)e; return 0; }
static int __cdecl float_handler(MathError *e) {
    expect("callback has no intermediate FP flags",(_mm_getcsr()&0x3f)==0);
    if (e->name[0]=='f') { D argument={.d=e->a};expect("callback preserves original float subnormal",argument.u==UINT64_C(0x36a0000000000000)); }
    D halfway={.u=UINT64_C(0x3ff0000010000000)};e->result=halfway.d;return 1;
}
static void __cdecl invalid(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) { (void)a;(void)b;(void)c;(void)d;(void)e; ++callbacks; }

static void effects(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"), m=LoadLibraryA("msvcrt.dll"), nt=GetModuleHandleA("ntdll.dll");
    int *ue=((int*(*)(void))GetProcAddress(u,"_errno"))(), *me=((int*(*)(void))GetProcAddress(m,"_errno"))();
    unsigned long *dos=((unsigned long*(*)(void))GetProcAddress(u,"__doserrno"))();
    double(*sq)(double)=(void*)GetProcAddress(u,"sqrt");
    double(*nearby_op)(double)=(void*)GetProcAddress(u,"nearbyint");
    double(*ri)(double)=(void*)GetProcAddress(u,"rint");
    double(*step)(double,double)=(void*)GetProcAddress(u,"nextafter");
    double(*minimum)(double,double)=(void*)GetProcAddress(u,"fmin");
    double(*scale)(double,int)=(void*)GetProcAddress(m,"ldexp");
    void(*setu)(void*)=(void*)GetProcAddress(u,"__setusermatherr");
    void(*setm)(void*)=(void*)GetProcAddress(m,"__setusermatherr");
    unsigned saved=_mm_getcsr();
    *ue=71;*me=72;*dos=73;callbacks=0;setu(handled);setm(NULL);
    _mm_setcsr(0x1f80); expect("handler replaces sqrt result",sq(-4)==42); expect("handler owns UCRT state",callbacks==1 && *ue==71 && *me==72 && *dos==73);
    expect("handler sees original controls",(_mm_getcsr() & ~0x3fu)==0x1f80);
    setu(unhandled); D bad={.d=sq(-1)}; expect("unhandled domain",(bad.u & UINT64_C(0x7ff8000000000000))==UINT64_C(0x7ff8000000000000) && *ue==33 && callbacks==2);
    setu(NULL);setm(handled);*me=72;expect("msvcrt handler independent",scale(1.0,2000)==42 && callbacks==3 && *me==72);setm(NULL);
    uint64_t state=UINT64_C(0x454e565f41424921);
    for (int i=0;i<100000;++i) {
        state+=UINT64_C(0x9e3779b97f4a7c15);uint64_t random=state;
        random=(random^(random>>30))*UINT64_C(0xbf58476d1ce4e5b9);
        random=(random^(random>>27))*UINT64_C(0x94d049bb133111eb);random^=random>>31;
        int use_u=(int)(random&1), before=callbacks;
        setu(use_u ? handled:NULL);setm(use_u ? NULL:handled);*ue=71;*me=72;
        D a={.d=sq(-1)},b={.d=scale(1,2000)};
        if ((use_u && a.d!=42) || (!use_u && b.d!=42) || callbacks!=before+1 || *ue!=(use_u ? 71:33) || *me!=(use_u ? 34:72) || *dos!=73) { expect("seeded handler isolation",0);break; }
    }
    setu(NULL);setm(NULL);
    setu(float_handler);
    for (unsigned mode=0;mode<4;++mode) {
        unsigned controls=0x1f80|(mode<<13);F small={.u=1},value;*ue=71;
        _mm_setcsr(controls);value.f=((float(*)(float,float))GetProcAddress(u,"fmodf"))(small.f,0);
        expect("float callback controlled rounding",value.u==(mode==2 ? 0x3f800001u:0x3f800000u));
        expect("float callback effect publication",(_mm_getcsr()&0x3f)==0x21 && *ue==71);
    }
    setu(NULL);_mm_setcsr(0x1f80);
    *ue=81; *me=82; ((double(*)(double))GetProcAddress(nt,"sqrt"))(-1); expect("ntdll has no CRT errno",*ue==81 && *me==82);
    _mm_setcsr(0x1f80); expect("nearbyint nearest",nearby_op(1.5)==2 && !(_mm_getcsr() & 0x20));
    _mm_setcsr(0x1f84); expect("nearbyint old flags",nearby_op(1.5)==2 && (_mm_getcsr() & 0x3f)==4);
    _mm_setcsr(0x1f80); expect("rint adds inexact",ri(1.5)==2 && (_mm_getcsr() & 0x20));
    D tiny={.u=1}, negative_zero={.u=UINT64_C(0x8000000000000000)}, snan={.u=UINT64_C(0x7ff0000000000123)};
    _mm_setcsr(0x1f80); D stepped={.d=step(0,tiny.d)}; expect("nextafter underflow",stepped.u==1 && (_mm_getcsr()&0x30)==0x30);
    _mm_setcsr(0x1f80); D selected={.d=minimum(0,negative_zero.d)};expect("minimum signed zero",selected.u==negative_zero.u);
    _mm_setcsr(0x1f80);expect("minimum signaling NaN no effects",minimum(snan.d,1)==1 && !(_mm_getcsr()&0x3f));
    void*(*setinvalid)(void*)=(void*)GetProcAddress(u,"_set_invalid_parameter_handler");
    void *old=setinvalid(invalid); int calls=callbacks;*ue=0;
    expect("frexp null validation",((double(*)(double,int*))GetProcAddress(u,"frexp"))(1,NULL)==0 && callbacks==calls+1 && *ue==22);setinvalid(old);
    D norm={.u=UINT64_C(0x0010000000000000)};
    _mm_setcsr(0x9f80);D flushed={.d=((double(*)(double,int))GetProcAddress(u,"ldexp"))(norm.d,-1)};
    expect("FTZ arithmetic output",flushed.u==0 && (_mm_getcsr()&0x30)==0x30 && (_mm_getcsr()&0x8000));
    unsigned char fp_save[512] __attribute__((aligned(16)));uint32_t mxcsr_mask;
    __asm__ volatile("fxsave %0" : "=m"(fp_save));memcpy(&mxcsr_mask,fp_save+28,4);
    if (mxcsr_mask&0x40) {
        _mm_setcsr(0x1fc0);D zeroed={.d=((double(*)(double,int))GetProcAddress(u,"ldexp"))(tiny.d,100)};
        expect("DAZ arithmetic input",zeroed.u==0 && (_mm_getcsr()&~0x3f)==0x1fc0);
        _mm_setcsr(0x1fc0);D bit_step={.d=step(0,tiny.d)};
        expect("DAZ preserves stepping bits",bit_step.u==1);
        int exponent=0;D mantissa={.d=((double(*)(double,int*))GetProcAddress(u,"frexp"))(tiny.d,&exponent)};
        expect("DAZ preserves decomposition bits",mantissa.u==UINT64_C(0x3fe0000000000000) && exponent==-1073);
    }
    _mm_setcsr(saved);
    int caught=0;
    __try { ((double(*)(double,int*))GetProcAddress(u,"frexp"))(1,(int*)(uintptr_t)1); }
    __except(EXCEPTION_EXECUTE_HANDLER) { caught=GetExceptionCode()==EXCEPTION_ACCESS_VIOLATION; }
    expect("bad pointer is guest exception",caught);
    _mm_setcsr(0x1f00);caught=0;
    __try { sq(-1); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_INVALID_OPERATION; }
    _mm_setcsr(saved);expect("unmasked invalid is SEH",caught);
    _mm_setcsr(0x1b80);caught=0;
    __try { scale(1,2000); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_OVERFLOW; }
    _mm_setcsr(saved);expect("unmasked overflow is SEH",caught);
    _mm_setcsr(0x1780);caught=0;
    __try { scale(1,-2000); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_UNDERFLOW; }
    _mm_setcsr(saved);expect("unmasked underflow is SEH",caught);
    _mm_setcsr(0x0f80);caught=0;
    __try { sq(2); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_INEXACT_RESULT; }
    _mm_setcsr(saved);expect("unmasked inexact is SEH",caught);
    _mm_setcsr(0x1e80);caught=0;
    __try { sq(tiny.d); }
    __except(EXCEPTION_EXECUTE_HANDLER) { _mm_setcsr(saved);caught=GetExceptionCode()==EXCEPTION_FLT_DENORMAL_OPERAND; }
    _mm_setcsr(saved);expect("unmasked denormal is SEH",caught);
}

int main(void) {
    for (unsigned i=0;i<sizeof entries/sizeof entries[0];++i) replay(&entries[i]);
    effects();
    if (!failures) printf("exact math exports: %u; four modes; 100000 tuples each: ok\n",(unsigned)(sizeof entries/sizeof entries[0]));
    return failures ? 1:0;
}
