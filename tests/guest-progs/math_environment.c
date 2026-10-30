// level: crt
// cflags: -fms-extensions -fno-builtin
// D160 candidate SSE object semantics, independently observed with MXCSR.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>
#include <excpt.h>
typedef int (__cdecl *GetEnvironment)(void *);
typedef int (__cdecl *SetEnvironment)(const void *);
typedef int (__cdecl *GetFlags)(void *,int);
typedef int (__cdecl *SetFlags)(const void *,int);
static GetEnvironment get_environment,hold_environment;
static SetEnvironment set_environment;
static GetFlags get_flags;static SetFlags set_flags;
static const uint32_t default_environment[2]={0x3f00003f,0};
static unsigned fault_state;
static uint64_t next(uint64_t *state) {
    uint64_t z=(*state+=UINT64_C(0x9e3779b97f4a7c15));
    z=(z^(z>>30))*UINT64_C(0xbf58476d1ce4e5b9);z=(z^(z>>27))*UINT64_C(0x94d049bb133111eb);return z^(z>>31);
}
static unsigned win_status(unsigned raw) {
    return ((raw&1)?16:0)|((raw&4)?8:0)|((raw&8)?4:0)|((raw&16)?2:0)|((raw&32)?1:0);
}
static unsigned raw_status(unsigned portable) {
    return ((portable&16)?1:0)|((portable&8)?4:0)|((portable&4)?8:0)|((portable&2)?16:0)|((portable&1)?32:0);
}
static uint32_t read32(const unsigned char *bytes) {
    return (uint32_t)bytes[0]|((uint32_t)bytes[1]<<8)|((uint32_t)bytes[2]<<16)|((uint32_t)bytes[3]<<24);
}
static unsigned short cw87(void) { unsigned short v;__asm__ volatile("fnstcw %0":"=m"(v));return v; }
static unsigned short sw87(void) { unsigned short v;__asm__ volatile("fnstsw %0":"=m"(v));return v; }
static int failure(const char *what,unsigned n,unsigned got,unsigned expected) {
    _mm_setcsr(0x1f80);printf("math_environment %s %u: %08x != %08x\n",what,n,got,expected);return 1;
}
#define CHECK(what,n,got,expected) do {unsigned a=(got),b=(expected);if(a!=b)return failure(what,n,a,b);}while(0)
static int filter(EXCEPTION_POINTERS *p) {
    if(p->ExceptionRecord->ExceptionCode!=EXCEPTION_ACCESS_VIOLATION)return EXCEPTION_CONTINUE_SEARCH;
    fault_state=p->ContextRecord->MxCsr;return EXCEPTION_EXECUTE_HANDLER;
}
static DWORD WINAPI worker(void *argument) {
    unsigned raw=0x1fa1|((unsigned)(uintptr_t)argument<<13);
    unsigned char environment[8];_mm_setcsr(raw);
    if(get_environment(environment))return 1;
    for(unsigned i=0;i<10000;++i) {
        if(set_environment(default_environment)||_mm_getcsr()!=0x1f80)return 2;
        if(set_environment(environment)||_mm_getcsr()!=raw)return 3;
    }
    return 0;
}
int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");if(!u||!m)return 2;
#define GET(variable,name) do {variable=(void *)GetProcAddress(u,name);if(!variable)return 3;}while(0)
    GET(get_environment,"fegetenv");GET(set_environment,"fesetenv");GET(hold_environment,"feholdexcept");
    GET(get_flags,"fegetexceptflag");GET(set_flags,"fesetexceptflag");
    int *(__cdecl *app_errno)(void),*(__cdecl *os_errno)(void),*(__cdecl *legacy_errno)(void);
    unsigned long *(__cdecl *dos_errno)(void);
    GET(app_errno,"_errno");GET(os_errno,"_o__errno");GET(dos_errno,"__doserrno");
    legacy_errno=(void *)GetProcAddress(m,"_errno");if(!legacy_errno)return 4;
    int *app=app_errno(),*os=os_errno(),*legacy=legacy_errno();unsigned long *dos=dos_errno();
    *app=71;*os=72;*legacy=73;*dos=74;SetLastError(75);
    unsigned original=_mm_getcsr();unsigned short original_cw=cw87(),original_sw=sw87();
    struct __attribute__((aligned(16))) {unsigned char bytes[512];} fx;__asm__ volatile("fxsave %0":"=m"(fx));
    unsigned supported=*(const unsigned *)(const void *)(fx.bytes+28);if(!supported)supported=0xffbf;
    uint64_t state=UINT64_C(0x454e565f41424921);
    for(unsigned mode=0;mode<4;++mode)for(unsigned n=0;n<100000;++n) {
        unsigned random=(unsigned)next(&state),raw=(random&0x9fff)|(mode<<13);raw&=supported;
        unsigned char saved[10]={0xa5,0,0,0,0,0,0,0,0,0x5a},held[10]={0xa6,0,0,0,0,0,0,0,0,0x6a};
        unsigned char flags[6]={0xa7,0,0,0,0,0x7a};
        _mm_setcsr(raw);CHECK("get environment",n,get_environment(saved+1),0);
        CHECK("query preserves state",n,_mm_getcsr(),raw);
        _mm_setcsr(0x1f80);CHECK("restore environment",n,set_environment(saved+1),0);
        CHECK("restore exact SSE",n,_mm_getcsr(),raw);
        CHECK("hold environment",n,hold_environment(held+1),0);
        CHECK("hold nonstop",n,_mm_getcsr(),(raw|0x1f80)&~63u);
        for(unsigned i=1;i<=8;++i)CHECK("hold saved snapshot",n,held[i],saved[i]);
        CHECK("held restore",n,set_environment(held+1),0);
        CHECK("held roundtrip",n,_mm_getcsr(),raw);
        unsigned selected=random&31;
        CHECK("get flags",n,get_flags(flags+1,(int)selected),0);
        CHECK("candidate scalar flag object",n,read32(flags+1),win_status(raw)&selected);
        CHECK("flag query state",n,_mm_getcsr(),raw);
        unsigned other=raw^((random>>16)&63);
        _mm_setcsr(other);CHECK("capture flag source",n,get_flags(flags+1,31),0);
        _mm_setcsr(raw);CHECK("set flags",n,set_flags(flags+1,(int)selected),0);
        unsigned wanted=(raw&~raw_status(selected))|(other&raw_status(selected));
        CHECK("selective sticky restore",n,_mm_getcsr(),wanted);
        CHECK("default environment",n,set_environment(default_environment),0);
        CHECK("default SSE state",n,_mm_getcsr(),0x1f80);
        CHECK("saved default restore",n,set_environment(saved+1),0);
        CHECK("default roundtrip",n,_mm_getcsr(),raw);
        CHECK("saved prefix",n,saved[0],0xa5);CHECK("saved suffix",n,saved[9],0x5a);
        CHECK("held prefix",n,held[0],0xa6);CHECK("held suffix",n,held[9],0x6a);
        CHECK("flags prefix",n,flags[0],0xa7);CHECK("flags suffix",n,flags[5],0x7a);
        CHECK("x87 control",n,cw87(),original_cw);CHECK("x87 status",n,sw87(),original_sw);
    }
    CHECK("app errno",0,*app,71);CHECK("OS errno",0,*os,72);CHECK("legacy errno",0,*legacy,73);
    CHECK("doserrno",0,*dos,74);CHECK("last error",0,GetLastError(),75);
    const uint32_t invalid[][2]={{0,0},{0x3f000400,0},{0x3f00003f,64},{0xff00003f,0}};
    for(unsigned n=0;n<4;++n) {
        _mm_setcsr(0x5fa1);if(!set_environment(invalid[n]))return failure("invalid encoding accepted",n,0,1);
        CHECK("invalid encoding preserves state",n,_mm_getcsr(),0x5fa1);
        CHECK("invalid encoding preserves errno",n,*app,71);
    }
    for(unsigned kind=0;kind<5;++kind) {
        unsigned fault=0;_mm_setcsr(0x5fa1);
        __try {
            if(kind==0)get_environment((void *)(uintptr_t)1);
            else if(kind==1)set_environment((void *)(uintptr_t)1);
            else if(kind==2)hold_environment((void *)(uintptr_t)1);
            else if(kind==3)get_flags((void *)(uintptr_t)1,31);
            else set_flags((void *)(uintptr_t)1,31);
        } __except(filter(GetExceptionInformation())) {fault=1;}
        CHECK("bad pointer fault",kind,fault,1);CHECK("saved fault environment",kind,fault_state,0x5fa1);
    }
    _mm_setcsr(0x5fa1);
    HANDLE threads[2]={CreateThread(0,0,worker,(void *)(uintptr_t)1,0,0),CreateThread(0,0,worker,(void *)(uintptr_t)2,0,0)};
    if(!threads[0]||!threads[1])return 5;
    if(WaitForMultipleObjects(2,threads,TRUE,INFINITE)!=WAIT_OBJECT_0)return 6;
    for(unsigned n=0;n<2;++n) {DWORD code=99;if(!GetExitCodeThread(threads[n],&code)||code)return 7;CloseHandle(threads[n]);}
    CHECK("main thread environment",0,_mm_getcsr(),0x5fa1);
    {
        void (__cdecl *fpreset)(void)=(void *)GetProcAddress(u,"_fpreset");
        int (__cdecl *get_fma)(void)=(void *)GetProcAddress(u,"_get_FMA3_enable");
        int (__cdecl *set_fma)(int)=(void *)GetProcAddress(u,"_set_FMA3_enable");
        if(!fpreset||!get_fma||!set_fma)return 5;
        _mm_setcsr(0x1fa1|(2u<<13));fpreset();
        CHECK("fpreset mxcsr",0,_mm_getcsr(),0x1f80);
        CHECK("fpreset x87 status",0,sw87()&0xff,0);
        CHECK("get fma3",0,get_fma(),0);CHECK("set fma3",0,set_fma(1),0);CHECK("fma3 stays off",0,get_fma(),0);
    }
    _mm_setcsr(original);puts("math_environment: ok");return 0;
}
