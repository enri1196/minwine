// level: crt
// cflags: -fms-extensions -fno-builtin
// D188/D49: exact Windows Server2025 build26100.33674 run42085711142.
// The fixture's first field cites probe_math-stdout.txt. Check both entry
// points, all captured masks/ops/results, App/OS errno, callback categories,
// exception flag0x80, continuation and all112 record bytes. This establishes
// these inputs only; further masks, callback/record mutation and builds need
// the additive Windows probe. No Wine output supplies these expectations.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
typedef double(__cdecl *Except1)(unsigned long, int, double, double, unsigned long, void *);
struct matherr_record {int type; char *name; double a1,a2,rv;};
static int calls,kind,callback_bad;
static uint64_t callback_bits;
static uint64_t bits(double d);
static int __cdecl on_matherr(struct matherr_record *e) {
    calls++;kind=e->type;callback_bits=bits(e->rv);
    callback_bad |= !e->name || strcmp(e->name,"exp") || e->a1!=2.5 || e->a2!=0.0;
    return 0;
}
static void set_mxcsr(unsigned m) {__asm__ volatile("ldmxcsr %0" : : "m"(m));}
static unsigned mxcsr(void) {unsigned m;__asm__ volatile("stmxcsr %0":"=m"(m));return m;}
static uint64_t bits(double d) {uint64_t b;memcpy(&b,&d,8);return b;}
static double value(uint64_t b) {double d;memcpy(&d,&b,8);return d;}
static unsigned seen_code,seen_flags,seen_params,hits;
static unsigned char record[112];
static void observe(EXCEPTION_POINTERS *p) {
    seen_code=p->ExceptionRecord->ExceptionCode;
    seen_flags=p->ExceptionRecord->ExceptionFlags;
    seen_params=p->ExceptionRecord->NumberParameters;
    if(seen_params==1) memcpy(record,(void *)p->ExceptionRecord->ExceptionInformation[0],sizeof record);
}
static int filter(EXCEPTION_POINTERS *p) {observe(p);return EXCEPTION_EXECUTE_HANDLER;}
static LONG CALLBACK continue_float(EXCEPTION_POINTERS *p) {
    unsigned c=p->ExceptionRecord->ExceptionCode;
    if(c<0xc000008d || c>0xc0000093 || ++hits>3)return EXCEPTION_CONTINUE_SEARCH;
    observe(p);return EXCEPTION_CONTINUE_EXECUTION;
}
static const struct row {
    unsigned line,os,flags;int op;uint64_t result;unsigned cw,before,handler,veh;
    uint64_t ret;unsigned after;int app_errno,os_errno;unsigned exception,veh_hits,matherr_calls;int kind;
    unsigned has_record;unsigned char record[112];unsigned statusfp;uint64_t callback_ret;
} rows[]={
#include "../fixtures/task21/windows/except-calls.h"
};
int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll");if(!u)return 2;
    Except1 f[2]={(void *)GetProcAddress(u,"_except1"),(void *)GetProcAddress(u,"_o__except1")};
    int *(__cdecl *app)(void)=(void *)GetProcAddress(u,"_errno");
    int *(__cdecl *os)(void)=(void *)GetProcAddress(u,"_o__errno");
    void(__cdecl *set)(void *)=(void *)GetProcAddress(u,"__setusermatherr");
    unsigned(__cdecl *statusfp)(void)=(void *)GetProcAddress(u,"_statusfp");
    unsigned(__cdecl *clearfp)(void)=(void *)GetProcAddress(u,"_clearfp");
    if(!f[0]||!f[1]||!app||!os||!set||!statusfp||!clearfp)return 3;
    int *ae=app(),*oe=os(),failures=0;
    for(unsigned i=0;i<sizeof rows/sizeof *rows;i++) {
        const struct row *r=&rows[i];set(r->handler?(void *)on_matherr:NULL);
        calls=kind=callback_bad=0;callback_bits=0;clearfp();seen_code=seen_flags=seen_params=hits=0;memset(record,0xee,sizeof record);
        void *veh=r->veh?AddVectoredExceptionHandler(1,continue_float):NULL;
        if(r->veh&&!veh)return 4;
        *ae=71;*oe=74;set_mxcsr(r->before);uint64_t ret=0x5a5a5a5a5a5a5a5aull;unsigned exception=0;
        __try {ret=bits(f[r->os](r->flags,r->op,2.5,value(r->result),r->cw,NULL));}
        __except(filter(GetExceptionInformation())) {exception=seen_code;}
        unsigned after=mxcsr(),status=statusfp();set_mxcsr(0x1f80);
        if(veh)RemoveVectoredExceptionHandler(veh);
        int bad=ret!=r->ret||after!=r->after||*ae!=r->app_errno||*oe!=r->os_errno||exception!=r->exception||
            hits!=r->veh_hits||calls!=(int)r->matherr_calls||kind!=r->kind||callback_bad||status!=r->statusfp||callback_bits!=r->callback_ret;
        if(r->has_record)bad|=seen_flags!=0x80||seen_params!=1||memcmp(record,r->record,sizeof record)!=0;
        if(bad){printf("FAIL probe_math-stdout.txt:%u ret=%016llx mxcsr=%04x errno=%d/%d exception=%08x flags=%x calls=%d kind=%d record=%d\n",
            r->line,(unsigned long long)ret,after,*ae,*oe,exception,seen_flags,calls,kind,memcmp(record,r->record,sizeof record));failures++;}
    }
    set(NULL);set_mxcsr(0x1f80);
    printf("math_except1_windows: %s (%u native calls)\n",failures?"FAILED":"ok",(unsigned)(sizeof rows/sizeof *rows));
    return failures?1:0;
}
