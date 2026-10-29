// Independent C invocation through verified libm addresses. No DUT linkage.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fenv.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef union { uint64_t bits; double value; } Real;
int main(void) {
    void *library=dlopen("libm.so.6",RTLD_NOW);if(!library)return 1;
    const char *names[]={"log10","log1p"};
    const uint64_t inputs[]={UINT64_C(0x3feffffffffffff8),UINT64_C(0x3fdffffffffffff1),UINT64_C(0x0010000000000000)};
    const int modes[]={FE_TONEAREST,FE_DOWNWARD,FE_UPWARD,FE_TOWARDZERO};
    for(unsigned function=0;function<2;++function) {
        void *address=dlsym(library,names[function]);Dl_info info;
        if(!address || !dladdr(address,&info))return 2;
        double(*reference)(double)=NULL;
        // POSIX dlsym explicitly permits conversion to the function pointer.
        *(void **)(&reference)=address;
        for(unsigned i=0;i<3;++i)for(unsigned mode=0;mode<4;++mode) {
            Real input={.bits=inputs[i]},result;fenv_t original;
            if(feholdexcept(&original) || fesetround(modes[mode]))return 3;
            result.value=reference(input.value);int flags=fetestexcept(FE_ALL_EXCEPT);
            if(fesetenv(&original))return 4;
            printf("%s %u %016" PRIx64 " %016" PRIx64 " %x %s\n",names[function],mode,input.bits,result.bits,flags,info.dli_fname);
        }
    }
    return 0;
}
