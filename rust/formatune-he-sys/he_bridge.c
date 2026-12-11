#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <math.h>

#include "psx.h"
#include "bios.h"
#include "iop.h"
#include "spu.h"
#include "mkhebios.h"

static uint8_t *g_bios_buf = NULL;
static uint32_t g_bios_size = 0;

#define HE_SCOPE_CHANS 48
#define HE_SCOPE_RING_CAP 256
#define HE_SCOPE_SAMPLES 64

static float g_he_rings[HE_SCOPE_CHANS][HE_SCOPE_RING_CAP];
static int g_he_wp[HE_SCOPE_CHANS];
static int g_he_core = 0;

typedef struct {
    int active;
    uint32_t pitch;
    uint32_t start_off;
    uint32_t loop_off;
    int32_t env_lvl;
    int32_t v_l;
    int32_t v_r;
    uint32_t note_gen;
} HeVoiceState;

typedef struct {
    int valid;
    uint32_t start_off;
    uint32_t ram_size;
    float base_midi;
} HeAdpcmCache;

static HeVoiceState g_he_voices[HE_SCOPE_CHANS];
static const uint8_t *g_he_ram = NULL;
static uint32_t g_he_ram_size = 0;
static HeAdpcmCache g_he_adpcm_cache[256];

static void he_scope_reset(void) {
    memset(g_he_rings, 0, sizeof(g_he_rings));
    memset(g_he_wp, 0, sizeof(g_he_wp));
    g_he_core = 0;
    memset(g_he_voices, 0, sizeof(g_he_voices));
    memset(g_he_adpcm_cache, 0, sizeof(g_he_adpcm_cache));
    g_he_ram = NULL;
    g_he_ram_size = 0;
}

void he_scope_set_core(int core) {
    g_he_core = (core != 0) ? 1 : 0;
}

void he_scope_record_chan(int ch, const sint32 *ibuf, int r, int total, sint32 v_l, sint32 v_r) {
    if (ch < 0 || ch >= 24 || total <= 0) return;
    int idx = g_he_core * 24 + ch;
    int wp = g_he_wp[idx];
    float *ring = g_he_rings[idx];
    if (!ibuf || r <= 0) {
        int n = total > HE_SCOPE_RING_CAP ? HE_SCOPE_RING_CAP : total;
        for (int i = 0; i < n; ++i) {
            ring[wp] = 0.0f;
            wp = (wp + 1) & (HE_SCOPE_RING_CAP - 1);
        }
        g_he_wp[idx] = wp;
        return;
    }
    sint32 v_avg = (v_l + v_r) >> 1;
    for (int i = 0; i < r; ++i) {
        sint32 q = (v_avg * ibuf[i]) >> 16;
        float val = (float)q / 12288.0f;
        if (val > 1.0f) val = 1.0f;
        if (val < -1.0f) val = -1.0f;
        ring[wp] = val;
        wp = (wp + 1) & (HE_SCOPE_RING_CAP - 1);
    }
    for (int i = r; i < total; ++i) {
        ring[wp] = 0.0f;
        wp = (wp + 1) & (HE_SCOPE_RING_CAP - 1);
    }
    g_he_wp[idx] = wp;
}

int32_t he_init(void) {
    return psx_init();
}

int32_t he_set_bios(const uint8_t *data, uint32_t size) {
    if (!data || size < 1024) {
        return -1;
    }

    if (g_bios_buf) {
        free(g_bios_buf);
        g_bios_buf = NULL;
        g_bios_size = 0;
    }

    /* If user supplied a full 4MB PS2 BIOS dump, convert it to HE BIOS via mkhebios */
    if (size >= 4 * 1024 * 1024) {
        int out_size = 0;
        void *tmp_copy = malloc(size);
        if (!tmp_copy) return -2;
        memcpy(tmp_copy, data, size);
        void *he_bios = mkhebios_create(tmp_copy, &out_size);
        free(tmp_copy);
        if (he_bios && out_size > 0) {
            g_bios_buf = (uint8_t *)malloc((size_t)out_size);
            if (!g_bios_buf) {
                mkhebios_delete(he_bios);
                return -2;
            }
            memcpy(g_bios_buf, he_bios, (size_t)out_size);
            g_bios_size = (uint32_t)out_size;
            mkhebios_delete(he_bios);
            bios_set_image(g_bios_buf, g_bios_size);
            return psx_init();
        }
    }

    g_bios_buf = (uint8_t *)malloc(size);
    if (!g_bios_buf) return -2;
    memcpy(g_bios_buf, data, size);
    g_bios_size = size;
    bios_set_image(g_bios_buf, g_bios_size);
    return psx_init();
}

int32_t he_has_bios(void) {
    return (bios_get_image_native() != NULL && bios_get_imagesize() > 0) ? 1 : 0;
}

