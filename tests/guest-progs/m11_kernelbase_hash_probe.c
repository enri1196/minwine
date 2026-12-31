// level: crt
// link: shlwapi
// cflags: -fms-extensions -Wno-format -Wno-unused-function
//
// D1452, an observation (run B45): what HashData gives for each byte alone, how two bytes and
// more go into one, how each place of the result differs from its neighbour, past the 256th
// too, and what the two forms of UrlHash take for the bytes of an address. The 32-bit program,
// m11_wow64_kernelbase_hash_probe.c, includes this file.
#include "edges.h"

#include <shlwapi.h>

static BYTE out[1100];
static void hashed(const BYTE *data, DWORD size, DWORD count) {
    memset(out, 7, sizeof out);
    const HRESULT r = HashData((BYTE *)data, size, out, count);
    if (r != S_OK) printf(" (%lx)", r);
    for (DWORD i = 0; i < count; i++) printf("%s%02x", i % 32 ? "" : " ", out[i]);
    printf("%s\n", out[count] == 7 ? "" : " and more");
}

static void h_bytes(void) {
    for (int b = 0; b < 256; b++) {
        const BYTE data = (BYTE)b;
        printf("%02x to 16:", b), hashed(&data, 1, 16);
    }
}
static void h_places(void) {
    static const BYTE ones[] = {0, 1, 0x80, 0xFF};
    for (int i = 0; i < 4; i++) printf("%02x to 600:", ones[i]), hashed(&ones[i], 1, 600);
}
static void h_texts(void) {
    static BYTE data[1000];
    static const DWORD sizes[] = {0, 1, 2, 3, 4, 5, 8, 16, 100, 255, 256, 257, 1000};
    for (int k = 0; k < 3; k++) {
        for (int i = 0; i < 1000; i++) data[i] = (BYTE)(k == 0 ? 0 : k == 1 ? i : i * i * 5 + i / 7 + 3);
        for (int i = 0; i < 13; i++) printf("text %d, %lu to 32:", k, sizes[i]), hashed(data, sizes[i], 32);
    }
    // Two bytes in both orders.
    unsigned seed = 1452;
    for (int i = 0; i < 64; i++) {
        seed = seed * 1103515245 + 12345;
        const BYTE two[] = {(BYTE)(seed >> 16), (BYTE)(seed >> 24)}, back[] = {two[1], two[0]};
        printf("%02x%02x to 8:", two[0], two[1]), hashed(two, 2, 8);
        printf("%02x%02x to 8:", back[0], back[1]), hashed(back, 2, 8);
    }
}
// The data and the result in the same memory: in which order the bytes are read and written.
static void h_over(void) {
    static const int shifts[] = {0, 1, 4, -1, -4};
    for (int i = 0; i < 5; i++) {
        BYTE room[32];
        for (int k = 0; k < 32; k++) room[k] = (BYTE)(k * 11 + 1);
        const HRESULT r = HashData(room + 8, 8, room + 8 + shifts[i], 8);
        printf("result at %+d of the data: %lx ", shifts[i], r);
        for (int k = 0; k < 32; k++) printf("%02x", room[k]);
        printf("\n");
    }
}
static void h_urls(void) {
    static const WCHAR *const urls[] = {L"", L"a", L"A", L"http://a/b", L"HTTP://A/b", L"http://a/%20b", L"http://a/ b", L"\xE9", L"\x20AC", L"\x436", L"\xD83D\xDE00", L"a\x2026z"};
    for (int i = 0; i < 12; i++) {
        char narrow[40];
        WideCharToMultiByte(CP_ACP, 0, urls[i], -1, narrow, 40, NULL, NULL);
        printf("address %d, W: %lx", i, UrlHashW(urls[i], out, 16));
        for (int k = 0; k < 16; k++) printf("%s%02x", k ? "" : " ", out[k]);
        printf(", A: %lx", UrlHashA(narrow, out, 16));
        for (int k = 0; k < 16; k++) printf("%s%02x", k ? "" : " ", out[k]);
        printf(", its bytes:"), hashed((const BYTE *)narrow, (DWORD)strlen(narrow), 16);
    }
}

static const struct part parts[] = {{"H-bytes", h_bytes, ASKED}, {"H-places", h_places, ASKED}, {"H-texts", h_texts, ASKED}, {"H-over", h_over, ASKED}, {"H-urls", h_urls, ASKED}};
EDGES("m11_kernelbase_hash_probe", parts)
