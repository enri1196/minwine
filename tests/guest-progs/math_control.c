// level: crt
// cflags: -fms-extensions -fno-builtin
// D135 independent Windows/x64 state model and actual DLL calls.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>
#include <excpt.h>
typedef unsigned (__cdecl *Control)(unsigned,unsigned);
typedef int (__cdecl *Secure)(unsigned *,unsigned,unsigned);
typedef unsigned (__cdecl *Status)(void);
typedef void (__cdecl *Invalid)(const wchar_t *,const wchar_t *,const wchar_t *,unsigned,uintptr_t);
typedef Invalid (__cdecl *SetInvalid)(Invalid);
static Control control87,controlfp;
static Secure secure;
static Status statusfp,clearfp;
static int (__cdecl *getround)(void),(__cdecl *setround)(int),(__cdecl *clearexcept)(int),(__cdecl *testexcept)(int);
static int (__cdecl *flt_rounds)(void),*(__cdecl *fp_code)(void);
static short (__cdecl *class64)(double),(__cdecl *classlong)(double),(__cdecl *class32)(float);
static short (__cdecl *test64)(const double *),(__cdecl *testlong)(const double *),(__cdecl *test32)(const float *);
static int (__cdecl *compare64)(double,double),(__cdecl *comparelong)(double,double),(__cdecl *compare32)(float,float);
static int (__cdecl *sign64)(double),(__cdecl *signlong)(double),(__cdecl *sign32)(float);
static int (__cdecl *os_sign64)(double),(__cdecl *os_signlong)(double),(__cdecl *os_sign32)(float);
static uintptr_t (__cdecl *set_signal)(int,uintptr_t);
static int (__cdecl *raise_signal)(int);
static int *(__cdecl *ucrt_errno)(void),*(__cdecl *msvcrt_errno)(void);
static SetInvalid set_invalid;
static unsigned invalid_calls;
static unsigned fault_mxcsr,continue_seen;
static unsigned signal_seen,signal_bad;
static void __cdecl fp_handler(int sig,int code) {
    if(sig!=8||code!=0x8c||*fp_code()!=0x8c)signal_bad=1;
    *fp_code()=0x99;
    ++signal_seen;
}
static int fault_filter(EXCEPTION_POINTERS *p) {
    if(p->ExceptionRecord->ExceptionCode!=EXCEPTION_ACCESS_VIOLATION)return EXCEPTION_CONTINUE_SEARCH;
    fault_mxcsr=p->ContextRecord->MxCsr;return EXCEPTION_EXECUTE_HANDLER;
}
static LONG CALLBACK continue_filter(EXCEPTION_POINTERS *p) {
    if(p->ExceptionRecord->ExceptionCode!=EXCEPTION_ILLEGAL_INSTRUCTION)return EXCEPTION_CONTINUE_SEARCH;
    if(p->ContextRecord->MxCsr!=0x5f80)return EXCEPTION_CONTINUE_SEARCH;
    p->ContextRecord->Rip+=2;continue_seen=1;return EXCEPTION_CONTINUE_EXECUTION;
}
static uint64_t random_state=UINT64_C(0x454e565f41424921);
static uint64_t random64(void) {
    uint64_t z=(random_state+=UINT64_C(0x9e3779b97f4a7c15));
    z=(z^(z>>30))*UINT64_C(0xbf58476d1ce4e5b9);
    z=(z^(z>>27))*UINT64_C(0x94d049bb133111eb);
    return z^(z>>31);
}
static unsigned win_status(unsigned raw) {
    return ((raw&1)?0x10:0)|((raw&2)?0x80000:0)|((raw&4)?8:0)|
           ((raw&8)?4:0)|((raw&16)?2:0)|((raw&32)?1:0);
}
static unsigned win_control(unsigned raw) {
    unsigned dn=0;
    if(raw&0x40) dn=(raw&0x8000)?1:2;
    else if(raw&0x8000) dn=3;
    return win_status(raw>>7)|((raw&0x6000)>>5)|(dn<<24);
}
static unsigned raw_control(unsigned portable) {
    unsigned dn=(portable>>24)&3;
    return ((portable&0x10)?0x80:0)|((portable&0x80000)?0x100:0)|
           ((portable&8)?0x200:0)|((portable&4)?0x400:0)|
           ((portable&2)?0x800:0)|((portable&1)?0x1000:0)|
           ((portable&0x300)<<5)|((dn==1||dn==2)?0x40:0)|
           ((dn==1||dn==3)?0x8000:0);
}
static unsigned short x87_control(void) { unsigned short v; __asm__ volatile("fnstcw %0":"=m"(v));return v; }
static unsigned short x87_status(void) { unsigned short v; __asm__ volatile("fnstsw %0":"=m"(v));return v; }
static int failure(const char *what,unsigned n,unsigned a,unsigned b) {
    _mm_setcsr(0x1f80);printf("math_control %s %u: %08x != %08x\n",what,n,a,b);return 1;
}
#define CHECK(what,n,a,b) do { unsigned aa=(a),bb=(b);if(aa!=bb)return failure(what,n,aa,bb); }while(0)
static int expected_class(uint64_t bits,unsigned fraction,unsigned exponent_bits) {
    uint64_t fraction_mask=(UINT64_C(1)<<fraction)-1;
    unsigned exponent=(unsigned)(bits>>fraction)&((1u<<exponent_bits)-1);
    if(exponent==((1u<<exponent_bits)-1))return (bits&fraction_mask)?2:1;
    if(!exponent)return (bits&fraction_mask)?-2:0;
    return -1;
}
static uint64_t stratified_class_bits(uint64_t random,unsigned fraction,unsigned exponent_bits,unsigned n) {
    uint64_t mask=(UINT64_C(1)<<fraction)-1;
    uint64_t sign=(random>>63)<<(fraction+exponent_bits);
    uint64_t infinity=((UINT64_C(1)<<exponent_bits)-1)<<fraction;
    switch(n%8) {
        case 0:return sign;
        case 1:return sign|((random&mask)|1);
        case 2:return sign|(UINT64_C(1)<<fraction);
        case 3:return sign|(infinity-1);
        case 4:return sign|infinity;
        case 5:return sign|infinity|(UINT64_C(1)<<(fraction-1))|(random&mask);
        case 6:return sign|infinity|((random&((UINT64_C(1)<<(fraction-1))-1))|1);
        default:return sign|(((random%((UINT64_C(1)<<exponent_bits)-2))+1)<<fraction)|(random&mask);
    }
}
static int expected_compare(uint64_t a,uint64_t b,unsigned fraction,unsigned exponent_bits) {
    uint64_t sign=UINT64_C(1)<<(fraction+exponent_bits),mask=(sign-1)|sign;
    if(expected_class(a,fraction,exponent_bits)==2||expected_class(b,fraction,exponent_bits)==2)return 0;
    if((a&(sign-1))==0)a=0;
    if((b&(sign-1))==0)b=0;
    uint64_t left=(a&sign)?(~a&mask):(a|sign),right=(b&sign)?(~b&mask):(b|sign);
    return left<right?1:left>right?4:2;
}
static int check_compare(unsigned n,uint64_t a,uint64_t b,uint32_t c,uint32_t d,unsigned raw) {
    union { uint64_t u;double d; } left={.u=a},right={.u=b};
    union { uint32_t u;float f; } left32={.u=c},right32={.u=d};
    _mm_setcsr(raw);
    CHECK("double compare",n,compare64(left.d,right.d),expected_compare(a,b,52,11));
    CHECK("double compare state",n,_mm_getcsr(),raw);
    CHECK("long compare",n,comparelong(left.d,right.d),expected_compare(a,b,52,11));
    CHECK("long compare state",n,_mm_getcsr(),raw);
    CHECK("float compare",n,compare32(left32.f,right32.f),expected_compare(c,d,23,8));
    CHECK("float compare state",n,_mm_getcsr(),raw);
    return 0;
}
static int check_class(unsigned n,uint64_t a,uint32_t b,unsigned raw) {
    union { uint64_t u;double d; } x={.u=a};
    union { uint32_t u;float f; } y={.u=b};
    _mm_setcsr(raw);
    CHECK("double class",n,class64(x.d),expected_class(a,52,11));
    CHECK("double class state",n,_mm_getcsr(),raw);
    CHECK("long double class",n,classlong(x.d),expected_class(a,52,11));
    CHECK("long double class state",n,_mm_getcsr(),raw);
    CHECK("float class",n,class32(y.f),expected_class(b,23,8));
    CHECK("float class state",n,_mm_getcsr(),raw);
    CHECK("double pointer class",n,test64(&x.d),expected_class(a,52,11));
    CHECK("double pointer class state",n,_mm_getcsr(),raw);
    if(x.u!=a)return failure("double pointer mutation",n,0,1);
    CHECK("long pointer class",n,testlong(&x.d),expected_class(a,52,11));
    CHECK("long pointer class state",n,_mm_getcsr(),raw);
    if(x.u!=a)return failure("long pointer mutation",n,0,1);
    CHECK("float pointer class",n,test32(&y.f),expected_class(b,23,8));
    CHECK("float pointer class state",n,_mm_getcsr(),raw);
    CHECK("float pointer mutation",n,y.u,b);
    CHECK("double sign predicate",n,sign64(x.d)!=0,a>>63);
    CHECK("double sign state",n,_mm_getcsr(),raw);
    CHECK("long sign predicate",n,signlong(x.d)!=0,a>>63);
    CHECK("long sign state",n,_mm_getcsr(),raw);
    CHECK("float sign predicate",n,sign32(y.f)!=0,b>>31);
    CHECK("float sign state",n,_mm_getcsr(),raw);
    CHECK("OS double sign predicate",n,os_sign64(x.d)!=0,a>>63);
    CHECK("OS double sign state",n,_mm_getcsr(),raw);
    CHECK("OS long sign predicate",n,os_signlong(x.d)!=0,a>>63);
    CHECK("OS long sign state",n,_mm_getcsr(),raw);
    CHECK("OS float sign predicate",n,os_sign32(y.f)!=0,b>>31);
    CHECK("OS float sign state",n,_mm_getcsr(),raw);
    return 0;
}
static void __cdecl handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    (void)a;(void)b;(void)c;(void)d;(void)e;++invalid_calls;
}
static DWORD WINAPI thread_state(void *argument) {
    unsigned rounding=(unsigned)(uintptr_t)argument;
    if(*fp_code()!=0)return 4;
    int *address=fp_code();*address=0x100+(int)rounding;
    SetLastError(0x1234+rounding);
    _mm_setcsr(0x1f80|(rounding<<13));
    for(unsigned n=0;n<10000;++n) {
        if(controlfp(0,0)!=(0x8001f|(rounding<<8)))return 1;
        if(statusfp()!=0)return 2;
        if(getround()!=(int)(rounding<<8))return 3;
        if(flt_rounds()!=((rounding==1)?3:2))return 5;
        if(fp_code()!=address||*fp_code()!=0x100+(int)rounding)return 6;
        if(GetLastError()!=0x1234+rounding)return 7;
    }
    return 0;
}
int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");
    if(!u||!m)return 2;
