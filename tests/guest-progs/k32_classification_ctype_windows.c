// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D206 / D49: Windows Server 2025 build 26100, source b6454f8, run 42221195630.
// Input: tests/windows-observations/ctype/bmp-run-42221195630.txt
// SHA-256: b78ca11265cab3f249084b0fbd95b51a95a8d90f3ef4ac83a09ef208053b2779
// Each native sweep call used count=1. Multi-unit tests below exercise the
// documented per-unit default; they are not native multi-unit evidence.
#include "k32.h"
static int failures;
static void expect(const char *label,int ok) {
    if (!ok) { out("FAIL ");out(label);out("\n");++failures; }
}
static const struct { WCHAR unit; WORD ctype2,ctype3; } samples[]={
    {0x0000,0,0},
    {0x0001,0,0},
    {0x0008,0,0},
    {0x0009,9,8},
    {0x000a,8,8},
    {0x000d,8,8},
    {0x000e,0,0},
    {0x001f,9,0},
    {0x0020,10,72},
    {0x0021,11,72},
    {0x0022,11,1096},
    {0x0024,5,1096},
    {0x002f,7,1096},
    {0x0030,3,64},
    {0x0039,3,64},
    {0x003a,7,72},
    {0x0040,11,1096},
    {0x0041,1,32832},
    {0x005a,1,32832},
    {0x005b,11,72},
    {0x0060,11,1098},
    {0x0061,1,32832},
    {0x007a,1,32832},
    {0x007b,11,72},
    {0x007f,0,0},
    {0x0080,0,0},
    {0x0081,0,0},
    {0x009f,0,0},
    {0x00a0,7,8},
    {0x00c9,1,32771},
    {0x00e9,1,32771},
    {0x0152,1,32768},
    {0x0300,11,3},
    {0x0301,11,3},
    {0x036f,11,1},
    {0x0370,1,32768},
    {0x03a9,1,32768},
    {0x0416,1,32768},
    {0x0500,1,32768},
    {0x0640,2,34304},
    {0x200b,0,0},
    {0x200c,0,0},
    {0x200d,0,0},
    {0x200e,1,0},
    {0x200f,2,0},
    {0x2028,10,0},
    {0x2029,8,0},
    {0x202a,0,0},
    {0x202e,0,0},
    {0x202f,7,0},
    {0x2066,0,0},
    {0x2069,0,0},
    {0x20ac,5,8},
    {0x3000,10,128},
    {0x3040,0,0},
    {0x3041,1,32800},
    {0x309f,1,32800},
    {0x30a0,11,48},
    {0x30a1,1,32912},
    {0x4dff,11,8},
    {0x4e00,1,33024},
    {0x4e2d,1,33024},
    {0x9fff,0,0},
    {0xa000,1,32768},
    {0xd7ff,0,0},
    {0xd800,1,2048},
    {0xd83d,1,2048},
    {0xdbff,1,2048},
    {0xdc00,1,4096},
    {0xde00,1,4096},
    {0xdfff,1,4096},
    {0xe000,1,0},
    {0xfffe,0,0},
    {0xffff,0,0},
};
void entry(void) {
    const DWORD kinds[]={CT_CTYPE2,CT_CTYPE3};
    for (unsigned k=0;k<2;k++) {
        show("kind",kinds[k]);
        for (unsigned i=0;i<sizeof samples/sizeof samples[0];i++) {
            WCHAR src=samples[i].unit;
            WORD dst[3]={0xeeee,0xeeee,0xeeee};
            WORD want=k?samples[i].ctype3:samples[i].ctype2;
            BOOL ok=GetStringTypeW(kinds[k],&src,1,dst+1);
            show("unit",src);show("mask",dst[1]);
            expect("native single-unit success/mask",ok && dst[1]==want);
            expect("single-unit guards",dst[0]==0xeeee && dst[2]==0xeeee);
        }
        // Local regression of the unverified multi-unit default, including
        // embedded NUL and separate surrogate halves (no scalar combination).
        static const WCHAR src[]={0x41,0x20,0,0xd83d,0xde00,0xffff};
        WORD dst[8];for (unsigned i=0;i<8;i++) dst[i]=0xeeee;
        expect("multi-unit success",GetStringTypeW(kinds[k],src,6,dst+1));
        for (unsigned i=0;i<6;i++) {
            for (unsigned j=0;j<sizeof samples/sizeof samples[0];j++) {
                if (samples[j].unit==src[i])
                    expect("multi-unit per-unit default",dst[i+1]==(k?samples[j].ctype3:samples[j].ctype2));
            }
        }
        expect("multi-unit guards",dst[0]==0xeeee && dst[7]==0xeeee);
        // Use the existing NUL-terminated interpretation of any negative count.
        // Native negative-count/multi-unit CTYPE2/3 results remain unverified.
        for (int count=-1;count>=-2;--count) {
            WORD terminated[3]={0xeeee,0xeeee,0xeeee};
            expect("negative-count default",GetStringTypeW(kinds[k],L"A",count,terminated));
            expect("negative-count A/NUL",terminated[0]==(k?32832:1) && terminated[1]==0);
            expect("negative-count guard",terminated[2]==0xeeee);
        }
        // Preserve existing pointer validation and the pre-D206 zero-count
        // error precedence. These are regression checks, not sweep observations.
        WORD untouched=0xeeee;WCHAR same=0x41;
        SetLastError(0);expect("NULL source",!GetStringTypeW(kinds[k],NULL,1,&untouched) && GetLastError()==87);
        SetLastError(0);expect("NULL output",!GetStringTypeW(kinds[k],L"A",1,NULL) && GetLastError()==87);
        SetLastError(0);expect("identical pointers",!GetStringTypeW(kinds[k],&same,1,(WORD *)&same) && GetLastError()==87);
        expect("identical pointer unchanged",same==0x41);
        SetLastError(0);expect("zero count preserves previous error",!GetStringTypeW(kinds[k],L"A",0,&untouched) && GetLastError()==120);
        expect("validation preserves output",untouched==0xeeee);
    }
    show("failures",failures);ExitProcess(failures!=0);
}
