// The parts of an xWMA file that is compiled into the program.
#pragma once
#include <string.h>
#include <windows.h>
#include <mmreg.h>

struct xwma {
    WAVEFORMATEX format;
    const UINT32 *dpds;  // The decoded bytes up to the end of each packet.
    UINT32 packets;
    const BYTE *data;
    UINT32 bytes;
};

/// `file` stays where the parts point.
static struct xwma xwma_of(const BYTE *file, UINT32 size) {
    struct xwma x;
    memset(&x, 0, sizeof x);
    for (UINT32 at = 12; at + 8 <= size;) {
        UINT32 n;
        memcpy(&n, file + at + 4, 4);
        const BYTE *body = file + at + 8;
        if (!memcmp(file + at, "fmt ", 4))
            memcpy(&x.format, body, sizeof x.format);
        if (!memcmp(file + at, "dpds", 4)) {
            x.dpds = (const UINT32 *)body;
            x.packets = n / 4;
        }
        if (!memcmp(file + at, "data", 4)) {
            x.data = body;
            x.bytes = n;
        }
        at += 8 + n + (n & 1);
    }
    return x;
}
