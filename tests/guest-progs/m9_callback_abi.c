// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// D230-D232: independent compiler-generated PE callbacks. Private bridge
// self-check, oracle=no: the call numbers have no Windows counterpart.
#include "k32.h"
#include <stddef.h>
#include <stdint.h>

typedef struct { uint32_t nr,argc; uint64_t args[16]; } Raw;
typedef struct { uint32_t version,count,fp,reserved; uint64_t args[16]; } Frame;
typedef struct { uint32_t version,op,length,timeout; uint64_t generation,id; } Request;
typedef struct {
    uint32_t version,status,length,reserved;
    uint64_t generation,sequence,id;
    uint32_t host_tid,guest_tid;
    uint64_t pumps;
    uint32_t worker_host_tid,reserved2;
    unsigned char payload[64];
} Answer;
/* D707: nt_types::platform's CallbackFrame, PlatformRequest and
   PlatformCompletion assert the same offsets. */
_Static_assert(sizeof(Frame)==144 && offsetof(Frame,count)==4 && offsetof(Frame,fp)==8
               && offsetof(Frame,reserved)==12 && offsetof(Frame,args)==16,"CallbackFrame");
_Static_assert(sizeof(Request)==32 && offsetof(Request,op)==4 && offsetof(Request,length)==8
               && offsetof(Request,timeout)==12 && offsetof(Request,generation)==16
               && offsetof(Request,id)==24,"PlatformRequest");
_Static_assert(offsetof(Answer,status)==4 && offsetof(Answer,length)==8 && offsetof(Answer,reserved)==12
               && offsetof(Answer,generation)==16 && offsetof(Answer,sequence)==24 && offsetof(Answer,id)==32
               && offsetof(Answer,host_tid)==40 && offsetof(Answer,guest_tid)==44 && offsetof(Answer,pumps)==48
               && offsetof(Answer,worker_host_tid)==56 && offsetof(Answer,reserved2)==60
               && offsetof(Answer,payload)==64,"PlatformCompletion");
void *memcpy(void *dst,const void *src,size_t n) {
    volatile unsigned char *d=dst; const volatile unsigned char *s=src;
    for(size_t i=0;i<n;i++) d[i]=s[i]; return dst;
}
static DWORD owner_tid;
static uint64_t owner_teb;
static volatile LONG faults;
static volatile LONG failed;

static uint32_t gate(Raw *raw) {
    return ((uint32_t (*)(Raw *))(uintptr_t)*(volatile uint64_t *)(uintptr_t)0x7ffd0000)(raw);
}
static uint64_t teb(void) { uint64_t value; __asm__("movq %%gs:0x30,%0":"=r"(value)); return value; }
static void require(int yes) { if(!yes) InterlockedExchange(&failed,1); }
static uint32_t invoke(void *fn,Frame *frame,uint64_t *result) {
    Raw raw={82,5,{(uint64_t)(uintptr_t)fn,(uint64_t)(uintptr_t)GetModuleHandleW(0),(uint64_t)(uintptr_t)frame,16+frame->count*8,(uint64_t)(uintptr_t)result}};
    return gate(&raw);
}
static uint64_t terminal_callback(uint64_t mode) {
    if(mode==1) ExitProcess(0xc1234500);
    if(mode==2) ExitThread(0xc1234501);
    RaiseException(0xe0420042,0,0,0);
    return 0;
}
static int contains(const char *s,const char *word) {
    for(;*s;s++) { const char *a=s,*b=word; while(*b && *a==*b) a++,b++; if(!*b) return 1; } return 0;
}
static uint64_t leaf(uint64_t a,uint64_t b,uint64_t c,uint64_t d,uint64_t e,uint64_t f,uint64_t g,uint64_t h,
                     uint64_t i,uint64_t j,uint64_t k,uint64_t l,uint64_t m,uint64_t n,uint64_t o,uint64_t p) {
    uint64_t v[]={a,b,c,d,e,f,g,h,i,j,k,l,m,n,o,p};
    for(unsigned index=0;index<16;index++) require(v[index]==0xfedcba9800000000ULL+index);
    require(GetCurrentThreadId()==owner_tid && teb()==owner_teb);
    return 0xfedcba9b89abcdefULL; // both previous exit-tag bits set
}
static uint64_t floating(double a,float b,uint64_t c,double d,uint64_t e,double f) {
    require(a==1.5 && b==2.25f && c==0x123456789abcdef0ULL && d==-3.75 && e==0x9876543210abcdefULL && f==8.5);
    return 0x8000000300000042ULL;
}
static uint64_t narrow(unsigned char a,unsigned short b,unsigned long c,int d,int64_t e) {
    require(a==0x12 && b==0x3456 && c==0x789abcdeUL && d==-7 && e==-9);
    return (uint64_t)(int64_t)-11;
}
static void raise_inner(void) { RaiseException(0xe0420042,0,0,0); }
static uint64_t exception_callback(uint64_t a,uint64_t b,uint64_t c,uint64_t d,uint64_t e) {
    require(a==1 && b==2 && c==3 && d==4 && e==5);
    __try { raise_inner(); }
    __except(GetExceptionCode()==0xe0420042?EXCEPTION_EXECUTE_HANDLER:EXCEPTION_CONTINUE_SEARCH) { faults++; }
    return 0xffff000388887777ULL;
}
static uint64_t nested(uint64_t a,uint64_t b,uint64_t c,uint64_t d) {
    require(a==11 && b==12 && c==13 && d==14);
    Frame frame={1,5,0,0,{1,2,3,4,5}}; uint64_t result=0;
    require(invoke(exception_callback,&frame,&result)==0 && result==0xffff000388887777ULL);
    require(GetCurrentThreadId()==owner_tid && teb()==owner_teb);
    return 0x8765432100000000ULL;
}

