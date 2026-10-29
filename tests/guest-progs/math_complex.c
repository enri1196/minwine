// level: crt
// cflags: -fms-extensions -fno-builtin
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>
#include "math_common_boundaries.h"
#include "math_complex_replay.h"
typedef union {uint64_t bits;double value;} D;
typedef union {uint32_t bits;float value;} F;
typedef struct {double v[2];} C64;
typedef struct {float v[2];} C32;
_Static_assert(sizeof(C64)==16 && sizeof(C32)==8,"Microsoft complex aggregate sizes");
static int failures,*error_u,*error_m;
static unsigned long *dos_u,*dos_m;
static void expect(const char *what,int yes) {if(!yes){printf("FAIL %s\n",what);++failures;}}
static uint64_t next(uint64_t *state){uint64_t x=(*state+=UINT64_C(0x9e3779b97f4a7c15));x=(x^(x>>30))*UINT64_C(0xbf58476d1ce4e5b9);x=(x^(x>>27))*UINT64_C(0x94d049bb133111eb);return x^(x>>31);}
static void mix(uint64_t *h,uint64_t x){*h=(*h^x)*UINT64_C(0x100000001b3);}
static void invoke(FARPROC proc,int op,int single,uint64_t *a,uint64_t *r){
 if(single){C32 x,y,z;for(int i=0;i<2;i++){F p={.bits=(uint32_t)a[i]},q={.bits=(uint32_t)a[i+2]};x.v[i]=p.value;y.v[i]=q.value;}
  if(op==0){F f={.value=((float(*)(C32))proc)(x)};r[0]=f.bits;r[1]=0;return;}
  z=op==1?((C32(*)(C32,C32))proc)(x,y):((C32(*)(C32,float))proc)(x,y.v[0]);
  for(int i=0;i<2;i++){F f={.value=z.v[i]};r[i]=f.bits;}
 }else{C64 x,y,z;for(int i=0;i<2;i++){D p={.bits=a[i]},q={.bits=a[i+2]};x.v[i]=p.value;y.v[i]=q.value;}
  if(op==0){D d={.value=((double(*)(C64))proc)(x)};r[0]=d.bits;r[1]=0;return;}
  z=op==1?((C64(*)(C64,C64))proc)(x,y):((C64(*)(C64,double))proc)(x,y.v[0]);
  for(int i=0;i<2;i++){D d={.value=z.v[i]};r[i]=d.bits;}
 }
}
static void one(FARPROC proc,int op,int single,unsigned mode,uint64_t *a,uint64_t *hash,unsigned *count){
 unsigned controls=0x1f80|(mode<<13),old=(*count&1)?4:0;uint64_t r[2];
 unsigned short cw,sw,ca,sa;__asm__ volatile("fnstcw %0":"=m"(cw));__asm__ volatile("fnstsw %0":"=m"(sw));
 *error_u=71;*error_m=72;*dos_u=73;*dos_m=74;_mm_setcsr(controls|old);
 invoke(proc,op,single,a,r);unsigned flags=_mm_getcsr();
 __asm__ volatile("fnstcw %0":"=m"(ca));__asm__ volatile("fnstsw %0":"=m"(sa));
 mix(hash,r[0]);mix(hash,r[1]);mix(hash,flags&0x3d);++*count;
 // Exact errno is checked by explicit targeted cases; every replay checks isolation.
 if((flags&~0x3f)!=controls || (flags&old)!=old || cw!=ca || sw!=sa || *error_m!=72 || *dos_u!=73 || *dos_m!=74 || (*error_u!=71 && *error_u!=33 && *error_u!=34)){
  if(failures<4)printf("FAIL complex state op=%d mode=%u flags=%x errno=%d\n",op,mode,flags,*error_u);++failures;
 }
}
static void replay(HMODULE u,int op,int variant){
 const char *names[3][3]={{"norm","normf","norml"},{"_Cmulcc","_FCmulcc","_LCmulcc"},{"_Cmulcr","_FCmulcr","_LCmulcr"}};
 FARPROC proc=GetProcAddress(u,names[op][variant]);expect("complex arithmetic export",proc!=0);if(!proc)return;
 int single=variant==1;uint64_t sign=UINT64_C(1)<<(single?31:63),inf=single?UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000),quiet=single?UINT64_C(0x400000):UINT64_C(0x8000000000000),unit=single?UINT64_C(0x3f800000):UINT64_C(0x3ff0000000000000),half=single?UINT64_C(0x3f000000):UINT64_C(0x3fe0000000000000);
 int arity=op==0?2:op==1?4:3;
 for(unsigned mode=0;mode<4;mode++){
  uint64_t hash=UINT64_C(0xcbf29ce484222325),state=single?UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448);unsigned count=0;
  for(unsigned i=0;i<100000;i++){uint64_t a[4]={0};for(int j=0;j<arity;j++){a[j]=next(&state);if(single)a[j]&=UINT64_C(0xffffffff);}one(proc,op,single,mode,a,&hash,&count);}
  for(unsigned i=0;i<sizeof(common_boundaries)/sizeof(*common_boundaries);i++)if(common_boundaries[i].precision==(single?32:64)){
   uint64_t x=common_boundaries[i].bits;
   if(op==0){uint64_t a[][4]={{x,0,0,0},{0,x,0,0},{x,x,0,0}};for(int j=0;j<3;j++)one(proc,op,single,mode,a[j],&hash,&count);}
   else if(op==1){uint64_t a[][4]={{x,0,unit,0},{0,x,0,unit},{x,x,unit,unit|sign},{x,unit,unit,x},{x,0,half,0}};for(int j=0;j<5;j++)one(proc,op,single,mode,a[j],&hash,&count);}
   else{uint64_t a[][4]={{x,0,unit,0},{0,x,unit|sign,0},{unit,unit,x,0},{x,x,half,0}};for(int j=0;j<4;j++)one(proc,op,single,mode,a[j],&hash,&count);}
  }
  uint64_t choices[]={0,sign,inf,inf|sign,inf|quiet|123,inf|1,unit,unit|sign};
  unsigned total=1u<<(3*arity);
  for(unsigned i=0;i<total;i++){uint64_t a[4]={0};unsigned n=i;for(int j=arity-1;j>=0;j--){a[j]=choices[n&7];n>>=3;}one(proc,op,single,mode,a,&hash,&count);}
  if(op==1){uint64_t maximum=inf-1,a[][4]={{maximum,maximum,maximum,maximum},{maximum,maximum,maximum,maximum|sign},{unit,unit,unit,unit}};for(int j=0;j<3;j++)one(proc,op,single,mode,a[j],&hash,&count);}
  unsigned row=op*12+variant*4+mode;
  if(hash!=complex_replay[row].hash || count!=complex_replay[row].count){printf("FAIL %s mode=%u hash=%llx want=%llx count=%u/%u\n",names[op][variant],mode,(unsigned long long)hash,(unsigned long long)complex_replay[row].hash,count,complex_replay[row].count);++failures;}
 }
}
static void representation(HMODULE u,int single,int variant){
 const char *builds[]={"_Cbuild","_FCbuild","_LCbuild"};
 FARPROC build=GetProcAddress(u,builds[variant]),real=GetProcAddress(u,single?"crealf":"creal"),imag=GetProcAddress(u,single?"cimagf":"cimag"),conj=GetProcAddress(u,single?"conjf":"conj"),proj=GetProcAddress(u,single?"cprojf":"cproj");
 expect("complex representation exports",build&&real&&imag&&conj&&proj);if(!build||!real||!imag||!conj||!proj)return;
 uint64_t state=single?UINT64_C(0x4d38425f46333221):UINT64_C(0x4d38425f4d415448),sign=UINT64_C(1)<<(single?31:63),inf=single?UINT64_C(0x7f800000):UINT64_C(0x7ff0000000000000);
 for(unsigned mode=0;mode<4;mode++)for(unsigned i=0;i<100000+sizeof(common_boundaries)/sizeof(*common_boundaries);i++){
  uint64_t x=next(&state),y=next(&state);if(single){x&=UINT64_C(0xffffffff);y&=UINT64_C(0xffffffff);}
  if(i>=100000){unsigned j=i-100000;if(common_boundaries[j].precision!=(single?32:64))continue;x=common_boundaries[j].bits;y=x^sign;}
  unsigned controls=0x1f80|(mode<<13),old=i&1?0x21:0;*error_u=71;_mm_setcsr(controls|old);
  uint64_t r[2],c[2],p[2],a,b;
  if(single){F dx={.bits=(uint32_t)x},dy={.bits=(uint32_t)y};C32 z=((C32(*)(float,float))build)(dx.value,dy.value),cz=((C32(*)(C32))conj)(z),pz=((C32(*)(C32))proj)(z);F ar={.value=((float(*)(C32))real)(z)},br={.value=((float(*)(C32))imag)(z)};a=ar.bits;b=br.bits;for(int j=0;j<2;j++){F v={.value=z.v[j]},w={.value=cz.v[j]},t={.value=pz.v[j]};r[j]=v.bits;c[j]=w.bits;p[j]=t.bits;}}
  else{D dx={.bits=x},dy={.bits=y};C64 z=((C64(*)(double,double))build)(dx.value,dy.value),cz=((C64(*)(C64))conj)(z),pz=((C64(*)(C64))proj)(z);D ar={.value=((double(*)(C64))real)(z)},br={.value=((double(*)(C64))imag)(z)};a=ar.bits;b=br.bits;for(int j=0;j<2;j++){D v={.value=z.v[j]},w={.value=cz.v[j]},t={.value=pz.v[j]};r[j]=v.bits;c[j]=w.bits;p[j]=t.bits;}}
  int infinite=(x&(sign-1))==inf || (y&(sign-1))==inf;
  if(r[0]!=x||r[1]!=y||a!=x||b!=y||c[0]!=x||c[1]!=(y^sign)||p[0]!=(infinite?inf:x)||p[1]!=(infinite?(y&sign):y)||_mm_getcsr()!=(controls|old)||*error_u!=71){if(failures<4)printf("FAIL representation variant=%d x=%llx\n",variant,(unsigned long long)x);++failures;}
 }
}
static void targeted_errors(HMODULE u){
 FARPROC mul=GetProcAddress(u,"_Cmulcr");uint64_t r[2];
 uint64_t cases[][4]={{0,0,UINT64_C(0x7ff0000000000000),0},{UINT64_C(0x7fefffffffffffff),0,UINT64_C(0x4000000000000000),0},{1,0,UINT64_C(0x3fe0000000000000),0},{UINT64_C(0x3ff0000000000000),0,UINT64_C(0x3ff0000000000000),0}};
 unsigned want_flags[]={1,40,48,0};int want_error[]={33,34,34,71};
 for(int i=0;i<4;i++){*error_u=71;_mm_setcsr(0x1f80);invoke(mul,2,0,cases[i],r);expect("complex semantic errno/effects",*error_u==want_error[i] && (_mm_getcsr()&0x3d)==want_flags[i]);}
 // Exact subnormal product: FTZ flushes the result; DAZ clears input first.
 uint64_t a[]={UINT64_C(0x0010000000000000),0,UINT64_C(0x3fe0000000000000),0};
 *error_u=71;_mm_setcsr(0x9f80);invoke(mul,2,0,a,r);expect("complex FTZ",r[0]==0&&(_mm_getcsr()&0x3d)==48&&*error_u==34);
 a[0]=1;*error_u=71;_mm_setcsr(0x1fc0);invoke(mul,2,0,a,r);expect("complex DAZ",r[0]==0&&(_mm_getcsr()&0x3d)==0&&*error_u==71);
}
int main(void){
 HMODULE u=LoadLibraryA("ucrtbase.dll"),m=LoadLibraryA("msvcrt.dll");expect("CRT libraries",u&&m);if(!u||!m)return 1;
 error_u=((int*(*)(void))GetProcAddress(u,"_errno"))();error_m=((int*(*)(void))GetProcAddress(m,"_errno"))();dos_u=((unsigned long*(*)(void))GetProcAddress(u,"__doserrno"))();dos_m=((unsigned long*(*)(void))GetProcAddress(m,"__doserrno"))();
 for(int op=0;op<3;op++)for(int variant=0;variant<3;variant++)replay(u,op,variant);
 for(int variant=0;variant<3;variant++)representation(u,variant==1,variant);
 targeted_errors(u);
 _mm_setcsr(0x1f80);if(failures)return 1;puts("math complex ABI ok");return 0;
}
