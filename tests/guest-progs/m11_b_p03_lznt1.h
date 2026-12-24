// LZNT1 streams put together element by element from the grammar of
// [MS-XCA] section 2.5.1 (D1165, D1166), with the data they stand for.

#pragma once
#include "m11_b_p03.h"

typedef struct {
    UCHAR packed[0x3000], data[0x4000];
    ULONG len, size;                 // of the two
    ULONG header, flags, element, u; // of the chunk: places, the next flag, the bytes it stands for
} Stream;

static void put(Stream *s, UCHAR byte) {
    s->packed[s->len++] = byte;
}

static void byte_of_data(Stream *s, UCHAR byte) {
    s->data[s->size++] = byte;
    s->u++;
}

// "Bits [11:0] contain the size of the compressed chunk, minus three bytes."
static void finish_chunk(Stream *s, ULONG kind) {
    ULONG header = kind | 3 << 12 | (s->len - s->header - 3);
    s->packed[s->header] = (UCHAR)header;
    s->packed[s->header + 1] = (UCHAR)(header >> 8);
}

static void start_chunk(Stream *s) {
    s->header = s->len;
    s->len += 2;
    s->element = s->u = 0;
}

static void flag(Stream *s, int word) {
    if (s->element % 8 == 0) {
        s->flags = s->len;
        put(s, 0);
    }
    s->packed[s->flags] |= (UCHAR)(word << s->element++ % 8);
}

static void literal(Stream *s, UCHAR byte) {
    flag(s, 0);
    put(s, byte);
    byte_of_data(s, byte);
}

// "Let M be the largest value in [4...12] such that 2^(M-1) < U, or 4."
static ULONG width(ULONG u) {
    ULONG m = 12;
    while (m > 4 && !(1u << (m - 1) < u))
        m--;
    return m;
}

static void word(Stream *s, ULONG displacement, ULONG length) {
    ULONG w = (displacement - 1) << (16 - width(s->u)) | (length - 3);
    flag(s, 1);
    put(s, (UCHAR)w);
    put(s, (UCHAR)(w >> 8));
    while (length--)
        byte_of_data(s, s->data[s->size - displacement]);
}

// Go on in the chunk until it stands for `to` bytes, with both elements.
static void advance(Stream *s, ULONG to) {
    while (s->u < to) {
        ULONG left = to - s->u, length = 3 + lcg(14);
        if (s->u < 9 || left < 3 || lcg(5) == 0)
            literal(s, (UCHAR)lcg(256));
        else
            word(s, 1 + lcg(s->u), length < left ? length : left);
    }
}

static void compressed_chunk(Stream *s, ULONG size) {
    start_chunk(s);
    advance(s, size);
    finish_chunk(s, 1 << 15);
}

static void plain_chunk(Stream *s, ULONG size) {
    start_chunk(s);
    while (size--) {
        UCHAR byte = (UCHAR)lcg(256);
        put(s, byte);
        byte_of_data(s, byte);
    }
    finish_chunk(s, 0);
}
