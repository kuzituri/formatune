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

void twosf_render(void *handle, int16_t *out, uint32_t stereo_frames) {
    if (!handle || !out || stereo_frames == 0) return;
    TwoSfHandle *h = (TwoSfHandle *)handle;
    state_render(&h->state, out, stereo_frames);
}
