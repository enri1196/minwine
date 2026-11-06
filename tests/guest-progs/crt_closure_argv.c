// level: crt
// D104/D210/D49: UCRT wildcard expansion, sorted per D104's documented
// project default. msvcrt's documented D178 no-expansion subset is separate.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
static int failures;
static void expect(const char *s,int ok) {printf("%s: %s\n",s,ok?"ok":"FAIL");if(!ok)++failures;}
int main(int argc,char **argv) {
    int contract=argc>1&&!strcmp(argv[1],"--msvcrt-contract");
    const char *names[]={"wc\\z.txt","wc\\A.txt","wc\\q.dat","wc\\long.dat"};
    expect("directory fixture",CreateDirectoryA("wc",NULL));
    for(unsigned i=0;i<4;i++) {
        HANDLE h=CreateFileA(names[i],GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,NULL,CREATE_ALWAYS,0,NULL);
        expect("file fixture",h!=INVALID_HANDLE_VALUE);if(h!=INVALID_HANDLE_VALUE)CloseHandle(h);
    }
    HMODULE ucrt=GetModuleHandleW(L"ucrtbase.dll");
    int (__cdecl *configure)(int)=(void *)GetProcAddress(ucrt,"_configure_narrow_argv");
    int (__cdecl *wide)(int)=(void *)GetProcAddress(ucrt,"_configure_wide_argv");
    int *(__cdecl *argc_slot)(void)=(void *)GetProcAddress(ucrt,"__p___argc");
    char ***(__cdecl *argv_slot)(void)=(void *)GetProcAddress(ucrt,"__p___argv");
    wchar_t ***(__cdecl *wargv_slot)(void)=(void *)GetProcAddress(ucrt,"__p___wargv");
    expect("argv exports",configure&&wide&&argc_slot&&argv_slot&&wargv_slot);
    if(!contract&&configure&&wide&&argc_slot&&argv_slot&&wargv_slot) {
        expect("unexpanded mode",configure(1)==0&&*argc_slot()==4);
        char **a=*argv_slot();
        expect("literal wildcards",a&&!strcmp(a[1],"wc\\*.txt")&&!strcmp(a[2],"wc\\?.dat")&&!strcmp(a[3],"wc\\missing*.none")&&a[4]==NULL);
        expect("expanded narrow mode",configure(2)==0&&*argc_slot()==5);
        a=*argv_slot();
        const char *expected[]={"wc\\A.txt","wc\\z.txt","wc\\q.dat","wc\\missing*.none"};
        int ok=a&&*argc_slot()==5;
        if(ok)for(int i=0;i<4;i++)if(strcmp(a[i+1],expected[i]))ok=0;
        expect("narrow sorted directory prefix/question/no-match",ok&&a[5]==NULL);
        expect("expanded wide mode",wide(2)==0&&*argc_slot()==5);
        wchar_t **w=*wargv_slot();
        const wchar_t *wexpected[]={L"wc\\A.txt",L"wc\\z.txt",L"wc\\q.dat",L"wc\\missing*.none"};
        ok=w&&*argc_slot()==5;
        if(ok)for(int i=0;i<4;i++)if(wcscmp(w[i+1],wexpected[i]))ok=0;
        expect("wide sorted directory prefix/question/no-match",ok&&w[5]==NULL);
    }
    HMODULE legacy=LoadLibraryW(L"msvcrt.dll");
    int (__cdecl *getargs)(int *,char ***,char ***,int,void *)=(void *)GetProcAddress(legacy,"__getmainargs");
    expect("legacy getmainargs",getargs!=NULL);
    if(getargs) {
        int n=0,start=0;char **a=NULL,**env=NULL;
        expect("D178 msvcrt subset call",getargs(&n,&a,&env,1,&start)==0);
        // The opt-in documented-contract check intentionally exposes the
        // D178 missing implementation; it is not a passing conformance case.
        if(contract)expect("D104 msvcrt doWildCard expands",n==6&&a&&!strcmp(a[2],"wc\\A.txt"));
        else expect("D178 msvcrt still partial/no expansion",n==4&&a&&!strcmp(a[1],"wc\\*.txt"));
    }
    for(unsigned i=0;i<4;i++)DeleteFileA(names[i]);RemoveDirectoryA("wc");
    printf("argv closure failures=%d\n",failures);return failures!=0;
}
