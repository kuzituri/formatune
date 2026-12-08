/*
 * 64-bit clean PsxMem implementation based on sexypsf's PsxMem.c (GPL-2.0).
 * Fixes 64-bit pointer truncation in psxMemLUT[0x1f00 / 0x1f80 / 0xbfc0]
 * and makes psxMemShutdown() null-safe.
 */

#include <string.h>
#include <stdlib.h>
#include "PsxCommon.h"

void LoadPSXMem(u32 address, s32 length, char *data) {
    while (length > 0) {
        if (address & 65535) {
            u32 tmplen = ((65536 - (address & 65535)) > (u32)length)
                             ? (u32)length
                             : (65536 - (address & 65535));
            if (psxMemLUT[address >> 16]) {
                memcpy((char *)(psxMemLUT[address >> 16] + (address & 65535)), data, tmplen);
            }
            address += tmplen;
            data += tmplen;
            length -= (s32)tmplen;
            continue;
        }
        if (psxMemLUT[address >> 16]) {
            memcpy((char *)(psxMemLUT[address >> 16]), data, (length < 65536) ? length : 65536);
        }
        data += 65536;
        address += 65536;
        length -= 65536;
    }
}

static int spsf_writeok;

int psxMemInit(void) {
    int i;
    spsf_writeok = 1;

    psxMemLUT = (char **)malloc(0x10000 * sizeof(*psxMemLUT));
    if (!psxMemLUT) return -1;
    memset(psxMemLUT, 0, 0x10000 * sizeof(*psxMemLUT));

    psxM = (s8 *)malloc(0x00200000);
    psxP = (s8 *)malloc(0x00010000);
    psxH = (s8 *)malloc(0x00010000);
    psxR = (s8 *)malloc(0x00080000);
    if (!psxM || !psxP || !psxH || !psxR) {
        psxMemShutdown();
        return -1;
    }
    memset(psxM, 0, 0x00200000);
    memset(psxP, 0, 0x00010000);
    memset(psxH, 0, 0x00010000);
    memset(psxR, 0, 0x00080000);

    for (i = 0; i < 0x80; i++) {
        psxMemLUT[i + 0x0000] = (char *)&psxM[(i & 0x1f) << 16];
    }
    memcpy(psxMemLUT + 0x8000, psxMemLUT, 0x80 * sizeof(*psxMemLUT));
    memcpy(psxMemLUT + 0xa000, psxMemLUT, 0x80 * sizeof(*psxMemLUT));

    for (i = 0; i < 0x01; i++) psxMemLUT[i + 0x1f00] = (char *)&psxP[i << 16];
    for (i = 0; i < 0x01; i++) psxMemLUT[i + 0x1f80] = (char *)&psxH[i << 16];
    for (i = 0; i < 0x08; i++) psxMemLUT[i + 0xbfc0] = (char *)&psxR[i << 16];

    return 0;
}

void psxMemReset(void) {
    if (psxM) memset(psxM, 0, 0x00200000);
    if (psxP) memset(psxP, 0, 0x00010000);
    if (psxH) memset(psxH, 0, 0x00010000);
}

void psxMemShutdown(void) {
    free(psxM); psxM = NULL;
    free(psxP); psxP = NULL;
    free(psxH); psxH = NULL;
    free(psxR); psxR = NULL;
    free(psxMemLUT); psxMemLUT = NULL;
}

u8 psxMemRead8(u32 mem) {
    char *p;
    u32 t = mem >> 16;
    if (t == 0x1f80) {
        if (mem < 0x1f801000) return psxHu8(mem);
        return psxHwRead8(mem);
    }
    p = psxMemLUT[t];
    if (p != NULL) return *(u8 *)(p + (mem & 0xffff));
    return 0;
}

u16 psxMemRead16(u32 mem) {
    char *p;
    u32 t = mem >> 16;
    if (t == 0x1f80) {
        if (mem < 0x1f801000) return BFLIP16(psxHu16(mem));
        return psxHwRead16(mem);
    }
    p = psxMemLUT[t];
    if (p != NULL) return BFLIP16(*(u16 *)(p + (mem & 0xffff)));
    return 0;
}

u32 psxMemRead32(u32 mem) {
    char *p;
    u32 t = mem >> 16;
    if (t == 0x1f80) {
        if (mem < 0x1f801000) return BFLIP32(psxHu32(mem));
        return psxHwRead32(mem);
    }
    p = psxMemLUT[t];
    if (p != NULL) return BFLIP32(*(u32 *)(p + (mem & 0xffff)));
    return 0;
}

void psxMemWrite8(u32 mem, u8 value) {
    char *p;
    u32 t = mem >> 16;
    if (t == 0x1f80) {
        if (mem < 0x1f801000) psxHu8(mem) = value;
        else psxHwWrite8(mem, value);
        return;
    }
    p = psxMemLUT[t];
    if (p != NULL) *(u8 *)(p + (mem & 0xffff)) = value;
}

void psxMemWrite16(u32 mem, u16 value) {
    char *p;
    u32 t = mem >> 16;
    if (t == 0x1f80) {
        if (mem < 0x1f801000) psxHu16(mem) = BFLIP16(value);
        else psxHwWrite16(mem, value);
        return;
    }
    p = psxMemLUT[t];
    if (p != NULL) *(u16 *)(p + (mem & 0xffff)) = BFLIP16(value);
}

void psxMemWrite32(u32 mem, u32 value) {
    char *p;
    u32 t = mem >> 16;
    if (t == 0x1f80) {
        if (mem < 0x1f801000) psxHu32(mem) = BFLIP32(value);
        else psxHwWrite32(mem, value);
        return;
    }
    p = psxMemLUT[t];
    if (p != NULL) {
        *(u32 *)(p + (mem & 0xffff)) = BFLIP32(value);
    } else if (mem == 0xfffe0130) {
        int i;
        switch (value) {
            case 0x800:
            case 0x804:
                if (spsf_writeok == 0) break;
                spsf_writeok = 0;
                memset(psxMemLUT + 0x0000, 0, 0x80 * sizeof(*psxMemLUT));
                memset(psxMemLUT + 0x8000, 0, 0x80 * sizeof(*psxMemLUT));
                memset(psxMemLUT + 0xa000, 0, 0x80 * sizeof(*psxMemLUT));
                break;
            case 0x1e988:
                if (spsf_writeok == 1) break;
                spsf_writeok = 1;
                for (i = 0; i < 0x80; i++) {
                    psxMemLUT[i + 0x0000] = (char *)&psxM[(i & 0x1f) << 16];
                }
                memcpy(psxMemLUT + 0x8000, psxMemLUT, 0x80 * sizeof(*psxMemLUT));
                memcpy(psxMemLUT + 0xa000, psxMemLUT, 0x80 * sizeof(*psxMemLUT));
                break;
            default:
                break;
        }
    }
}
