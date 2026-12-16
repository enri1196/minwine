// level: kernel32-only
// link: crt_closure_watch
// cflags: -ffreestanding -fno-builtin
// D104/D210/D49: documented exit cleanup and LIFO contracts. D891 (native
// run r2 49664228817, child-fl-*): every path that reaches ExitProcess has
// its streams flushed at ucrtbase's detach, so the observer sees the 8
// buffered bytes after _exit, _Exit and quick_exit too (observed), and after
// _c_exit and a no-report-fault abort (inferred: both end in ExitProcess).
// No CRT startup: each mode calls ucrtbase's exports directly, avoiding
// mingw's startup exit tables or statically linked exit wrappers.
#include "k32.h"
__declspec(dllimport) void closure_watch_expect(int,int);
__declspec(dllimport) void closure_watch_note(int);
__declspec(dllimport) void closure_watch_fail(void);
typedef void (__cdecl *vfn)(void);
typedef int (__cdecl *regfn)(vfn);
typedef struct { void *first,*last,*end; } table_t;
static table_t table;
static int (__cdecl *reg)(table_t *,vfn);
static int local_sequence;
static void __cdecl one(void) {closure_watch_note(1);}
static void __cdecl two(void) {closure_watch_note(2);}
static void __cdecl quick_one(void) {closure_watch_note(3);}
static void __cdecl quick_two(void) {closure_watch_note(4);}
static void __cdecl table_one(void) {local_sequence=10*local_sequence+1;}
static void __cdecl table_three(void) {local_sequence=10*local_sequence+3;}
static int tally;
static void __cdecl table_tally(void) {tally++;}
static void __cdecl table_two(void) {
    local_sequence=10*local_sequence+2;
    if(reg(&table,table_three)!=0)closure_watch_fail();
}
static void __cdecl aborted(int sig) {if(sig!=22)closure_watch_fail();closure_watch_note(5);}
static void expect(int ok) {if(!ok){out("FAIL exit setup\n");closure_watch_fail();}}
void entry(void) {
    const char *mode=GetCommandLineA();
    for(const char *p=mode;*p;p++)if(*p==' ')mode=p+1;
    // The observer is already initialized before this dynamic load (D121).
    HMODULE ucrt=LoadLibraryW(L"ucrtbase.dll");
    if(!ucrt){out("FAIL ucrtbase load\n");ExitProcess(1);}
#define GET(type,name) (type)(void *)GetProcAddress(ucrt,name)
    regfn normal=GET(regfn,"_crt_atexit"),quick=GET(regfn,"_crt_at_quick_exit");
    void *(__cdecl *open)(const char *,const char *)=GET(void *(__cdecl *)(const char *,const char *),"fopen");
    int (__cdecl *puts_to)(const char *,void *)=GET(int (__cdecl *)(const char *,void *),"fputs");
    int (__cdecl *buffer)(void *,char *,int,size_t)=GET(int (__cdecl *)(void *,char *,int,size_t),"setvbuf");
    expect(normal&&quick&&open&&puts_to&&buffer);
    if(!normal||!quick||!open||!puts_to||!buffer)ExitProcess(1);
    static char storage[4096];void *stream=open("closure-exit.txt","wb");
    expect(stream&&buffer(stream,storage,0,sizeof storage)==0);
    if(!stream)ExitProcess(1);
    expect(puts_to("buffered",stream)>=0);
    expect(normal(one)==0&&normal(two)==0&&quick(quick_one)==0&&quick(quick_two)==0);
    if(same(mode,"tables")) {
        int (__cdecl *init)(table_t *)=GET(int (__cdecl *)(table_t *),"_initialize_onexit_table");
        int (__cdecl *execute)(table_t *)=GET(int (__cdecl *)(table_t *),"_execute_onexit_table");
        reg=GET(int (__cdecl *)(table_t *,vfn),"_register_onexit_function");
        expect(init&&execute&&reg);if(!init||!execute||!reg)ExitProcess(1);
        expect(init(&table)==0&&execute(&table)==0);
        expect(reg(&table,table_one)==0&&reg(&table,table_two)==0);
        expect(init(&table)==0); // Existing nonempty table must survive init.
        expect(execute(&table)==0&&local_sequence==231);
        expect(execute(&table)==0&&local_sequence==231);
        expect(init(&table)==0&&reg(&table,table_one)==0&&execute(&table)==0&&local_sequence==2311);
        // D154/D886: the OS-mode twins work on the same table format and
        // leave both errno slots alone on success and for a NULL table. A
        // failed growth (ENOMEM in the OS errno) cannot be driven here.
        int (__cdecl *oinit)(table_t *)=GET(int (__cdecl *)(table_t *),"_o__initialize_onexit_table");
        int (__cdecl *oexecute)(table_t *)=GET(int (__cdecl *)(table_t *),"_o__execute_onexit_table");
        int (__cdecl *oreg)(table_t *,vfn)=GET(int (__cdecl *)(table_t *,vfn),"_o__register_onexit_function");
        int *(__cdecl *app_errno)(void)=GET(int *(__cdecl *)(void),"_errno");
        int *(__cdecl *os_errno)(void)=GET(int *(__cdecl *)(void),"_o__errno");
        expect(oinit&&oexecute&&oreg&&app_errno&&os_errno);
        if(!oinit||!oexecute||!oreg||!app_errno||!os_errno)ExitProcess(1);
        int (__cdecl *plain)(table_t *,vfn)=reg;
        *app_errno()=1111;*os_errno()=2222;
        reg=oreg;local_sequence=0;
        expect(oinit(&table)==0&&oexecute(&table)==0&&local_sequence==0);
        expect(oreg(&table,table_one)==0&&oreg(&table,table_two)==0);
        expect(oinit(&table)==0); // A nonempty table survives the twin's init too.
        expect(oexecute(&table)==0&&local_sequence==231);
        // Registered through the twin, run by the plain function, and back.
        local_sequence=0;
        expect(oinit(&table)==0&&oreg(&table,table_one)==0&&oreg(&table,table_three)==0);
        expect(execute(&table)==0&&local_sequence==31);
        local_sequence=0;
        expect(init(&table)==0&&plain(&table,table_three)==0&&plain(&table,table_one)==0);
        expect(oexecute(&table)==0&&local_sequence==13);
        // Forty entries grow the twin's table past its first 32 slots.
        expect(oinit(&table)==0);
        for(int i=0;i<40;i++)expect(oreg(&table,table_tally)==0);
        expect(oexecute(&table)==0&&tally==40);
        expect(*app_errno()==1111&&*os_errno()==2222);
        expect(oinit(NULL)==-1&&oreg(NULL,table_one)==-1&&oexecute(NULL)==-1);
        expect(*app_errno()==1111&&*os_errno()==2222);
        closure_watch_expect(8,0);ExitProcess(0);
    }
    if(same(mode,"cexit")) {
        vfn f=GET(vfn,"_cexit");expect(f!=NULL);if(!f)ExitProcess(1);
        f();
        HANDLE h=CreateFileA("closure-exit.txt",GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_WRITE,NULL,OPEN_EXISTING,0,NULL);
        char data[9];DWORD got=0;
        expect(h!=INVALID_HANDLE_VALUE&&ReadFile(h,data,8,&got,NULL)&&got==8);
        if(h!=INVALID_HANDLE_VALUE)CloseHandle(h);
        for(unsigned i=0;i<got;i++)expect(data[i]=="buffered"[i]);
        closure_watch_expect(8,21);f();ExitProcess(0);
    }
    if(same(mode,"c_exit")) {
        vfn f=GET(vfn,"_c_exit");expect(f!=NULL);if(!f)ExitProcess(1);
        f();closure_watch_expect(8,0);ExitProcess(0);
    }
    if(same(mode,"abort")) {
        unsigned (__cdecl *flags)(unsigned,unsigned)=GET(unsigned (__cdecl *)(unsigned,unsigned),"_set_abort_behavior");
        void *(__cdecl *sig)(int,void *)=GET(void *(__cdecl *)(int,void *),"signal");
        vfn f=GET(vfn,"abort");expect(flags&&sig&&f);if(!flags||!sig||!f)ExitProcess(1);
        unsigned old=flags(0,3);expect((flags(1,1)&3)==0);
        expect((flags(0,1)&3)==1);flags(old&~2u,3);
        sig(22,(void *)aborted);closure_watch_expect(8,5);f();
    } else {
        const char *name=same(mode,"quick_exit")?"quick_exit":same(mode,"_exit")?"_exit":same(mode,"_Exit")?"_Exit":"exit";
        void (__cdecl *f)(int)=GET(void (__cdecl *)(int),name);expect(f!=NULL);if(!f)ExitProcess(1);
        closure_watch_expect(8,same(mode,"exit")?21:same(mode,"quick_exit")?43:0);
        f(0);
    }
    expect(0);ExitProcess(1);
}
