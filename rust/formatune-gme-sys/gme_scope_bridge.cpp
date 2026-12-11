#include <math.h>
#include <stdint.h>
#include <string.h>

namespace {

static const int RING_CAP = 1024;
static const int SCOPE_SAMPLES = 64;
static const int MAX_CHANS = 8;

struct RingBuf {
    float buf[RING_CAP];
    int write_pos;
};

static RingBuf g_spc_rings[8] = {};
static RingBuf g_ym_rings[6] = {};
static int g_ym_cur_ch = 0;

static RingBuf g_pcm_ring = {};

// PSG 4 oscillators (0..3) using cycle-bucketed frame buffers + combined (ch 7)
static float g_psg_raw[4][SCOPE_SAMPLES] = {};
static int g_psg_last_bin[4] = {};
static float g_psg_last_amp[4] = {};
static int g_psg_cur_osc = 0;
static int g_psg_frame_start = 0;
static int g_psg_frame_end = 1;
static float g_psg_latest[4][SCOPE_SAMPLES] = {};
static float g_psg_combined[SCOPE_SAMPLES] = {};

static inline void ring_push(RingBuf &r, float val) {
    if (val > 1.0f) val = 1.0f;
    if (val < -1.0f) val = -1.0f;
    r.buf[r.write_pos] = val;
    r.write_pos = (r.write_pos + 1) & (RING_CAP - 1);
}

static void extract_triggered_from_ring(const RingBuf &r, float *dst, int out_len) {
    if (out_len <= 0) return;
    float linear[RING_CAP];
    int start = r.write_pos;
    for (int i = 0; i < RING_CAP; ++i) {
        linear[i] = r.buf[(start + i) & (RING_CAP - 1)];
    }

    int stride = RING_CAP / (out_len * 2);
    if (stride < 1) stride = 1;
    if (stride > 4) stride = 4;
    int window = out_len * stride;
    int search_end = RING_CAP - window;
    if (search_end < 0) search_end = 0;
    float trigger_pos = (float)search_end;

    if (search_end > 1) {
        int search_start = search_end > 512 ? (search_end - 512) : 1;
        if (search_start < 1) search_start = 1;
        float mean = 0.0f;
        int span_len = (search_end - (search_start - 1)) + 1;
        for (int i = search_start - 1; i <= search_end; ++i) {
            mean += linear[i];
        }
        mean /= (float)span_len;
        for (int i = search_end; i >= search_start; --i) {
            float prev = linear[i - 1];
            float curr = linear[i];
            if (prev <= mean && curr > mean) {
                float denom = curr - prev;
                float frac = (denom > 1e-6f) ? ((mean - prev) / denom) : 0.0f;
                if (frac < 0.0f) frac = 0.0f;
                if (frac > 1.0f) frac = 1.0f;
                trigger_pos = (float)(i - 1) + frac;
                break;
            }
        }
    }

    int last_idx = RING_CAP - 1;
    for (int i = 0; i < out_len; ++i) {
        float pos = trigger_pos + (float)i * (float)stride;
        int idx = (int)floorf(pos);
        if (idx < 0) idx = 0;
        if (idx > last_idx) idx = last_idx;
        int next = idx + 1;
        if (next > last_idx) next = last_idx;
        float t = pos - (float)idx;
        if (t < 0.0f) t = 0.0f;
        if (t > 1.0f) t = 1.0f;
        float v = linear[idx] + (linear[next] - linear[idx]) * t;
        if (v > 1.0f) v = 1.0f;
        if (v < -1.0f) v = -1.0f;
        dst[i] = v;
    }
}

static inline int psg_time_to_bin(int time, int total) {
    if (total <= 0) return 0;
    int bin = (int)(((int64_t)time * SCOPE_SAMPLES) / (int64_t)total);
    if (bin < 0) bin = 0;
    if (bin >= SCOPE_SAMPLES) bin = SCOPE_SAMPLES - 1;
    return bin;
}

} // namespace

