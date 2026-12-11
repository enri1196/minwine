// level: kernel32-only
// link: ws2_32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D801): an observation-only probe of Windows' wsock32.dll, which God
// of War (2018) imports by ordinal.
//
//   observe wsock32.base <n>                the export directory's ordinal base
//   observe wsock32.export <ordinal> <name> code | forward <target>
//                                           every export, in ordinal order
//                                           (an ordinal with no name prints "-")
//   observe wsock32.set-ip-ttl-1.1 ...      setsockopt through wsock32 with
//                                           the Windows Sockets 1.1 IP_TTL (7):
//                                           its result, and what ws2_32's
//                                           getsockopt(IP_TTL) (4) reads back
//   observe wsock32.get-ip-tos-1.1 ...      getsockopt through wsock32 with the
//                                           1.1 IP_TOS (8) after ws2_32 set
//                                           IP_TOS (3)
//
// Only Windows' names, ordinals and constants are printed. Exit code 0.

#include <winsock2.h>
#include <ws2tcpip.h>
#include "k32.h"

typedef int(WINAPI *sockopt_set_t)(SOCKET, int, int, const char *, int);
typedef int(WINAPI *sockopt_get_t)(SOCKET, int, int, char *, int *);

static void exports(HMODULE m) {
    BYTE *base = (BYTE *)m;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!d.VirtualAddress) {
        out("observe wsock32.exports none\n");
        return;
    }
    IMAGE_EXPORT_DIRECTORY *e = (IMAGE_EXPORT_DIRECTORY *)(base + d.VirtualAddress);
    DWORD *functions = (DWORD *)(base + e->AddressOfFunctions);
    DWORD *names = (DWORD *)(base + e->AddressOfNames);
    WORD *ordinals = (WORD *)(base + e->AddressOfNameOrdinals);
    show("observe wsock32.base", e->Base);
    for (DWORD i = 0; i < e->NumberOfFunctions; i++) {
        if (!functions[i])
            continue;
        out("observe wsock32.export ");
        dec(e->Base + i);
        out(" ");
        const char *name = "-";
        for (DWORD k = 0; k < e->NumberOfNames; k++)
            if (ordinals[k] == i)
                name = (const char *)(base + names[k]);
        out(name);
        DWORD rva = functions[i];
        if (rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size) {
            out(" forward ");
            out((const char *)(base + rva));
        } else {
            out(" code");
        }
        out("\n");
    }
}

void entry(void) {
    HMODULE w = LoadLibraryW(L"wsock32.dll");
    if (!w) {
        show("observe wsock32.load-error", GetLastError());
        ExitProcess(0);
    }
    exports(w);
    sockopt_set_t set11 = (sockopt_set_t)(void *)GetProcAddress(w, "setsockopt");
    sockopt_get_t get11 = (sockopt_get_t)(void *)GetProcAddress(w, "getsockopt");
    WSADATA wd;
    if (set11 && get11 && WSAStartup(MAKEWORD(2, 2), &wd) == 0) {
        SOCKET s = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
        int ttl = 33, back = 0, len = sizeof back;
        int r = set11(s, IPPROTO_IP, 7, (const char *)&ttl, sizeof ttl);
        int e = r ? WSAGetLastError() : 0;
        getsockopt(s, IPPROTO_IP, IP_TTL, (char *)&back, &len);
        out("observe wsock32.set-ip-ttl-1.1 result=");
        dec(r);
        out(" error=");
        dec(e);
        out(back == 33 ? " ws2-ttl=set-value\n" : " ws2-ttl=other\n");
        int tos = 0x20, got = -1;
        len = sizeof got;
        setsockopt(s, IPPROTO_IP, IP_TOS, (const char *)&tos, sizeof tos);
        r = get11(s, IPPROTO_IP, 8, (char *)&got, &len);
        e = r ? WSAGetLastError() : 0;
        out("observe wsock32.get-ip-tos-1.1 result=");
        dec(r);
        out(" error=");
        dec(e);
        out(got == 0x20 ? " value=ws2-tos\n" : " value=other\n");
        closesocket(s);
        WSACleanup();
    }
    out("observe done 1\n");
    ExitProcess(0);
}