#define GET(variable,name) do { variable=(void *)GetProcAddress(u,name);if(!variable)return failure("missing export",0,0,1); }while(0)
    GET(control87,"_control87");GET(controlfp,"_controlfp");GET(secure,"_controlfp_s");
    GET(statusfp,"_statusfp");GET(clearfp,"_clearfp");GET(ucrt_errno,"_errno");GET(set_invalid,"_set_invalid_parameter_handler");
    GET(getround,"fegetround");GET(setround,"fesetround");GET(clearexcept,"feclearexcept");GET(testexcept,"fetestexcept");
    GET(flt_rounds,"__fpe_flt_rounds");GET(fp_code,"__fpecode");
    GET(class64,"_dclass");GET(class32,"_fdclass");GET(classlong,"_ldclass");
    GET(test64,"_dtest");GET(test32,"_fdtest");GET(testlong,"_ldtest");
    GET(compare64,"_dpcomp");GET(compare32,"_fdpcomp");GET(comparelong,"_ldpcomp");
    GET(sign64,"_dsign");GET(signlong,"_ldsign");GET(sign32,"_fdsign");
    GET(os_sign64,"_o__dsign");GET(os_signlong,"_o__ldsign");GET(os_sign32,"_o__fdsign");
    GET(set_signal,"signal");GET(raise_signal,"raise");
    msvcrt_errno=(void *)GetProcAddress(m,"_errno");if(!msvcrt_errno)return 3;
    unsigned original=_mm_getcsr();unsigned short original_cw=x87_control(),original_sw=x87_status();
    struct __attribute__((aligned(16))) { unsigned char bytes[512]; } fx;
    __asm__ volatile("fxsave %0":"=m"(fx));
    unsigned supported=*(unsigned *)(void *)(fx.bytes+28);if(!supported)supported=0xffbf;
    *ucrt_errno()=71;*msvcrt_errno()=72;
    int *code_address=fp_code();CHECK("initial FP code",0,*code_address,0);
    *code_address=0x6a;
    for(unsigned mode=0;mode<4;++mode)for(unsigned n=0;n<100000;++n) {
        unsigned r=(unsigned)random64(),raw=0x1f80|(r&63)|(mode<<13);
        raw|=((r>>8)&0x8040)&supported;
        unsigned mask=(unsigned)random64()&0x0308031f;
        unsigned value=(unsigned)random64()&0x0308031f;
        // No FP arithmetic follows an update. Pending unmasked trap delivery
        // is a separate acceptance question; test control mapping with clear
        // flags whenever changing exception masks.
        if(mask&0x8001f)raw&=~63u;
        for(unsigned kind=0;kind<3;++kind) {
            unsigned actual_mask=mask&~((kind==0)?0:0x80000u);
            unsigned desired=(win_control(raw)&~actual_mask)|(value&actual_mask);
            unsigned expected=(raw&~0xffc0u)|raw_control(desired);
            if(expected&~supported)continue;
            _mm_setcsr(raw);
            unsigned answer=0;
            if(kind==0)answer=control87(value,mask);
            else if(kind==1)answer=controlfp(value,mask);
            else CHECK("secure return",n,secure(&answer,value,mask),0);
            CHECK("new control",n,answer,desired);
            CHECK("hardware effect",n,_mm_getcsr(),expected);
            CHECK("x87 control",n,x87_control(),original_cw);
            CHECK("x87 status",n,x87_status(),original_sw);
        }
        _mm_setcsr(raw|0x1f80);
        static const unsigned rounds[]={1,3,2,0};
        CHECK("FLT_ROUNDS",n,flt_rounds(),rounds[mode]);
        CHECK("FLT_ROUNDS preserves",n,_mm_getcsr(),raw|0x1f80);
        SetLastError(0x12345678);
        if(fp_code()!=code_address)return failure("stable FP code address",n,0,1);
        CHECK("FP code persists",n,*fp_code(),0x6a);
        CHECK("FP code last error",n,GetLastError(),0x12345678);
        CHECK("FP code FP state",n,_mm_getcsr(),raw|0x1f80);
        if(check_class(n,random64(),(uint32_t)random64(),raw|0x1f80))return 1;
        if(check_class(n,stratified_class_bits(random64(),52,11,n),
                       (uint32_t)stratified_class_bits(random64(),23,8,n),raw|0x1f80))return 1;
        if(check_compare(n,random64(),random64(),(uint32_t)random64(),(uint32_t)random64(),raw|0x1f80))return 1;
        if(check_compare(n,stratified_class_bits(random64(),52,11,n),stratified_class_bits(random64(),52,11,n/8),
                         (uint32_t)stratified_class_bits(random64(),23,8,n),(uint32_t)stratified_class_bits(random64(),23,8,n/8),raw|0x1f80))return 1;
        CHECK("status",n,statusfp(),win_status(raw));
        CHECK("status preserves",n,_mm_getcsr(),raw|0x1f80);
        CHECK("clear previous",n,clearfp(),win_status(raw));
        CHECK("clear exact",n,_mm_getcsr(),(raw|0x1f80)&~63u);
        _mm_setcsr(raw|0x1f80);
        CHECK("FE round query",n,getround(),(raw>>5)&0x300);
        CHECK("FE round query preserves",n,_mm_getcsr(),raw|0x1f80);
        unsigned round=(r>>16)&0x300;
        CHECK("FE set round return",n,setround((int)round),0);
        unsigned after=((raw|0x1f80)&~0x6000u)|(round<<5);
        CHECK("FE round hardware effect",n,_mm_getcsr(),after);
        unsigned selected=r&31;
        CHECK("FE exception query",n,testexcept((int)selected),win_status(raw)&selected);
        CHECK("FE query preserves",n,_mm_getcsr(),after);
        CHECK("FE clear return",n,clearexcept((int)selected),0);
        unsigned clear_bits=raw_control(selected)>>7;
        CHECK("FE selective clear",n,_mm_getcsr(),after&~clear_bits);
        CHECK("FE preserves x87",n,x87_control(),original_cw);
        CHECK("FE preserves x87 status",n,x87_status(),original_sw);
    }
    CHECK("UCRT errno",0,*ucrt_errno(),71);CHECK("msvcrt errno",0,*msvcrt_errno(),72);
    // Exact class boundaries include signed zeros, subnormal/normal neighbors,
    // both infinities and quiet/signaling NaNs under masked and unmasked state.
    static const uint64_t edge64[]={0,UINT64_C(0x8000000000000000),1,UINT64_C(0xfffffffffffff),UINT64_C(0x10000000000000),UINT64_C(0x7fefffffffffffff),UINT64_C(0x7ff0000000000000),UINT64_C(0xfff0000000000000),UINT64_C(0x7ff0000000000001),UINT64_C(0xfff8000000000123)};
    static const uint32_t edge32[]={0,0x80000000,1,0x7fffff,0x800000,0x7f7fffff,0x7f800000,0xff800000,0x7f800001,0xffc00123};
    for(unsigned mode=0;mode<4;++mode)for(unsigned dn=0;dn<4;++dn)for(unsigned flags=0;flags<64;++flags)for(unsigned n=0;n<10;++n) {
        unsigned raw=(mode<<13)|flags|(((dn&1)?0x40:0)|((dn&2)?0x8000:0));
        raw&=supported;
        if(check_class(n,edge64[n],edge32[n],raw))return 1;
        for(unsigned other=0;other<10;++other)
            if(check_compare(n,edge64[n],edge64[other],edge32[n],edge32[other],raw))return 1;
    }
    _mm_setcsr(0x1f80);
    unsigned char class_buffer[11]={0x55,0x01,0,0,0,0,0,0xf0,0x7f,0x66,0x77};
    CHECK("unaligned double pointer",0,test64((const double *)(const void *)(class_buffer+1)),2);
    CHECK("unaligned long pointer",0,testlong((const double *)(const void *)(class_buffer+1)),2);
    CHECK("unaligned float pointer",0,test32((const float *)(const void *)(class_buffer+5)),2);
    static const unsigned char original_class_buffer[11]={0x55,0x01,0,0,0,0,0,0xf0,0x7f,0x66,0x77};
    for(unsigned n=0;n<11;++n)CHECK("unaligned input/canaries",n,class_buffer[n],original_class_buffer[n]);
    unsigned class_fault=0;
    __try { test64((const double *)(uintptr_t)1); }
    __except(fault_filter(GetExceptionInformation())) { class_fault|=1; }
    __try { testlong((const double *)(uintptr_t)1); }
    __except(fault_filter(GetExceptionInformation())) { class_fault|=2; }
    __try { test32((const float *)(uintptr_t)1); }
    __except(fault_filter(GetExceptionInformation())) { class_fault|=4; }
    CHECK("classification bad pointer faults",0,class_fault,7);
    _mm_setcsr(0x1f80);
    uintptr_t old_signal=set_signal(8,(uintptr_t)fp_handler);
    CHECK("explicit SIGFPE return",0,raise_signal(8),0);
    CHECK("explicit SIGFPE seen",0,signal_seen,1);
    CHECK("explicit SIGFPE code",0,signal_bad,0);
    CHECK("explicit SIGFPE restored",0,*fp_code(),0x6a);
    CHECK("SIGFPE resets handler",0,set_signal(8,old_signal),0);
    CHECK("SIGFPE errno",0,*ucrt_errno(),71);
    CHECK("SIGFPE other CRT errno",0,*msvcrt_errno(),72);
    CHECK("SIGFPE FP state",0,_mm_getcsr(),0x1f80);
    _mm_setcsr(0x7fa3);
    for(unsigned n=0;n<4;++n) {
        int invalid_modes[]={-1,1,0x400,0x80000};
        if(!setround(invalid_modes[n]))return failure("FE unsupported mode",n,0,1);
        CHECK("FE unsupported mode preserves",n,_mm_getcsr(),0x7fa3);
        CHECK("FE unsupported errno",n,*ucrt_errno(),71);
    }
    _mm_setcsr(0x1f80);
    Invalid old_handler=set_invalid(handler);
    unsigned output=0xdeadbeef;
    CHECK("invalid secure",0,secure(&output,0,0x30000),22);
    CHECK("invalid callback",0,invalid_calls,1);
    CHECK("invalid errno",0,*ucrt_errno(),22);
    CHECK("invalid state",0,_mm_getcsr(),0x1f80);
    CHECK("other errno",0,*msvcrt_errno(),72);
    set_invalid(old_handler);
    // Valid optional output, unaligned output, and real invalid output fault.
    CHECK("optional output",0,secure(0,0x200,0x300),0);
    unsigned char unaligned[8]={0};
    CHECK("unaligned return",0,secure((unsigned *)(void *)(unaligned+1),0,0),0);
    unsigned copied=0;for(unsigned i=0;i<4;++i)copied|=(unsigned)unaligned[i+1]<<(8*i);
    CHECK("unaligned output",0,copied,0x8021f);
    unsigned fault=0;
    __try { secure((unsigned *)(uintptr_t)1,0,0); }
    __except(fault_filter(GetExceptionInformation())) { fault=1; }
    CHECK("bad pointer fault",0,fault,1);
    CHECK("saved fault rounding",0,fault_mxcsr,0x5f80);
    // x64 has no unwind descriptor for MXCSR. A scope that modifies its
    // controls restores them explicitly after an unwind (Microsoft x64 ABI).
    _mm_setcsr(0x5f80);
    PVOID vectored=AddVectoredExceptionHandler(1,continue_filter);if(!vectored)return 7;
    __asm__ volatile("ud2");
    CHECK("continued exception",0,continue_seen,1);
    CHECK("continued state",0,_mm_getcsr(),0x5f80);
    RemoveVectoredExceptionHandler(vectored);
    HANDLE threads[2]={CreateThread(0,0,thread_state,(void *)(uintptr_t)1,0,0),CreateThread(0,0,thread_state,(void *)(uintptr_t)2,0,0)};
    if(!threads[0]||!threads[1])return 4;
    CHECK("state after thread creation",0,_mm_getcsr(),0x5f80);
    if(WaitForMultipleObjects(2,threads,TRUE,INFINITE)!=WAIT_OBJECT_0)return 5;
    for(unsigned i=0;i<2;++i) { DWORD exit=99;if(!GetExitCodeThread(threads[i],&exit)||exit)return 6;CloseHandle(threads[i]); }
    CHECK("main thread state",0,_mm_getcsr(),0x5f80);
    CHECK("main thread FP code",0,*fp_code(),0x6a);
    _mm_setcsr(original);
    puts("math_control: ok");return 0;
}
