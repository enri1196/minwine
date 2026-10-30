/* Actual-Windows evidence capture for unresolved D122/D145/D149 ABI contracts.
 * Build with existing llvm-mingw: x86_64-w64-mingw32-clang -O2 -fno-builtin
 * tools/math/windows-state-probe.c -o windows-state-probe.exe
 * Run on actual Windows, retaining stdout, OS/CPU identity and the printed
 * ucrtbase.dll file version/hash. Output from minwine/Wine is NOT Windows evidence.
 * This records observations, never supplies guessed reference expectations.
 */
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>

typedef struct { uint32_t control,status; } WinEnvironment;
typedef int (__cdecl *GetEnvironment)(WinEnvironment *);
typedef int (__cdecl *SetEnvironment)(const WinEnvironment *);
typedef int (__cdecl *GetFlags)(uint32_t *,int);
typedef int (__cdecl *SetFlags)(const uint32_t *,int);
typedef void (__cdecl *Reset)(void);
typedef void (__cdecl *SetControl)(unsigned,unsigned);
typedef int (__cdecl *FmaGet)(void);
typedef int (__cdecl *FmaSet)(int);
typedef short (__cdecl *PrivateInteger)(void *,short);
typedef short (__cdecl *PrivateScale)(void *,long);
typedef short (__cdecl *PrivateUnscale)(short *,void *);
typedef int (__cdecl *Sign64)(double);
typedef int (__cdecl *Sign32)(float);

