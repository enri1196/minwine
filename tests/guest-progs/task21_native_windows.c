// level: crt
// cflags: -fms-extensions -fno-builtin
// D187: self-check exact Windows Server 2025 26100.33674 observations (D49).
#include <stdint.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef short(__cdecl *Norm)(unsigned short *);
typedef double(__cdecl *Except)(unsigned long, int, double, double, unsigned long, void *);
typedef LONG(NTAPI *Format)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG, ULONG *);
static int failed, hits, expected_kind;
static void check(const char *name, int ok) { if (!ok) { printf("FAIL %s\n", name); failed = 1; } }
static unsigned mxcsr(void) { unsigned m; __asm__ volatile("stmxcsr %0" : "=m"(m)); return m; }
static void setcsr(unsigned m) { __asm__ volatile("ldmxcsr %0" : : "m"(m)); }
struct math_error { int type; char *name; double arg1, arg2, retval; };
static int __cdecl matherr(struct math_error *e) {
    hits++;
    check("matherr record", e->type == expected_kind && strcmp(e->name, "exp") == 0 && e->arg1 == 2.5 && e->arg2 == 0);
    return 0;
}
static void va_format(Format f, const WCHAR *fmt, ...) {
    WCHAR out[32]; ULONG n = 0; va_list ap; va_start(ap, fmt);
    LONG status = f(fmt, 0, 0, 0, 0, &ap, out, sizeof out, &n); va_end(ap);
    check("single star va_list shifts", status == 0 && n == 16 && lstrcmpW(out, L"  ab cd") == 0);
}
static void __cdecl ill_handler(int sig) {check("privileged SIGILL",sig==4);hits++;}
int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll"); HMODULE n = GetModuleHandleA("ntdll.dll");
    if (!u || !n) return 2;
    const char *names[] = {"_dnorm", "_o__dnorm", "_fdnorm"};
    const unsigned states[] = {0x1f80, 0x1fbf, 0x9fc0};
    for (unsigned k = 0; k < 3; k++) {
        Norm f = (Norm)(void *)GetProcAddress(u, names[k]); if (!f) return 3;
        for (unsigned state = 0; state < 3; state++) {
            unsigned short cell[6] = {0xa5a5, 1, 0, 0, 0, 0xa5a5};
            unsigned words = k == 2 ? 2 : 4; cell[1 + words] = 0xa5a5;
            setcsr(states[state]); short r = f(cell + 1); unsigned after = mxcsr(); setcsr(0x1f80);
            check("dnorm characteristic", r == (k == 2 ? -22 : -51));
            check("dnorm guards and words", cell[0] == 0xa5a5 && cell[1 + words] == 0xa5a5 && cell[1] == 0 && cell[2] == 0 && (k == 2 || (cell[3] == 0 && cell[4] == 0)));
            check("dnorm MXCSR", after == states[state]);
        }
    }
    int *(__cdecl *app)(void) = (void *)GetProcAddress(u, "_errno");
    int *(__cdecl *os)(void) = (void *)GetProcAddress(u, "_o__errno");
    void(__cdecl *setmatherr)(void *) = (void *)GetProcAddress(u, "__setusermatherr");
    if (!app || !os || !setmatherr) return 3;
    setmatherr((void *)matherr);
    const char *en[] = {"_except1", "_o__except1"};
    for (unsigned k = 0; k < 2; k++) {
        Except f = (Except)(void *)GetProcAddress(u, en[k]); if (!f) return 3;
        expected_kind = 3;
        *app() = 71; *os() = 74; hits = 0; setcsr(0x1f80);
        double v = f(1, 20, 2.5, 7.0, 0x1f80, NULL); unsigned after = mxcsr(); setcsr(0x1f80);
        uint64_t bits; memcpy(&bits, &v, 8);
        check("except1 masked result/state", bits == UINT64_C(0x7ff0000000000000) && after == 0x1f88);
        check("except1 errno split", *app() == (k ? 71 : 34) && *os() == (k ? 34 : 74));
        check("except1 callback split", hits == (k ? 0 : 1));
        setcsr(0x1f80); v = f(1, 0, 2.5, 7.0, 0x7f80, NULL); after = mxcsr(); setcsr(0x1f80); memcpy(&bits, &v, 8);
        check("except1 directed overflow", bits == UINT64_C(0x7fefffffffffffff) && after == 0x7f88);
        const unsigned flags[] = {2, 4, 8, 0x20, 0x10};
        const int kinds[] = {4, 2, 1, 5, 0};
        const int errors[] = {0, 34, 33, 0, 0};
        for (unsigned j = 0; j < 5; j++) {
            *app() = 71; *os() = 74; hits = 0; expected_kind = kinds[j];
            setcsr(0x1f80); f(flags[j], 20, 2.5, 7.0, 0x1f80, NULL); setcsr(0x1f80);
            check("except1 error category", *app() == (!k && errors[j] ? errors[j] : 71) && *os() == (k && errors[j] ? errors[j] : 74));
            check("except1 callback category", hits == (!k && kinds[j] ? 1 : 0));
        }
    }
    setmatherr(NULL);
    WCHAR buf[32]; ULONG len = 0;
    Format f = (Format)(void *)GetProcAddress(n, "RtlFormatMessage"); if (!f) return 3;
    memset(buf, 0x2a, sizeof buf);
    check("NULL returned length", f(L"abc", 0, 0, 0, 1, NULL, buf, sizeof buf, NULL) == 0 && buf[3] == 0 && buf[4] == 0x2a2a && lstrcmpW(buf, L"abc") == 0);
    Format ex = (Format)(void *)GetProcAddress(n, "RtlFormatMessageEx"); if (!ex) return 3;
    // Ex's insert ABI is unresolved. The captured no-insert call needs no
    // context, and the existing adapter accepts its zero final argument.
    typedef LONG(NTAPI *Ex)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG, ULONG *, ULONG);
    memset(buf, 0x2a, sizeof buf);
    check("Ex plain NULL length", ((Ex)(void *)ex)(L"abc", 0, 0, 0, 1, NULL, buf, sizeof buf, NULL, 0) == 0 && buf[3] == 0 && buf[4] == 0x2a2a);
    int store = 0x5555; ULONG_PTR args[] = {(ULONG_PTR)&store};
    check("insert n emits letter", f(L"<%1!n!>", 0, 0, 0, 1, (va_list *)args, buf, sizeof buf, &len) == 0 && lstrcmpW(buf, L"<n>") == 0 && store == 0x5555 && len == 8);
    va_format(f, L"%1!*s! %2", 4, L"ab", L"cd", L"ef");
    check("string plus numeric flags", CompareStringW(0x409, 0x1008, L"coop", -1, L"co-op", -1) == 3);
    check("numeric leading zeros", CompareStringW(0x409, 8, L"2", -1, L"02", -1) == 3);
    SYSTEMTIME time = {2009, 3, 0, 7, 0, 0, 0, 0};
    check("year y yy", GetDateFormatW(0x409, 0, &time, L"y yy", buf, 32) == 5 && lstrcmpW(buf, L"9 09") == 0);
    check("genitive flag on day", GetLocaleInfoW(0x409, LOCALE_SDAYNAME1 | LOCALE_RETURN_GENITIVE_NAMES, buf, 32) == 7 && lstrcmpW(buf, L"Monday") == 0);
    static const struct {unsigned line;const WCHAR *format;unsigned width,ret;const WCHAR *text;} wrapping[]={
#include "../fixtures/task21/windows/public-wrapping.h"
    };
    for(unsigned i=0;i<sizeof wrapping/sizeof *wrapping;i++) {
        WCHAR output[256];const unsigned flags=FORMAT_MESSAGE_FROM_STRING|FORMAT_MESSAGE_ARGUMENT_ARRAY|wrapping[i].width;
        unsigned r=FormatMessageW(flags,wrapping[i].format,0,0,output,256,NULL);
        if(r!=wrapping[i].ret||lstrcmpW(output,wrapping[i].text)) {
            printf("FAIL probe_rtlmessage-stdout.txt:%u public wrapping\n",wrapping[i].line);failed=1;
        }
    }
    static const struct {unsigned line,flags;WORD h,m,s;const WCHAR *picture,*text;} time_rows[]={
#include "../fixtures/task21/windows/times.h"
    };
    for(unsigned i=0;i<sizeof time_rows/sizeof *time_rows;i++) {
        const WORD h=time_rows[i].h,m=time_rows[i].m,s=time_rows[i].s;
        SYSTEMTIME st={2024,2,0,29,h,m,s,7};WCHAR output[256];
        unsigned ret=GetTimeFormatW(0x409,time_rows[i].flags,&st,time_rows[i].picture,output,256);
        if(ret!=(unsigned)lstrlenW(time_rows[i].text)+1||lstrcmpW(output,time_rows[i].text)) {
            printf("FAIL probe_nls-stdout.txt:%u time picture\n",time_rows[i].line);failed=1;
        }
    }
    // Native synthetic control, artifact probe_seh_filter-stdout.txt:115.
    typedef void(__cdecl *Handler)(int);
    typedef Handler(__cdecl *Signal)(int,Handler);
    typedef int(__cdecl *Filter)(unsigned long,EXCEPTION_POINTERS *);
    Signal signal=(Signal)(void *)GetProcAddress(u,"signal");
    Filter filter=(Filter)(void *)GetProcAddress(u,"_seh_filter_exe");
    if(!signal||!filter)return 3;
    EXCEPTION_RECORD er={0};CONTEXT context={0};EXCEPTION_POINTERS ep={&er,&context};
    er.ExceptionCode=0xc0000096;signal(4,ill_handler);hits=0;
    check("privileged filter continues",filter(0xc0000096,&ep)==-1&&hits==1);
    check("privileged handler retained",signal(4,NULL)==ill_handler);
    // Native insert-local overflow: artifact probe_rtlmessage-stdout.txt:81-86.
    ULONG_PTR textargs[]={(ULONG_PTR)L"one"};
    for(unsigned bytes=4;bytes<=9;bytes++) {
        memset(buf,0x2a,sizeof buf);len=77;
        unsigned cap=bytes/2;
        check("insert overflow status",f(L"x%1y",0,0,0,1,(va_list *)textargs,buf,bytes,&len)==(LONG)0x80000005&&len==77);
        check("insert overflow NUL and guard",buf[cap-1]==0&&buf[cap]==0x2a2a&&buf[0]==L'x');
    }
    if (!failed) puts("task21_native_windows: ok");
    return failed;
}
