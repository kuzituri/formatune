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
#include <math.h>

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
static uint32_t g_spsf_note_gen[SPSF_SCOPE_CHANS];
typedef struct { int valid; uint32_t start_off; float base_midi; } SpsfAdpcmCache;
static SpsfAdpcmCache g_spsf_adpcm_cache[256];

void spsf_scope_reset(void) {
    memset(g_spsf_rings, 0, sizeof(g_spsf_rings));
    memset(g_spsf_write_pos, 0, sizeof(g_spsf_write_pos));
    memset(g_spsf_note_gen, 0, sizeof(g_spsf_note_gen));
    memset(g_spsf_adpcm_cache, 0, sizeof(g_spsf_adpcm_cache));
}

void spsf_scope_note_on(int ch) {
    if (ch >= 0 && ch < SPSF_SCOPE_CHANS) {
        g_spsf_note_gen[ch] = (g_spsf_note_gen[ch] + 1u) & 0xFFFFu;
    }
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

static float yin_segment_midi(const float *seg, int seg_len, float *out_cmndf) {
    if (seg_len < 64) { *out_cmndf = 1.0f; return -1.0f; }
    float mean = 0.0f;
    for (int i = 0; i < seg_len; ++i) mean += seg[i];
    mean /= (float)seg_len;

    float energy = 0.0f;
    for (int i = 0; i < seg_len; ++i) {
        float v = seg[i] - mean;
        energy += v * v;
    }
    if (energy / (float)seg_len < 1e-6f) { *out_cmndf = 1.0f; return -1.0f; }

    int max_lag = seg_len / 2;
    if (max_lag > 900) max_lag = 900;
    int w = seg_len - max_lag;
    if (w > 512) w = 512;
    if (w < 32 || max_lag < 8) { *out_cmndf = 1.0f; return -1.0f; }

    static float cmndf[904];
    cmndf[0] = 1.0f;
    float running = 0.0f;
    int step = (w > 256) ? 2 : 1;
    for (int tau = 1; tau <= max_lag; ++tau) {
        float d = 0.0f;
        for (int i = 0; i < w; i += step) {
            float diff = (seg[i] - mean) - (seg[i + tau] - mean);
            d += diff * diff;
        }
        running += d;
        cmndf[tau] = (running > 1e-12f) ? (d * (float)tau / running) : 1.0f;
    }

    int best_tau = 0;
    for (int tau = 4; tau < max_lag; ++tau) {
        if (cmndf[tau] < 0.18f && cmndf[tau] <= cmndf[tau - 1] && cmndf[tau] <= cmndf[tau + 1]) {
            best_tau = tau;
            break;
        }
    }
    if (best_tau == 0) {
        float min_v = 1.0f;
        for (int tau = 4; tau < max_lag; ++tau) {
            if (cmndf[tau] < min_v) {
                min_v = cmndf[tau];
                best_tau = tau;
            }
        }
        *out_cmndf = min_v;
        if (min_v > 0.42f) return -1.0f;
    } else {
        *out_cmndf = cmndf[best_tau];
    }

    float tau_f = (float)best_tau;
    if (best_tau >= 1 && best_tau < max_lag) {
        float a = cmndf[best_tau - 1];
        float b = cmndf[best_tau];
        float c = cmndf[best_tau + 1];
        float denom = 2.0f * (a - 2.0f * b + c);
        if (fabsf(denom) > 1e-6f) {
            float delta = (a - c) / denom;
            if (delta > -0.5f && delta < 0.5f) tau_f += delta;
        }
    }
    if (tau_f < 2.0f) return -1.0f;
    float freq = 44100.0f / tau_f;
    return 69.0f + 12.0f * log2f(freq / 440.0f);
}

static float calibrate_psx_vag_base_midi(const uint8_t *spu_ram, uint32_t start_off, uint32_t reg_loop_off) {
    if (!spu_ram || start_off >= 0x80000u - 16u) return -1.0f;
    static const int f0_tbl[5] = { 0, 60, 115, 98, 122 };
    static const int f1_tbl[5] = { 0, 0, -52, -55, -60 };
    static float pcm[12288];
    int pcm_len = 0;
    int loop_start_idx = -1;
    uint32_t loop_off = (reg_loop_off >= start_off && reg_loop_off < 0x80000u - 16u) ? reg_loop_off : start_off;
    uint32_t addr = start_off;
    int prev1 = 0, prev2 = 0;
    int blocks = 0;

    while (pcm_len + 28 <= 12288 && blocks < 430) {
        if (addr + 16u > 0x80000u) break;
        if (addr == reg_loop_off && loop_start_idx < 0 && blocks > 0) {
            loop_start_idx = pcm_len;
        }
        uint8_t sf = spu_ram[addr];
        uint8_t flags = spu_ram[addr + 1];
        int shift = sf & 0x0F;
        if (shift > 12) shift = 9;
        int filt = (sf >> 4) & 0x07;
        if (filt > 4) filt = 0;
        int f0 = f0_tbl[filt];
        int f1 = f1_tbl[filt];

        if ((flags & 4u) && loop_start_idx < 0) {
            loop_off = addr;
            loop_start_idx = pcm_len;
        }

        for (int i = 0; i < 14; ++i) {
            uint8_t b = spu_ram[addr + 2 + i];
            for (int nib_i = 0; nib_i < 2; ++nib_i) {
                int nib = (nib_i == 0) ? (b & 0x0F) : ((b >> 4) & 0x0F);
                int16_t raw = (int16_t)(nib << 12);
                int sample = ((int)raw >> shift) + ((prev1 * f0 + prev2 * f1 + 32) >> 6);
                if (sample > 32767) sample = 32767;
                else if (sample < -32768) sample = -32768;
                prev2 = prev1;
                prev1 = sample;
                pcm[pcm_len++] = (float)sample / 32768.0f;
            }
        }
        blocks++;
        addr += 16u;
        if (flags & 1u) {
            if ((flags & 2u) && loop_off + 16u <= 0x80000u) {
                if (loop_start_idx < 0) loop_start_idx = pcm_len;
                addr = loop_off;
            } else {
                break;
            }
        }
    }

    if (pcm_len < 64) return -1.0f;

    /* Try up to 3 candidate windows (loop steady-state, peak-energy region, early body) and pick cleanest YIN */
    int cands[3];
    int cand_count = 0;
    if (loop_start_idx >= 0 && (pcm_len - loop_start_idx) >= 128) {
        cands[cand_count++] = loop_start_idx;
    }
    /* Find highest-RMS 512-sample region (handles samples with leading silence or slow attack) */
    int best_e_off = 0;
    float best_e = 0.0f;
    for (int off = 0; off + 256 <= pcm_len; off += 256) {
        float e = 0.0f;
        int lim = off + 256;
        for (int i = off; i < lim; ++i) e += pcm[i] * pcm[i];
        if (e > best_e) {
            best_e = e;
            best_e_off = off;
        }
    }
    cands[cand_count++] = best_e_off;
    if (pcm_len > 1024) {
        cands[cand_count++] = pcm_len / 3;
    }

    float best_midi = -1.0f;
    float best_cmndf = 1.0f;
    for (int ci = 0; ci < cand_count; ++ci) {
        int s_off = cands[ci];
        int s_len = pcm_len - s_off;
        if (s_len > 2048) s_len = 2048;
        float cm = 1.0f;
        float m = yin_segment_midi(pcm + s_off, s_len, &cm);
        if (m >= 0.0f && cm < best_cmndf) {
            best_cmndf = cm;
            best_midi = m;
        }
    }
    return best_midi;
}

int spsf_get_channel_notes(float *out_notes, int max_channels) {
    if (!out_notes || max_channels <= 0) return 0;
    int n = max_channels < SPSF_SCOPE_CHANS ? max_channels : SPSF_SCOPE_CHANS;
    uint32_t mute = g_spsf_mute_mask;
    for (int ch = 0; ch < n; ++ch) {
        const SPUCHAN *c = &s_chan[ch];
        int vl = c->iLeftVolume < 0 ? -c->iLeftVolume : c->iLeftVolume;
        int vr = c->iRightVolume < 0 ? -c->iRightVolume : c->iRightVolume;
        int vmax = vl > vr ? vl : vr;
        /* ADSRX.lVolume is EnvelopeVol >> 21 (0..1023) */
        int env_lvl = c->ADSRX.lVolume;
        if (env_lvl <= 0 && c->ADSRX.EnvelopeVol > 0) {
            env_lvl = c->ADSRX.EnvelopeVol >> 21;
        }
        if (((mute >> ch) & 1u) || !c->bOn || c->bNoise || c->iRawPitch <= 0 || vmax < 16 || env_lvl < 4 || !c->pStart || !spuMemC) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }
        ptrdiff_t diff = c->pStart - (u8 *)spuMemC;
        if (diff < 0 || diff >= 0x80000) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }
        uint32_t start_off = (uint32_t)diff;
        uint32_t reg_loop_off = start_off;
        if (c->pLoop) {
            ptrdiff_t ldiff = c->pLoop - (u8 *)spuMemC;
            if (ldiff >= 0 && ldiff < 0x80000) reg_loop_off = (uint32_t)ldiff;
        }
        uint32_t slot = ((start_off >> 4) * 2654435761u) & 255u;
        SpsfAdpcmCache *ce = &g_spsf_adpcm_cache[slot];
        if (!ce->valid || ce->start_off != start_off) {
            ce->start_off = start_off;
            ce->base_midi = calibrate_psx_vag_base_midi((const uint8_t *)spuMemC, start_off, reg_loop_off);
            ce->valid = 1;
        }
        if (ce->base_midi < 0.0f) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }
        float midi = ce->base_midi + 12.0f * log2f((float)c->iRawPitch / 4096.0f);
        if (midi < 12.0f) midi = 12.0f;
        if (midi > 115.0f) midi = 115.0f;
        float vel = ((float)vmax / 16384.0f) * ((float)env_lvl / 1024.0f);
        if (vel < 0.18f) vel = 0.18f;
        if (vel > 1.0f) vel = 1.0f;
        out_notes[ch * 3] = midi;
        out_notes[ch * 3 + 1] = vel;
        out_notes[ch * 3 + 2] = (float)(g_spsf_note_gen[ch] + 1u);
    }
    return n;
}
