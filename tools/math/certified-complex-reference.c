// D141 standalone MPC component-interval diagnostics, never production.
#define main scalar_reference_main
#include "certified-reference.c"
#undef main
#include <mpc.h>
static void complex_evaluate(unsigned function,mpc_ptr out,mpc_srcptr z,mpc_srcptr w,mpfr_rnd_t rounding,int directions[2]) {
    if(function==0) { directions[0]=mpc_abs(mpc_realref(out),z,rounding);mpfr_set_zero(mpc_imagref(out),0);directions[1]=0; }
    else if(function==1) { directions[0]=mpc_arg(mpc_realref(out),z,rounding);mpfr_set_zero(mpc_imagref(out),0);directions[1]=0; }
    else { int inex;mpc_rnd_t r=MPC_RND(rounding,rounding);
        switch(function) {
        case 2:inex=mpc_sqrt(out,z,r);break;case 3:inex=mpc_exp(out,z,r);break;
        case 4:inex=mpc_log(out,z,r);break;case 5:inex=mpc_log10(out,z,r);break;
        case 6:inex=mpc_sin(out,z,r);break;case 7:inex=mpc_cos(out,z,r);break;
        case 8:inex=mpc_tan(out,z,r);break;case 9:inex=mpc_sinh(out,z,r);break;
        case 10:inex=mpc_cosh(out,z,r);break;case 11:inex=mpc_tanh(out,z,r);break;
        case 12:inex=mpc_asin(out,z,r);break;case 13:inex=mpc_acos(out,z,r);break;
        case 14:inex=mpc_atan(out,z,r);break;case 15:inex=mpc_asinh(out,z,r);break;
        case 16:inex=mpc_acosh(out,z,r);break;case 17:inex=mpc_atanh(out,z,r);break;
        case 18:inex=mpc_pow(out,z,w,r);break;default:abort(); }
        directions[0]=MPC_INEX_RE(inex);directions[1]=MPC_INEX_IM(inex); }
}
static unsigned native_effects(unsigned function,mpc_srcptr z,mpc_srcptr w,unsigned precision,mpfr_rnd_t mode,uint64_t values[2]) {
    mpc_t result;mpc_init2(result,precision==64?53:24);int directions[2];
    mpfr_clear_flags();
    complex_evaluate(function,result,z,w,mode,directions);
    unsigned initial_flags=(mpfr_divby0_p()?4:0)|(mpfr_nanflag_p()?1:0);
    int backend_underflow=mpfr_underflow_p(),backend_overflow=mpfr_overflow_p();
    mpfr_exp_t old_min=mpfr_get_emin(),old_max=mpfr_get_emax();
    if(mpfr_set_emin(precision==64?-1073:-148)||mpfr_set_emax(precision==64?1024:128))abort();
    unsigned flags=initial_flags;
    for(unsigned component=0;component<2;++component) {
        mpfr_ptr value=component?mpc_imagref(result):mpc_realref(result);
        // A nonzero ternary direction distinguishes an inexact backend range
        // endpoint from an exact zero/pole. Its original sign and MPFR range
        // flag certify native saturation even after changing the exponent
        // bounds; mpfr_check_range cannot resurrect an already-zero endpoint.
        if(directions[component]&&backend_underflow&&mpfr_zero_p(value)) {
            int negative=mpfr_signbit(value)!=0;
            values[component]=(negative?(UINT64_C(1)<<(precision-1)):0)|
                ((mode==MPFR_RNDU&&!negative)||(mode==MPFR_RNDD&&negative)?1:0);
            flags|=16;continue;
        }
        if(directions[component]&&backend_overflow&&mpfr_inf_p(value)) {
            int negative=mpfr_signbit(value)!=0;
            uint64_t infinity=precision==64?UINT64_C(0x7ff0000000000000):UINT64_C(0x7f800000);
            int to_infinity=mode==MPFR_RNDN||(mode==MPFR_RNDU&&!negative)||(mode==MPFR_RNDD&&negative);
            values[component]=(negative?(UINT64_C(1)<<(precision-1)):0)|(infinity-(uint64_t)!to_infinity);
            flags|=8;continue;
        }
        mpfr_clear_flags();
        int direction=mpfr_check_range(value,directions[component],mode);
        direction=mpfr_subnormalize(value,direction,mode);
        int overflow=mpfr_overflow_p();
        values[component]=native_bits(value,precision,mode);
        uint64_t magnitude=values[component]&((UINT64_C(1)<<(precision-1))-1);
        uint64_t normal=precision==64?UINT64_C(0x0010000000000000):UINT64_C(0x00800000);
        if(overflow)flags|=8;
        if(direction&&magnitude<normal)flags|=16;
    }
    if(mpfr_set_emin(old_min)||mpfr_set_emax(old_max))abort();
    mpc_clear(result);return flags;
}
// D155 independent finite-range certificate. For t=exp(-2h), h>16384,
// 0<t<2^-32768 and denominator 1+2t*cos(2p)+t² lies in(1/2,2).
// The decaying component has magnitude <4t<2^-32766; its sign is sin(2p).
// The unit component differs from1 with sign -(cos(2p)+t). MPFR's strict
// cosine enclosure proves |cos(2p)|>2^-16384, hence that sign is -cos(2p).
static int extreme_tangent(unsigned function,mpc_srcptr z,unsigned precision,unsigned mode,uint64_t result[2],unsigned *flags,unsigned *certificate_precision) {
    if(function!=8&&function!=11)return 0;
    mpfr_srcptr growth=function==8?mpc_imagref(z):mpc_realref(z);
    mpfr_srcptr phase=function==8?mpc_realref(z):mpc_imagref(z);
    if(!mpfr_number_p(growth)||!mpfr_number_p(phase)||mpfr_cmpabs_ui(growth,16384)<=0)return 0;
    mpfr_t p,sl,su,cl,cu,threshold;mpfr_inits2(256,p,sl,su,cl,cu,threshold,(mpfr_ptr)0);
    int sine_sign=0,cosine_sign=0;unsigned working;
    for(working=256;working<=16384;working*=2) {
        mpfr_set_prec(p,working);mpfr_set_prec(sl,working);mpfr_set_prec(su,working);mpfr_set_prec(cl,working);mpfr_set_prec(cu,working);
        mpfr_set(p,phase,MPFR_RNDN);mpfr_mul_2ui(p,p,1,MPFR_RNDN);
        mpfr_sin_cos(sl,cl,p,MPFR_RNDD);mpfr_sin_cos(su,cu,p,MPFR_RNDU);
        sine_sign=mpfr_sgn(sl);cosine_sign=mpfr_sgn(cl);
        mpfr_set_ui_2exp(threshold,1,-16384,MPFR_RNDN);
        if(sine_sign==mpfr_sgn(su)&&cosine_sign==mpfr_sgn(cu)&&
           (mpfr_zero_p(phase)||sine_sign!=0)&&cosine_sign!=0&&
           mpfr_cmpabs(cl,threshold)>0&&mpfr_cmpabs(cu,threshold)>0)break;
    }
    if(working>16384){fprintf(stderr,"unresolved extreme tangent certificate\n");abort();}
    uint64_t sign=UINT64_C(1)<<(precision-1),one=precision==64?UINT64_C(0x3ff0000000000000):UINT64_C(0x3f800000);
    int small_negative=sine_sign<0||(sine_sign==0&&mpfr_signbit(phase));
    uint64_t small=(small_negative?sign:0)|((sine_sign!=0)&&((mode==2&&!small_negative)||(mode==1&&small_negative))?1:0);
    int negative=mpfr_signbit(growth),below=cosine_sign>0;
    unsigned magnitude_mode=negative?(mode==1?2:mode==2?1:mode):mode;
    uint64_t large=one;
    if(below&&(magnitude_mode==1||magnitude_mode==3))--large;
    if(!below&&magnitude_mode==2)++large;
    large|=negative?sign:0;
    result[function==8?0:1]=small;result[function==8?1:0]=large;
    *flags=sine_sign!=0?16:0;*certificate_precision=working;
    mpfr_clears(p,sl,su,cl,cu,threshold,(mpfr_ptr)0);return 1;
}
static void interval_times(mpfr_ptr lo,mpfr_ptr hi,mpfr_srcptr a,mpfr_srcptr b,mpfr_srcptr scalar) {
    mpfr_mul(lo,mpfr_signbit(scalar)?b:a,scalar,MPFR_RNDD);
    mpfr_mul(hi,mpfr_signbit(scalar)?a:b,scalar,MPFR_RNDU);
}
// Independently enclose w*Log(z), whose finite logarithmic components fit
// MPFR's exponent range even if Exp(w*Log(z)) does not. A phase enclosure of
// width<1/2 and strict sine/cosine endpoint signs cannot cross a critical
// point, so their extrema occur at an endpoint. The separately bounded growth
// and |sin|,|cos|>2^-16384 prove native overflow/underflow for every nonzero
// component; exact axis phases use correctly rounded MPFR sinpi/cospi.
static int extreme_power(unsigned function,mpc_srcptr z,mpc_srcptr w,unsigned precision,unsigned mode,uint64_t result[2],unsigned *flags,unsigned *certificate_precision) {
    if(function!=18||!mpfr_number_p(mpc_realref(z))||!mpfr_number_p(mpc_imagref(z))||
       !mpfr_number_p(mpc_realref(w))||!mpfr_number_p(mpc_imagref(w))||
       (mpfr_zero_p(mpc_realref(z))&&mpfr_zero_p(mpc_imagref(z))))return 0;
    mpc_t l,u;mpc_init2(l,256);mpc_init2(u,256);
    mpfr_t gl,gu,pl,pu,al,au,bl,bu,sl,su,cl,cu,ss,cc,width,threshold,units;
    mpfr_inits2(256,gl,gu,pl,pu,al,au,bl,bu,sl,su,cl,cu,ss,cc,width,threshold,units,(mpfr_ptr)0);
    unsigned working;int growth_sign=0,sine_sign=0,cosine_sign=0,done=0;
    int real_axis=mpfr_zero_p(mpc_imagref(z)),imag_axis=mpfr_zero_p(mpc_realref(z));
    int unit_axis=(real_axis&&mpfr_cmpabs_ui(mpc_realref(z),1)==0)||(imag_axis&&mpfr_cmpabs_ui(mpc_imagref(z),1)==0);
    // A diagonal base with a real exponent has the exact phase w*(odd)*pi/4.
    int diagonal=mpfr_cmpabs(mpc_realref(z),mpc_imagref(z))==0&&mpfr_zero_p(mpc_imagref(w));
    int pi_phase=diagonal||((real_axis||imag_axis)&&(unit_axis||mpfr_zero_p(mpc_imagref(w))));
    for(working=256;working<=16384;working*=2) {
        mpc_set_prec(l,working);mpc_set_prec(u,working);
        mpfr_ptr arrays[]={gl,gu,pl,pu,al,au,bl,bu,sl,su,cl,cu,ss,cc,width,threshold,units};
        for(unsigned i=0;i<sizeof(arrays)/sizeof(arrays[0]);++i)mpfr_set_prec(arrays[i],working);
        mpc_log(l,z,MPC_RNDDD);mpc_log(u,z,MPC_RNDUU);
        interval_times(al,au,mpc_realref(l),mpc_realref(u),mpc_realref(w));
        interval_times(bl,bu,mpc_imagref(l),mpc_imagref(u),mpc_imagref(w));
        mpfr_sub(gl,al,bu,MPFR_RNDD);mpfr_sub(gu,au,bl,MPFR_RNDU);
        if(mpfr_cmp_si(gl,32768)>0)growth_sign=1;
        else if(mpfr_cmp_si(gu,-32768)<0)growth_sign=-1;
        else if(mpfr_cmp_si(gl,-65536)>0&&mpfr_cmp_si(gu,65536)<0){done=-1;break;}
        else continue;
        if(pi_phase) {
            if(real_axis&&!mpfr_signbit(mpc_realref(z)))mpfr_set_zero(units,0);
            else if(diagonal) {
                mpfr_mul_ui(units,mpc_realref(w),mpfr_signbit(mpc_realref(z))?3:1,MPFR_RNDN);
                mpfr_div_2ui(units,units,2,MPFR_RNDN);
                if(mpfr_signbit(mpc_imagref(z)))mpfr_neg(units,units,MPFR_RNDN);
            } else {
                mpfr_set(units,mpc_realref(w),MPFR_RNDN);
                if(imag_axis)mpfr_div_2ui(units,units,1,MPFR_RNDN);
                if(mpfr_signbit(mpc_imagref(z)))mpfr_neg(units,units,MPFR_RNDN);
            }
            mpfr_sinpi(sl,units,MPFR_RNDD);mpfr_sinpi(su,units,MPFR_RNDU);
            mpfr_cospi(cl,units,MPFR_RNDD);mpfr_cospi(cu,units,MPFR_RNDU);
        } else {
            interval_times(al,au,mpc_realref(l),mpc_realref(u),mpc_imagref(w));
            interval_times(bl,bu,mpc_imagref(l),mpc_imagref(u),mpc_realref(w));
            mpfr_add(pl,al,bl,MPFR_RNDD);mpfr_add(pu,au,bu,MPFR_RNDU);
            mpfr_sub(width,pu,pl,MPFR_RNDU);
            if(mpfr_cmp_d(width,.5)>=0)continue;
            mpfr_sin(sl,pl,MPFR_RNDD);mpfr_sin(su,pl,MPFR_RNDU);
            mpfr_cos(cl,pl,MPFR_RNDD);mpfr_cos(cu,pl,MPFR_RNDU);
            mpfr_sin(ss,pu,MPFR_RNDD);if(mpfr_cmp(ss,sl)<0)mpfr_set(sl,ss,MPFR_RNDD);
            mpfr_sin(ss,pu,MPFR_RNDU);if(mpfr_cmp(ss,su)>0)mpfr_set(su,ss,MPFR_RNDU);
            mpfr_cos(cc,pu,MPFR_RNDD);if(mpfr_cmp(cc,cl)<0)mpfr_set(cl,cc,MPFR_RNDD);
            mpfr_cos(cc,pu,MPFR_RNDU);if(mpfr_cmp(cc,cu)>0)mpfr_set(cu,cc,MPFR_RNDU);
        }
        sine_sign=mpfr_sgn(sl);cosine_sign=mpfr_sgn(cl);
        mpfr_set_ui_2exp(threshold,1,-16384,MPFR_RNDN);
        int sine_ok=sine_sign==mpfr_sgn(su)&&((pi_phase&&mpfr_zero_p(sl)&&mpfr_zero_p(su))||(mpfr_cmpabs(sl,threshold)>0&&mpfr_cmpabs(su,threshold)>0));
        int cosine_ok=cosine_sign==mpfr_sgn(cu)&&((pi_phase&&mpfr_zero_p(cl)&&mpfr_zero_p(cu))||(mpfr_cmpabs(cl,threshold)>0&&mpfr_cmpabs(cu,threshold)>0));
        if(sine_ok&&cosine_ok){done=1;break;}
    }
    if(done==0){fprintf(stderr,"unresolved extreme power certificate\n");abort();}
    if(done==1) {
        uint64_t sign=UINT64_C(1)<<(precision-1),infinity=precision==64?UINT64_C(0x7ff0000000000000):UINT64_C(0x7f800000);
        int signs[]={cosine_sign,sine_sign};
        for(unsigned i=0;i<2;++i) {
            int negative=signs[i]<0;
            if(signs[i]==0){result[i]=0;continue;}
            if(growth_sign>0) {
                int to_infinity=mode==0||(mode==2&&!negative)||(mode==1&&negative);
                result[i]=(negative?sign:0)|(infinity-(uint64_t)!to_infinity);
            } else result[i]=(negative?sign:0)|((mode==2&&!negative)||(mode==1&&negative)?1:0);
        }
        *flags=growth_sign>0?8:16;*certificate_precision=working;
    }
    mpc_clear(l);mpc_clear(u);mpfr_clears(gl,gu,pl,pu,al,au,bl,bu,sl,su,cl,cu,ss,cc,width,threshold,units,(mpfr_ptr)0);
    return done==1;
}
int main(int argc,char **argv) {
    int acceptance=argc==2&&!strcmp(argv[1],"--accept");
    int compare=acceptance||(argc==2&&!strcmp(argv[1],"--compare"));if(argc>1&&!compare)return 2;
    Dl_info info;if(!dladdr((void *)mpc_get_version,&info)||!info.dli_fname)return 2;
    fprintf(stderr,"MPC %s MPFR %s library %s; strict component intervals 256..16384 bits\n",mpc_get_version(),mpfr_get_version(),info.dli_fname);
    mpc_t z,w,lower,upper;mpc_init2(z,256);mpc_init2(w,256);mpc_init2(lower,256);mpc_init2(upper,256);
    mpfr_rnd_t modes[]={MPFR_RNDN,MPFR_RNDD,MPFR_RNDU,MPFR_RNDZ};
    char line[384];unsigned function,precision,mode,dut_flags=0,dut_error=0;uint64_t x,y,u=0,v=0,dut[2]={0,0};
    uint64_t count=0,bounds=0,classes=0,effects=0,semantics=0,worst=0,policies=0,range_certificates=0;unsigned maximum=0,printed[19]={0},printed_effects[19]={0};
    while(fgets(line,sizeof(line),stdin)) {
        int fields=sscanf(line,"%u %u %u %" SCNx64 " %" SCNx64 " %" SCNx64 " %" SCNx64 " %x %u",&function,&precision,&mode,&x,&y,&dut[0],&dut[1],&dut_flags,&dut_error);
        if(function==18)fields=sscanf(line,"%u %u %u %" SCNx64 " %" SCNx64 " %" SCNx64 " %" SCNx64 " %" SCNx64 " %" SCNx64 " %x %u",&function,&precision,&mode,&x,&y,&u,&v,&dut[0],&dut[1],&dut_flags,&dut_error);
        if(fields!=(acceptance?9:compare?7:5)+(function==18?2:0)||function>18||(precision!=32&&precision!=64)||mode>3)return 3;
        mpfr_set_d(mpc_realref(z),input(x,precision),MPFR_RNDN);mpfr_set_d(mpc_imagref(z),input(y,precision),MPFR_RNDN);
        mpfr_set_d(mpc_realref(w),input(u,precision),MPFR_RNDN);mpfr_set_d(mpc_imagref(w),input(v,precision),MPFR_RNDN);
        // MPFR set_d(NaN) leaves an unspecified NaN sign. Preserve the
        // original descriptor explicitly instead of inheriting a prior row.
        if(mpfr_nan_p(mpc_realref(z)))mpfr_setsign(mpc_realref(z),mpc_realref(z),x>>(precision-1),MPFR_RNDN);
        if(mpfr_nan_p(mpc_imagref(z)))mpfr_setsign(mpc_imagref(z),mpc_imagref(z),y>>(precision-1),MPFR_RNDN);
        if(mpfr_nan_p(mpc_realref(w)))mpfr_setsign(mpc_realref(w),mpc_realref(w),u>>(precision-1),MPFR_RNDN);
        if(mpfr_nan_p(mpc_imagref(w)))mpfr_setsign(mpc_imagref(w),mpc_imagref(w),v>>(precision-1),MPFR_RNDN);
        uint64_t a[2],b[2];unsigned working;
        for(working=256;working<=16384;working*=2) {
            mpc_set_prec(lower,working);mpc_set_prec(upper,working);int directions[2];
            mpfr_clear_flags();complex_evaluate(function,lower,z,w,MPFR_RNDD,directions);
            a[0]=native(mpc_realref(lower),precision,modes[mode],directions[0]);a[1]=native(mpc_imagref(lower),precision,modes[mode],directions[1]);
            mpfr_clear_flags();complex_evaluate(function,upper,z,w,MPFR_RNDU,directions);
            b[0]=native(mpc_realref(upper),precision,modes[mode],directions[0]);b[1]=native(mpc_imagref(upper),precision,modes[mode],directions[1]);
            // Exact signed zero is not an ordered interval width. MPC chooses
            // its sign with the requested result rounding, which can differ
            // between the downward and upward endpoint calls (notably z^0).
            uint64_t sign_mask=UINT64_C(1)<<(precision-1);
            if(((a[0]|b[0])&~sign_mask)==0||((a[1]|b[1])&~sign_mask)==0) {
                mpc_t exact;mpc_init2(exact,working);int exact_directions[2];
                complex_evaluate(function,exact,z,w,modes[mode],exact_directions);
                for(unsigned part=0;part<2;++part)if(((a[part]|b[part])&~sign_mask)==0&&exact_directions[part]==0) {
                    mpfr_srcptr component=part?mpc_imagref(exact):mpc_realref(exact);
                    a[part]=b[part]=native(component,precision,modes[mode],0);
                }
                mpc_clear(exact);
            }
            if(a[0]==b[0]&&a[1]==b[1])break;
        }
        if(working>16384) {fprintf(stderr,"unresolved: %s",line);return 5;}
        uint64_t range_values[2];unsigned range_flags=0,range_precision=0;
        int range_certificate=extreme_tangent(function,z,precision,mode,range_values,&range_flags,&range_precision);
        if(!range_certificate)range_certificate=extreme_power(function,z,w,precision,mode,range_values,&range_flags,&range_precision);
        if(range_certificate) {
            if(range_certificates<32)printf("FINITE_RANGE_CERTIFICATE function=%u precision=%u mode=%u x=%016" PRIx64 " y=%016" PRIx64 " raw_MPC=%016" PRIx64 ",%016" PRIx64 " required=%016" PRIx64 ",%016" PRIx64 " phase_precision=%u\n",function,precision,mode,x,y,a[0],a[1],range_values[0],range_values[1],range_precision);
            a[0]=b[0]=range_values[0];a[1]=b[1]=range_values[1];++range_certificates;
        }
        if(compare) {
            uint64_t sign=UINT64_C(1)<<(precision-1),infinity=precision==64?UINT64_C(0x7ff0000000000000):UINT64_C(0x7f800000),quiet=precision==64?UINT64_C(0x8000000000000):UINT64_C(0x400000);
            // D155 C23 G.6.3.1: cacosh(+-0+iNaN) has an imaginary
            // half-pi component; MPC1.4.1 instead returns imaginary NaN.
            if(function==16&&(x&(sign-1))==0&&(y&(sign-1))>infinity) {
                uint64_t raw=a[1];mpfr_t lo,hi;mpfr_init2(lo,256);mpfr_init2(hi,256);
                int ld=mpfr_const_pi(lo,MPFR_RNDD),hd=mpfr_const_pi(hi,MPFR_RNDU);
                mpfr_div_2ui(lo,lo,1,MPFR_RNDD);mpfr_div_2ui(hi,hi,1,MPFR_RNDU);
                uint64_t left=native(lo,precision,modes[mode],ld),right=native(hi,precision,modes[mode],hd);
                if(left!=right)abort();
                a[1]=left;
                printf("SEMANTIC_DESCRIPTOR C23_cacosh_zero_nan function=%u precision=%u mode=%u x=%016" PRIx64 " y=%016" PRIx64 " raw_MPC_imag=%016" PRIx64 " required_imag=%016" PRIx64 "\n",function,precision,mode,x,y,raw,a[1]);
                ++policies;mpfr_clear(lo);mpfr_clear(hi);
            }
            int signaling=((x&(sign-1))>infinity&&!(x&quiet))||((y&(sign-1))>infinity&&!(y&quiet));
            if(function==18)signaling|=((u&(sign-1))>infinity&&!(u&quiet))||((v&(sign-1))>infinity&&!(v&quiet));
            if(function==0&&signaling&&((x&(sign-1))==infinity||(y&(sign-1))==infinity)) {
                uint64_t expected=((x&(sign-1))>infinity?x:y)|quiet;
                if(dut[0]!=expected)return 8;
                a[0]=expected;++policies;
            }
            for(unsigned component=0;component<2;++component) {
                int wc=category(a[component],precision),gc=category(dut[component],precision);
                int fail=wc!=gc||((wc==0||wc==3)&&a[component]!=dut[component]);uint64_t error=0;
                if(wc<3&&gc<3) {uint64_t l=ordered(a[component],precision),r=ordered(dut[component],precision);error=l>r?l-r:r-l;if(error>worst)worst=error;}
                if((fail||error>1)&&printed[function]++<64)printf("FAILED function=%u precision=%u mode=%u x=%016" PRIx64 " y=%016" PRIx64 " u=%016" PRIx64 " v=%016" PRIx64 " component=%u DUT=%016" PRIx64 " certified=%016" PRIx64 " ulp=%" PRIu64 " class=%d\n",function,precision,mode,x,y,u,v,component,dut[component],a[component],error,fail);
                bounds+=error>1;classes+=fail;
            }
            if(acceptance) {
                int input_nan=(x&(sign-1))>infinity||(y&(sign-1))>infinity;
                if(function==18)input_nan|=(u&(sign-1))>infinity||(v&(sign-1))>infinity;
                uint64_t values[2];
                unsigned flags=input_nan?(signaling?1:0):range_certificate?range_flags:native_effects(function,z,w,precision,modes[mode],values);
                unsigned error=input_nan?0:flags&1?1:flags&4?2:flags&8?3:flags&16?4:0;
                if(!input_nan&&!range_certificate)for(unsigned part=0;part<2;++part)if(values[part]!=a[part]) {
                    fprintf(stderr,"MPC interval/native-emulation disagreement function=%u precision=%u mode=%u x=%016" PRIx64 " y=%016" PRIx64 " part=%u native=%016" PRIx64 " interval=%016" PRIx64 "\n",function,precision,mode,x,y,part,values[part],a[part]);return 9;
                }
                int effect=(dut_flags&0x1d)!=flags,semantic=dut_error!=error;
                if((effect||semantic)&&printed_effects[function]++<64)printf("FAILED effects function=%u precision=%u mode=%u x=%016" PRIx64 " y=%016" PRIx64 " u=%016" PRIx64 " v=%016" PRIx64 " DUT_flags=%x expected_flags=%x DUT_error=%u expected_error=%u\n",function,precision,mode,x,y,u,v,dut_flags,flags,dut_error,error);
                effects+=effect;semantics+=semantic;
            }
            ++count;if(working>maximum)maximum=working;
        } else printf("%u %u %u %016" PRIx64 " %016" PRIx64 " %016" PRIx64 " %016" PRIx64 " %u\n",function,precision,mode,x,y,a[0],a[1],working);
    }
    mpc_clear(z);mpc_clear(w);mpc_clear(lower);mpc_clear(upper);
    if(compare)printf("SUMMARY count=%" PRIu64 " worst_ulp=%" PRIu64 " bound_failures=%" PRIu64 " class_failures=%" PRIu64 " effect_failures=%" PRIu64 " semantic_failures=%" PRIu64 " policy_cases=%" PRIu64 " finite_range_certificates=%" PRIu64 " max_precision=%u\n",count,worst,bounds,classes,effects,semantics,policies,range_certificates,maximum);
    return ferror(stdin)||ferror(stdout)?1:(bounds||classes||effects||semantics?7:0);
}
