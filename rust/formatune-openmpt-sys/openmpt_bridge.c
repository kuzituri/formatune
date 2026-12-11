#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "libopenmpt/libopenmpt.h"
#include "libopenmpt/libopenmpt_ext.h"

typedef struct {
    openmpt_module_ext *mod_ext;
    openmpt_module *mod;
    openmpt_module_ext_interface_interactive interactive;
    int has_interactive;
} fm_openmpt_t;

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

void *fm_openmpt_open(const uint8_t *data, size_t size, char *err_out, size_t err_cap) {
    if (err_out && err_cap > 0) err_out[0] = '\0';
    if (!data || size < 16) {
        copy_cstr(err_out, err_cap, "Data too small for OpenMPT module");
        return NULL;
    }

    fm_openmpt_t *ctx = (fm_openmpt_t *)calloc(1, sizeof(fm_openmpt_t));
    if (!ctx) {
        copy_cstr(err_out, err_cap, "Out of memory");
        return NULL;
    }

    int err_code = 0;
    const char *err_msg = NULL;
    ctx->mod_ext = openmpt_module_ext_create_from_memory(
        data,
        size,
        NULL,
        NULL,
        NULL,
        NULL,
        &err_code,
        &err_msg,
        NULL
    );

    if (err_msg) {
        copy_cstr(err_out, err_cap, err_msg);
        openmpt_free_string(err_msg);
    }

    if (!ctx->mod_ext) {
        if (err_out && err_cap > 0 && err_out[0] == '\0') {
            copy_cstr(err_out, err_cap, "openmpt_module_ext_create_from_memory failed");
        }
        free(ctx);
        return NULL;
    }

    ctx->mod = openmpt_module_ext_get_module(ctx->mod_ext);
    if (!ctx->mod) {
        openmpt_module_ext_destroy(ctx->mod_ext);
        free(ctx);
        copy_cstr(err_out, err_cap, "openmpt_module_ext_get_module returned NULL");
        return NULL;
    }

    openmpt_module_set_repeat_count(ctx->mod, -1);
    ctx->has_interactive = openmpt_module_ext_get_interface(
        ctx->mod_ext,
        LIBOPENMPT_EXT_C_INTERFACE_INTERACTIVE,
        &ctx->interactive,
        sizeof(ctx->interactive)
    );

    return ctx;
}

void fm_openmpt_close(void *h) {
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    if (ctx->mod_ext) {
        openmpt_module_ext_destroy(ctx->mod_ext);
    }
    free(ctx);
}

int32_t fm_openmpt_num_subsongs(void *h) {
    if (!h) return 1;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    int32_t n = openmpt_module_get_num_subsongs(ctx->mod);
    return n > 0 ? n : 1;
}

int32_t fm_openmpt_select_subsong(void *h, int32_t index) {
    if (!h) return 0;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    return openmpt_module_select_subsong(ctx->mod, index);
}

void fm_openmpt_subsong_name(void *h, int32_t index, char *out, size_t cap) {
    if (!out || cap == 0) return;
    out[0] = '\0';
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    const char *s = openmpt_module_get_subsong_name(ctx->mod, index);
    if (s) {
        copy_cstr(out, cap, s);
        openmpt_free_string(s);
    }
}

void fm_openmpt_metadata(void *h, const char *key, char *out, size_t cap) {
    if (!out || cap == 0) return;
    out[0] = '\0';
    if (!h || !key) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    const char *s = openmpt_module_get_metadata(ctx->mod, key);
    if (s) {
        copy_cstr(out, cap, s);
        openmpt_free_string(s);
    }
}

uint64_t fm_openmpt_duration_ms(void *h) {
    if (!h) return 0;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    double secs = openmpt_module_get_duration_seconds(ctx->mod);
    if (!isfinite(secs) || secs <= 0.0) return 0;
    double ms = secs * 1000.0;
    if (ms > (double)UINT64_MAX) return 0;
    return (uint64_t)ms;
}

int32_t fm_openmpt_num_channels(void *h) {
    if (!h) return 0;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    int32_t n = openmpt_module_get_num_channels(ctx->mod);
    return n > 0 ? n : 0;
}

void fm_openmpt_channel_name(void *h, int32_t ch, char *out, size_t cap) {
    if (!out || cap == 0) return;
    out[0] = '\0';
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    const char *s = openmpt_module_get_channel_name(ctx->mod, ch);
    if (s) {
        copy_cstr(out, cap, s);
        openmpt_free_string(s);
    }
}