// Full 128-bit XMM6-15 plus RSI/RDI sentinel, across a reentrant host gate.
// The PE caller saves/restores its own nonvolatile state around this helper.
extern uint32_t register_sentinel(Raw *raw);
__asm__(
".text\n.globl register_sentinel\n"
".seh_proc register_sentinel\nregister_sentinel:\n"
"pushq %rsi\n.seh_pushreg %rsi\npushq %rdi\n.seh_pushreg %rdi\n"
"subq $200,%rsp\n.seh_stackalloc 200\n"
"movdqu %xmm6,32(%rsp)\n.seh_savexmm %xmm6,32\n"
"movdqu %xmm7,48(%rsp)\n.seh_savexmm %xmm7,48\n"
"movdqu %xmm8,64(%rsp)\n.seh_savexmm %xmm8,64\n"
"movdqu %xmm9,80(%rsp)\n.seh_savexmm %xmm9,80\n"
"movdqu %xmm10,96(%rsp)\n.seh_savexmm %xmm10,96\n"
"movdqu %xmm11,112(%rsp)\n.seh_savexmm %xmm11,112\n"
"movdqu %xmm12,128(%rsp)\n.seh_savexmm %xmm12,128\n"
"movdqu %xmm13,144(%rsp)\n.seh_savexmm %xmm13,144\n"
"movdqu %xmm14,160(%rsp)\n.seh_savexmm %xmm14,160\n"
"movdqu %xmm15,176(%rsp)\n.seh_savexmm %xmm15,176\n.seh_endprologue\n"
"stmxcsr 192(%rsp)\nmovl 192(%rsp),%eax\nxorl $0x2000,%eax\nmovl %eax,196(%rsp)\nldmxcsr 196(%rsp)\nmovq $0x5151,%rsi\nmovq $0x7171,%rdi\n"
".irp reg,6,7,8,9,10,11,12,13,14,15\nmovl $\\reg,%edx\nmovd %edx,%xmm\\reg\npshufd $0,%xmm\\reg,%xmm\\reg\n.endr\n"
"movq 0x7ffd0000,%rax\ncall *%rax\ntestl %eax,%eax\njnz 9f\n"
"cmpq $0x5151,%rsi\njne 8f\ncmpq $0x7171,%rdi\njne 8f\nstmxcsr 196(%rsp)\nmovl 192(%rsp),%edx\nxorl $0x2000,%edx\nxorl 196(%rsp),%edx\nandl $0xffc0,%edx\njnz 8f\n"
".irp reg,6,7,8,9,10,11,12,13,14,15\nmovl $\\reg,%edx\nmovd %edx,%xmm0\npshufd $0,%xmm0,%xmm0\npcmpeqb %xmm\\reg,%xmm0\npmovmskb %xmm0,%edx\ncmpl $65535,%edx\njne 8f\n.endr\n"
"jmp 9f\n8: movl $1,%eax\n9: ldmxcsr 192(%rsp)\n"
"movdqu 32(%rsp),%xmm6\nmovdqu 48(%rsp),%xmm7\nmovdqu 64(%rsp),%xmm8\nmovdqu 80(%rsp),%xmm9\nmovdqu 96(%rsp),%xmm10\nmovdqu 112(%rsp),%xmm11\nmovdqu 128(%rsp),%xmm12\nmovdqu 144(%rsp),%xmm13\nmovdqu 160(%rsp),%xmm14\nmovdqu 176(%rsp),%xmm15\n"
"addq $200,%rsp\npopq %rdi\npopq %rsi\nret\n.seh_endproc\n");

