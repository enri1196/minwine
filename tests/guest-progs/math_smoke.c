// level: crt
// cflags: -fno-builtin
// D107/D123: rounded oracle integration only; exactness is tested elsewhere.
#include <windows.h>
#include <stdio.h>

static FARPROC get(HMODULE dll, const char *name) {
    FARPROC p=GetProcAddress(dll,name);
    if (!p) printf("missing %s\n",name);
    return p;
}

int main(void) {
    HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll"),n=GetModuleHandleA("ntdll.dll");
    if (!u || !m || !n) return 2;
    const char *unary[]={"sqrt","floor","ceil","trunc","round","nearbyint","rint","fabs"};
    const double arguments[]={2,-1.75,-1.75,-1.75,0.5,0.5,0.5,-1.75};
    for (unsigned i=0;i<sizeof unary/sizeof unary[0];++i) {
        FARPROC p=get(u,unary[i]);if (!p) return 2;
        printf("%s %.15g\n",unary[i],((double(*)(double))p)(arguments[i]));
    }
    const char *binary[]={"fmod","remainder","fmin","fmax","fdim","copysign","nextafter"};
    for (unsigned i=0;i<sizeof binary/sizeof binary[0];++i) {
        FARPROC p=get(u,binary[i]);if (!p) return 2;
        printf("%s %.15g\n",binary[i],((double(*)(double,double))p)(7,2));
    }
    FARPROC p=get(u,"fma");if (!p) return 2;
    printf("fma %.15g\n",((double(*)(double,double,double))p)(1,2,3));
    p=get(u,"modf");if (!p) return 2;
    double integral=0,part=((double(*)(double,double*))p)(1.75,&integral);
    printf("modf %.15g %.15g\n",part,integral);
    p=get(m,"frexp");if (!p) return 2;
    int exponent=0;part=((double(*)(double,int*))p)(1.5,&exponent);
    printf("msvcrt frexp %.15g %d\n",part,exponent);
    p=get(m,"ldexp");if (!p) return 2;
    printf("msvcrt ldexp %.15g\n",((double(*)(double,int))p)(0.75,2));
    p=get(n,"sqrt");if (!p) return 2;
    printf("ntdll sqrt %.15g\n",((double(*)(double))p)(2));
    p=get(u,"sqrtf");if (!p) return 2;
    printf("sqrtf %.15g\n",(double)((float(*)(float))p)(2));
    return 0;
}
