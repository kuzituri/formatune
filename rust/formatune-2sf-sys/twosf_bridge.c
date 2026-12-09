/*
 * Thin C bridge for vio2sf (Nintendo DS 2SF emulator, GPL-2.0).
 */

#include <stdlib.h>
#include <string.h>
#include "desmume/state.h"

typedef struct {
    NDS_state state;
    uint8_t *rom_copy;
    uint32_t rom_size;
} TwoSfHandle;

void *twosf_create(
    const uint8_t *rom,
    uint32_t rom_size,
    const uint8_t *savestate,
    uint32_t savestate_size,
    int initial_frames,
    int sync_type,
    int arm9_clockdown,
    int arm7_clockdown,
    unsigned long interpolation
) {
    if (!rom || rom_size == 0) return NULL;

    TwoSfHandle *h = (TwoSfHandle *)calloc(1, sizeof(TwoSfHandle));
    if (!h) return NULL;

    h->rom_copy = (uint8_t *)malloc(rom_size + 16);
    if (!h->rom_copy) {
        free(h);
        return NULL;
    }
    memcpy(h->rom_copy, rom, rom_size);
    memset(h->rom_copy + rom_size, 0, 16);
    h->rom_size = rom_size;

    h->state.dwInterpolation = interpolation;
    h->state.dwChannelMute = 0;
    h->state.initial_frames = initial_frames;
    h->state.sync_type = sync_type;
    h->state.arm9_clockdown_level = arm9_clockdown;
    h->state.arm7_clockdown_level = arm7_clockdown;

    if (state_init(&h->state) != 0) {
        free(h->rom_copy);
        free(h);
        return NULL;
    }

    state_setrom(&h->state, h->rom_copy, h->rom_size, 0);

    if (savestate && savestate_size > 0) {
        state_loadstate(&h->state, savestate, savestate_size);
    }

    return h;
}

void twosf_destroy(void *handle) {
    if (!handle) return;
    TwoSfHandle *h = (TwoSfHandle *)handle;
    state_deinit(&h->state);
    free(h->rom_copy);
    free(h);
}

void twosf_set_mute_mask(void *handle, uint32_t mask) {
    if (!handle) return;
    TwoSfHandle *h = (TwoSfHandle *)handle;
    h->state.dwChannelMute = (unsigned long)(mask & 0xFFFFu);
}

void twosf_set_interpolation(void *handle, uint32_t interp) {
    if (!handle) return;
    TwoSfHandle *h = (TwoSfHandle *)handle;
    h->state.dwInterpolation = (unsigned long)(interp > 2 ? 2 : interp);
}

#include <string.h>

#define TWOSF_SCOPE_CHANNELS 16
#define TWOSF_SCOPE_RING 256

#ifdef _MSC_VER
#define TWOSF_TLS __declspec(thread)
#else
#define TWOSF_TLS __thread
#endif

static TWOSF_TLS float g_twosf_scope_ring[TWOSF_SCOPE_CHANNELS][TWOSF_SCOPE_RING];
static TWOSF_TLS uint32_t g_twosf_scope_pos[TWOSF_SCOPE_CHANNELS];
static TWOSF_TLS int g_twosf_scope_active = 0;

void twosf_scope_reset(void) {
    memset(g_twosf_scope_ring, 0, sizeof(g_twosf_scope_ring));
    memset(g_twosf_scope_pos, 0, sizeof(g_twosf_scope_pos));
    g_twosf_scope_active = 0;
}

void twosf_scope_set_active(int active) {
    g_twosf_scope_active = active;
}

void twosf_scope_record(int ch, int32_t sample) {
    if (!g_twosf_scope_active || ch < 0 || ch >= TWOSF_SCOPE_CHANNELS) return;
    float s = (float)sample * (1.0f / 32768.0f);
    if (s > 1.0f) s = 1.0f;
    else if (s < -1.0f) s = -1.0f;
    uint32_t idx = g_twosf_scope_pos[ch]++ & (TWOSF_SCOPE_RING - 1);
    g_twosf_scope_ring[ch][idx] = s;
}

void twosf_scope_silence(int ch, int count) {
    if (!g_twosf_scope_active || ch < 0 || ch >= TWOSF_SCOPE_CHANNELS || count <= 0) return;
    if (count >= TWOSF_SCOPE_RING) {
        memset(g_twosf_scope_ring[ch], 0, sizeof(g_twosf_scope_ring[ch]));
        g_twosf_scope_pos[ch] += (uint32_t)count;
        return;
    }
    for (int i = 0; i < count; i++) {
        uint32_t idx = g_twosf_scope_pos[ch]++ & (TWOSF_SCOPE_RING - 1);
        g_twosf_scope_ring[ch][idx] = 0.0f;
    }
}

void twosf_render(void *handle, int16_t *out, uint32_t stereo_frames) {
    if (!handle || !out || stereo_frames == 0) return;
    TwoSfHandle *h = (TwoSfHandle *)handle;
    state_render(&h->state, out, stereo_frames);
}

void twosf_get_channel_waveforms(void *handle, float *out, uint32_t samples_per_ch) {
    (void)handle;
    if (!out || samples_per_ch == 0) return;
    uint32_t n = samples_per_ch > TWOSF_SCOPE_RING ? TWOSF_SCOPE_RING : samples_per_ch;
    for (int ch = 0; ch < TWOSF_SCOPE_CHANNELS; ch++) {
        uint32_t end_pos = g_twosf_scope_pos[ch];
        uint32_t start_pos = end_pos - n;
        float *dst = out + (size_t)ch * n;
        for (uint32_t i = 0; i < n; i++) {
            dst[i] = g_twosf_scope_ring[ch][(start_pos + i) & (TWOSF_SCOPE_RING - 1)];
        }
    }
}
