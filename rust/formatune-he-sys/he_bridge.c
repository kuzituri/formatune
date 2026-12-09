#include <stdlib.h>
#include <stdint.h>
#include <string.h>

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

static void he_scope_reset(void) {
    memset(g_he_rings, 0, sizeof(g_he_rings));
    memset(g_he_wp, 0, sizeof(g_he_wp));
    g_he_core = 0;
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
