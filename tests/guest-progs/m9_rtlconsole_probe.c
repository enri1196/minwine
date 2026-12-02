// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 40 (D663): an observation-only probe of ntdll's undocumented
// RtlConsoleMultiByteToUnicodeN on native Windows. The calls use the
// public ReactOS NDK declaration:
//   NTSTATUS RtlConsoleMultiByteToUnicodeN(PWCH UnicodeString,
//       ULONG UnicodeSize, PULONG ResultSize, PCSTR MbString, ULONG MbSize,
//       PULONG Unknown)
// with sizes in bytes. Every call runs under __try; every out-pointer
// starts as a sentinel (output units 0xAAAA, result size and the sixth
// argument 0xCCCCCCCC), and each line prints what they hold after the
// call, so a wrong guess shows instead of being assumed.
//
// Lines:
//   observe cp oem=<GetOEMCP> acp=<GetACP>
//   observe rcm <key> st=<NTSTATUS hex>|exc:<code> res=<hex> six=<hex> out=<units hex, 8 or fewer>
//   observe oem <key> st=<hex> res=<hex> out=<units>     (RtlOemToUnicodeN, same input)
//   observe glyph <key> n=<count> out=<units>             (MultiByteToWideChar CP_OEMCP, MB_USEGLYPHCHARS)
// Keys: byte-XX (each single byte, room for 8 units), mixed ("AB\x01\x7F\x82\xFF"),
// utf8 (C3 A9), outsize-<n> (4-byte "ABCD" into n output bytes),
// nullres, nullsix, mbsize0, nullout. The program exits 0.

#include "k32.h"

typedef LONG(NTAPI *rcm_fn)(WCHAR *, ULONG, ULONG *, const char *, ULONG, ULONG *);
typedef LONG(NTAPI *oem_fn)(WCHAR *, ULONG, ULONG *, const char *, ULONG);
static rcm_fn rcm;
static oem_fn oem;

static void units(const WCHAR *u, unsigned n) {
    out(" out=");
    for (unsigned i = 0; i < n; i++) {
        if (i)
            out(",");
        hex(u[i]);
    }
}

static void fill(WCHAR *u, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        u[i] = 0xAAAA;
}

static void one(const char *key, const char *mb, ULONG mbsize, ULONG outbytes, int nullres, int nullsix, int nullout) {
    WCHAR u[8];
    ULONG res = 0xCCCCCCCC, six = 0xCCCCCCCC;
    LONG st = 0;
    DWORD exc = 0;
    fill(u, 8);
    out("observe rcm ");
    out(key);
    if (!rcm) {
        out(" missing\n");
        return;
    }
    __try {
        st = rcm(nullout ? 0 : u, outbytes, nullres ? 0 : &res, mb, mbsize, nullsix ? 0 : &six);
    } __except (exc = GetExceptionCode(), 1) {
    }
    if (exc) {
        out(" exc:");
        hex(exc);
    } else {
        out(" st=");
        hex((unsigned long)st);
    }
    out(" res=");
    hex(res);
    out(" six=");
    hex(six);
    units(u, 8);
    out("\n");
    if (oem && !nullres && !nullsix && !nullout) {
        WCHAR v[8];
        ULONG r = 0xCCCCCCCC;
        LONG s = 0;
        fill(v, 8);
        exc = 0;
        __try {
            s = oem(v, outbytes, &r, mb, mbsize);
        } __except (exc = GetExceptionCode(), 1) {
        }
        out("observe oem ");
        out(key);
        if (exc) {
            out(" exc:");
            hex(exc);
        } else {
            out(" st=");
            hex((unsigned long)s);
        }
        out(" res=");
        hex(r);
        units(v, 8);
        out("\n");
        WCHAR w[8];
        fill(w, 8);
        int n = mbsize ? MultiByteToWideChar(CP_OEMCP, MB_USEGLYPHCHARS, mb, (int)mbsize, w, 8) : 0;
        out("observe glyph ");
        out(key);
        out(" n=");
        dec(n);
        units(w, 8);
        out("\n");
    }
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    rcm = (rcm_fn)(void *)GetProcAddress(nt, "RtlConsoleMultiByteToUnicodeN");
    oem = (oem_fn)(void *)GetProcAddress(nt, "RtlOemToUnicodeN");
    out("observe cp oem=");
    dec(GetOEMCP());
    out(" acp=");
    dec(GetACP());
    out("\n");
    for (int b = 0; b < 256; b++) {
        char key[8] = {'b', 'y', 't', 'e', '-', "0123456789abcdef"[b >> 4], "0123456789abcdef"[b & 15], 0};
        char mb[1] = {(char)b};
        one(key, mb, 1, 16, 0, 0, 0);
    }
    one("mixed", "AB\x01\x7f\x82\xff", 6, 16, 0, 0, 0);
    one("utf8", "\xc3\xa9", 2, 16, 0, 0, 0);
    one("outsize-0", "ABCD", 4, 0, 0, 0, 0);
    one("outsize-1", "ABCD", 4, 1, 0, 0, 0);
    one("outsize-2", "ABCD", 4, 2, 0, 0, 0);
    one("outsize-3", "ABCD", 4, 3, 0, 0, 0);
    one("outsize-4", "ABCD", 4, 4, 0, 0, 0);
    one("nullres", "AB", 2, 16, 1, 0, 0);
    one("nullsix", "AB", 2, 16, 0, 1, 0);
    one("mbsize0", "AB", 0, 16, 0, 0, 0);
    one("nullout", "AB", 2, 16, 0, 0, 1);
    ExitProcess(0);
}