void *he_create(uint8_t version) {
    uint32_t sz = psx_get_state_size(version);
    if (sz == 0) return NULL;
    void *state = calloc(1, sz);
    if (!state) return NULL;
    psx_clear_state(state, version);
    void *iop = psx_get_iop_state(state);
    if (iop) {
        iop_set_compat(iop, IOP_COMPAT_FRIENDLY);
    }
    he_scope_reset();
    return state;
}

void he_destroy(void *state) {
    if (state) {
        free(state);
    }
}

int32_t he_upload_psxexe(void *state, const uint8_t *program, uint32_t size) {
    if (!state || !program || size == 0) return -1;
    return psx_upload_psxexe(state, (void *)program, size);
}

void he_set_refresh(void *state, uint32_t refresh) {
    if (state && (refresh == 50 || refresh == 60)) {
        psx_set_refresh(state, refresh);
    }
}

void he_set_cycles_per_sample(void *state, uint32_t cps) {
    if (!state) return;
    void *iop = psx_get_iop_state(state);
    if (iop) {
        iop_set_cycles_per_sample(iop, cps);
    }
}

void he_set_reverb(void *state, uint8_t enable) {
    if (!state) return;
    void *iop = psx_get_iop_state(state);
    if (!iop) return;
    void *spu = iop_get_spu_state(iop);
    if (spu) {
        spu_enable_reverb(spu, enable ? 1 : 0);
    }
}

void he_set_voice_mute(void *state, uint8_t channel, uint8_t mute) {
    if (!state) return;
    void *iop = psx_get_iop_state(state);
    if (!iop) return;
    void *spu = iop_get_spu_state(iop);
    if (spu) {
        spu_enable_mute(spu, channel, mute ? 1 : 0);
    }
}

typedef int32_t (*he_readfile_cb)(
    void *context,
    const char *path,
    int32_t offset,
    char *buffer,
    int32_t length
);

typedef struct {
    he_readfile_cb cb;
    void *ctx;
} he_readfile_trampoline_t;

static sint32 EMU_CALL psx_readfile_adapter(
    void *context,
    const char *path,
    sint32 offset,
    char *buffer,
    sint32 length
) {
    he_readfile_trampoline_t *tr = (he_readfile_trampoline_t *)context;
    if (!tr || !tr->cb) return -1;
    return tr->cb(tr->ctx, path, offset, buffer, length);
}

void *he_set_readfile(void *state, he_readfile_cb cb, void *ctx) {
    if (!state) return NULL;
    if (!cb) {
        psx_set_readfile(state, NULL, NULL);
        return NULL;
    }
    he_readfile_trampoline_t *tr = (he_readfile_trampoline_t *)malloc(sizeof(he_readfile_trampoline_t));
    if (!tr) return NULL;
    tr->cb = cb;
    tr->ctx = ctx;
    psx_set_readfile(state, psx_readfile_adapter, tr);
    return tr;
}

void he_free_readfile_trampoline(void *tr) {
    if (tr) free(tr);
}

int32_t he_execute(void *state, int32_t cycles, int16_t *sound_buf, uint32_t *sound_samples) {
    if (!state || !sound_samples) return -2;
    return psx_execute(state, cycles, sound_buf, sound_samples, 0);
}

int32_t he_get_channel_waveforms(void *state, float *out, int32_t max_channels, int32_t samples_per_ch) {
    (void)state;
    if (!out || max_channels <= 0 || samples_per_ch <= 0) return 0;
    int ch_count = HE_SCOPE_CHANS < max_channels ? HE_SCOPE_CHANS : max_channels;
    int copy_n = samples_per_ch < HE_SCOPE_SAMPLES ? samples_per_ch : HE_SCOPE_SAMPLES;
    float linear[HE_SCOPE_RING_CAP];

    for (int ch = 0; ch < ch_count; ++ch) {
        float *row = out + (size_t)ch * (size_t)samples_per_ch;
        int wp = g_he_wp[ch];
        for (int i = 0; i < HE_SCOPE_RING_CAP; ++i) {
            linear[i] = g_he_rings[ch][(wp + i) & (HE_SCOPE_RING_CAP - 1)];
        }
        int stride = HE_SCOPE_RING_CAP / (copy_n * 2);
        if (stride < 1) stride = 1;
        if (stride > 3) stride = 3;
        int window = copy_n * stride;
        int search_end = HE_SCOPE_RING_CAP - window;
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
            if (idx >= HE_SCOPE_RING_CAP) idx = HE_SCOPE_RING_CAP - 1;
            row[i] = linear[idx];
        }
        if (samples_per_ch > copy_n) {
            memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
        }
    }
    return ch_count;
}

void he_scope_voice_on(int ch) {
    if (ch < 0 || ch >= 24) return;
    int idx = g_he_core * 24 + ch;
    g_he_voices[idx].note_gen = (g_he_voices[idx].note_gen + 1u) & 0xFFFFu;
}

