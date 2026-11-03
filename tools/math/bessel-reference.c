/* D159 HOST ONLY. Independent directed-interval contour quadrature.
 * No DUT coefficients or production dependency. See bessel-reference.md.
 */
#include <mpfr.h>
#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { mpfr_t lo,hi; } BR;
typedef struct { BR re,im; } BC;
static mpfr_prec_t bprec;
static mpfr_t scratch[8];
static BR products[4];
static BC temporary;
static void ri(BR *a){mpfr_init2(a->lo,bprec);mpfr_init2(a->hi,bprec);}
static void rc(BR *a){mpfr_clear(a->lo);mpfr_clear(a->hi);}
static void ci(BC *a){ri(&a->re);ri(&a->im);}
static void cc(BC *a){rc(&a->re);rc(&a->im);}
static void rs(BR *a,const BR *b){mpfr_set(a->lo,b->lo,MPFR_RNDD);mpfr_set(a->hi,b->hi,MPFR_RNDU);}
static void ru(BR *a,unsigned long n){mpfr_set_ui(a->lo,n,MPFR_RNDD);mpfr_set_ui(a->hi,n,MPFR_RNDU);}
static void rp(BR *a,mpfr_srcptr x){mpfr_set(a->lo,x,MPFR_RNDD);mpfr_set(a->hi,x,MPFR_RNDU);}
static void ra(BR *z,const BR *a,const BR *b){mpfr_add(z->lo,a->lo,b->lo,MPFR_RNDD);mpfr_add(z->hi,a->hi,b->hi,MPFR_RNDU);}
static void rn(BR *z,const BR *a){mpfr_neg(scratch[4],a->hi,MPFR_RNDD);mpfr_neg(z->hi,a->lo,MPFR_RNDU);mpfr_set(z->lo,scratch[4],MPFR_RNDD);}
static void rd(BR *z,const BR *a,const BR *b){mpfr_sub(scratch[4],a->lo,b->hi,MPFR_RNDD);mpfr_sub(z->hi,a->hi,b->lo,MPFR_RNDU);mpfr_set(z->lo,scratch[4],MPFR_RNDD);}
static void rm(BR *z,const BR *a,const BR *b){
    mpfr_mul(scratch[0],a->lo,b->lo,MPFR_RNDD);mpfr_mul(scratch[1],a->lo,b->hi,MPFR_RNDD);
    mpfr_mul(scratch[2],a->hi,b->lo,MPFR_RNDD);mpfr_mul(scratch[3],a->hi,b->hi,MPFR_RNDD);
    mpfr_set(scratch[4],scratch[0],MPFR_RNDD);for(int i=1;i<4;i++)if(mpfr_less_p(scratch[i],scratch[4]))mpfr_set(scratch[4],scratch[i],MPFR_RNDD);
    mpfr_mul(scratch[0],a->lo,b->lo,MPFR_RNDU);mpfr_mul(scratch[1],a->lo,b->hi,MPFR_RNDU);
    mpfr_mul(scratch[2],a->hi,b->lo,MPFR_RNDU);mpfr_mul(scratch[3],a->hi,b->hi,MPFR_RNDU);
    mpfr_set(scratch[5],scratch[0],MPFR_RNDU);for(int i=1;i<4;i++)if(mpfr_greater_p(scratch[i],scratch[5]))mpfr_set(scratch[5],scratch[i],MPFR_RNDU);
    mpfr_set(z->lo,scratch[4],MPFR_RNDD);mpfr_set(z->hi,scratch[5],MPFR_RNDU);
}
static void rv(BR *z,const BR *a,const BR *b){
    if(mpfr_sgn(b->lo)<=0){fprintf(stderr,"reference interval division crosses zero\n");abort();}
    mpfr_ui_div(scratch[6],1,b->hi,MPFR_RNDD);mpfr_ui_div(scratch[7],1,b->lo,MPFR_RNDU);
    BR inverse;ri(&inverse);mpfr_set(inverse.lo,scratch[6],MPFR_RNDD);mpfr_set(inverse.hi,scratch[7],MPFR_RNDU);rm(z,a,&inverse);rc(&inverse);
}
static void rui(BR *z,const BR *a,unsigned long n){mpfr_mul_ui(z->lo,a->lo,n,MPFR_RNDD);mpfr_mul_ui(z->hi,a->hi,n,MPFR_RNDU);}
static void rdi(BR *z,const BR *a,unsigned long n){mpfr_div_ui(z->lo,a->lo,n,MPFR_RNDD);mpfr_div_ui(z->hi,a->hi,n,MPFR_RNDU);}
static void rab(mpfr_ptr out,const BR *a){mpfr_abs(scratch[6],a->lo,MPFR_RNDU);mpfr_abs(scratch[7],a->hi,MPFR_RNDU);mpfr_max(out,scratch[6],scratch[7],MPFR_RNDU);}
static void rexp(BR *z,const BR *a){mpfr_exp(z->lo,a->lo,MPFR_RNDD);mpfr_exp(z->hi,a->hi,MPFR_RNDU);}
static void rsqrt(BR *z,const BR *a){mpfr_sqrt(z->lo,a->lo,MPFR_RNDD);mpfr_sqrt(z->hi,a->hi,MPFR_RNDU);}
static void racosh(BR *z,const BR *a){mpfr_acosh(z->lo,a->lo,MPFR_RNDD);mpfr_acosh(z->hi,a->hi,MPFR_RNDU);}
static void racos(BR *z,const BR *a){mpfr_acos(scratch[4],a->hi,MPFR_RNDD);mpfr_acos(z->hi,a->lo,MPFR_RNDU);mpfr_set(z->lo,scratch[4],MPFR_RNDD);}
static void rtrig(BR *z,const BR *a,int cosine){
    /* Both real sine and cosine are globally 1-Lipschitz. */
    mpfr_add(scratch[0],a->lo,a->hi,MPFR_RNDN);mpfr_div_2ui(scratch[0],scratch[0],1,MPFR_RNDN);
    mpfr_sub(scratch[1],scratch[0],a->lo,MPFR_RNDU);mpfr_sub(scratch[2],a->hi,scratch[0],MPFR_RNDU);mpfr_max(scratch[1],scratch[1],scratch[2],MPFR_RNDU);
    if(cosine){mpfr_cos(scratch[2],scratch[0],MPFR_RNDD);mpfr_cos(scratch[3],scratch[0],MPFR_RNDU);}
    else {mpfr_sin(scratch[2],scratch[0],MPFR_RNDD);mpfr_sin(scratch[3],scratch[0],MPFR_RNDU);}
    mpfr_sub(z->lo,scratch[2],scratch[1],MPFR_RNDD);mpfr_add(z->hi,scratch[3],scratch[1],MPFR_RNDU);
    if(mpfr_cmp_si(z->lo,-1)<0)mpfr_set_si(z->lo,-1,MPFR_RNDD);
    if(mpfr_cmp_ui(z->hi,1)>0)mpfr_set_ui(z->hi,1,MPFR_RNDU);
}
static void cs(BC *z,const BC *a){rs(&z->re,&a->re);rs(&z->im,&a->im);}
static void cz(BC *z){ru(&z->re,0);ru(&z->im,0);}
static void ca(BC *z,const BC *a,const BC *b){ra(&z->re,&a->re,&b->re);ra(&z->im,&a->im,&b->im);}
static void cd(BC *z,const BC *a,const BC *b){rd(&z->re,&a->re,&b->re);rd(&z->im,&a->im,&b->im);}
static void cm(BC *z,const BC *a,const BC *b){
    rm(&products[0],&a->re,&b->re);rm(&products[1],&a->im,&b->im);
    rm(&products[2],&a->re,&b->im);rm(&products[3],&a->im,&b->re);
    rd(&temporary.re,&products[0],&products[1]);ra(&temporary.im,&products[2],&products[3]);cs(z,&temporary);
}
static void cr(BC *z,const BC *a,const BR *r){rm(&z->re,&a->re,r);rm(&z->im,&a->im,r);}
static void cui(BC *z,const BC *a,unsigned long n){rui(&z->re,&a->re,n);rui(&z->im,&a->im,n);}
static void cdi(BC *z,const BC *a,unsigned long n){rdi(&z->re,&a->re,n);rdi(&z->im,&a->im,n);}
static void cab(mpfr_ptr out,const BC *a){rab(out,&a->re);rab(scratch[0],&a->im);mpfr_add(out,out,scratch[0],MPFR_RNDU);}
static void cexponential(BC *z,const BC *a){
    BR e,c,s;ri(&e);ri(&c);ri(&s);rexp(&e,&a->re);rtrig(&c,&a->im,1);rtrig(&s,&a->im,0);rm(&z->re,&e,&c);rm(&z->im,&e,&s);rc(&e);rc(&c);rc(&s);
}
static void chyper(BC *sh,BC *ch,const BC *a){
    BR s,c,si,co;ri(&s);ri(&c);ri(&si);ri(&co);
    mpfr_sinh(s.lo,a->re.lo,MPFR_RNDD);mpfr_sinh(s.hi,a->re.hi,MPFR_RNDU);
    if(mpfr_sgn(a->re.lo)>=0){mpfr_cosh(c.lo,a->re.lo,MPFR_RNDD);mpfr_cosh(c.hi,a->re.hi,MPFR_RNDU);}
    else if(mpfr_sgn(a->re.hi)<=0){mpfr_cosh(c.lo,a->re.hi,MPFR_RNDD);mpfr_cosh(c.hi,a->re.lo,MPFR_RNDU);}
    else {mpfr_set_ui(c.lo,1,MPFR_RNDD);mpfr_abs(scratch[0],a->re.lo,MPFR_RNDU);mpfr_abs(scratch[1],a->re.hi,MPFR_RNDU);mpfr_max(scratch[0],scratch[0],scratch[1],MPFR_RNDU);mpfr_cosh(c.hi,scratch[0],MPFR_RNDU);}
    rtrig(&si,&a->im,0);rtrig(&co,&a->im,1);
    rm(&sh->re,&s,&co);rm(&sh->im,&c,&si);rm(&ch->re,&c,&co);rm(&ch->im,&s,&si);
    rc(&s);rc(&c);rc(&si);rc(&co);
}
static void widen(BR *a,mpfr_srcptr error){mpfr_sub(a->lo,a->lo,error,MPFR_RNDD);mpfr_add(a->hi,a->hi,error,MPFR_RNDU);}

