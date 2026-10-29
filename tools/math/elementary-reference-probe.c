// Independent libm invocations, no Rust/DUT linkage. D127-D129 investigations.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fenv.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
typedef union { uint64_t bits;double value; } Real;
int main(void) {
    void *library=dlopen("libm.so.6",RTLD_NOW);if(!library)return 1;
    const uint64_t inputs[]={UINT64_C(0x3ff0000000000000),UINT64_C(0x400bb9d3beb8c86e),UINT64_C(0xc06a40c14bca2a8a)};
    const int modes[]={FE_TONEAREST,FE_DOWNWARD,FE_UPWARD,FE_TOWARDZERO};
    void *address=dlsym(library,"cbrt");Dl_info info;
    if(!address || !dladdr(address,&info) || !strstr(info.dli_fname,"libm.so"))return 2;
    double(*reference)(double);_Static_assert(sizeof(reference)==sizeof(address),"POSIX pointer representation");memcpy(&reference,&address,sizeof(reference));
    for(unsigned i=0;i<3;++i)for(unsigned mode=0;mode<4;++mode) {
        Real x={.bits=inputs[i]},y;fenv_t original;
        if(feholdexcept(&original) || fesetround(modes[mode]))return 3;
        y.value=reference(x.value);int flags=fetestexcept(FE_ALL_EXCEPT);
        if(fesetenv(&original))return 4;
        printf("cbrt %u %016" PRIx64 " %016" PRIx64 " %x %s\n",mode,x.bits,y.bits,flags,info.dli_fname);
    }
    return 0;
}