void he_scope_voice_state(
    int ch, int active, uint32_t pitch, uint32_t start_off, uint32_t loop_off,
    int32_t env_lvl, int32_t v_l, int32_t v_r, const uint8_t *ram, uint32_t ram_size
) {
    if (ch < 0 || ch >= 24) return;
    int idx = g_he_core * 24 + ch;
    g_he_voices[idx].active = active;
    g_he_voices[idx].pitch = pitch;
    g_he_voices[idx].start_off = start_off;
    g_he_voices[idx].loop_off = loop_off;
    g_he_voices[idx].env_lvl = env_lvl;
    g_he_voices[idx].v_l = v_l;
    g_he_voices[idx].v_r = v_r;
    if (ram && ram_size >= 0x10000u) {
        g_he_ram = ram;
        g_he_ram_size = ram_size;
    }
}

static float he_yin_segment_midi(const float *seg, int seg_len, float base_sr, float *out_cmndf) {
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
    float freq = base_sr / tau_f;
    return 69.0f + 12.0f * log2f(freq / 440.0f);
}

static float he_calibrate_vag_base_midi(const uint8_t *ram, uint32_t ram_size, uint32_t start_off, uint32_t reg_loop_off, float base_sr) {
    if (!ram || ram_size < 32u || start_off + 16u > ram_size) return -1.0f;
    static const int f0_tbl[5] = { 0, 60, 115, 98, 122 };
    static const int f1_tbl[5] = { 0, 0, -52, -55, -60 };
    static float pcm[12288];
    int pcm_len = 0;
    int loop_start_idx = -1;
    uint32_t loop_off = (reg_loop_off >= start_off && reg_loop_off + 16u <= ram_size) ? reg_loop_off : start_off;
    uint32_t addr = start_off;
    int prev1 = 0, prev2 = 0;
    int blocks = 0;

    while (pcm_len + 28 <= 12288 && blocks < 430) {
        if (addr + 16u > ram_size) break;
        if (addr == reg_loop_off && loop_start_idx < 0 && blocks > 0) {
            loop_start_idx = pcm_len;
        }
        uint8_t sf = ram[addr];
        uint8_t flags = ram[addr + 1];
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
            uint8_t b = ram[addr + 2 + i];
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
            if ((flags & 2u) && loop_off + 16u <= ram_size) {
                if (loop_start_idx < 0) loop_start_idx = pcm_len;
                addr = loop_off;
            } else {
                break;
            }
        }
    }

    if (pcm_len < 64) return -1.0f;

    int cands[3];
    int cand_count = 0;
    if (loop_start_idx >= 0 && (pcm_len - loop_start_idx) >= 128) {
        cands[cand_count++] = loop_start_idx;
    }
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
        float m = he_yin_segment_midi(pcm + s_off, s_len, base_sr, &cm);
        if (m >= 0.0f && cm < best_cmndf) {
            best_cmndf = cm;
            best_midi = m;
        }
    }
    return best_midi;
}

int32_t he_get_channel_notes(void *state, float *out_notes, int32_t max_channels, float base_sr, uint32_t mute_mask) {
    (void)state;
    if (!out_notes || max_channels <= 0) return 0;
    int n = HE_SCOPE_CHANS < max_channels ? HE_SCOPE_CHANS : max_channels;
    const uint8_t *ram = g_he_ram;
    uint32_t ram_size = g_he_ram_size;

    for (int ch = 0; ch < n; ++ch) {
        const HeVoiceState *vs = &g_he_voices[ch];
        int32_t vl = vs->v_l < 0 ? -vs->v_l : vs->v_l;
        int32_t vr = vs->v_r < 0 ? -vs->v_r : vs->v_r;
        int32_t vmax = vl > vr ? vl : vr;
        int muted = (ch < 32) && (((mute_mask >> ch) & 1u) != 0);

        if (muted || !vs->active || !ram || ram_size < 32u || vs->pitch == 0 || vmax < 16 || vs->env_lvl < 4) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }

        uint32_t start_off = vs->start_off & (ram_size - 1u);
        uint32_t loop_off = vs->loop_off & (ram_size - 1u);
        uint32_t slot = ((start_off >> 4) * 2654435761u) & 255u;
        HeAdpcmCache *ce = &g_he_adpcm_cache[slot];
        if (!ce->valid || ce->start_off != start_off || ce->ram_size != ram_size) {
            ce->start_off = start_off;
            ce->ram_size = ram_size;
            ce->base_midi = he_calibrate_vag_base_midi(ram, ram_size, start_off, loop_off, base_sr);
            ce->valid = 1;
        }
        if (ce->base_midi < 0.0f) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }

        float midi = ce->base_midi + 12.0f * log2f((float)vs->pitch / 4096.0f);
        if (midi < 12.0f) midi = 12.0f;
        if (midi > 115.0f) midi = 115.0f;
        float vel = ((float)vmax / 32768.0f) * ((float)vs->env_lvl / 32768.0f);
        if (vel < 0.18f) vel = 0.18f;
        if (vel > 1.0f) vel = 1.0f;
        out_notes[ch * 3] = midi;
        out_notes[ch * 3 + 1] = vel;
        out_notes[ch * 3 + 2] = (float)(vs->note_gen + 1u);
    }
    return n;
}