/* Integrate exp(x*sinh(w)-n*w-offset) dw on an affine finite contour.
 * A Cauchy circle of radius 4r bounds each local Taylor remainder. */
static void integrate(BC *out,const BC *left,const BC *right,const BR *x,unsigned long n,const BR *offset,unsigned pieces,unsigned degree){
    BC *e=calloc(degree+1,sizeof(*e)),*f=calloc(degree+1,sizeof(*f));if(!e||!f)abort();
    for(unsigned k=0;k<=degree;k++){ci(&e[k]);ci(&f[k]);}
    BC step,center,sh,ch,power,term,sum,value;ci(&step);ci(&center);ci(&sh);ci(&ch);ci(&power);ci(&term);ci(&sum);ci(&value);
    BR a,r,R;ri(&a);ri(&r);ri(&R);ru(&r,1);rdi(&r,&r,2*pieces);rui(&R,&r,4);
    mpfr_t bound,tail,norm,phase,Rpower,rad,derivative,error;mpfr_inits2(bprec,bound,tail,norm,phase,Rpower,rad,derivative,error,(mpfr_ptr)0);
    cd(&step,right,left);cz(out);
    for(unsigned segment=0;segment<pieces;segment++){
        cui(&center,&step,2*segment+1);cdi(&center,&center,2*pieces);ca(&center,&center,left);
        chyper(&sh,&ch,&center);cr(&e[0],&sh,x);cui(&term,&center,n);cd(&e[0],&e[0],&term);rd(&e[0].re,&e[0].re,offset);
        cr(&term,&ch,x);mpfr_sub_ui(term.re.lo,term.re.lo,n,MPFR_RNDD);mpfr_sub_ui(term.re.hi,term.re.hi,n,MPFR_RNDU);cm(&e[1],&term,&step);
        cs(&power,&step);
        for(unsigned k=2;k<=degree;k++){cm(&power,&power,&step);cdi(&power,&power,k);cm(&term,&power,k&1?&ch:&sh);cr(&e[k],&term,x);}
        cexponential(&f[0],&e[0]);
        for(unsigned k=1;k<=degree;k++){
            cz(&sum);for(unsigned j=1;j<=k;j++){cm(&term,&e[j],&f[k-j]);cui(&term,&term,j);ca(&sum,&sum,&term);}cdi(&f[k],&sum,k);
        }
        cs(&sum,&f[0]);rs(&a,&r);rm(&a,&a,&r);ru(&r,1);rdi(&r,&r,2*pieces);
        /* Horner evaluation of the even Taylor integral coefficients. */
        cz(&sum);
        unsigned even=degree&~1u;
        for(int k=(int)even;k>=0;k-=2){cr(&sum,&sum,&a);cdi(&term,&f[k],(unsigned)k+1);ca(&sum,&sum,&term);}
        rui(&a,&r,2);cr(&sum,&sum,&a);cm(&sum,&sum,&step);ca(out,out,&sum);

        /* |E(z)-E(center)| <= sum_{j=1}^{16}|E_j| R^j +
         * x exp(|center|+|step|R) (|step|R)^17/17!. */
        mpfr_set(bound,e[0].re.hi,MPFR_RNDU);mpfr_set_ui(Rpower,1,MPFR_RNDU);
        for(unsigned j=1;j<=16;j++){mpfr_mul(Rpower,Rpower,R.hi,MPFR_RNDU);cab(norm,&e[j]);mpfr_mul(norm,norm,Rpower,MPFR_RNDU);mpfr_add(bound,bound,norm,MPFR_RNDU);}
        cab(norm,&step);mpfr_mul(rad,norm,R.hi,MPFR_RNDU);cab(phase,&center);mpfr_add(phase,phase,rad,MPFR_RNDU);mpfr_exp(phase,phase,MPFR_RNDU);
        mpfr_pow_ui(tail,rad,17,MPFR_RNDU);for(unsigned k=2;k<=17;k++)mpfr_div_ui(tail,tail,k,MPFR_RNDU);mpfr_mul(tail,tail,x->hi,MPFR_RNDU);mpfr_mul(tail,tail,phase,MPFR_RNDU);mpfr_add(bound,bound,tail,MPFR_RNDU);
        mpfr_exp(error,bound,MPFR_RNDU);mpfr_div_2ui(error,error,2*(degree+1),MPFR_RNDU);mpfr_mul_ui(error,error,4,MPFR_RNDU);mpfr_div_ui(error,error,3,MPFR_RNDU);
        mpfr_mul(error,error,r.hi,MPFR_RNDU);mpfr_mul_ui(error,error,2,MPFR_RNDU);cab(norm,&step);mpfr_mul(error,error,norm,MPFR_RNDU);
        widen(&out->re,error);widen(&out->im,error);
        ru(&r,1);rdi(&r,&r,2*pieces);
    }
    mpfr_clears(bound,tail,norm,phase,Rpower,rad,derivative,error,(mpfr_ptr)0);rc(&a);rc(&r);rc(&R);
    cc(&step);cc(&center);cc(&sh);cc(&ch);cc(&power);cc(&term);cc(&sum);cc(&value);
    for(unsigned k=0;k<=degree;k++){cc(&e[k]);cc(&f[k]);}free(e);free(f);
}

