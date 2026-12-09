/*
 * Formatune unity build & pull-based C bridge for sexypsf (GPL-2.0).
 *
 * Compiling sexypsf in a single translation unit:
 *  - Avoids duplicate-symbol errors on MSVC and modern -fno-common Clang/GCC
 *    from non-extern globals in PsxMem.h and R3000A.h.
 *  - Keeps vendor/sexypsf completely unmodified.
 *  - Replaces Misc.c with a pure in-memory PS-X EXE chain loader and
 *    chunk-by-chunk pull renderer driven by Formatune's Rust audio thread.
 */

#ifdef _MSC_VER
#define _CRT_SECURE_NO_WARNINGS
#define __attribute__(x)
#pragma warning(disable: 4018 4101 4146 4244 4267 4305 4334 4554 4996)
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

/* Core sexypsf sources */
#include "psx_mem_fixed.c"
#include "../vendor/sexypsf/R3000A.c"
#include "../vendor/sexypsf/PsxCounters.c"
#include "../vendor/sexypsf/PsxDma.c"
#include "../vendor/sexypsf/Spu.c"
#include "../vendor/sexypsf/PsxHw.c"
#include "../vendor/sexypsf/PsxInterpreter.c"
#include "../vendor/sexypsf/PsxHLE.c"
#include "spu_patched.c"

/* -------------------------------------------------------------------------
 * Formatune pull-based bridge
 * ------------------------------------------------------------------------- */

typedef struct {
    int16_t *data;
    size_t len;      /* number of int16 samples (L, R interleaved) */
    size_t cap;
    size_t read_pos;
} SpsfPcmBuf;

static SpsfPcmBuf g_pcm = {0};
static int g_initialized = 0;
static uint32_t g_spsf_mute_mask = 0;

#define SPSF_SCOPE_CHANS 24
#define SPSF_SCOPE_RING_CAP 256
#define SPSF_SCOPE_SAMPLES 64

static float g_spsf_rings[SPSF_SCOPE_CHANS][SPSF_SCOPE_RING_CAP];
static int g_spsf_write_pos[SPSF_SCOPE_CHANS];

void spsf_scope_reset(void) {
    memset(g_spsf_rings, 0, sizeof(g_spsf_rings));
    memset(g_spsf_write_pos, 0, sizeof(g_spsf_write_pos));
}

void spsf_scope_record(int ch, int sample) {
    if (ch < 0 || ch >= SPSF_SCOPE_CHANS) return;
    float val = (float)sample / 8192.0f;
    if (val > 1.0f) val = 1.0f;
    if (val < -1.0f) val = -1.0f;
    int pos = g_spsf_write_pos[ch];
    g_spsf_rings[ch][pos] = val;
    g_spsf_write_pos[ch] = (pos + 1) & (SPSF_SCOPE_RING_CAP - 1);
}

uint32_t spsf_get_mute_mask(void) {
    return g_spsf_mute_mask;
}

void spsf_set_mute_mask(uint32_t mask) {
    g_spsf_mute_mask = mask;
}

