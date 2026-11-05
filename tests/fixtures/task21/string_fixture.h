/* PE32+ string-table fixture generator, D183. Included by guest tests.
 * No compiler-produced binary is committed. One .rsrc section at file
 * 0x200 -> RVA 0x1000 with an RT_STRING (6) tree: blocks 1 and 2, US
 * English, sixteen counted UTF-16 strings each (Microsoft PE-format
 * resource layout). No code, imports or entry point.
 */
static unsigned char sf_file[4096];
static unsigned sf_next;
static void sf16(unsigned p, unsigned v) {sf_file[p]=v;sf_file[p+1]=v>>8;}
static void sf32(unsigned p, unsigned v) {sf16(p,v);sf16(p+2,v>>16);}
static unsigned sf_alloc(unsigned n) {unsigned p=sf_next;sf_next=(p+n+3)&~3u;return p;}
static unsigned sf_dir(unsigned ids) {unsigned p=sf_alloc(16+8*ids);sf16(p+14,ids);return p;}
static void sf_edge(unsigned d,unsigned i,unsigned id,unsigned child,int directory) {
    sf32(d+16+8*i,id);sf32(d+20+8*i,(child-0x200)|(directory?0x80000000u:0));
}
/* A block of sixteen strings; NULL entries are empty. */
static unsigned sf_block(const WCHAR *const s[16]) {
    unsigned n=0;
    for(unsigned k=0;k<16;k++){unsigned l=0;if(s[k])while(s[k][l])l++;n+=2+2*l;}
    unsigned e=sf_alloc(16),p=sf_alloc(n),at=p;
    for(unsigned k=0;k<16;k++){
        unsigned l=0;if(s[k])while(s[k][l])l++;
        sf16(at,l);for(unsigned j=0;j<l;j++)sf16(at+2+2*j,s[k][j]);at+=2+2*l;
    }
    sf32(e,0x1000+p-0x200);sf32(e+4,n);sf32(e+8,1200);
    unsigned lang=sf_dir(1);sf_edge(lang,0,0x409,e,0);return lang;
}
static void sf_make(void) {
    for(unsigned i=0;i<sizeof sf_file;i++)sf_file[i]=0;
    sf16(0,0x5a4d);sf32(0x3c,0x80);sf32(0x80,0x4550);
    sf16(0x84,0x8664);sf16(0x86,1);sf16(0x94,240);sf16(0x96,0x2023);
    unsigned o=0x98;
    sf16(o,0x20b);sf32(o+8,0xe00);
    sf32(o+24,0);sf32(o+28,0x00000005); /* ImageBase 0x500000000 */
    sf32(o+32,4096);sf32(o+36,512);sf16(o+40,6);sf16(o+48,6);
    sf32(o+56,8192);sf32(o+60,512);sf16(o+68,3);
    sf32(o+72,0x100000);sf32(o+80,0x1000);sf32(o+88,0x100000);sf32(o+96,0x1000);sf32(o+108,16);
    unsigned sec=o+240;sf_file[sec]='.';sf_file[sec+1]='r';sf_file[sec+2]='s';sf_file[sec+3]='r';sf_file[sec+4]='c';
    sf32(sec+8,0xe00);sf32(sec+12,0x1000);sf32(sec+16,0xe00);sf32(sec+20,0x200);sf32(sec+36,0x40000040);
    sf_next=0x200;
    unsigned root=sf_dir(1),names=sf_dir(2);
    sf_edge(root,0,6,names,1);
    static const WCHAR *const first[16]={0,L"Hello",0,L"World!"};
    static const WCHAR *const second[16]={0,L"seventeen"};
    sf_edge(names,0,1,sf_block(first),1);sf_edge(names,1,2,sf_block(second),1);
    sf32(o+112+16,0x1000);sf32(o+112+20,sf_next-0x200);
}
static int sf_write(const WCHAR *path) {
    sf_make();DWORD n=0;HANDLE f=CreateFileW(path,GENERIC_WRITE,0,0,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,0);
    if(f==INVALID_HANDLE_VALUE)return 0;
    int ok=WriteFile(f,sf_file,sizeof sf_file,&n,0)&&n==sizeof sf_file;CloseHandle(f);return ok;
}
