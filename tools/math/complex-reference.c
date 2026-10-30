// D139 native C99 complex reference shim. No Microsoft aggregate ABI calls.
#define _GNU_SOURCE
#include <complex.h>
#include <dlfcn.h>
#include <errno.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xmmintrin.h>
typedef union { double value;uint64_t bits; } D;
typedef union { float value;uint32_t bits; } F;
static void *symbols[19][2];
static void call(unsigned function,unsigned single,uint64_t x,uint64_t y,uint64_t u,uint64_t v,uint64_t *real,uint64_t *imaginary) {
    *imaginary=0;
    if(single) {
        F a={.bits=(uint32_t)x},b={.bits=(uint32_t)y},r,i;float _Complex z,result;
        __real__ z=a.value;__imag__ z=b.value;
        if(function<2)r.value=((float(*)(float _Complex))symbols[function][1])(z);
        else { if(function==18) { F c={.bits=(uint32_t)u},d={.bits=(uint32_t)v};float _Complex w;__real__ w=c.value;__imag__ w=d.value;result=((float _Complex(*)(float _Complex,float _Complex))symbols[function][1])(z,w); }
               else { result=((float _Complex(*)(float _Complex))symbols[function][1])(z); }r.value=__real__ result;i.value=__imag__ result;*imaginary=i.bits; }
        *real=r.bits;
    } else {
        D a={.bits=x},b={.bits=y},r,i;double _Complex z,result;
        __real__ z=a.value;__imag__ z=b.value;
        if(function<2)r.value=((double(*)(double _Complex))symbols[function][0])(z);
        else { if(function==18) { D c={.bits=u},d={.bits=v};double _Complex w;__real__ w=c.value;__imag__ w=d.value;result=((double _Complex(*)(double _Complex,double _Complex))symbols[function][0])(z,w); }
               else { result=((double _Complex(*)(double _Complex))symbols[function][0])(z); }r.value=__real__ result;i.value=__imag__ result;*imaginary=i.bits; }
        *real=r.bits;
    }
}
int main(void) {
    void *library=dlopen("libm.so.6",RTLD_NOW|RTLD_LOCAL);if(!library)return 2;
    const char *names[19][2]={{"cabs","cabsf"},{"carg","cargf"},{"csqrt","csqrtf"},{"cexp","cexpf"},{"clog","clogf"},{"clog10","clog10f"},{"csin","csinf"},{"ccos","ccosf"},{"ctan","ctanf"},{"csinh","csinhf"},{"ccosh","ccoshf"},{"ctanh","ctanhf"},{"casin","casinf"},{"cacos","cacosf"},{"catan","catanf"},{"casinh","casinhf"},{"cacosh","cacoshf"},{"catanh","catanhf"},{"cpow","cpowf"}};
    for(unsigned function=0;function<19;++function)for(unsigned single=0;single<2;++single) {
        Dl_info info;void *p=dlsym(library,names[function][single]);
        if(!p||!dladdr(p,&info)||!strstr(info.dli_fname,"/libm.so"))return 3;
        symbols[function][single]=p;fprintf(stderr,"reference %s %s %p\n",names[function][single],info.dli_fname,p);
    }
    char line[256];unsigned function,precision,mode;uint64_t x,y,u=0,v=0;
    while(fgets(line,sizeof(line),stdin)) {
        int fields=sscanf(line,"%u %u %u %" SCNx64 " %" SCNx64 " %" SCNx64 " %" SCNx64,&function,&precision,&mode,&x,&y,&u,&v);
        if(fields!=(function==18?7:5)||function>18||(precision!=32&&precision!=64)||mode>3)return 4;
        uint64_t real,imaginary,sticky_real,sticky_imaginary;
        _mm_setcsr(0x1f80|(mode<<13));errno=7103;
        call(function,precision==32,x,y,u,v,&real,&imaginary);
        unsigned flags=_mm_getcsr()&63;int error=errno;
        _mm_setcsr(0x1fa1|(mode<<13));errno=7103;
        call(function,precision==32,x,y,u,v,&sticky_real,&sticky_imaginary);
        unsigned sticky_flags=_mm_getcsr()&63;int sticky_error=errno;
        if(sticky_real!=real||sticky_imaginary!=imaginary||sticky_flags!=(flags|0x21)||sticky_error!=error)return 5;
        printf("%016" PRIx64 " %016" PRIx64 " %x %d\n",real,imaginary,flags,error);fflush(stdout);
    }
    return ferror(stdin)||ferror(stdout)||dlclose(library);
}