/* Positive x and positive order >=4096 only. Bounds are mathematical output
 * intervals; caller must decide native rounding/effects from the entire bounds.
 * Returns 1 for an enclosure, 0 for an explicitly unsupported region. */
int minwine_bessel_interval(mpfr_ptr lower,mpfr_ptr upper,unsigned long n,mpfr_srcptr input,int second){
    if(n<4096||n>UINT64_C(2147483648)||!mpfr_number_p(input)||mpfr_sgn(input)<=0)return 0;
    /* The separately proved saturation region is handled by the caller. */
    if(mpfr_cmp_ui_2exp(input,n,-1)<=0)return 0;
    bprec=mpfr_get_prec(lower);if(bprec<512)bprec=512;
    if(mpfr_get_exp(input)+512>bprec)bprec=mpfr_get_exp(input)+512;
    mpfr_exp_t saved_emin=mpfr_get_emin(),saved_emax=mpfr_get_emax();
    if(mpfr_set_emin(mpfr_get_emin_min())||mpfr_set_emax(mpfr_get_emax_max()))abort();
    for(int i=0;i<8;i++)mpfr_init2(scratch[i],bprec);
    for(int i=0;i<4;i++)ri(&products[i]);
    ci(&temporary);
    BR x,order,h,v,a,b,s,root,pi,zero,result,chi,factor,tail;BR *items[]={&x,&order,&h,&v,&a,&b,&s,&root,&pi,&zero,&result,&chi,&factor,&tail};
    for(unsigned i=0;i<sizeof(items)/sizeof(items[0]);i++)ri(items[i]);
    BC left,right,I,J;ci(&left);ci(&right);ci(&I);ci(&J);rp(&x,input);ru(&order,n);ru(&zero,0);
    mpfr_const_pi(pi.lo,MPFR_RNDD);mpfr_const_pi(pi.hi,MPFR_RNDU);
    ru(&a,2);rv(&h,&a,&order);mpfr_cbrt(h.lo,h.lo,MPFR_RNDD);mpfr_cbrt(h.hi,h.hi,MPFR_RNDU);rd(&a,&x,&order);rm(&v,&a,&h);
    int handled=1;
    if(mpfr_cmp_si(v.lo,-24)>=0&&mpfr_cmp_ui(v.hi,24)<=0){
        /* D159 near-turning contours, with discarded absolute tails <2^-2000. */
        cz(&left);cz(&right);rui(&left.re,&h,20);rn(&left.re,&left.re);integrate(&I,&left,&right,&x,n,&zero,80,128);
        /* This contour is exactly real, so its imaginary integral is zero. */
        ru(&I.im,0);
        rui(&right.re,&h,14);ru(&a,3);rsqrt(&a,&a);rm(&right.im,&right.re,&a);cz(&left);integrate(&J,&left,&right,&x,n,&zero,56,128);
        ca(&I,&I,&J);mpfr_set_ui_2exp(scratch[0],1,-2000,MPFR_RNDU);widen(&I.re,scratch[0]);widen(&I.im,scratch[0]);
        if(second){rn(&result,&I.re);rv(&result,&result,&pi);}else rv(&result,&I.im,&pi);
    }else if(mpfr_cmp(x.hi,order.lo)<0){
        /* Recessive J: shifted circular coefficient contour. */
        rd(&a,&order,&x);ra(&b,&order,&x);rm(&s,&a,&b);rsqrt(&s,&s);rsqrt(&root,&s);
        rv(&a,&order,&x);racosh(&a,&a);rm(&chi,&order,&a);rd(&chi,&chi,&s);
        if(!second){
            cz(&left);cz(&right);rs(&left.re,&a);rs(&right.re,&a);ru(&b,32);rv(&right.im,&b,&root);rn(&b,&chi);
            integrate(&I,&left,&right,&x,n,&b,128,96);
            mpfr_set_ui_2exp(scratch[0],1,-270,MPFR_RNDU);mpfr_div(scratch[0],scratch[0],root.lo,MPFR_RNDU);widen(&I.im,scratch[0]);
            rn(&b,&chi);rexp(&factor,&b);rm(&result,&I.im,&factor);rv(&result,&result,&pi);
        }else{
            /* Dominant real saddle. Keep the separate contour correction bound. */
            rn(&a,&a);cz(&left);cz(&right);ru(&b,32);rv(&b,&b,&root);rd(&left.re,&a,&b);ra(&right.re,&a,&b);
            if(mpfr_sgn(right.re.lo)>0)mpfr_set_zero(right.re.lo,1);
            if(mpfr_sgn(right.re.hi)>0)mpfr_set_zero(right.re.hi,1);
            integrate(&I,&left,&right,&x,n,&chi,256,96);
            mpfr_set_ui_2exp(scratch[0],1,-270,MPFR_RNDU);mpfr_div(scratch[0],scratch[0],root.lo,MPFR_RNDU);widen(&I.re,scratch[0]);
            rexp(&factor,&chi);rm(&result,&I.re,&factor);rn(&result,&result);rv(&result,&result,&pi);
            rd(&a,&order,&x);mpfr_ui_div(scratch[0],3,a.lo,MPFR_RNDU);mpfr_div(scratch[0],scratch[0],pi.lo,MPFR_RNDU);widen(&result,scratch[0]);
        }
    }else if(mpfr_cmp(x.lo,order.hi)>0){
        /* Oscillatory Gaussian saddle t=i*acos(n/x)+(1+i)*u/sqrt(s). */
        rd(&a,&x,&order);ra(&b,&x,&order);rm(&s,&a,&b);rsqrt(&s,&s);rsqrt(&root,&s);rv(&a,&order,&x);racos(&a,&a);
        ru(&b,32);rv(&b,&b,&root);cz(&left);cz(&right);
        mpfr_min(left.re.lo,a.lo,b.lo,MPFR_RNDD);mpfr_min(left.re.hi,a.hi,b.hi,MPFR_RNDU);rn(&left.re,&left.re);ra(&left.im,&a,&left.re);
        rs(&right.re,&b);ra(&right.im,&a,&b);
        integrate(&I,&left,&right,&x,n,&zero,256,96);
        mpfr_set_ui_2exp(scratch[0],1,-430,MPFR_RNDU);mpfr_div(scratch[0],scratch[0],root.lo,MPFR_RNDU);widen(&I.re,scratch[0]);widen(&I.im,scratch[0]);
        {
            /* The remaining left contour is real, positive and monotone. */
            mpfr_sinh(chi.lo,a.lo,MPFR_RNDD);mpfr_sinh(chi.hi,a.hi,MPFR_RNDU);rm(&chi,&chi,&x);rm(&factor,&a,&order);rd(&chi,&factor,&chi);rexp(&chi,&chi);
            mpfr_cosh(factor.lo,a.lo,MPFR_RNDD);mpfr_cosh(factor.hi,a.hi,MPFR_RNDU);rm(&factor,&factor,&x);rd(&factor,&factor,&order);rv(&tail,&chi,&factor);mpfr_add(I.re.hi,I.re.hi,tail.hi,MPFR_RNDU);
        }
        if(second){rn(&result,&I.re);rv(&result,&result,&pi);}else rv(&result,&I.im,&pi);
    }else handled=0;
    if(handled){mpfr_set(lower,result.lo,MPFR_RNDD);mpfr_set(upper,result.hi,MPFR_RNDU);}
    for(unsigned i=0;i<sizeof(items)/sizeof(items[0]);i++)rc(items[i]);
    cc(&left);cc(&right);cc(&I);cc(&J);
    for(int i=0;i<8;i++)mpfr_clear(scratch[i]);
    for(int i=0;i<4;i++)rc(&products[i]);
    cc(&temporary);
    if(mpfr_set_emin(saved_emin)||mpfr_set_emax(saved_emax))abort();
    return handled;
}