void fm_openmpt_set_mute_mask(void *h, uint32_t mask) {
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    if (!ctx->has_interactive || !ctx->interactive.set_channel_mute_status) return;
    int32_t n = openmpt_module_get_num_channels(ctx->mod);
    for (int32_t i = 0; i < n; ++i) {
        int mute = (i < 32) ? (((mask >> (uint32_t)i) & 1u) != 0) : 0;
        ctx->interactive.set_channel_mute_status(ctx->mod_ext, i, mute);
    }
}

void fm_openmpt_set_tempo(void *h, double factor) {
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    if (!ctx->has_interactive || !ctx->interactive.set_tempo_factor) return;
    if (!isfinite(factor) || factor <= 0.0) return;
    if (factor < 0.1) factor = 0.1;
    if (factor > 4.0) factor = 4.0;
    ctx->interactive.set_tempo_factor(ctx->mod_ext, factor);
}

void fm_openmpt_set_stereo_separation(void *h, int32_t percent) {
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    if (percent < 0) percent = 0;
    if (percent > 200) percent = 200;
    openmpt_module_set_render_param(
        ctx->mod,
        OPENMPT_MODULE_RENDER_STEREOSEPARATION_PERCENT,
        percent
    );
}

void fm_openmpt_set_interp(void *h, int32_t taps) {
    if (!h) return;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    openmpt_module_set_render_param(
        ctx->mod,
        OPENMPT_MODULE_RENDER_INTERPOLATIONFILTER_LENGTH,
        taps
    );
}

int32_t fm_openmpt_seek_ms(void *h, uint64_t ms) {
    if (!h) return -1;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    openmpt_module_set_position_seconds(ctx->mod, (double)ms / 1000.0);
    return 0;
}

size_t fm_openmpt_render_i16(void *h, int32_t sample_rate, int16_t *out_stereo, size_t frames) {
    if (!h || !out_stereo || frames == 0) return 0;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    return openmpt_module_read_interleaved_stereo(ctx->mod, sample_rate, frames, out_stereo);
}

int32_t fm_openmpt_get_channel_vu(void *h, float *out_vu, int32_t max_channels) {
    if (!h || !out_vu || max_channels <= 0) return 0;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    int32_t n = openmpt_module_get_num_channels(ctx->mod);
    if (n > max_channels) n = max_channels;
    for (int32_t ch = 0; ch < n; ++ch) {
        out_vu[ch] = openmpt_module_get_current_channel_vu_mono(ctx->mod, ch);
    }
    return n;
}

static uint32_t g_ompt_note_gen[64] = {0};
static int32_t g_ompt_last_pat = -1;
static int32_t g_ompt_last_row = -1;

int32_t fm_openmpt_get_channel_notes(void *h, float *out_notes, int32_t max_channels) {
    if (!h || !out_notes || max_channels <= 0) return 0;
    fm_openmpt_t *ctx = (fm_openmpt_t *)h;
    int32_t n = openmpt_module_get_num_channels(ctx->mod);
    if (n > max_channels) n = max_channels;
    if (n > 64) n = 64;
    int32_t pat = openmpt_module_get_current_pattern(ctx->mod);
    int32_t row = openmpt_module_get_current_row(ctx->mod);
    int row_changed = (pat != g_ompt_last_pat || row != g_ompt_last_row);
    g_ompt_last_pat = pat;
    g_ompt_last_row = row;
    for (int32_t ch = 0; ch < n; ++ch) {
        float vu = openmpt_module_get_current_channel_vu_mono(ctx->mod, ch);
        uint8_t cmd_note = 0;
        if (pat >= 0 && row >= 0) {
            cmd_note = openmpt_module_get_pattern_row_channel_command(
                ctx->mod, pat, row, ch, OPENMPT_MODULE_COMMAND_NOTE
            );
        }
        if (cmd_note >= 1 && cmd_note <= 120) {
            if (row_changed) g_ompt_note_gen[ch] = (g_ompt_note_gen[ch] + 1u) & 0xFFFFu;
            float midi = (float)(cmd_note + 11);
            if (midi < 12.0f) midi = 12.0f;
            if (midi > 115.0f) midi = 115.0f;
            out_notes[ch * 3] = midi;
            out_notes[ch * 3 + 1] = vu > 0.05f ? (vu > 1.0f ? 1.0f : vu) : 0.75f;
            out_notes[ch * 3 + 2] = (float)(g_ompt_note_gen[ch] + 1u);
        } else if (cmd_note >= 254) {
            out_notes[ch * 3] = -2.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
        } else {
            out_notes[ch * 3] = 0.0f;
            out_notes[ch * 3 + 1] = vu > 1.0f ? 1.0f : (vu < 0.0f ? 0.0f : vu);
            out_notes[ch * 3 + 2] = (float)(g_ompt_note_gen[ch] + 1u);
        }
    }
    return n;
}