static Answer identity(uint64_t generation,uint64_t id) {
    Request r={1,1,0,3000,generation,id}; Answer a={0};
    Raw raw={81,4,{(uint64_t)(uintptr_t)&r,sizeof(r),(uint64_t)(uintptr_t)&a,sizeof(a)}};
    require(gate(&raw)==0 && a.version==1 && a.status==0 && a.id==id && a.guest_tid==GetCurrentThreadId() && a.worker_host_tid!=a.host_tid && a.worker_host_tid);
    return a;
}
static DWORD WINAPI second_thread(LPVOID p) {
    uint64_t generation=*(uint64_t *)p;
    Answer a=identity(generation,123);
    require(a.pumps==0 && GetCurrentThreadId()!=owner_tid && teb()!=owner_teb); // console path has not initialized SDL
#ifdef M9_VIDEO
    Request r={1,2,0,5000,generation,124}; Answer video={0};
    Raw raw={81,4,{(uint64_t)(uintptr_t)&r,sizeof(r),(uint64_t)(uintptr_t)&video,sizeof(video)}};
    require(gate(&raw)==0 && video.pumps>0 && video.host_tid==a.host_tid && video.guest_tid==GetCurrentThreadId());
    require(video.length==7); for(unsigned i=0;i<7;i++) require(video.payload[i]=="wayland"[i]);
    out(failed?"late Wayland init: FAIL\n":"late Wayland init: pass\n");
#endif
    return failed?1:0;
}
void entry(void) {
    owner_tid=GetCurrentThreadId(); owner_teb=teb();
    const char *line=GetCommandLineA();
    if(contains(line,"--callback-")) {
        Frame end={1,1,0,0,{contains(line,"--callback-process")?1:contains(line,"--callback-thread")?2:3}};
        uint64_t result=0; invoke(terminal_callback,&end,&result); ExitProcess(99);
    }
    Answer a=identity(0,42); require(a.generation && a.sequence && a.host_tid && a.pumps==0);
    HANDLE thread=CreateThread(0,0,second_thread,&a.generation,0,0); require(thread!=0);
    require(WaitForSingleObject(thread,5000)==WAIT_OBJECT_0); CloseHandle(thread);
    Frame frame={1,16,0,0,{0}}; uint64_t result=0;
    for(unsigned i=0;i<16;i++) frame.args[i]=0xfedcba9800000000ULL+i;
    require(invoke(leaf,&frame,&result)==0 && result==0xfedcba9b89abcdefULL);
    Frame fp={1,6,0x2b,0,{0x3ff8000000000000ULL,0x40100000,0x123456789abcdef0ULL,0xc00e000000000000ULL,0x9876543210abcdefULL,0x4021000000000000ULL}};
    require(invoke(floating,&fp,&result)==0 && result==0x8000000300000042ULL);
    Frame widths={1,5,0,0,{0xdeadbeef12340012ULL,0xdeadbeef12343456ULL,0xdeadbeef789abcdeULL,0x12345678fffffff9ULL,(uint64_t)-9}};
    require(invoke(narrow,&widths,&result)==0 && result==(uint64_t)-11);
    Frame nest={1,4,0,0,{11,12,13,14}};
    Raw raw={82,5,{(uint64_t)(uintptr_t)nested,(uint64_t)(uintptr_t)GetModuleHandleW(0),(uint64_t)(uintptr_t)&nest,48,(uint64_t)(uintptr_t)&result}};
    require(register_sentinel(&raw)==0 && result==0x8765432100000000ULL && faults==1);
    require(GetCurrentThreadId()==owner_tid && teb()==owner_teb);
    out(failed?"m9 callback ABI: FAIL\n":"m9 callback ABI: pass\n"); ExitProcess(failed?1:0);
}