#ifndef MINWINE_BESSEL_REFERENCE_LIBRARY
typedef union {uint64_t bits;double value;} BD;
typedef union {uint32_t bits;float value;} BF;
int main(void){
    char name[16];unsigned precision,mode;uint64_t bits;long n,previous_n=0;int previous_second=-1;
    mpfr_t x,previous_x,lo,hi;mpfr_inits2(768,x,previous_x,lo,hi,(mpfr_ptr)0);
    const mpfr_rnd_t modes[]={MPFR_RNDN,MPFR_RNDD,MPFR_RNDU,MPFR_RNDZ};
    while(scanf("%15s %u %u %"SCNx64" %ld",name,&precision,&mode,&bits,&n)==5){
        if((precision!=64&&precision!=32)||mode>3||n<4096)return 2;
        BD a={.bits=bits};BF f={.bits=(uint32_t)bits};mpfr_set_d(x,precision==64?a.value:f.value,MPFR_RNDN);
        int second=!strcmp(name,"yn");
        if(previous_n!=n||previous_second!=second||mpfr_cmp(x,previous_x)){
            if(!minwine_bessel_interval(lo,hi,(unsigned long)n,x,second))return 3;
            previous_n=n;previous_second=second;mpfr_set(previous_x,x,MPFR_RNDN);
        }
        uint64_t l,h;
        if(precision==64){BD p={.value=mpfr_get_d(lo,modes[mode])},q={.value=mpfr_get_d(hi,modes[mode])};l=p.bits;h=q.bits;}
        else {BF p={.value=mpfr_get_flt(lo,modes[mode])},q={.value=mpfr_get_flt(hi,modes[mode])};l=p.bits;h=q.bits;}
        printf("%s %u %u %016"PRIx64" %ld %016"PRIx64" %016"PRIx64" %s\n",name,precision,mode,bits,n,l,h,l==h?"CERTIFIED":"UNDECIDED");fflush(stdout);
    }
    mpfr_clears(x,previous_x,lo,hi,(mpfr_ptr)0);return 0;
}
#endif
