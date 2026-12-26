// M11 (D1271): what the m11_b_p01_* programs share. Every function is the
// DLL's own (MODULE, ntdll unless the program says otherwise), found by name;
// `p_` before it here. A program lists its functions once, `X(result, name,
// (arguments))`, in FUNCTIONS.
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#ifndef MODULE
#define MODULE L"ntdll.dll"
#endif

#define X(r, n, a) typedef r(__cdecl *n##_t) a; static n##_t p_##n;
FUNCTIONS
#undef X

static int missing;

static void load(void) {
    setvbuf(stdout, NULL, _IONBF, 0); // A crash keeps what came before it.
    HMODULE m = LoadLibraryW(MODULE);
#define X(r, n, a) \
    if (!(p_##n = (n##_t)(void *)GetProcAddress(m, #n))) { printf("missing: %s\n", #n); missing++; }
    FUNCTIONS
#undef X
}

// n bytes at p: printable ones as they are, others in hexadecimal.
static const char *bytes(const void *p, int n) {
    static char ring[4][512];
    static int at;
    char *out = ring[at++ & 3];
    int k = 0;
    for (int i = 0; i < n; i++) {
        unsigned char c = ((const unsigned char *)p)[i];
        k += sprintf(out + k, c >= 0x20 && c < 0x7f && c != '\\' ? "%c" : "\\%02x", c);
    }
    out[k] = 0;
    return out;
}

// The same for n UTF-16 units.
static const char *units(const wchar_t *p, int n) {
    static char ring[4][1024];
    static int at;
    char *out = ring[at++ & 3];
    int k = 0;
    for (int i = 0; i < n; i++)
        k += sprintf(out + k, p[i] >= 0x20 && p[i] < 0x7f && p[i] != '\\' ? "%c" : "\\%04x", p[i]);
    out[k] = 0;
    return out;
}

// Where p points inside s, in elements; -1 for NULL.
#define OFF(p, s) ({ __auto_type off_ = (p); off_ ? (int)(off_ - (s)) : -1; })
#define SIGN(v) ({ __auto_type sign_ = (v); (sign_ > 0) - (sign_ < 0); })
#define FILL(b) memset(b, '#', sizeof(b))