int spsf_get_channel_waveforms(float *out, int max_channels, int samples_per_ch) {
    if (!out || max_channels <= 0 || samples_per_ch <= 0) return 0;
    int ch_count = SPSF_SCOPE_CHANS < max_channels ? SPSF_SCOPE_CHANS : max_channels;
    int copy_n = samples_per_ch < SPSF_SCOPE_SAMPLES ? samples_per_ch : SPSF_SCOPE_SAMPLES;
    float linear[SPSF_SCOPE_RING_CAP];

    for (int ch = 0; ch < ch_count; ++ch) {
        float *row = out + (size_t)ch * (size_t)samples_per_ch;
        if ((g_spsf_mute_mask >> ch) & 1u) {
            memset(row, 0, (size_t)samples_per_ch * sizeof(float));
            continue;
        }
        int wp = g_spsf_write_pos[ch];
        for (int i = 0; i < SPSF_SCOPE_RING_CAP; ++i) {
            linear[i] = g_spsf_rings[ch][(wp + i) & (SPSF_SCOPE_RING_CAP - 1)];
        }
        int stride = SPSF_SCOPE_RING_CAP / (copy_n * 2);
        if (stride < 1) stride = 1;
        if (stride > 3) stride = 3;
        int window = copy_n * stride;
        int search_end = SPSF_SCOPE_RING_CAP - window;
        int trigger = 0;
        if (search_end > 1) {
            float mean = 0.0f;
            for (int i = 0; i < search_end; ++i) mean += linear[i];
            mean /= (float)search_end;
            for (int i = 1; i < search_end; ++i) {
                if (linear[i - 1] <= mean && linear[i] > mean) {
                    trigger = i;
                    break;
                }
            }
        }
        for (int i = 0; i < copy_n; ++i) {
            int idx = trigger + i * stride;
            if (idx >= SPSF_SCOPE_RING_CAP) idx = SPSF_SCOPE_RING_CAP - 1;
            row[i] = linear[idx];
        }
        if (samples_per_ch > copy_n) {
            memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
        }
    }
    return ch_count;
}

static void pcm_reset(void) {
    g_pcm.len = 0;
    g_pcm.read_pos = 0;
}

static void pcm_free(void) {
    free(g_pcm.data);
    g_pcm.data = NULL;
    g_pcm.len = 0;
    g_pcm.cap = 0;
    g_pcm.read_pos = 0;
}

static void pcm_push(const int16_t *samples, size_t count) {
    if (count == 0) return;
    /* Compact buffer if read_pos grew large */
    if (g_pcm.read_pos > 0) {
        size_t rem = g_pcm.len - g_pcm.read_pos;
        if (rem > 0) {
            memmove(g_pcm.data, g_pcm.data + g_pcm.read_pos, rem * sizeof(int16_t));
        }
        g_pcm.len = rem;
        g_pcm.read_pos = 0;
    }
    if (g_pcm.len + count > g_pcm.cap) {
        size_t new_cap = g_pcm.cap ? g_pcm.cap * 2 : 16384;
        while (new_cap < g_pcm.len + count) new_cap *= 2;
        int16_t *new_data = (int16_t *)realloc(g_pcm.data, new_cap * sizeof(int16_t));
        if (!new_data) return;
        g_pcm.data = new_data;
        g_pcm.cap = new_cap;
    }
    memcpy(g_pcm.data + g_pcm.len, samples, count * sizeof(int16_t));
    g_pcm.len += count;
}

/* Callback invoked by sexypsf's SPUendflush() when audio is ready */
void sexyd_update(unsigned char *pSound, long lBytes) {
    if (!pSound || lBytes <= 0) return;
    size_t sample_count = (size_t)lBytes / sizeof(int16_t);
    pcm_push((const int16_t *)pSound, sample_count);
}

static uint32_t read_le32(const uint8_t *p) {
    return (uint32_t)p[0]
         | ((uint32_t)p[1] << 8)
         | ((uint32_t)p[2] << 16)
         | ((uint32_t)p[3] << 24);
}

void spsf_close(void) {
    if (g_initialized) {
        psxShutdown();
        g_initialized = 0;
    }
    pcm_free();
    spsf_scope_reset();
}

/*
 * Open a resolved PSF1 executable chain.
 * `exes` are decompressed PS-X EXEs ordered base-lib first, main PSF last
 * (matching Highly Experimental / psf_common::resolve_psf_chain ordering).
 * Each EXE has a 0x800-byte PS-X EXE header followed by payload bytes.
 * Returns 0 on success, negative on error.
 */
