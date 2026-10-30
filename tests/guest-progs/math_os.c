// level: crt
// cflags: -fms-extensions -fno-builtin
// D154 alias ABI replay; mathematical acceptance is independently MPFR/MPC gated.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <xmmintrin.h>
#include <excpt.h>
#include "math_common_boundaries.h"
#include "math_binary_boundaries.h"
typedef union { uint64_t u;double d; } D;
typedef union { uint32_t u;float f; } F;
typedef struct { double re,im; } Complex;
typedef struct { const char *name,*base;unsigned single,kind; } Exposure;
#include "math_os_descriptors.h"
#include "math_os_boundaries.h"
static int *app_error,*os_error,*other_error;
static unsigned long *app_dos,*other_dos;
static int (__cdecl *os_get_dos)(unsigned long *),(__cdecl *os_set_dos)(unsigned long);
static unsigned mask;
static uint64_t calls;
static unsigned app_invalid_calls,os_invalid_calls,os_local_calls,matherr_calls;
static uint64_t next(uint64_t *s) {
    uint64_t v=(*s+=UINT64_C(0x9e3779b97f4a7c15));
    v=(v^(v>>30))*UINT64_C(0xbf58476d1ce4e5b9);v=(v^(v>>27))*UINT64_C(0x94d049bb133111eb);return v^(v>>31);
}
static unsigned short cw87(void) { unsigned short v;__asm__ volatile("fnstcw %0":"=m"(v));return v; }
static unsigned short sw87(void) { unsigned short v;__asm__ volatile("fnstsw %0":"=m"(v));return v; }
static uint64_t invoke(FARPROC fn,const Exposure *e,const uint64_t bits[3],int n,uint64_t *part,int *exponent) {
    D a={.u=bits[0]},b={.u=bits[1]},c={.u=bits[2]},r;
    F x={.u=(uint32_t)bits[0]},y={.u=(uint32_t)bits[1]},z={.u=(uint32_t)bits[2]},s;
    switch(e->kind) {
    case 0:if(e->single){s.f=((float(__cdecl *)(float))fn)(x.f);return s.u;}r.d=((double(__cdecl *)(double))fn)(a.d);return r.u;
    case 1:if(e->single){s.f=((float(__cdecl *)(float,float))fn)(x.f,y.f);return s.u;}r.d=((double(__cdecl *)(double,double))fn)(a.d,b.d);return r.u;
    case 2:if(e->single){s.f=((float(__cdecl *)(float,int))fn)(x.f,n);return s.u;}r.d=((double(__cdecl *)(double,int))fn)(a.d,n);return r.u;
    case 3:if(e->single){s.f=((float(__cdecl *)(float,float,float))fn)(x.f,y.f,z.f);return s.u;}r.d=((double(__cdecl *)(double,double,double))fn)(a.d,b.d,c.d);return r.u;
    case 4:if(e->single)return (uint64_t)(int64_t)((int(__cdecl *)(float))fn)(x.f);return (uint64_t)(int64_t)((int(__cdecl *)(double))fn)(a.d);
    case 5:if(e->single)return (uint64_t)((int64_t(__cdecl *)(float))fn)(x.f);return (uint64_t)((int64_t(__cdecl *)(double))fn)(a.d);
    case 6:r.d=((double(__cdecl *)(double,int *))fn)(a.d,exponent);return r.u;
    case 7:if(e->single){F p;s.f=((float(__cdecl *)(float,float *))fn)(x.f,&p.f);*part=p.u;return s.u;}else {D p;r.d=((double(__cdecl *)(double,double *))fn)(a.d,&p.d);*part=p.u;return r.u;}
    case 8:if(e->single){s.f=((float(__cdecl *)(float,float,int *))fn)(x.f,y.f,exponent);return s.u;}r.d=((double(__cdecl *)(double,double,int *))fn)(a.d,b.d,exponent);return r.u;
    case 9:{const char *tags[]={"","0","123","0x1234","invalid","18446744073709551615"};if(e->single){s.f=((float(__cdecl *)(const char *))fn)(tags[(unsigned)n%6]);return s.u;}r.d=((double(__cdecl *)(const char *))fn)(tags[(unsigned)n%6]);return r.u;}
    case 10:{Complex v={a.d,b.d};r.d=((double(__cdecl *)(Complex))fn)(v);return r.u;}
    case 11:if(e->single)return (uint64_t)(int64_t)((short(__cdecl *)(float))fn)(x.f);return (uint64_t)(int64_t)((short(__cdecl *)(double))fn)(a.d);
    case 12:if(e->single)return (uint64_t)(int64_t)((short(__cdecl *)(const float *))fn)(&x.f);return (uint64_t)(int64_t)((short(__cdecl *)(const double *))fn)(&a.d);
    case 13:if(e->single)return (uint64_t)(int64_t)((int(__cdecl *)(float,float))fn)(x.f,y.f);return (uint64_t)(int64_t)((int(__cdecl *)(double,double))fn)(a.d,b.d);
    case 14:if(e->single){s.f=((float(__cdecl *)(float,int))fn)(x.f,n);return s.u;}r.d=((double(__cdecl *)(double,int))fn)(a.d,n);return r.u;
    case 15:if(e->single){s.f=((float(__cdecl *)(float,unsigned))fn)(x.f,(unsigned)n);return s.u;}r.d=((double(__cdecl *)(double,unsigned))fn)(a.d,(unsigned)n);return r.u;
    case 16:return (uint64_t)(int64_t)((int(__cdecl *)(void))fn)();
    case 17:if(e->single)return (uint64_t)(int64_t)((int(__cdecl *)(float))fn)(x.f);return (uint64_t)(int64_t)((int(__cdecl *)(double))fn)(a.d);
    default:return UINT64_MAX;
    }
}
static int check(const Exposure *e,FARPROC fn,FARPROC ordinary,const uint64_t bits[3],int n,unsigned mode,unsigned index) {
    unsigned controls=0x1f80|(mode<<13)|((index&1)?0x8000:0)|((index&2)?0x40:0),old=(index>>2)&63;
    controls&=mask;unsigned raw=controls|old;
    unsigned short cw=cw87(),sw=sw87();
    *app_error=71;*os_error=72;*other_error=73;*app_dos=74;*other_dos=75;os_set_dos(76);SetLastError(77);
    uint64_t expected_part=0,part=0;int expected_exponent=123,exponent=123;
    _mm_setcsr(raw);
    uint64_t expected=invoke(ordinary,e,bits,n,&expected_part,&expected_exponent);
    unsigned expected_flags=_mm_getcsr();int expected_error=*app_error;
    *app_error=71;*os_error=71;*other_error=73;*app_dos=74;*other_dos=75;os_set_dos(76);SetLastError(77);
    _mm_setcsr(raw);
    uint64_t got=invoke(fn,e,bits,n,&part,&exponent);
    unsigned flags=_mm_getcsr();DWORD last=GetLastError();unsigned short after_cw=cw87(),after_sw=sw87();
    unsigned long dos;os_get_dos(&dos);
    ++calls;
    if(got!=expected||part!=expected_part||exponent!=expected_exponent||flags!=expected_flags||
       *app_error!=71||*os_error!=expected_error||*other_error!=73||*app_dos!=74||*other_dos!=75||dos!=76||last!=77||cw!=after_cw||sw!=after_sw) {
        _mm_setcsr(0x1f80);
        printf("math_os %s input=%016llx/%016llx n=%d raw=%x got=%016llx expected=%016llx flags=%x/%x errno=%d/%d want=%d x87=%x/%x:%x/%x\n",e->name,
            (unsigned long long)bits[0],(unsigned long long)bits[1],n,raw,(unsigned long long)got,(unsigned long long)expected,flags,expected_flags,*app_error,*os_error,expected_error,cw,after_cw,sw,after_sw);return 1;
    }
    return 0;
}
static unsigned family(const Exposure *e) {
    const char *base=e->base;
    if(!strncmp(base,"log",3)||strstr(base,"dlog"))return 1;
    if(strstr(base,"gamma"))return 4;
    if(strstr(base,"erf"))return 3;
    if(!strcmp(base,"_j0")||!strcmp(base,"_j1")||!strcmp(base,"_y0")||!strcmp(base,"_y1"))return 5;
    const char *prefixes[]={"exp","atan","asin","acos","cbrt","hypot","sinh","cosh","tanh","pow","sin","cos","tan","_hypot","_cabs"};
    for(unsigned i=0;i<sizeof(prefixes)/sizeof(prefixes[0]);++i)if(!strncmp(base,prefixes[i],strlen(prefixes[i])))return 2;
    if(strstr(base,"dsin"))return 2;
    return 0;
}
static int replay(HMODULE dll,const Exposure *e) {
    FARPROC fn=GetProcAddress(dll,e->name),ordinary=GetProcAddress(dll,e->base);
    if(!fn||!ordinary){printf("math_os missing %s/%s\n",e->name,e->base);return 1;}
    unsigned precision=e->single?32:64,fraction=e->single?23:52;
    uint64_t sign=UINT64_C(1)<<(precision-1),infinity=e->single?UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
    for(unsigned mode=0;mode<4;++mode) {
        uint64_t state=e->single?UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);
        unsigned index=0;
        for(unsigned i=0;i<100000;++i) {
            uint64_t b[3]={next(&state),next(&state),next(&state)};int n=(int)(uint32_t)next(&state);
            if(e->single)for(unsigned j=0;j<3;++j)b[j]&=UINT64_C(0xffffffff);
            if(check(e,fn,ordinary,b,n,mode,index++))return 1;
        }
        for(unsigned i=0;i<sizeof(common_boundaries)/sizeof(common_boundaries[0]);++i) {
            if(common_boundaries[i].precision!=(int)precision)continue;
            uint64_t b[3]={common_boundaries[i].bits,0,0};
            if(e->kind==1||e->kind==3||e->kind==8||e->kind==10||e->kind==13) {
                for(unsigned j=0;j<sizeof(common_boundaries)/sizeof(common_boundaries[0]);++j) {
                    if(common_boundaries[j].precision!=(int)precision)continue;
                    b[1]=common_boundaries[j].bits;b[2]=b[0]^sign;
                    if(check(e,fn,ordinary,b,0,mode,index++))return 1;
                }
            } else if(e->kind==2) {
                int orders[]={INT32_MIN,-2099,-1075,-150,-1,0,1,128,1024,2099,INT32_MAX};
                for(unsigned j=0;j<sizeof(orders)/sizeof(orders[0]);++j)if(check(e,fn,ordinary,b,orders[j],mode,index++))return 1;
            } else if(check(e,fn,ordinary,b,0,mode,index++))return 1;
        }
        if(e->kind==4||e->kind==5)for(unsigned width=31;width<=63;width+=32) {
            uint64_t anchor=(uint64_t)((e->single?127:1023)+width)<<fraction;
            for(int delta=-16;delta<=16;++delta)for(unsigned neg=0;neg<2;++neg) {
                uint64_t b[3]={(anchor+delta)|(neg?sign:0),0,0};
                if(check(e,fn,ordinary,b,0,mode,index++))return 1;
            }
        }
        unsigned group=family(e);
        for(unsigned i=0;i<sizeof(os_boundaries)/sizeof(os_boundaries[0]);++i) {
            if(os_boundaries[i].precision!=precision||os_boundaries[i].family!=group)continue;
            uint64_t anchor=os_boundaries[i].bits,magnitude=anchor&(sign-1);int radius=os_boundaries[i].radius;
            for(int delta=-radius;delta<=radius;++delta) {
                if((delta<0&&magnitude<(unsigned)-delta)||(delta>0&&magnitude>UINT64_MAX-(unsigned)delta))continue;
                uint64_t value=magnitude+delta;if(radius&&value>=infinity)continue;
                uint64_t b[3]={value|(anchor&sign),UINT64_C(1)<<fraction,0};
                if(check(e,fn,ordinary,b,0,mode,index++))return 1;
            }
        }
        int binary_function=(strstr(e->base,"hypot")||!strcmp(e->base,"_cabs"))?8:(!strncmp(e->base,"pow",3)?15:-1);
        if(binary_function>=0)for(unsigned i=0;i<sizeof(binary_boundaries)/sizeof(binary_boundaries[0]);++i) {
            if(binary_boundaries[i].precision!=(int)precision||binary_boundaries[i].function!=binary_function)continue;
            uint64_t anchor[2]={binary_boundaries[i].x,binary_boundaries[i].y};
            for(unsigned axis=0;axis<2;++axis)for(int delta=-binary_boundaries[i].radius;delta<=binary_boundaries[i].radius;++delta) {
                uint64_t magnitude=anchor[axis]&(sign-1);
                if((delta<0&&magnitude<(unsigned)-delta)||(delta>0&&magnitude>UINT64_MAX-(unsigned)delta))continue;
                uint64_t value=magnitude+delta;if(value>=infinity)continue;
                uint64_t b[3]={anchor[0],anchor[1],0};b[axis]=value|(anchor[axis]&sign);
                if(check(e,fn,ordinary,b,0,mode,index++))return 1;
            }
        }
        if(e->kind==2) {
            int bias=e->single?127:1023;
            for(int n=-bias-(int)fraction;n<=bias+1;++n)for(int delta=-16;delta<=16;++delta)for(unsigned neg=0;neg<2;++neg) {
                uint64_t b[3]={(((uint64_t)bias<<fraction)+delta)|(neg?sign:0),0,0};
                if(check(e,fn,ordinary,b,n,mode,index++))return 1;
            }
        }
    }
    _mm_setcsr(0x1f80);
    printf("math_os completed %s tuples=%llu\n",e->name,(unsigned long long)calls);fflush(stdout);
    return 0;
}
typedef void (__cdecl *Invalid)(const wchar_t *,const wchar_t *,const wchar_t *,unsigned,uintptr_t);
typedef Invalid (__cdecl *SetInvalid)(Invalid);
static void __cdecl app_handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    (void)a;(void)b;(void)c;(void)d;(void)e;++app_invalid_calls;
}
static void __cdecl os_handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    (void)a;(void)b;(void)c;(void)d;(void)e;++os_invalid_calls;
    // Callback-owned ordinary state remains application state.
    *app_error=81;
}
static void __cdecl os_local_handler(const wchar_t *a,const wchar_t *b,const wchar_t *c,unsigned d,uintptr_t e) {
    (void)a;(void)b;(void)c;(void)d;(void)e;++os_local_calls;
}
static int __cdecl math_handler(void *exception) { (void)exception;++matherr_calls;return 0; }
static DWORD WINAPI thread_check(void *argument) {
    HMODULE dll=(HMODULE)argument;
    int *a=((int *(__cdecl *)(void))GetProcAddress(dll,"_errno"))();
    int *o=((int *(__cdecl *)(void))GetProcAddress(dll,"_o__errno"))();
    if(a==app_error||o==os_error||a==o||*a||*o)return 1;
    *a=91;*o=92;
    ((double(__cdecl *)(double))GetProcAddress(dll,"_o_sqrt"))(-1.0);
    if(*a!=91||*o!=33)return 2;
    return 0;
}
static int ownership(HMODULE dll) {
    SetInvalid set_app=(SetInvalid)GetProcAddress(dll,"_set_invalid_parameter_handler");
    SetInvalid set_os=(SetInvalid)GetProcAddress(dll,"_o__set_invalid_parameter_handler");
    SetInvalid set_local=(SetInvalid)GetProcAddress(dll,"_o__set_thread_local_invalid_parameter_handler");
    Invalid (__cdecl *get_os)(void)=(Invalid(__cdecl *)(void))GetProcAddress(dll,"_o__get_invalid_parameter_handler");
    Invalid (__cdecl *get_local)(void)=(Invalid(__cdecl *)(void))GetProcAddress(dll,"_o__get_thread_local_invalid_parameter_handler");
    void (__cdecl *set_math)(uintptr_t)=(void(__cdecl *)(uintptr_t))GetProcAddress(dll,"__setusermatherr");
    int (__cdecl *secure)(unsigned *,unsigned,unsigned)=(int(__cdecl *)(unsigned *,unsigned,unsigned))GetProcAddress(dll,"_o__controlfp_s");
    int (__cdecl *set_os_error)(int)=(int(__cdecl *)(int))GetProcAddress(dll,"_o__set_errno");
    int (__cdecl *get_os_error)(int *)=(int(__cdecl *)(int *))GetProcAddress(dll,"_o__get_errno");
    if(!set_app||!set_os||!set_local||!get_os||!get_local||!set_math||!secure||!set_os_error||!get_os_error)return 1;
    // Primary Microsoft initialization installs a returning OS default IPH.
    if(!get_os())return 14;
    *app_error=71;*os_error=72;_mm_setcsr(0x1f80);
    unsigned untouched=0x12345678;
    if(secure(&untouched,UINT32_MAX,UINT32_MAX)!=22||*app_error!=71||*os_error!=22||untouched!=0x12345678)return 15;
    Invalid app_old=set_app(app_handler),os_old=set_os(os_handler),local_old=set_local(NULL);
    if(get_os()!=os_handler||get_local()!=NULL)return 2;
    set_math((uintptr_t)math_handler);
    *app_error=71;*os_error=72;_mm_setcsr(0x1f80);
    ((double(__cdecl *)(double))GetProcAddress(dll,"_o_sqrt"))(-1.0);
    if(matherr_calls||*app_error!=71||*os_error!=33)return 3;
    ((double(__cdecl *)(double))GetProcAddress(dll,"sqrt"))(-1.0);
    if(matherr_calls!=1||*app_error!=33||*os_error!=33)return 4;
    set_math(0);
    *app_error=71;*os_error=72;_mm_setcsr(0x1f80);
    unsigned current=0x12345678;
    if(secure(&current,UINT32_MAX,UINT32_MAX)!=22||app_invalid_calls||os_invalid_calls!=1||*app_error!=81||*os_error!=22||current!=0x12345678||_mm_getcsr()!=0x1f80)return 5;
    set_local(os_local_handler);
    if(get_local()!=os_local_handler||get_os()!=os_handler)return 6;
    if(get_os_error(NULL)!=22||os_local_calls!=1||os_invalid_calls!=1)return 7;
    if(set_os_error(123)||*os_error!=123||*app_error!=81)return 8;
    int value=0;if(get_os_error(&value)||value!=123)return 9;
    if(secure(&current,0x200,0x300)||(_mm_getcsr()&0x6000)!=0x4000)return 10;
    _mm_setcsr(0x1f80);*app_error=71;*os_error=72;
    HANDLE thread=CreateThread(NULL,0,thread_check,dll,0,NULL);if(!thread)return 11;
    if(WaitForSingleObject(thread,30000)!=WAIT_OBJECT_0)return 12;
    DWORD code;if(!GetExitCodeThread(thread,&code)||code||!CloseHandle(thread)||*app_error!=71||*os_error!=72)return 13;
    set_local(local_old);set_os(os_old);set_app(app_old);return 0;
}
static unsigned fault_raw,fault_code;
static LONG CALLBACK inspect_fp(EXCEPTION_POINTERS *p) {
    if(p->ExceptionRecord->ExceptionCode!=EXCEPTION_FLT_INVALID_OPERATION)return EXCEPTION_CONTINUE_SEARCH;
    fault_raw=p->ContextRecord->MxCsr;fault_code=p->ExceptionRecord->ExceptionCode;
    p->ContextRecord->MxCsr|=0x1f80;return EXCEPTION_CONTINUE_EXECUTION;
}
static int traps(HMODULE dll) {
    PVOID handler=AddVectoredExceptionHandler(1,inspect_fp);if(!handler)return 1;
    *app_error=71;*os_error=72;_mm_setcsr(0x1f00);
    ((double(__cdecl *)(double))GetProcAddress(dll,"_o_sqrt"))(-1.0);
    unsigned after=_mm_getcsr();_mm_setcsr(0x1f80);RemoveVectoredExceptionHandler(handler);
    if(fault_code!=EXCEPTION_FLT_INVALID_OPERATION||(fault_raw&0x1f81)!=0x1f01||(after&0x1f81)!=0x1f81||*app_error!=71||*os_error!=33)return 2;
    return 0;
}
int main(int argc,char **argv) {
    HMODULE dll=LoadLibraryA("ucrtbase.dll"),other=LoadLibraryA("msvcrt.dll");if(!dll||!other)return 1;
    app_error=((int *(__cdecl *)(void))GetProcAddress(dll,"_errno"))();
    os_error=((int *(__cdecl *)(void))GetProcAddress(dll,"_o__errno"))();
    other_error=((int *(__cdecl *)(void))GetProcAddress(other,"_errno"))();
    app_dos=((unsigned long *(__cdecl *)(void))GetProcAddress(dll,"__doserrno"))();
    other_dos=((unsigned long *(__cdecl *)(void))GetProcAddress(other,"__doserrno"))();
    os_get_dos=(int(__cdecl *)(unsigned long *))GetProcAddress(dll,"_o__get_doserrno");
    os_set_dos=(int(__cdecl *)(unsigned long))GetProcAddress(dll,"_o__set_doserrno");
    if(!app_error||!os_error||!other_error||app_error==os_error||!app_dos||!other_dos||!os_get_dos||!os_set_dos)return 2;
    struct { unsigned char bytes[512]; } __attribute__((aligned(16))) area;
    __asm__ volatile("fxsave %0":"=m"(area));memcpy(&mask,area.bytes+28,4);if(!mask)mask=0xffbf;
    unsigned saved=_mm_getcsr();
    int result=ownership(dll);if(result){_mm_setcsr(saved);printf("math_os ownership %d\n",result);return 3;}
    if(argc<2||strcmp(argv[1],"state-only"))for(unsigned i=0;i<sizeof(exposures)/sizeof(exposures[0]);++i)if(replay(dll,&exposures[i]))return 4;
    result=traps(dll);_mm_setcsr(saved);if(result){printf("math_os traps %d raw=%x code=%x\n",result,fault_raw,fault_code);return 5;}
    printf("math_os: ok exposures=%u tuples=%llu\n",(unsigned)(sizeof(exposures)/sizeof(exposures[0])),(unsigned long long)calls);return 0;
}
