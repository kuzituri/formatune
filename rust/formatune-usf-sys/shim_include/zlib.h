/* Minimal zlib.h shim providing adler32() for lazyusf2's interpreter_tlb.def */
#ifndef FORMATUNE_USF_ZLIB_SHIM_H
#define FORMATUNE_USF_ZLIB_SHIM_H

#include <stdint.h>
#include <stddef.h>

typedef uint8_t Bytef;
typedef uint32_t uInt;
typedef unsigned long uLong;

static inline uLong adler32(uLong adler, const Bytef *buf, uInt len) {
    const uint32_t MOD_ADLER = 65521u;
    if (!buf) return 1UL;
    uint32_t a = (uint32_t)(adler & 0xFFFFu);
    uint32_t b = (uint32_t)((adler >> 16) & 0xFFFFu);
    for (uInt i = 0; i < len; ++i) {
        a = (a + buf[i]) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    return ((uLong)b << 16) | (uLong)a;
}

#endif
