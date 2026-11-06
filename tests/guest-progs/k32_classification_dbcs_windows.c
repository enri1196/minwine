// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D210 / D49: LEADALL, Windows Server 2025 build 26100.
// run 42215027991 (108fac4) and run 42221195630 (b6454f8).
// Fixed observed endpoints/outside neighbors; not DBCS conversion coverage.
#include "k32.h"
static int failures;
static void expect(const char *label,int ok) {
    if (!ok) { out("FAIL ");out(label);out("\n");++failures; }
}
static const struct { UINT cp; BYTE byte, lead; } samples[]={
    {932,0x00,0},
    {932,0x80,0},
    {932,0x81,1},
    {932,0x9f,1},
    {932,0xa0,0},
    {932,0xdf,0},
    {932,0xe0,1},
    {932,0xfc,1},
    {932,0xfd,0},
    {932,0xff,0},
    {936,0x00,0},
    {936,0x80,0},
    {936,0x81,1},
    {936,0xfe,1},
    {936,0xff,0},
    {949,0x00,0},
    {949,0x80,0},
    {949,0x81,1},
    {949,0xfe,1},
    {949,0xff,0},
    {950,0x00,0},
    {950,0x80,0},
    {950,0x81,1},
    {950,0xfe,1},
    {950,0xff,0},
    {1361,0x00,0},
    {1361,0x83,0},
    {1361,0x84,1},
    {1361,0xd3,1},
    {1361,0xd4,0},
    {1361,0xd7,0},
    {1361,0xd8,1},
    {1361,0xde,1},
    {1361,0xdf,0},
    {1361,0xe0,1},
    {1361,0xf9,1},
    {1361,0xfa,0},
    {1361,0xff,0},
};
void entry(void) {
    for (unsigned i=0;i<sizeof samples/sizeof samples[0];i++) {
        SetLastError(0x1234);
        BOOL lead=IsDBCSLeadByteEx(samples[i].cp,samples[i].byte);
        show("cp",samples[i].cp);show("byte",samples[i].byte);
        expect("observed lead byte",lead==samples[i].lead);
        expect("observed LastError",GetLastError()==0x1234);
    }
    /* 1200 is not a lead-byte page: Windows reports FALSE with error 87 for every byte (run 42215027991). */
    for (unsigned b=0;b<=0xff;b++) {
        SetLastError(0x1234);
        expect("1200 not DBCS, error 87",!IsDBCSLeadByteEx(1200,(BYTE)b) && GetLastError()==87);
    }
    const UINT pages[]={0,1,2,3,437,1252,20127,65001};
    const BYTE bytes[]={0,0x7f,0x80,0x81,0x9f,0xa0,0xdf,0xe0,0xfc,0xfd,0xfe,0xff};
    for (unsigned p=0;p<sizeof pages/sizeof pages[0];p++)
        for (unsigned b=0;b<sizeof bytes;b++) {
            SetLastError(0x1234);
            expect("non-DBCS page",!IsDBCSLeadByteEx(pages[p],bytes[b]) && GetLastError()==0x1234);
        }
    SetLastError(0);
    expect("invalid page unchanged",!IsDBCSLeadByteEx(0xffffffff,0x81) && GetLastError()==87);
    show("failures",failures);ExitProcess(failures!=0);
}