static unsigned short control87(void) {
    unsigned short result;
    __asm__ volatile("fnstcw %0":"=m"(result));
    return result;
}
static unsigned short status87(void) {
    unsigned short result;
    __asm__ volatile("fnstsw %0":"=m"(result));
    return result;
}
static void write_control87(unsigned short value) {
    __asm__ volatile("fldcw %0"::"m"(value));
}
static void state(const char *operation,unsigned index,int result,const WinEnvironment *object,uint32_t flags) {
    unsigned raw=_mm_getcsr();
    unsigned short cw=control87(),sw=status87();
    printf("%s,%u,%d,%08x,%08x,%08x,%08x,%04x,%04x\n",operation,index,result,
           object?object->control:0,object?object->status:0,flags,raw,cw,sw);
}
static void seed(unsigned raw,unsigned short cw) {
    _mm_setcsr(raw);
    write_control87(cw);
}
static void private_capture(HMODULE crt,unsigned supported,unsigned short original_cw) {
    const struct {const char *name;unsigned single,kind;} entries[]={
        {"_d_int",0,0},{"_ld_int",0,0},{"_fd_int",1,0},
        {"_dscale",0,1},{"_ldscale",0,1},{"_fdscale",1,1},
        {"_dunscale",0,2},{"_ldunscale",0,2},{"_fdunscale",1,2}
    };
    const int exponents[]={-32768,-1074,-53,-52,-24,-23,-1,0,1,23,24,52,53,1024,32767};
    const uint64_t samples64[]={0,UINT64_C(0x8000000000000000),1,UINT64_C(0xfffffffffffff),
        UINT64_C(0x3ffc000000000000),UINT64_C(0xbffc000000000000),UINT64_C(0x7fefffffffffffff),
        UINT64_C(0x7ff0000000000000),UINT64_C(0x7ff0000000000001),UINT64_C(0xfff8000000000123)};
    const uint32_t samples32[]={0,0x80000000,1,0x7fffff,0x3fe00000,0xbfe00000,0x7f7fffff,0x7f800000,0x7f800001,0xffc00123};
    const char *sign_names[]={"_dsign","_ldsign","_fdsign"};
    puts("sign_header,name,precision,input,return,mxcsr");
    for(unsigned name=0;name<3;++name) {
        FARPROC procedure=GetProcAddress(crt,sign_names[name]);
        if(!procedure) {printf("private_missing,%s\n",sign_names[name]);continue;}
        for(unsigned sample=0;sample<10;++sample) {
            seed(0x1fa1,original_cw|0x3f);
            int result;
            if(name==2) {union {uint32_t u;float f;} value={.u=samples32[sample]};result=((Sign32)(void *)procedure)(value.f);}
            else {union {uint64_t u;double d;} value={.u=samples64[sample]};result=((Sign64)(void *)procedure)(value.d);}
            unsigned after=_mm_getcsr();
            printf("sign,%s,%u,%016llx,%08x,%08x\n",sign_names[name],name==2?32:64,
                (unsigned long long)(name==2?samples32[sample]:samples64[sample]),(unsigned)result,after);
        }
    }
    puts("private_header,name,precision,mode,denormal,exponent,input,output,class,secondary_exponent,mxcsr");
    for(unsigned entry=0;entry<sizeof(entries)/sizeof(entries[0]);++entry) {
        FARPROC procedure=GetProcAddress(crt,entries[entry].name);
        if(!procedure) {printf("private_missing,%s\n",entries[entry].name);continue;}
        for(unsigned mode=0;mode<4;++mode)for(unsigned dn=0;dn<4;++dn)
            for(unsigned sample=0;sample<10;++sample)for(unsigned exp=0;exp<sizeof(exponents)/sizeof(exponents[0]);++exp) {
                uint64_t input=entries[entry].single?samples32[sample]:samples64[sample],output=input;
                unsigned raw=0x1fa1|(mode<<13)|((dn&1)?0x40:0)|((dn&2)?0x8000:0);
                if(raw&~supported)continue;
                short secondary=0x5b6e,result;
                seed(raw,original_cw|0x3f);
                if(entries[entry].kind==0)result=((PrivateInteger)(void *)procedure)(&output,(short)exponents[exp]);
                else if(entries[entry].kind==1)result=((PrivateScale)(void *)procedure)(&output,(long)exponents[exp]);
                else result=((PrivateUnscale)(void *)procedure)(&secondary,&output);
                unsigned after=_mm_getcsr();
                printf("private,%s,%u,%u,%u,%d,%016llx,%016llx,%d,%d,%08x\n",entries[entry].name,
                    entries[entry].single?32:64,mode,dn,exponents[exp],(unsigned long long)input,
                    (unsigned long long)output,result,secondary,after);
            }
    }
}
int main(void) {
    HMODULE nt=GetModuleHandleA("ntdll.dll");
    if(nt&&GetProcAddress(nt,"wine_get_version")) {
        fputs("Wine is not an actual-Windows oracle.\n",stderr);return 77;
    }
    HMODULE crt=LoadLibraryA("ucrtbase.dll");
    if(!crt)return 2;
    char path[MAX_PATH];
    if(!GetModuleFileNameA(crt,path,MAX_PATH))return 3;
    printf("ucrtbase=%s\n",path);
    GetEnvironment get_env=(GetEnvironment)(void *)GetProcAddress(crt,"fegetenv");
    SetEnvironment set_env=(SetEnvironment)(void *)GetProcAddress(crt,"fesetenv");
    GetEnvironment hold_env=(GetEnvironment)(void *)GetProcAddress(crt,"feholdexcept");
    GetFlags get_flags=(GetFlags)(void *)GetProcAddress(crt,"fegetexceptflag");
    SetFlags set_flags=(SetFlags)(void *)GetProcAddress(crt,"fesetexceptflag");
    Reset reset=(Reset)(void *)GetProcAddress(crt,"_fpreset");
    SetControl set_control=(SetControl)(void *)GetProcAddress(crt,"_set_controlfp");
    FmaGet fma_get=(FmaGet)(void *)GetProcAddress(crt,"_get_FMA3_enable");
    FmaSet fma_set=(FmaSet)(void *)GetProcAddress(crt,"_set_FMA3_enable");
    if(!get_env||!set_env||!hold_env||!get_flags||!set_flags||!reset||!set_control||!fma_get||!fma_set)return 4;
    unsigned saved_raw=_mm_getcsr();
    unsigned short saved_cw=control87();
    struct __attribute__((aligned(16))) { unsigned char bytes[512]; } fx;
    __asm__ volatile("fxsave %0":"=m"(fx));
    unsigned supported=*(const unsigned *)(const void *)(fx.bytes+28);
    if(!supported)supported=0xffbf;
    printf("mxcsr_mask=%08x\n",supported);
    puts("operation,index,result,environment_control,environment_status,flag_object,mxcsr,x87_control,x87_status");
    for(unsigned mode=0;mode<4;++mode)for(unsigned denormal=0;denormal<4;++denormal)for(unsigned old=0;old<64;++old) {
        unsigned index=(mode*4+denormal)*64+old;
        unsigned raw=0x1f80|(mode<<13)|old;
        raw|=((denormal&1)?0x40:0)|((denormal&2)?0x8000:0);
        if(raw&~supported)continue;
        unsigned short cw=(saved_cw&~0x0c00u)|(((mode+1)%4)<<10)|0x3f;
        WinEnvironment env={0xdeadbeef,0xdeadbeef};
        uint32_t flags=0xdeadbeef;
        seed(raw,cw);state("seed",index,0,0,0);
        int result=get_env(&env);
        int env_saved=result==0;
        state("fegetenv",index,result,&env,0);
        seed(raw,cw);result=get_flags(&flags,0x1f);
        state("fegetexceptflag",index,result,0,flags);
        if(result==0) {
            seed((raw&~63u)|((~old)&63),cw);
            result=set_flags(&flags,0x1f);
            state("fesetexceptflag",index,result,0,flags);
        }
        if(env_saved) {
            seed(0x1f80,saved_cw|0x3f);
            result=set_env(&env);
            state("fesetenv",index,result,&env,0);
        }
        WinEnvironment held={0xdeadbeef,0xdeadbeef};
        seed(raw,cw);result=hold_env(&held);
        state("feholdexcept",index,result,&held,0);
        seed(raw,cw);reset();state("_fpreset",index,0,0,0);
        seed(raw,cw);set_control(((mode+2)%4)<<8,0x300);
        state("_set_controlfp",index,0,0,0);
    }
    private_capture(crt,supported,saved_cw);
    seed(saved_raw,saved_cw);
    int fma_original=fma_get();
    printf("fma,original,%d\n",fma_original);
    printf("fma,disable,%d\n",fma_set(0));
    printf("fma,get_disabled,%d\n",fma_get());
    printf("fma,enable,%d\n",fma_set(1));
    printf("fma,get_enabled,%d\n",fma_get());
    printf("fma,restore,%d\n",fma_set(fma_original!=0));
    seed(saved_raw,saved_cw);
    return 0;
}
