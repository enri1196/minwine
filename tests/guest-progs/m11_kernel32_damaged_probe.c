// level: crt
// link: user32
// Observation only (D1443): what the LZ functions do with a compressed file that ends before its size, and what the
// string functions take of an id above 16 bits. It prints counts, errors and yes or no.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>

typedef int(WINAPI *Init)(int);
typedef int(WINAPI *Read)(int, char *, int);
typedef LONG(WINAPI *Seek)(int, LONG, int);
typedef LONG(WINAPI *Copy)(int, int);
typedef void(WINAPI *Close)(int);
typedef int(WINAPI *Base)(HMODULE, UINT, LPWSTR, int);

static jmp_buf back;
static LONG CALLBACK caught(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != 0xC0000005) return EXCEPTION_CONTINUE_SEARCH;
    longjmp(back, 1);
}

static FARPROC proc(const char *n) { return GetProcAddress(GetModuleHandleA("kernel32"), n); }

/// A file of `there` literal bytes whose head says `size`.
static HANDLE file(int there, DWORD size) {
    static BYTE b[20000];
    int n = 14;
    memcpy(b, "SZDD\x88\xF0\x27\x33" "A", 10);
    memcpy(b + 10, &size, 4);
    for (int i = 0; i < there; i++) {
        if (i % 8 == 0) b[n++] = 0xFF;
        b[n++] = (BYTE)(i % 251 + 1);
    }
    DWORD put;
    HANDLE h = CreateFileA("damaged.tm_", GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, b, n, &put, NULL);
    return h;
}

static void show(const char *what, int h, int n) {
    static char b[20000];
    int same = 0, touched = 0;
    memset(b, 0, sizeof b);
    int got = ((Read)proc("LZRead"))(h, b, n);
    while (same < (int)sizeof b && (BYTE)b[same] == same % 251 + 1) same++;
    for (int i = 0; i < (int)sizeof b; i++) if (b[i]) touched = i + 1;
    printf("  %s, %d asked: %d, right from the start %d, last byte written %d\n", what, n, got, same, touched);
}

static void damaged(int there, DWORD size) {
    static const int ASK[] = {100, 3000, 5000, 9000};
    printf("%d bytes there, %lu promised\n", there, size);
    for (int i = 0; i < 4; i++) {
        HANDLE f = file(there, size);
        int h = ((Init)proc("LZInit"))((int)(INT_PTR)f);
        if (h < 0) printf("  LZInit %d\n", h);
        show("first", h, ASK[i]);
        printf("  position %ld\n", ((Seek)proc("LZSeek"))(h, 0, 1));
        show("again", h, 100);
        printf("  position %ld\n", ((Seek)proc("LZSeek"))(h, 0, 1));
        printf("  to the start %ld\n", ((Seek)proc("LZSeek"))(h, 0, 0));
        show("from the start", h, 50);
        HANDLE to = CreateFileA("damaged.out", GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
        LONG copied = ((Copy)proc("LZCopy"))(h, (int)(INT_PTR)to);
        printf("  LZCopy %ld, written %lu\n", copied, GetFileSize(to, NULL));
        CloseHandle(to);
        ((Close)proc("LZClose"))(h);
    }
}

static void strings(void) {
    static const UINT ID[] = {3, 0x10003, 0x50003, 0xFFFF0003, 0x13, 0x10013, 0xFFFFF, 0xFFFFF003, 0xFFF3, 0x1FFF3};
    static const WCHAR BLOCK[] = L"\0\0\0\5three\0\0\0\0\0\0\0\0\0\0\0", LAST[] = L"\0\0\0\4last\0\0\0\0\0\0\0\0\0\0\0";
    char me[MAX_PATH];
    GetModuleFileNameA(NULL, me, MAX_PATH);
    CopyFileA(me, "strings.exe", FALSE);
    HANDLE u = BeginUpdateResourceA("strings.exe", FALSE);
    UpdateResourceA(u, (LPCSTR)6, (LPCSTR)1, 0, (void *)BLOCK, sizeof BLOCK - 2);
    UpdateResourceA(u, (LPCSTR)6, (LPCSTR)0x1000, 0, (void *)LAST, sizeof LAST - 2);
    printf("strings made %d\n", EndUpdateResourceA(u, FALSE));
    HMODULE m = LoadLibraryExA("strings.exe", NULL, LOAD_LIBRARY_AS_DATAFILE), base = GetModuleHandleA("kernelbase");
    Base of[] = {(Base)proc("LoadStringBaseW"), (Base)GetProcAddress(base, "LoadStringW"), LoadStringW};
    static const char *NAME[] = {"LoadStringBaseW", "kernelbase LoadStringW", "user32 LoadStringW"};
    for (int f = 0; f < 3; f++) {
        for (int i = 0; of[f] && i < 10; i++) {
            WCHAR w[40] = L"-";
            SetLastError(777);
            if (setjmp(back)) printf("%s 0x%X: access violation\n", NAME[f], ID[i]);
            else {
                int n = of[f](m, ID[i], w, 40);
                printf("%s 0x%X: %d, error %lu, \"%ls\"\n", NAME[f], ID[i], n, GetLastError(), w);
            }
        }
    }
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    AddVectoredExceptionHandler(1, caught);
    damaged(2000, 8000);
    damaged(6000, 9000);
    strings();
    return 0;
}