extern "C" {

void gme_scope_reset(void) {
    memset(g_spc_rings, 0, sizeof(g_spc_rings));
    memset(g_ym_rings, 0, sizeof(g_ym_rings));
    g_ym_cur_ch = 0;
    memset(&g_pcm_ring, 0, sizeof(g_pcm_ring));
    memset(g_psg_raw, 0, sizeof(g_psg_raw));
    memset(g_psg_last_bin, 0, sizeof(g_psg_last_bin));
    memset(g_psg_last_amp, 0, sizeof(g_psg_last_amp));
    g_psg_cur_osc = 0;
    g_psg_frame_start = 0;
    g_psg_frame_end = 1;
    memset(g_psg_latest, 0, sizeof(g_psg_latest));
    memset(g_psg_combined, 0, sizeof(g_psg_combined));
}

void gme_scope_spc_record(int ch, int sample) {
    if (ch < 0 || ch >= 8) return;
    // spc v->volume is +-128, output is +-16384 -> (output * (vl+vr)) >> 8 is roughly +-16384
    ring_push(g_spc_rings[ch], (float)sample / 16384.0f);
}

void gme_scope_ym2612_set_ch(int ch) {
    if (ch >= 0 && ch < 6) {
        g_ym_cur_ch = ch;
    }
}

void gme_scope_ym2612_record(int sample) {
    if (g_ym_cur_ch < 0 || g_ym_cur_ch >= 6) return;
    ring_push(g_ym_rings[g_ym_cur_ch], (float)sample / 12288.0f);
}

void gme_scope_ym2612_silence_ch(int ch, int count) {
    int target = (ch < 0) ? g_ym_cur_ch : ch;
    if (target < 0 || target >= 6 || count <= 0) return;
    int n = count > RING_CAP ? RING_CAP : count;
    for (int i = 0; i < n; ++i) {
        ring_push(g_ym_rings[target], 0.0f);
    }
}

void gme_scope_pcm_record(int amp) {
    if (amp < 0) {
        ring_push(g_pcm_ring, 0.0f);
    } else {
        ring_push(g_pcm_ring, ((float)(amp - 128)) / 128.0f);
    }
}

void gme_scope_psg_set_osc(int osc, int start_time, int end_time) {
    if (osc < 0 || osc >= 4) return;
    g_psg_cur_osc = osc;
    g_psg_frame_start = start_time;
    g_psg_frame_end = end_time > 0 ? end_time : 1;
}

void gme_scope_psg_init_amp(int time, int amp) {
    int osc = g_psg_cur_osc;
    if (osc < 0 || osc >= 4) return;
    int bin = psg_time_to_bin(time, g_psg_frame_end);
    int prev = g_psg_last_bin[osc];
    float pamp = g_psg_last_amp[osc];
    for (int b = prev; b < bin; ++b) {
        g_psg_raw[osc][b] = pamp;
    }
    float cur = (float)amp / 64.0f;
    g_psg_raw[osc][bin] = cur;
    g_psg_last_bin[osc] = bin;
    g_psg_last_amp[osc] = cur;
}

void gme_scope_psg_step(int time, int amp) {
    int osc = g_psg_cur_osc;
    if (osc < 0 || osc >= 4) return;
    int bin = psg_time_to_bin(time, g_psg_frame_end);
    int prev = g_psg_last_bin[osc];
    float pamp = g_psg_last_amp[osc];
    for (int b = prev; b < bin; ++b) {
        g_psg_raw[osc][b] = pamp;
    }
    float cur = (float)amp / 64.0f;
    g_psg_raw[osc][bin] = cur;
    g_psg_last_bin[osc] = bin;
    g_psg_last_amp[osc] = cur;
}

void gme_scope_psg_fill(int amp, int time, int end_time) {
    int osc = g_psg_cur_osc;
    if (osc < 0 || osc >= 4) return;
    int b0 = psg_time_to_bin(time, end_time > 0 ? end_time : g_psg_frame_end);
    int b1 = SCOPE_SAMPLES;
    float cur = (float)amp / 64.0f;
    for (int b = b0; b < b1; ++b) {
        g_psg_raw[osc][b] = cur;
    }
    g_psg_last_bin[osc] = b1 - 1;
    g_psg_last_amp[osc] = cur;
}

void gme_scope_psg_end_frame(int end_time) {
    (void)end_time;
    memset(g_psg_combined, 0, sizeof(g_psg_combined));
    for (int osc = 0; osc < 4; ++osc) {
        int prev = g_psg_last_bin[osc];
        float pamp = g_psg_last_amp[osc];
        for (int b = prev; b < SCOPE_SAMPLES; ++b) {
            g_psg_raw[osc][b] = pamp;
        }
        float min_v = g_psg_raw[osc][0];
        float max_v = min_v;
        for (int b = 1; b < SCOPE_SAMPLES; ++b) {
            if (g_psg_raw[osc][b] < min_v) min_v = g_psg_raw[osc][b];
            if (g_psg_raw[osc][b] > max_v) max_v = g_psg_raw[osc][b];
        }
        if (max_v - min_v < 0.002f) {
            memset(g_psg_latest[osc], 0, sizeof(g_psg_latest[osc]));
        } else {
            for (int b = 0; b < SCOPE_SAMPLES; ++b) {
                float v = g_psg_raw[osc][b] * 1.4f;
                if (v > 1.0f) v = 1.0f;
                if (v < -1.0f) v = -1.0f;
                g_psg_latest[osc][b] = v;
                g_psg_combined[b] += v * 0.45f;
            }
        }
        g_psg_last_bin[osc] = 0;
    }
    for (int b = 0; b < SCOPE_SAMPLES; ++b) {
        if (g_psg_combined[b] > 1.0f) g_psg_combined[b] = 1.0f;
        if (g_psg_combined[b] < -1.0f) g_psg_combined[b] = -1.0f;
    }
}

int gme_scope_get_waveforms(int mode, float *out, int max_channels, int samples_per_ch) {
    if (!out || max_channels <= 0 || samples_per_ch <= 0) return 0;
    int copy_n = samples_per_ch < SCOPE_SAMPLES ? samples_per_ch : SCOPE_SAMPLES;

    if (mode == 1) {
        // SPC / SP2 (8 voices)
        int n = max_channels < 8 ? max_channels : 8;
        for (int ch = 0; ch < n; ++ch) {
            float *row = out + (size_t)ch * (size_t)samples_per_ch;
            extract_triggered_from_ring(g_spc_rings[ch], row, copy_n);
            if (samples_per_ch > copy_n) {
                memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
            }
        }
        return n;
    } else if (mode == 2) {
        // VGM / GYM FM + PCM + PSG (8 voices)
        int n = max_channels < 8 ? max_channels : 8;
        for (int ch = 0; ch < n; ++ch) {
            float *row = out + (size_t)ch * (size_t)samples_per_ch;
            if (ch < 6) {
                extract_triggered_from_ring(g_ym_rings[ch], row, copy_n);
            } else if (ch == 6) {
                extract_triggered_from_ring(g_pcm_ring, row, copy_n);
            } else {
                memcpy(row, g_psg_combined, (size_t)copy_n * sizeof(float));
            }
            if (samples_per_ch > copy_n) {
                memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
            }
        }
        return n;
    } else if (mode == 3) {
        // VGM pure SMS PSG (4 voices)
        int n = max_channels < 4 ? max_channels : 4;
        for (int ch = 0; ch < n; ++ch) {
            float *row = out + (size_t)ch * (size_t)samples_per_ch;
            memcpy(row, g_psg_latest[ch], (size_t)copy_n * sizeof(float));
            if (samples_per_ch > copy_n) {
                memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
            }
        }
        return n;
    }
    return 0;
}


int gme_scope_get_ring(int mode, int ch, float *out, int out_len) {
    if (!out || out_len <= 0 || ch < 0) return 0;
    const RingBuf *src = nullptr;
    int native_sr = 0;
    if (mode == 1 && ch < 8) {
        src = &g_spc_rings[ch];
        native_sr = 32000;
    } else if (mode == 2) {
        if (ch < 6) {
            src = &g_ym_rings[ch];
            native_sr = 44100;
        } else if (ch == 6) {
            src = &g_pcm_ring;
            native_sr = 44100;
        }
    }
    if (!src) return 0;
    int n = out_len < RING_CAP ? out_len : RING_CAP;
    int start = (src->write_pos - n) & (RING_CAP - 1);
    for (int i = 0; i < n; ++i) {
        out[i] = src->buf[(start + i) & (RING_CAP - 1)];
    }
    return native_sr;
}
} // extern "C"