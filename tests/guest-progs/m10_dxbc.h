// M10 (D765): DXBC containers for the Direct3D 12 programs. A container
// is assembled here around hand-written SM 5.0 tokens: input and output
// signatures (ISGN, OSGN) and the shader (SHEX), with the container's
// checksum, the MD5 variant of DXC's DxilHash (ComputeHashRetail). Direct3D
// 12 takes DXBC of shader model 5.0 and 5.1 as well as DXIL (Learn,
// "Shader model 5.1" and D3D12_SHADER_BYTECODE).
//
// The vertex shader passes a position and a colour through; the pixel
// shader writes the colour: the triangle of m10_frame.h.
#ifndef M10_DXBC_H
#define M10_DXBC_H

#include <stdint.h>
#include <string.h>

// MD5's rounds over one 64-byte block.
static void dxbc_md5_block(uint32_t s[4], const uint32_t x[16]) {
    static const uint32_t k[64] = {
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391};
    static const int r[64] = {7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9,  14, 20, 5, 9,
                              14, 20, 5, 9,  14, 20, 5, 9,  14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
                              4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21};
    uint32_t a = s[0], b = s[1], c = s[2], d = s[3];
    for (int i = 0; i < 64; i++) {
        uint32_t f;
        int g;
        if (i < 16) {
            f = (b & c) | (~b & d);
            g = i;
        } else if (i < 32) {
            f = (d & b) | (~d & c);
            g = (5 * i + 1) % 16;
        } else if (i < 48) {
            f = b ^ c ^ d;
            g = (3 * i + 5) % 16;
        } else {
            f = c ^ (b | ~d);
            g = (7 * i) % 16;
        }
        uint32_t t = d;
        d = c;
        c = b;
        uint32_t v = a + f + k[i] + x[g];
        b = b + ((v << r[i]) | (v >> (32 - r[i])));
        a = t;
    }
    s[0] += a;
    s[1] += b;
    s[2] += c;
    s[3] += d;
}

// The DXBC checksum of `n` bytes: MD5 with the length in bits as the first
// word of the last block and (n << 1) | 1 as its last word.
static void dxbc_hash(const uint8_t *data, uint32_t n, uint32_t out[4]) {
    uint32_t s[4] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476};
    uint32_t full = n & ~63u, left = n - full;
    uint32_t x[16];
    for (uint32_t at = 0; at < full; at += 64) {
        memcpy(x, data + at, 64);
        dxbc_md5_block(s, x);
    }
    uint8_t pad[128] = {0};
    if (left < 56) {
        x[0] = n << 3;
        memcpy((uint8_t *)x + 4, data + full, left);
        memset((uint8_t *)x + 4 + left, 0, 56 - left);
        ((uint8_t *)x)[4 + left] = 0x80;
        x[15] = (n << 1) | 1;
        dxbc_md5_block(s, x);
    } else {
        memcpy(pad, data + full, left);
        pad[left] = 0x80;
        memcpy(x, pad, 64);
        dxbc_md5_block(s, x);
        memset(x, 0, 64);
        x[0] = n << 3;
        x[15] = (n << 1) | 1;
        dxbc_md5_block(s, x);
    }
    memcpy(out, s, 16);
}

// One signature element: name, semantic index, system value, register,
// mask and read-write mask.
typedef struct {
    const char *name;
    uint32_t index, sysval, reg;
    uint8_t mask, rw;
} DxbcElem;

// An ISGN or OSGN chunk's data into `out`; its size.
static uint32_t dxbc_signature(uint8_t *out, const DxbcElem *e, uint32_t n) {
    uint32_t *w = (uint32_t *)out;
    w[0] = n;
    w[1] = 8;
    uint32_t at = 8 + 24 * n;
    for (uint32_t i = 0; i < n; i++) {
        uint32_t *el = w + 2 + 6 * i;
        el[0] = at;
        el[1] = e[i].index;
        el[2] = e[i].sysval;
        el[3] = 3; // D3D_REGISTER_COMPONENT_FLOAT32
        el[4] = e[i].reg;
        el[5] = (uint32_t)e[i].mask | (uint32_t)e[i].rw << 8;
        size_t len = strlen(e[i].name) + 1;
        memcpy(out + at, e[i].name, len);
        at += (uint32_t)len;
    }
    while (at % 4)
        out[at++] = 0xAB;
    return at;
}

