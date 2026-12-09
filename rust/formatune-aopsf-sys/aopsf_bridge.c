#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "ao.h"
#include "cpuintrf.h"
#include "psx.h"
#include "psx_external.h"
#include "psx_internal.h"
#include "spu/spu.h"

typedef int (*fm_aopsf_readfile_cb)(void *ctx, const char *path, int offset, char *buf, int len);

typedef struct {
    PSX_STATE *psx;
} fm_aopsf_t;

#define AOPSF_SCOPE_CHANS 48
#define AOPSF_SCOPE_RING_CAP 256
#define AOPSF_SCOPE_SAMPLES 64

static float g_aopsf_rings[AOPSF_SCOPE_CHANS][AOPSF_SCOPE_RING_CAP];
static int g_aopsf_wp[AOPSF_SCOPE_CHANS];
static int g_aopsf_core = 0;

static void aopsf_scope_reset(void) {
    memset(g_aopsf_rings, 0, sizeof(g_aopsf_rings));
    memset(g_aopsf_wp, 0, sizeof(g_aopsf_wp));
    g_aopsf_core = 0;
}

void aopsf_scope_set_core(int core) {
    g_aopsf_core = (core != 0) ? 1 : 0;
}

void aopsf_scope_record_chan(int ch, const int32_t *ibuf, int r, int total, int32_t v_l, int32_t v_r) {
    if (ch < 0 || ch >= 24 || total <= 0) return;
    int idx = g_aopsf_core * 24 + ch;
    int wp = g_aopsf_wp[idx];
    float *ring = g_aopsf_rings[idx];
    if (!ibuf || r <= 0) {
        int n = total > AOPSF_SCOPE_RING_CAP ? AOPSF_SCOPE_RING_CAP : total;
        for (int i = 0; i < n; ++i) {
            ring[wp] = 0.0f;
            wp = (wp + 1) & (AOPSF_SCOPE_RING_CAP - 1);
        }
        g_aopsf_wp[idx] = wp;
        return;
    }
    int32_t v_avg = (v_l + v_r) >> 1;
    for (int i = 0; i < r; ++i) {
        int32_t q = (v_avg * ibuf[i]) >> 16;
        float val = (float)q / 12288.0f;
        if (val > 1.0f) val = 1.0f;
        if (val < -1.0f) val = -1.0f;
        ring[wp] = val;
        wp = (wp + 1) & (AOPSF_SCOPE_RING_CAP - 1);
    }
    for (int i = r; i < total; ++i) {
        ring[wp] = 0.0f;
        wp = (wp + 1) & (AOPSF_SCOPE_RING_CAP - 1);
    }
    g_aopsf_wp[idx] = wp;
}

static void copy_cstr(char *dst, size_t dst_cap, const char *src) {
    if (!dst || dst_cap == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    size_t len = strlen(src);
    if (len >= dst_cap) len = dst_cap - 1;
    memcpy(dst, src, len);
    dst[len] = '\0';
}

void *fm_aopsf_open(
    fm_aopsf_readfile_cb read_cb,
    void *read_ctx,
    uint32_t refresh_hz,
    char *err_out,
    size_t err_cap
) {
    if (err_out && err_cap > 0) err_out[0] = '\0';
    if (!read_cb) {
        copy_cstr(err_out, err_cap, "Missing VFS read callback");
        return NULL;
    }

    uint32_t state_size = psx_get_state_size(2);
    if (state_size < sizeof(PSX_STATE)) {
        copy_cstr(err_out, err_cap, "Invalid aopsf PSX_STATE size");
        return NULL;
    }

    PSX_STATE *psx = (PSX_STATE *)calloc(1, state_size);
    if (!psx) {
        copy_cstr(err_out, err_cap, "Out of memory allocating aopsf PSX_STATE");
        return NULL;
    }

    if (refresh_hz == 50 || refresh_hz == 60) {
        psx_set_refresh(psx, refresh_hz);
    }
    psf2_register_readfile(psx, read_cb, read_ctx);

    if (read_cb(read_ctx, "psf2.irx", 0, NULL, 0) < 0) {
        copy_cstr(err_out, err_cap, "Invalid psf2.irx (missing from PSF2 filesystem)");
        free(psx);
        return NULL;
    }

    aopsf_scope_reset();

    if (psf2_start(psx) != AO_SUCCESS) {
        const char *err = psx_get_last_error(psx);
        copy_cstr(err_out, err_cap, (err && err[0]) ? err : "psf2_start failed");
        psf2_stop(psx);
        free(psx);
        return NULL;
    }

    fm_aopsf_t *ctx = (fm_aopsf_t *)calloc(1, sizeof(fm_aopsf_t));
    if (!ctx) {
        psf2_stop(psx);
        free(psx);
        copy_cstr(err_out, err_cap, "Out of memory");
        return NULL;
    }
    ctx->psx = psx;
    return ctx;
}

void fm_aopsf_close(void *h) {
    if (!h) return;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    if (ctx->psx) {
        psf2_stop(ctx->psx);
        free(ctx->psx);
        ctx->psx = NULL;
    }
    free(ctx);
}

int fm_aopsf_render(void *h, int16_t *out_stereo, uint32_t frames) {
    if (!h || !out_stereo || frames == 0) return -1;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    int32_t rc = psf2_gen(ctx->psx, out_stereo, frames);
    return (rc == AO_SUCCESS) ? 0 : -1;
}

int fm_aopsf_restart(void *h) {
    if (!h) return -1;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    return (psf2_command(ctx->psx, COMMAND_RESTART, 0) == AO_SUCCESS) ? 0 : -1;
}

void fm_aopsf_set_reverb(void *h, int enabled) {
    if (!h) return;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    PSX_STATE *psx = ctx->psx;
    if (psx && psx->offset_to_spu > 0) {
        spu_enable_reverb(SPUSTATE, enabled ? 1 : 0);
    }
}

int fm_aopsf_get_channel_waveforms(void *h, float *out, int max_channels, int samples_per_ch) {
    (void)h;
    if (!out || max_channels <= 0 || samples_per_ch <= 0) return 0;
    int ch_count = AOPSF_SCOPE_CHANS < max_channels ? AOPSF_SCOPE_CHANS : max_channels;
    int copy_n = samples_per_ch < AOPSF_SCOPE_SAMPLES ? samples_per_ch : AOPSF_SCOPE_SAMPLES;
    float linear[AOPSF_SCOPE_RING_CAP];

    for (int ch = 0; ch < ch_count; ++ch) {
        float *row = out + (size_t)ch * (size_t)samples_per_ch;
        int wp = g_aopsf_wp[ch];
        for (int i = 0; i < AOPSF_SCOPE_RING_CAP; ++i) {
            linear[i] = g_aopsf_rings[ch][(wp + i) & (AOPSF_SCOPE_RING_CAP - 1)];
        }
        int stride = AOPSF_SCOPE_RING_CAP / (copy_n * 2);
        if (stride < 1) stride = 1;
        if (stride > 3) stride = 3;
        int window = copy_n * stride;
        int search_end = AOPSF_SCOPE_RING_CAP - window;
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
            if (idx >= AOPSF_SCOPE_RING_CAP) idx = AOPSF_SCOPE_RING_CAP - 1;
            row[i] = linear[idx];
        }
        if (samples_per_ch > copy_n) {
            memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
        }
    }
    return ch_count;
}
