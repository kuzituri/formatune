#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "xmp.h"

typedef struct {
    char name[XMP_NAME_SIZE];
    char type[XMP_NAME_SIZE];
    int channels;
    int num_sequences;
    int total_time_ms;
    int bpm;
    int speed;
    int patterns;
} xmp_summary_t;

int xmp_bridge_get_summary(xmp_context ctx, int seq_index, xmp_summary_t *out) {
    if (!ctx || !out) return -1;
    memset(out, 0, sizeof(*out));
    struct xmp_module_info mi;
    xmp_get_module_info(ctx, &mi);
    if (!mi.mod) return -1;

    strncpy(out->name, mi.mod->name, XMP_NAME_SIZE - 1);
    strncpy(out->type, mi.mod->type, XMP_NAME_SIZE - 1);
    out->channels = mi.mod->chn;
    out->num_sequences = mi.num_sequences > 0 ? mi.num_sequences : 1;
    out->bpm = mi.mod->bpm;
    out->speed = mi.mod->spd;
    out->patterns = mi.mod->pat;
    if (mi.seq_data && seq_index >= 0 && seq_index < mi.num_sequences) {
        out->total_time_ms = mi.seq_data[seq_index].duration;
    } else {
        struct xmp_frame_info fi;
        xmp_get_frame_info(ctx, &fi);
        out->total_time_ms = fi.total_time;
    }
    return 0;
}

int xmp_bridge_get_seq_entry(xmp_context ctx, int seq_index) {
    if (!ctx) return 0;
    struct xmp_module_info mi;
    xmp_get_module_info(ctx, &mi);
    if (mi.seq_data && seq_index >= 0 && seq_index < mi.num_sequences) {
        return mi.seq_data[seq_index].entry_point;
    }
    return 0;
}

int xmp_bridge_get_channel_waveforms(xmp_context ctx, float *out, int max_channels, int samples_per_ch) {
    if (!ctx || !out || max_channels <= 0 || samples_per_ch <= 0) return 0;
    struct xmp_module_info mi;
    struct xmp_frame_info fi;
    memset(&mi, 0, sizeof(mi));
    memset(&fi, 0, sizeof(fi));
    xmp_get_module_info(ctx, &mi);
    xmp_get_frame_info(ctx, &fi);
    if (!mi.mod || !mi.mod->xxs) return 0;

    int ch_count = mi.mod->chn;
    if (ch_count < 0) ch_count = 0;
    if (ch_count > max_channels) ch_count = max_channels;
    if (ch_count > XMP_MAX_CHANNELS) ch_count = XMP_MAX_CHANNELS;

    for (int ch = 0; ch < ch_count; ++ch) {
        float *row = out + (size_t)ch * (size_t)samples_per_ch;
        const struct xmp_channel_info *ci = &fi.channel_info[ch];
        if (ci->volume == 0 || ci->period == 0 || ci->sample >= (unsigned int)mi.mod->smp) {
            memset(row, 0, (size_t)samples_per_ch * sizeof(float));
            continue;
        }
        const struct xmp_sample *smp = &mi.mod->xxs[ci->sample];
        if (!smp->data || smp->len <= 0) {
            memset(row, 0, (size_t)samples_per_ch * sizeof(float));
            continue;
        }

        double period = (double)ci->period / 4096.0;
        if (period < 1.0) period = 1.0;
        double step = ((3546895.0 / period) / 44100.0) * 2.0;
        if (step < 0.25) step = 0.25;
        if (step > 8.0) step = 8.0;

        float vol_scale = ((float)ci->volume / 64.0f) * 1.3f;
        if (vol_scale > 1.3f) vol_scale = 1.3f;

        int is_16bit = (smp->flg & XMP_SAMPLE_16BIT) != 0;
        int has_loop = (smp->flg & XMP_SAMPLE_LOOP) != 0 && smp->lpe > smp->lps && smp->lpe <= smp->len;
        double pos = (double)ci->position;
        if (pos >= (double)smp->len) {
            if (has_loop) {
                int loop_len = smp->lpe - smp->lps;
                pos = (double)smp->lps + fmod(pos - (double)smp->lps, (double)loop_len);
            } else {
                memset(row, 0, (size_t)samples_per_ch * sizeof(float));
                continue;
            }
        }

        for (int i = 0; i < samples_per_ch; ++i) {
            int idx = (int)pos;
            if (idx >= smp->len) {
                if (has_loop) {
                    int loop_len = smp->lpe - smp->lps;
                    idx = smp->lps + ((idx - smp->lps) % loop_len);
                } else {
                    row[i] = 0.0f;
                    continue;
                }
            }
            if (idx < 0) idx = 0;
            float norm = 0.0f;
            if (is_16bit) {
                const int16_t *p16 = (const int16_t *)smp->data;
                norm = (float)p16[idx] / 32768.0f;
            } else {
                const int8_t *p8 = (const int8_t *)smp->data;
                norm = (float)p8[idx] / 128.0f;
            }
            float val = norm * vol_scale;
            if (val > 1.0f) val = 1.0f;
            if (val < -1.0f) val = -1.0f;
            row[i] = val;
            pos += step;
        }
    }
    return ch_count;
}

static uint32_t g_xmp_note_gen[XMP_MAX_CHANNELS] = {0};
static int g_xmp_last_pos = -1;
static int g_xmp_last_row = -1;

int xmp_bridge_get_channel_notes(xmp_context ctx, float *out, int max_channels) {
    if (!ctx || !out || max_channels <= 0) return 0;
    struct xmp_module_info mi;
    struct xmp_frame_info fi;
    memset(&mi, 0, sizeof(mi));
    memset(&fi, 0, sizeof(fi));
    xmp_get_module_info(ctx, &mi);
    xmp_get_frame_info(ctx, &fi);
    if (!mi.mod) return 0;

    int ch_count = mi.mod->chn;
    if (ch_count < 0) ch_count = 0;
    if (ch_count > max_channels) ch_count = max_channels;
    if (ch_count > XMP_MAX_CHANNELS) ch_count = XMP_MAX_CHANNELS;

    int row_changed = (fi.pos != g_xmp_last_pos || fi.row != g_xmp_last_row);
    g_xmp_last_pos = fi.pos;
    g_xmp_last_row = fi.row;

    for (int ch = 0; ch < ch_count; ++ch) {
        const struct xmp_channel_info *ci = &fi.channel_info[ch];
        if (row_changed && ci->event.note > 0 && ci->event.note <= 128) {
            g_xmp_note_gen[ch] = (g_xmp_note_gen[ch] + 1u) & 0xFFFFu;
        }
        if (ci->volume == 0 || ci->period == 0) {
            out[ch * 3] = -1.0f;
            out[ch * 3 + 1] = 0.0f;
            out[ch * 3 + 2] = 0.0f;
        } else {
            float midi = (float)((int)ci->note + 12);
            if (midi < 12.0f) midi = 12.0f;
            if (midi > 115.0f) midi = 115.0f;
            float vel = (float)ci->volume / 64.0f;
            if (vel > 1.0f) vel = 1.0f;
            if (vel < 0.1f) vel = 0.1f;
            out[ch * 3] = midi;
            out[ch * 3 + 1] = vel;
            out[ch * 3 + 2] = (float)(g_xmp_note_gen[ch] + 1u);
        }
    }
    return ch_count;
}