// A DXBC container of ISGN, OSGN and SHEX. Returns its size.
static uint32_t dxbc_container(uint8_t *out, const DxbcElem *in, uint32_t nin, const DxbcElem *outs, uint32_t nout,
                               const uint32_t *code, uint32_t ncode) {
    uint8_t chunk[3][512];
    uint32_t size[3];
    const char *tag[3] = {"ISGN", "OSGN", "SHEX"};
    size[0] = dxbc_signature(chunk[0], in, nin);
    size[1] = dxbc_signature(chunk[1], outs, nout);
    memcpy(chunk[2], code, 4 * ncode);
    size[2] = 4 * ncode;
    uint32_t at = 32 + 4 * 3;
    uint32_t *w = (uint32_t *)out;
    memset(out, 0, at);
    memcpy(out, "DXBC", 4);
    w[5] = 1;
    w[7] = 3;
    for (int i = 0; i < 3; i++) {
        w[8 + i] = at;
        memcpy(out + at, tag[i], 4);
        memcpy(out + at + 4, &size[i], 4);
        memcpy(out + at + 8, chunk[i], size[i]);
        at += 8 + size[i];
    }
    w[6] = at;
    dxbc_hash(out + 20, at - 20, w + 1);
    return at;
}

// SM 4/5 tokens (d3d11tokenizedprogramformat.hpp).
#define DXBC_OP(code, len) ((uint32_t)(code) | (uint32_t)(len) << 24)
#define DXBC_MOV 54
#define DXBC_RET 62
#define DXBC_DCL_INPUT 95
#define DXBC_DCL_INPUT_PS 98
#define DXBC_DCL_OUTPUT 101
#define DXBC_DCL_OUTPUT_SIV 103
#define DXBC_INTERP_LINEAR (2u << 11)
#define DXBC_DST_O 0x001020F2u // o#.xyzw
#define DXBC_DCL_V 0x001010F2u // v#.xyzw
#define DXBC_SRC_V 0x00101E46u // v#.xyzw

// The triangle's vs_5_0 and ps_5_0 into `vs` and `ps` (1024 bytes each);
// their sizes.
static void dxbc_triangle(uint8_t *vs, uint32_t *vs_size, uint8_t *ps, uint32_t *ps_size) {
    static const uint32_t vsc[] = {
        0x00010050, 26,                                                   // vs_5_0
        DXBC_OP(DXBC_DCL_INPUT, 3),      DXBC_DCL_V, 0,                   // dcl_input v0.xyzw
        DXBC_OP(DXBC_DCL_INPUT, 3),      DXBC_DCL_V, 1,                   // dcl_input v1.xyzw
        DXBC_OP(DXBC_DCL_OUTPUT_SIV, 4), DXBC_DST_O, 0, 1,                // dcl_output_siv o0.xyzw, position
        DXBC_OP(DXBC_DCL_OUTPUT, 3),     DXBC_DST_O, 1,                   // dcl_output o1.xyzw
        DXBC_OP(DXBC_MOV, 5),            DXBC_DST_O, 0, DXBC_SRC_V, 0,    // mov o0, v0
        DXBC_OP(DXBC_MOV, 5),            DXBC_DST_O, 1, DXBC_SRC_V, 1,    // mov o1, v1
        DXBC_OP(DXBC_RET, 1),
    };
    static const uint32_t psc[] = {
        0x00000050, 14,                                                        // ps_5_0
        DXBC_OP(DXBC_DCL_INPUT_PS, 3) | DXBC_INTERP_LINEAR, DXBC_DCL_V, 1,     // dcl_input_ps linear v1.xyzw
        DXBC_OP(DXBC_DCL_OUTPUT, 3),                        DXBC_DST_O, 0,     // dcl_output o0.xyzw
        DXBC_OP(DXBC_MOV, 5), DXBC_DST_O, 0, DXBC_SRC_V, 1,                    // mov o0, v1
        DXBC_OP(DXBC_RET, 1),
    };
    static const DxbcElem vs_in[] = {{"POSITION", 0, 0, 0, 0xF, 0xF}, {"COLOR", 0, 0, 1, 0xF, 0xF}};
    static const DxbcElem vs_out[] = {{"SV_Position", 0, 1, 0, 0xF, 0}, {"COLOR", 0, 0, 1, 0xF, 0}};
    static const DxbcElem ps_in[] = {{"SV_Position", 0, 1, 0, 0xF, 0}, {"COLOR", 0, 0, 1, 0xF, 0xF}};
    static const DxbcElem ps_out[] = {{"SV_Target", 0, 0, 0, 0xF, 0}};
    *vs_size = dxbc_container(vs, vs_in, 2, vs_out, 2, vsc, sizeof vsc / 4);
    *ps_size = dxbc_container(ps, ps_in, 2, ps_out, 1, psc, sizeof psc / 4);
}

#endif