int spsf_open_chain(
    const uint8_t *const *exes,
    const uint32_t *sizes,
    uint32_t count,
    uint32_t refresh_hz
) {
    if (!exes || !sizes || count == 0) return -1;

    spsf_close();

    if (psxInit() != 0) {
        return -2;
    }
    g_initialized = 1;
    psxReset();
    SPUinit();
    SPUopen();
    pcm_reset();
    spsf_scope_reset();

    /* Load every EXE in order; base _lib (first valid EXE) sets initial PC/GP/SP per PSF1 spec */
    uint32_t pc = 0, gp = 0, sp = 0;
    int loaded_any = 0;

    for (uint32_t i = 0; i < count; i++) {
        const uint8_t *exe = exes[i];
        uint32_t sz = sizes[i];
        if (!exe || sz < 0x800) continue;
        if (memcmp(exe, "PS-X EXE", 8) != 0) continue;

        uint32_t exe_pc = read_le32(exe + 0x10);
        uint32_t exe_gp = read_le32(exe + 0x14);
        uint32_t t_addr = read_le32(exe + 0x18);
        uint32_t t_size = read_le32(exe + 0x1C);
        uint32_t s_addr = read_le32(exe + 0x30);
        uint32_t s_size = read_le32(exe + 0x34);

        uint32_t avail = sz - 0x800;
        if (t_size > avail) t_size = avail;
        if (t_size > 0) {
            LoadPSXMem(t_addr, (s32)t_size, (char *)(exe + 0x800));
        }

        uint32_t exe_sp = s_addr + s_size;
        if (!loaded_any) {
            pc = exe_pc;
            gp = exe_gp;
            sp = exe_sp;
            loaded_any = 1;
        } else {
            if (pc == 0 && exe_pc != 0) pc = exe_pc;
            if (gp == 0 && exe_gp != 0) gp = exe_gp;
            if (sp == 0 && exe_sp != 0) sp = exe_sp;
        }
    }

    if (!loaded_any) {
        spsf_close();
        return -3;
    }

    psxRegs.pc = pc;
    psxRegs.GPR.n.gp = gp;
    psxRegs.GPR.n.sp = (sp == 0) ? 0x801fff00u : sp;

    if (refresh_hz == 50) {
        psxCounters[3].rate = (PSXCLK / 50);
    } else {
        psxCounters[3].rate = (PSXCLK / 60);
    }

    /* Infinite length: Formatune's LoopFadeController manages duration & fade */
    SPUsetlength(~0, 0);

    return 0;
}

/*
 * Render `stereo_frames` stereo PCM16 frames (2 * stereo_frames int16 samples).
 * Returns the number of stereo frames written.
 */
uint32_t spsf_render(int16_t *out, uint32_t stereo_frames) {
    if (!g_initialized || !out || stereo_frames == 0) return 0;

    size_t needed = (size_t)stereo_frames * 2;
    /* Safety cap to avoid infinite loop on corrupt PSF1 executables */
    const uint32_t max_blocks = 2000000;
    uint32_t blocks = 0;

    while ((g_pcm.len - g_pcm.read_pos) < needed && blocks < max_blocks) {
        if (!CounterSPURun()) {
            break;
        }
        SPUendflush();
        if (!PSXM(psxRegs.pc)) {
            break;
        }
        psxCpu->ExecuteBlock();
        blocks++;
    }

    size_t avail = g_pcm.len - g_pcm.read_pos;
    size_t to_copy = avail < needed ? avail : needed;
    if (to_copy > 0) {
        memcpy(out, g_pcm.data + g_pcm.read_pos, to_copy * sizeof(int16_t));
        g_pcm.read_pos += to_copy;
    }
    if (to_copy < needed) {
        memset(out + to_copy, 0, (needed - to_copy) * sizeof(int16_t));
    }
    return (uint32_t)(to_copy / 2);
}

/*
 * Enable/disable hardware SPU reverb (non-zero = enabled).
 */
void spsf_set_reverb(int enabled) {
    if (!g_initialized) return;
    if (enabled) {
        spuCtrl |= 0x80;
    } else {
        spuCtrl &= ~0x80;
    }
}

/* Included last because PsxBios.c defines short register macros (ra, t1, pc0, etc.) */
#include "../vendor/sexypsf/PsxBios.c"
