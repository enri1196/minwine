/* Original PE32+ resource fixture generator, D181. Included by guest tests.
 * No compiler-produced binary is committed. Raw section at 0x200 -> RVA 0x1000.
 * Microsoft PE-format resource directory layout; no code/imports/entry point.
 */
static unsigned char rf_file[4096];
static unsigned rf_next;
static void rf16(unsigned p, unsigned v) {rf_file[p]=v;rf_file[p+1]=v>>8;}
static void rf32(unsigned p, unsigned v) {rf16(p,v);rf16(p+2,v>>16);}
static unsigned rf_alloc(unsigned n) {unsigned p=rf_next;rf_next=(p+n+3)&~3u;return p;}
static unsigned rf_dir(unsigned named,unsigned ids) {
    unsigned p=rf_alloc(16+8*(named+ids));rf16(p+12,named);rf16(p+14,ids);return p;
}
static unsigned rf_name(const WCHAR *s) {
    unsigned n=0;while(s[n])n++;
    unsigned p=rf_alloc(2+2*n);rf16(p,n);
    for(unsigned i=0;i<n;i++)rf16(p+2+2*i,s[i]);
    return 0x80000000u|(p-0x200);
}
static void rf_edge(unsigned d,unsigned i,unsigned key,unsigned child,int directory) {
    rf32(d+16+8*i,key);rf32(d+20+8*i,(child-0x200)|(directory?0x80000000u:0));
}
static unsigned rf_data(const unsigned char *s,unsigned n) {
    unsigned e=rf_alloc(16),p=rf_alloc(n);
    for(unsigned i=0;i<n;i++)rf_file[p+i]=s[i];
    rf32(e,0x1000+p-0x200);rf32(e+4,n);rf32(e+8,1252);return e;
}
static unsigned rf_language(unsigned lang,const unsigned char *s,unsigned n) {
    unsigned d=rf_dir(0,1);rf_edge(d,0,lang,rf_data(s,n),0);return d;
}
static void rf_make(void) {
    for(unsigned i=0;i<sizeof rf_file;i++)rf_file[i]=0;
    rf16(0,0x5a4d);rf32(0x3c,0x80);rf32(0x80,0x4550);
    rf16(0x84,0x8664);rf16(0x86,1);rf16(0x94,240);rf16(0x96,0x2023);
    unsigned o=0x98;
    rf16(o,0x20b);rf32(o+8,0xe00);
    rf32(o+24,0);rf32(o+28,0x00000005); /* ImageBase 0x500000000 */
    rf32(o+32,4096);rf32(o+36,512);rf16(o+40,6);rf16(o+48,6);
    rf32(o+56,8192);rf32(o+60,512);rf16(o+68,3);
    rf32(o+72,0x100000);rf32(o+80,0x1000);rf32(o+88,0x100000);rf32(o+96,0x1000);rf32(o+108,16);
    unsigned sec=o+240;rf_file[sec]='.';rf_file[sec+1]='r';rf_file[sec+2]='s';rf_file[sec+3]='r';rf_file[sec+4]='c';
    rf32(sec+8,0xe00);rf32(sec+12,0x1000);rf32(sec+16,0xe00);rf32(sec+20,0x200);rf32(sec+36,0x40000040);
    rf_next=0x200;
    unsigned root=rf_dir(1,2),custom=rf_dir(1,0),rc=rf_dir(1,2),ver=rf_dir(0,1);
    rf_edge(root,0,rf_name(L"CUSTOM"),custom,1);rf_edge(root,1,10,rc,1);rf_edge(root,2,16,ver,1);
    rf_edge(custom,0,rf_name(L"NAMED"),rf_language(0x409,(const unsigned char*)"named",5),1);
    rf_edge(rc,0,rf_name(L"CAF\xC9"),rf_language(0x409,(const unsigned char*)"ansi",4),1);
    unsigned langs=rf_dir(0,2);
    rf_edge(langs,0,0x409,rf_data((const unsigned char*)"hello",5),0);
    rf_edge(langs,1,0x410,rf_data((const unsigned char*)"ciao!!!",7),0);
    rf_edge(rc,1,101,langs,1);rf_edge(rc,2,102,rf_language(0x409,0,0),1);
    unsigned char version[92];for(unsigned i=0;i<sizeof version;i++)version[i]=0;
    version[0]=92;version[2]=52;
    const WCHAR *key=L"VS_VERSION_INFO";
    for(unsigned i=0;key[i];i++){version[6+2*i]=key[i];version[7+2*i]=key[i]>>8;}
    /* VS_FIXEDFILEINFO: signature, structure version, file version 1.2.3.4. */
    version[40]=0xbd;version[41]=4;version[42]=0xef;version[43]=0xfe;
    version[46]=1;version[48]=2;version[50]=1;version[52]=4;version[54]=3;
    version[64]=0x3f;version[76]=4;version[80]=2;
    rf_edge(ver,0,1,rf_language(0x409,version,sizeof version),1);
    rf32(o+112+16,0x1000);rf32(o+112+20,rf_next-0x200);
}
static int rf_write(void) {
    rf_make();DWORD n=0;HANDLE f=CreateFileW(L"resource-fixture.dll",GENERIC_WRITE,0,0,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,0);
    if(f==INVALID_HANDLE_VALUE)return 0;
    int ok=WriteFile(f,rf_file,sizeof rf_file,&n,0)&&n==sizeof rf_file;CloseHandle(f);return ok;
}
