// level: crt
// cflags: -fms-extensions -fno-builtin
// D147 actual-DLL ABI/state replay; mathematical acceptance is independent MPFR.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <xmmintrin.h>
#include "math_bessel_boundaries.h"
#include "math_bessel_replay.h"
typedef union {uint64_t bits;double value;} D;
typedef double (*Unary)(double);
static const char *names[]={"_j0","_j1","_y0","_y1"};
static int failures;
static int *error_u,*error_m;
static unsigned long *dos_u,*dos_m;
static void expect(const char *name,int value){if(!value){printf("FAIL %s\n",name);++failures;}}
static uint64_t random_bits(uint64_t *state){uint64_t x=(*state+=UINT64_C(0x9e3779b97f4a7c15));x=(x^(x>>30))*UINT64_C(0xbf58476d1ce4e5b9);x=(x^(x>>27))*UINT64_C(0x94d049bb133111eb);return x^(x>>31);}
static void mix(uint64_t *hash,uint64_t word){*hash=(*hash^word)*UINT64_C(0x100000001b3);}
static void invoke(Unary proc,uint64_t bits,unsigned controls,unsigned index,uint64_t *hash){
    D input={.bits=bits},output;
    unsigned old=index&1?4:0;
    unsigned short cw,sw,cw_after,sw_after;
    __asm__ volatile("fnstcw %0":"=m"(cw));__asm__ volatile("fnstsw %0":"=m"(sw));
    *error_u=71;*error_m=72;*dos_u=73;*dos_m=74;
    _mm_setcsr(controls|old);output.value=proc(input.value);
    unsigned after=_mm_getcsr();
    __asm__ volatile("fnstcw %0":"=m"(cw_after));__asm__ volatile("fnstsw %0":"=m"(sw_after));
    mix(hash,output.bits);mix(hash,after&0x3d);mix(hash,*error_u);
    if((after&~0x3f)!=controls || (after&old)!=old || cw!=cw_after || sw!=sw_after || *error_m!=72 || *dos_u!=73 || *dos_m!=74){
        printf("FAIL state x=%llx controls=%x after=%x errno=%d/%d\n",(unsigned long long)bits,controls,after,*error_u,*error_m);++failures;
    }
}
static void replay(HMODULE module,unsigned supported){
    for(unsigned entry=0;entry<4 && !failures;entry++){
        Unary proc=(Unary)GetProcAddress(module,names[entry]);expect(names[entry],proc!=NULL);if(!proc)continue;
        for(unsigned mode=0;mode<4 && !failures;mode++)for(unsigned control=0;control<4 && !failures;control++){
            unsigned controls=0x1f80|(mode<<13)|(control&1?0x8000:0)|(control&2?0x40:0);
            if(controls&~supported){printf("unsupported processor control combination %x\n",controls);continue;}
            uint64_t state=UINT64_C(0x4d38425f4d415448),hash=UINT64_C(0xcbf29ce484222325);unsigned count=0;
            for(unsigned i=0;i<100000 && !failures;i++)invoke(proc,random_bits(&state),controls,count++,&hash);
            for(unsigned i=0;i<sizeof(bessel_boundaries)/sizeof(bessel_boundaries[0]) && !failures;i++){
                if(bessel_boundaries[i].precision!=64)continue;
                uint64_t anchor=bessel_boundaries[i].bits,magnitude=anchor&UINT64_C(0x7fffffffffffffff);
                for(int delta=-bessel_boundaries[i].radius;delta<=bessel_boundaries[i].radius && !failures;delta++){
                    if(delta<0 && magnitude<(uint64_t)-delta)continue;
                    uint64_t bits=magnitude+delta;if(bits>=UINT64_C(0x7ff0000000000000))continue;
                    invoke(proc,bits|(anchor&UINT64_C(0x8000000000000000)),controls,count++,&hash);
                }
            }
            unsigned row=entry*16+mode*4+control;
            if(hash!=bessel_replay[row].hash || count!=bessel_replay[row].count){
                printf("FAIL replay %s mode=%u FTZ=%u DAZ=%u hash=%llx expected=%llx count=%u/%u\n",names[entry],mode,control&1,control>>1,(unsigned long long)hash,(unsigned long long)bessel_replay[row].hash,count,bessel_replay[row].count);++failures;
            }
            printf("Bessel %s mode=%u FTZ=%u DAZ=%u calls=%u hash=%llx\n",names[entry],mode,control&1,control>>1,count,(unsigned long long)hash);
            fflush(stdout);
        }
    }
}
typedef struct {HMODULE module;unsigned index;int failed;} Thread;
static DWORD WINAPI worker(void *argument){
    Thread *thread=argument;int *error=((int*(*)(void))GetProcAddress(thread->module,"_errno"))();
    unsigned controls=0x1f80|((thread->index+1)<<13);*error=91+thread->index;
    for(unsigned i=0;i<1000;i++)for(unsigned entry=0;entry<4;entry++){
        Unary proc=(Unary)GetProcAddress(thread->module,names[entry]);
        _mm_setcsr(controls|4);volatile double result=proc(3.0);(void)result;
        if(_mm_getcsr()!=(controls|4|32) || *error!=91+(int)thread->index)thread->failed=1;
        if(!(i&31))Sleep(0);
    }
    return 0;
}
static void thread_isolation(HMODULE module){
    Thread states[2]={{module,0,0},{module,1,0}};HANDLE threads[2];
    *error_u=81;_mm_setcsr(0x1f81);
    for(unsigned i=0;i<2;i++){threads[i]=CreateThread(NULL,0,worker,&states[i],0,NULL);expect("thread created",threads[i]!=NULL);}
    for(unsigned i=0;i<2;i++)if(threads[i]){expect("thread completed",WaitForSingleObject(threads[i],INFINITE)==WAIT_OBJECT_0);CloseHandle(threads[i]);expect("thread FP/errno isolation",!states[i].failed);}
    expect("main FP/errno isolation",*error_u==81 && _mm_getcsr()==0x1f81);
}
typedef struct {int kind;const char *name;double a,b,result;} Exception;
static int callbacks;
static int handler(Exception *e){
    callbacks++;expect("Bessel callback domain/name",e->kind==1 && !strcmp(e->name,"_y0"));
    expect("Bessel callback original arguments",e->a==-1 && e->b==0);
    expect("Bessel callback state before raises",_mm_getcsr()==0x1f84 && *error_u==71);
    e->result=0.5;return 1;
}
int main(void){
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");expect("CRT modules",u && m);if(!u || !m)return 1;
    error_u=((int*(*)(void))GetProcAddress(u,"_errno"))();error_m=((int*(*)(void))GetProcAddress(m,"_errno"))();
    dos_u=((unsigned long*(*)(void))GetProcAddress(u,"__doserrno"))();dos_m=((unsigned long*(*)(void))GetProcAddress(m,"__doserrno"))();
    unsigned saved=_mm_getcsr(),supported;__attribute__((aligned(16))) unsigned char state[512];__asm__ volatile("fxsave %0":"=m"(state));memcpy(&supported,state+28,4);if(!supported)supported=0xffbf;
    replay(u,supported);thread_isolation(u);
    void(*set)(void*)=(void*)GetProcAddress(u,"__setusermatherr");Unary y0=(Unary)GetProcAddress(u,"_y0");
    if(set && y0){set(handler);*error_u=71;_mm_setcsr(0x1f84);D result={.value=y0(-1)};set(NULL);expect("Bessel callback override",callbacks==1 && result.bits==UINT64_C(0x3fe0000000000000) && *error_u==71 && _mm_getcsr()==0x1f85);}
    _mm_setcsr(saved);printf("Bessel ABI/state failures=%d\n",failures);return failures?1:0;
}
