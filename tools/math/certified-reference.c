// D136 host diagnostics only. Unmodified system MPFR, never a DUT dependency.
#define _GNU_SOURCE
#include <mpfr.h>
#include <dlfcn.h>
#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef union { double value; uint64_t bits; } D;
typedef union { float value; uint32_t bits; } F;
static int evaluate(const char *name,mpfr_ptr out,mpfr_srcptr x,mpfr_srcptr y,mpfr_rnd_t mode,int *direction,int32_t order) {
#define UNARY(text,function) if(!strcmp(name,text)) { *direction=function(out,x,mode);return 1; }
#define BINARY(text,function) if(!strcmp(name,text)) { *direction=function(out,x,y,mode);return 1; }
    UNARY("log",mpfr_log) UNARY("log2",mpfr_log2) UNARY("log10",mpfr_log10) UNARY("log1p",mpfr_log1p)
    UNARY("exp",mpfr_exp) UNARY("exp2",mpfr_exp2) UNARY("expm1",mpfr_expm1)
    UNARY("sin",mpfr_sin) UNARY("cos",mpfr_cos) UNARY("tan",mpfr_tan)
    UNARY("asin",mpfr_asin) UNARY("acos",mpfr_acos) UNARY("atan",mpfr_atan)
    UNARY("sinh",mpfr_sinh) UNARY("cosh",mpfr_cosh) UNARY("tanh",mpfr_tanh)
    UNARY("asinh",mpfr_asinh) UNARY("acosh",mpfr_acosh) UNARY("atanh",mpfr_atanh)
    UNARY("cbrt",mpfr_cbrt) UNARY("erf",mpfr_erf) UNARY("erfc",mpfr_erfc)
    UNARY("tgamma",mpfr_gamma) UNARY("j0",mpfr_j0) UNARY("j1",mpfr_j1)
    UNARY("y0",mpfr_y0) UNARY("y1",mpfr_y1)
    BINARY("hypot",mpfr_hypot) BINARY("pow",mpfr_pow) BINARY("atan2",mpfr_atan2)
    if(!strcmp(name,"jn")) { *direction=mpfr_jn(out,(long)order,x,mode);return 1; }
    if(!strcmp(name,"yn")) { *direction=mpfr_yn(out,(long)order,x,mode);return 1; }
    if(!strcmp(name,"lgamma")) { int sign;*direction=mpfr_lgamma(out,&sign,x,mode);return 1; }
    return 0;
}
static uint64_t native_bits(mpfr_srcptr value,unsigned precision,mpfr_rnd_t mode) {
    if(precision==32) { F r={.value=mpfr_get_flt(value,mode)};return r.bits; }
    D r={.value=mpfr_get_d(value,mode)};return r.bits;
}
static double input(uint64_t bits,unsigned precision) {
    if(precision==32) { F r={.bits=(uint32_t)bits};return r.value; }
    D r={.bits=bits};return r.value;
}
static uint64_t native(mpfr_srcptr value,unsigned precision,mpfr_rnd_t mode,int direction) {
    const uint64_t sign=UINT64_C(1)<<(precision-1);
    const uint64_t infinity=precision==64?UINT64_C(0x7ff0000000000000):UINT64_C(0x7f800000);
    int negative=mpfr_signbit(value)!=0;
    // MPFR's exponent limits are far beyond either native format. A flagged
    // overflow/underflow therefore certifies native saturation for the FINITE
    // mathematical result; distinguish it from an exact pole/infinity.
    if(direction&&mpfr_overflow_p()&&(mpfr_inf_p(value)||(mpfr_number_p(value)&&mpfr_get_exp(value)>=mpfr_get_emax()))) {
        int to_infinity=mode==MPFR_RNDN||(mode==MPFR_RNDU&&!negative)||(mode==MPFR_RNDD&&negative);
        return (negative?sign:0)| (infinity-(uint64_t)!to_infinity);
    }
    if(direction&&mpfr_underflow_p()&&(mpfr_zero_p(value)||(mpfr_number_p(value)&&mpfr_get_exp(value)<=mpfr_get_emin()))) {
        int away=(mode==MPFR_RNDU&&!negative)||(mode==MPFR_RNDD&&negative);
        return (negative?sign:0)|(uint64_t)away;
    }
    uint64_t bits=native_bits(value,precision,mode);
    if(mode==MPFR_RNDN||!direction||!mpfr_number_p(value)||(bits&(sign-1))>=infinity)return bits;
    // The ternary result makes an inexact endpoint STRICT. If that endpoint
    // lies exactly on a native value, use the limit from inside the interval.
    // This certifies directed saturation such as erf(large finite x)<1.
    if(mpfr_cmp_d(value,input(bits,precision))==0) {
        int ceiling=mode==MPFR_RNDU||(mode==MPFR_RNDZ&&negative);
        int floor=mode==MPFR_RNDD||(mode==MPFR_RNDZ&&!negative);
        if(direction<0&&ceiling)return (bits&(sign-1))==0?1:(bits&sign?bits-1:bits+1);
        if(direction>0&&floor)return (bits&(sign-1))==0?(sign|1):(bits&sign?bits+1:bits-1);
    }
    return bits;
}
static int category(uint64_t bits,unsigned precision) {
    uint64_t magnitude=bits&((UINT64_C(1)<<(precision-1))-1);
    uint64_t infinity=precision==64?UINT64_C(0x7ff0000000000000):UINT64_C(0x7f800000);
    uint64_t normal=precision==64?UINT64_C(0x0010000000000000):UINT64_C(0x00800000);
    return !magnitude?0:magnitude<normal?1:magnitude<infinity?2:magnitude==infinity?3:4;
}
static uint64_t ordered(uint64_t bits,unsigned precision) {
    uint64_t sign=UINT64_C(1)<<(precision-1),mask=precision==64?UINT64_MAX:UINT64_C(0xffffffff);
    return bits&sign?(~bits&mask):(bits|sign);
}
int main(int argc,char **argv) {
    int acceptance=argc==2&&!strcmp(argv[1],"--accept");
    int emulation=acceptance||(argc==2&&!strcmp(argv[1],"--native-compare"));
    int compare=emulation||(argc==2&&!strcmp(argv[1],"--compare"));if(argc>1&&!compare)return 2;
    Dl_info info;
    if(!dladdr((void *)mpfr_get_version,&info)||!info.dli_fname)return 2;
    fprintf(stderr,"MPFR %s; header %s; library %s; directed endpoint agreement, cap 16384 bits\n",mpfr_get_version(),MPFR_VERSION_STRING,info.dli_fname);
    if(emulation)fprintf(stderr,"D138 native IEEE emulation: precision 24/53, emin -148/-1073, emax 128/1024, ternary mpfr_subnormalize\n");
    char line[256],name[32];unsigned precision,mode,dut_flags=0,dut_error=0;uint64_t a,b,dut=0;
    uint64_t count=0,bound_failures=0,class_failures=0,effect_failures=0,semantic_failures=0,worst=0,policy_cases=0;unsigned maximum_working=0;
    mpfr_rnd_t modes[]={MPFR_RNDN,MPFR_RNDD,MPFR_RNDU,MPFR_RNDZ};
    if(mpfr_get_emin()>-20000||mpfr_get_emax()<20000)return 6;
    mpfr_t x,y,lower,upper;mpfr_inits2(256,x,y,lower,upper,(mpfr_ptr)0);
    while(fgets(line,sizeof(line),stdin)) {
        int fields=sscanf(line,"%31s %u %u %" SCNx64 " %" SCNx64 " %" SCNx64 " %x %u",name,&precision,&mode,&a,&b,&dut,&dut_flags,&dut_error);
        if(fields!=(acceptance?8:compare?6:5)||(precision!=32&&precision!=64)||mode>3)return 3;
        unsigned working;uint64_t lo=0,hi=0;
        int exact_native=0,reference_overflow=0,reference_pole=0,reference_nan=0;
        if(emulation) {
            working=precision==64?53:24;
            if(mpfr_set_emin(precision==64?-1073:-148)||mpfr_set_emax(precision==64?1024:128))return 6;
            mpfr_set_prec(x,working);mpfr_set_prec(y,working);mpfr_set_prec(lower,working);
            mpfr_set_d(x,input(a,precision),MPFR_RNDN);mpfr_set_d(y,input(b,precision),MPFR_RNDN);
            int direction;mpfr_clear_flags();
            if(!evaluate(name,lower,x,y,modes[mode],&direction,(int32_t)(uint32_t)b))return 4;
            direction=mpfr_subnormalize(lower,direction,modes[mode]);
            exact_native=direction==0;reference_overflow=mpfr_overflow_p();reference_pole=mpfr_divby0_p();reference_nan=mpfr_nan_p(lower);
            lo=native_bits(lower,precision,modes[mode]);
        } else {
          mpfr_set_d(x,input(a,precision),MPFR_RNDN);mpfr_set_d(y,input(b,precision),MPFR_RNDN);
          for(working=256;working<=16384;working*=2) {
            mpfr_set_prec(lower,working);mpfr_set_prec(upper,working);
            int direction;
            mpfr_clear_flags();
            if(!evaluate(name,lower,x,y,MPFR_RNDD,&direction,(int32_t)(uint32_t)b))return 4;
            lo=native(lower,precision,modes[mode],direction);
            mpfr_clear_flags();
            if(!evaluate(name,upper,x,y,MPFR_RNDU,&direction,(int32_t)(uint32_t)b))return 4;
            hi=native(upper,precision,modes[mode],direction);
            if(lo==hi)break;
          }
        }
        if(working>16384) { fprintf(stderr,"unresolved: %s",line);return 5; }
        if(compare) {
            // MPFR has no signaling NaN representation. Check the D122
            // arithmetic policy from ORIGINAL input bits, not the converted
            // MPFR operands; preserve the count as separate policy evidence.
            uint64_t sign=UINT64_C(1)<<(precision-1),infinity=precision==64?UINT64_C(0x7ff0000000000000):UINT64_C(0x7f800000);
            uint64_t quiet=precision==64?UINT64_C(0x8000000000000):UINT64_C(0x400000);
            int snan_a=(a&(sign-1))>infinity&&!(a&quiet),snan_b=(b&(sign-1))>infinity&&!(b&quiet);
            int binary=!strcmp(name,"hypot")||!strcmp(name,"pow")||!strcmp(name,"atan2");
            int input_nan=(a&(sign-1))>infinity||(binary&&(b&(sign-1))>infinity);
            unsigned expected_flags=0,expected_error=0;
            uint64_t normal=precision==64?UINT64_C(0x0010000000000000):UINT64_C(0x00800000);
            if(input_nan)expected_flags=(snan_a||(binary&&snan_b))?1:0;
            else if(reference_nan) {expected_flags=1;expected_error=1;}
            else if(reference_pole) {expected_flags=4;expected_error=2;}
            else if(reference_overflow) {expected_flags=8;expected_error=3;}
            else if(!exact_native&&(lo&(sign-1))<normal) {expected_flags=16;expected_error=4;}
            if(input_nan&&(snan_a||(binary&&snan_b))) {
                uint64_t expected=((a&(sign-1))>infinity?a:b)|quiet;
                if(dut!=expected) { fprintf(stderr,"D122 signaling-NaN policy failed\n");return 8; }
                ++policy_cases;lo=expected;
            }
            int want_class=category(lo,precision),got_class=category(dut,precision);
            int class_failure=want_class!=got_class||((want_class==0||want_class==3)&&lo!=dut);
            if(!strcmp(name,"log1p")&&(a&(sign-1))>0&&(a&(sign-1))<normal) {
                if(dut!=a) { fprintf(stderr,"D126 Windows log1p identity failed\n");return 8; }
                ++policy_cases;class_failure=0; // Keep the mathematical ULP distance below.
                expected_flags=16;expected_error=0;
                if(acceptance&&dut_flags!=48)return 8;
            }
            uint64_t error=0;
            if(want_class<3&&got_class<3) {
                uint64_t x=ordered(lo,precision),y=ordered(dut,precision);error=x>y?x-y:y-x;
                if(error>worst)worst=error;
            }
            if((class_failure||error>1)&&bound_failures+class_failures<32)
                printf("FAILED %s %u %u x=%016" PRIx64 " y=%016" PRIx64 " DUT=%016" PRIx64 " certified=%016" PRIx64 " ulp=%" PRIu64 " class=%d precision=%u\n",name,precision,mode,a,b,dut,lo,error,class_failure,working);
            bound_failures+=error>1;class_failures+=class_failure;++count;
            if(acceptance) {
                int effect=(dut_flags&0x1d)!=expected_flags,semantic=dut_error!=expected_error;
                if((effect||semantic)&&effect_failures+semantic_failures<32)
                    printf("FAILED effects %s %u %u x=%016" PRIx64 " y=%016" PRIx64 " DUT_flags=%x expected_flags=%x DUT_error=%u expected_error=%u\n",name,precision,mode,a,b,dut_flags,expected_flags,dut_error,expected_error);
                effect_failures+=effect;semantic_failures+=semantic;
            }
            if(working>maximum_working)maximum_working=working;
        } else printf("%s %u %u %016" PRIx64 " %016" PRIx64 " %016" PRIx64 " %u\n",name,precision,mode,a,b,lo,working);
    }
    mpfr_clears(x,y,lower,upper,(mpfr_ptr)0);
    if(compare)printf("SUMMARY count=%" PRIu64 " worst_ulp=%" PRIu64 " bound_failures=%" PRIu64 " class_failures=%" PRIu64 " effect_failures=%" PRIu64 " semantic_failures=%" PRIu64 " policy_cases=%" PRIu64 " max_precision=%u\n",count,worst,bound_failures,class_failures,effect_failures,semantic_failures,policy_cases,maximum_working);
    return ferror(stdin)||ferror(stdout)?1:(bound_failures||class_failures||effect_failures||semantic_failures?7:0);
}
