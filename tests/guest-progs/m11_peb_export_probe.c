// level: crt
// M11 observation probe: PEB->Ldr module lists, LDR_DATA_TABLE_ENTRY fields
// and manual export-directory resolution of crypt32/bcrypt/wintrust, as a
// protector that walks the PEB instead of calling GetProcAddress would see
// them; then LoadLibrary(wintrust) + FreeLibrary and the lists again.
// Prints names and yes/no comparisons only, no addresses.
// link: version
#include <windows.h>
#include <stdio.h>
#include <intrin.h>

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } USTR;

#define LE(p, off, T) (*(T *)((BYTE *)(p) + (off)))

static BYTE *peb_ldr(void) { return *(BYTE **)((BYTE *)__readgsqword(0x60) + 0x18); }

static int ustr_ieq(USTR *u, const char *s) {
    size_t n = strlen(s);
    if (u->Length != n * 2) return 0;
    for (size_t i = 0; i < n; i++) {
        WCHAR c = u->Buffer[i];
        if (c >= 'a' && c <= 'z') c -= 32;
        char d = s[i];
        if (d >= 'a' && d <= 'z') d -= 32;
        if (c != (WCHAR)d) return 0;
    }
    return 1;
}

static ULONG x65599(USTR *u) {
    ULONG h = 0;
    for (int i = 0; i < u->Length / 2; i++) {
        WCHAR c = u->Buffer[i];
        if (c >= 'a' && c <= 'z') c -= 32;
        h = h * 65599 + c;
    }
    return h;
}

static void list(const char *tag, int listoff, int linkoff) {
    LIST_ENTRY *head = (LIST_ENTRY *)(peb_ldr() + listoff), *e;
    int n = 0, bad = 0;
    for (e = head->Flink; e != head && n < 200; e = e->Flink, n++) {
        if (e->Flink->Blink != e || e->Blink->Flink != e) bad++;
        BYTE *ent = (BYTE *)e - linkoff;
        printf("%s %d base=%.*ls full=%.*ls\n", tag, n, LE(ent, 0x58, USTR).Length / 2, LE(ent, 0x58, USTR).Buffer,
               LE(ent, 0x48, USTR).Length / 2, LE(ent, 0x48, USTR).Buffer);
    }
    printf("%s count=%d links_ok=%s\n", tag, n, bad ? "no" : "yes");
}

static BYTE *find(const char *name) {
    LIST_ENTRY *head = (LIST_ENTRY *)(peb_ldr() + 0x10), *e;
    for (e = head->Flink; e != head; e = e->Flink)
        if (ustr_ieq(&LE(e, 0x58, USTR), name)) return (BYTE *)e;
    return NULL;
}

static void *manual(BYTE *base, const char *fn, int *fwd) {
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[0];
    IMAGE_EXPORT_DIRECTORY *x = (IMAGE_EXPORT_DIRECTORY *)(base + d.VirtualAddress);
    DWORD *names = (DWORD *)(base + x->AddressOfNames), *funcs = (DWORD *)(base + x->AddressOfFunctions);
    WORD *ords = (WORD *)(base + x->AddressOfNameOrdinals);
    for (DWORD i = 0; i < x->NumberOfNames; i++)
        if (!strcmp((char *)base + names[i], fn)) {
            DWORD rva = funcs[ords[i]];
            *fwd = rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size;
            return base + rva;
        }
    return NULL;
}

static void dll(const char *name, const char **fns) {
    BYTE *ent = find(name);
    printf("%s in_ldr=%s\n", name, ent ? "yes" : "no");
    if (!ent) return;
    BYTE *base = LE(ent, 0x30, BYTE *);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    printf("%s base_matches_handle=%s\n", name, base == (BYTE *)GetModuleHandleA(name) ? "yes" : "no");
    printf("%s size_matches=%s\n", name, LE(ent, 0x40, ULONG) == nt->OptionalHeader.SizeOfImage ? "yes" : "no");
    printf("%s entry_matches=%s\n", name,
           LE(ent, 0x38, BYTE *) == (nt->OptionalHeader.AddressOfEntryPoint ? base + nt->OptionalHeader.AddressOfEntryPoint : NULL)
               ? "yes" : "no");
    printf("%s flags=%08lx loadcount=%u timestamp_matches=%s\n", name, LE(ent, 0x68, ULONG), LE(ent, 0x6C, USHORT),
           LE(ent, 0x80, ULONG) == nt->FileHeader.TimeDateStamp ? "yes" : "no");
    printf("%s ddag_present=%s originalbase_matches=%s\n", name, LE(ent, 0x98, void *) ? "yes" : "no",
           LE(ent, 0xF8, ULONGLONG) == nt->OptionalHeader.ImageBase ? "yes" : "no");
    printf("%s namehash_matches=%s loadreason=%ld\n", name, LE(ent, 0x108, ULONG) == x65599(&LE(ent, 0x58, USTR)) ? "yes" : "no",
           LE(ent, 0x10C, LONG));
    LIST_ENTRY *h = &LE(ent, 0x70, LIST_ENTRY);
    printf("%s hashlinks_ok=%s\n", name, h->Flink->Blink == h && h->Blink->Flink == h ? "yes" : "no");
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[0];
    IMAGE_EXPORT_DIRECTORY *x = (IMAGE_EXPORT_DIRECTORY *)(base + d.VirtualAddress);
    DWORD *names = (DWORD *)(base + x->AddressOfNames);
    int sorted = 1;
    for (DWORD i = 1; i < x->NumberOfNames; i++)
        if (strcmp((char *)base + names[i - 1], (char *)base + names[i]) >= 0) sorted = 0;
    printf("%s exports names=%lu funcs=%lu ordbase=%lu sorted=%s dllname=%s\n", name, x->NumberOfNames, x->NumberOfFunctions,
           x->Base, sorted ? "yes" : "no", (char *)base + x->Name);
    for (; *fns; fns++) {
        int fwd = 0;
        void *m = manual(base, *fns, &fwd);
        void *g = (void *)GetProcAddress((HMODULE)base, *fns);
        printf("%s %s manual_found=%s forwarder=%s matches_getprocaddress=%s\n", name, *fns, m ? "yes" : "no",
               fwd ? "yes" : "no", m && m == g ? "yes" : "no");
    }
}

static const char *c32[] = {"CryptQueryObject", "CryptMsgGetParam", "CertGetNameStringW", "CryptMsgClose", NULL};
static const char *bcr[] = {"BCryptCreateHash", "BCryptOpenAlgorithmProvider", NULL};
static const char *wvt[] = {"WinVerifyTrust", NULL};

static void all(const char *phase) {
    printf("== %s\n", phase);
    list("load", 0x10, 0x00);
    list("mem", 0x20, 0x10);
    list("init", 0x30, 0x20);
    dll("crypt32.dll", c32);
    dll("bcrypt.dll", bcr);
    dll("wintrust.dll", wvt);
}

int main(void) {
    all("start");
    HMODULE w = LoadLibraryA("C:\\Windows\\System32\\wintrust.dll");
    printf("loadlibrary wintrust=%s\n", w ? "yes" : "no");
    all("after_load");
    printf("freelibrary=%s\n", FreeLibrary(w) ? "yes" : "no");
    all("after_free");
    return 0;
}
