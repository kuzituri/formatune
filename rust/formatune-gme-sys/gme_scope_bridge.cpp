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

struct SpcVoiceState {
    int srcn;
    int pitch;
    int env;
    int vol_l;
    int vol_r;
    int is_noise;
    int dir_page;
    uint32_t note_gen;
};

struct BrrPitchCacheEntry {
    int valid;
    uint16_t s_addr;
    uint16_t l_addr;
    float base_midi; // < 0 means unpitched/percussion
};

static SpcVoiceState g_spc_voices[8] = {};
static const uint8_t *g_spc_ram = nullptr;
static BrrPitchCacheEntry g_brr_cache[256] = {};

struct YmVoiceState {
    int fnum;
    int block;
    int active;
    int level_1024;
    uint32_t note_gen;
};
struct SimpleToneState {
    int active;
    float midi;
    float vel;
    int prev_midi;
    int prev_vol;
    uint32_t note_gen;
};

static YmVoiceState g_ym_voices[6] = {};
static SimpleToneState g_sms_psg[3] = {};
static SimpleToneState g_nes_tones[3] = {};
static SimpleToneState g_gb_tones[3] = {};
static SimpleToneState g_vrc6_tones[3] = {};

static inline void update_simple_tone(SimpleToneState &st, bool active, float freq, int vol, int max_vol) {
    if (active && freq >= 27.5f && freq <= 12544.0f && vol > 0) {
        float midi = 69.0f + 12.0f * log2f(freq / 440.0f);
        if (midi < 12.0f) midi = 12.0f;
        if (midi > 115.0f) midi = 115.0f;
        int midi_i = (int)(midi + 0.5f);
        if (!st.active || midi_i != st.prev_midi || vol > st.prev_vol + 2) {
            st.note_gen = (st.note_gen + 1u) & 0xFFFFu;
        }
        float v = (float)vol / (float)(max_vol > 0 ? max_vol : 15);
        if (v < 0.20f) v = 0.20f;
        if (v > 1.0f) v = 1.0f;
        st.active = 1;
        st.midi = midi;
        st.vel = v;
        st.prev_midi = midi_i;
        st.prev_vol = vol;
    } else {
        st.active = 0;
        st.midi = -1.0f;
        st.vel = 0.0f;
        st.prev_midi = -1;
        st.prev_vol = 0;
    }
}

static float calibrate_brr_base_midi(const uint8_t *ram, uint16_t start_addr, uint16_t loop_addr) {
    if (!ram || start_addr == 0 || start_addr >= 0xFFF0) return -1.0f;

    static float pcm[8192];
    int pcm_len = 0;
    int loop_start_idx = -1;
    int addr = (int)start_addr;
    int p1 = 0;
    int p2 = 0;
    int blocks = 0;

    while (pcm_len + 16 <= 8192 && blocks < 512) {
        if (addr < 0 || addr + 9 > 0x10000) break;
        if (addr == (int)loop_addr && loop_start_idx < 0 && blocks > 0) {
            loop_start_idx = pcm_len;
        }
        uint8_t hdr = ram[addr];
        int shift = hdr >> 4;
        int filt = (hdr >> 2) & 3;
        int loop_flag = (hdr >> 1) & 1;
        int end_flag = hdr & 1;

        for (int i = 0; i < 8; ++i) {
            uint8_t byte = ram[addr + 1 + i];
            for (int nib_idx = 0; nib_idx < 2; ++nib_idx) {
                int nib = (nib_idx == 0) ? (byte >> 4) : (byte & 0x0F);
                if (nib >= 8) nib -= 16;
                int s = (shift <= 12) ? ((nib << shift) >> 1) : (nib < 0 ? -2048 : 0);
                if (filt == 1) {
                    s += p1 + ((-p1) >> 4);
                } else if (filt == 2) {
                    s += (p1 << 1) + ((-((p1 << 1) + p1)) >> 5) - p2 + (p2 >> 4);
                } else if (filt == 3) {
                    s += (p1 << 1) + ((-(p1 * 13)) >> 6) - p2 + ((p2 * 3) >> 4);
                }
                if (s > 32767) s = 32767;
                else if (s < -32768) s = -32768;
                int16_t s16 = (int16_t)((uint16_t)(s << 1));
                s = (int)(s16 >> 1);
                p2 = p1;
                p1 = s;
                pcm[pcm_len++] = (float)s / 16384.0f;
            }
        }
        blocks++;
        addr += 9;
        if (end_flag) {
            if (loop_flag && loop_addr < 0xFFF7) {
                if (loop_start_idx < 0) loop_start_idx = pcm_len;
                addr = (int)loop_addr;
            } else {
                break;
            }
        }
    }

    if (pcm_len < 64) return -1.0f;

    // Prefer looped steady-state region; for unlooped samples skip initial attack transient
    int seg_start = 0;
    if (loop_start_idx >= 0 && (pcm_len - loop_start_idx) >= 128) {
        seg_start = loop_start_idx;
    } else if (pcm_len > 512) {
        seg_start = 256;
    }
    int seg_len = pcm_len - seg_start;
    if (seg_len > 2048) seg_len = 2048;
    if (seg_len < 64) return -1.0f;

    const float *seg = pcm + seg_start;
    float mean = 0.0f;
    for (int i = 0; i < seg_len; ++i) mean += seg[i];
    mean /= (float)seg_len;

    float energy = 0.0f;
    for (int i = 0; i < seg_len; ++i) {
        float v = seg[i] - mean;
        energy += v * v;
    }
    if (energy / (float)seg_len < 1e-5f) return -1.0f;

    int max_lag = seg_len / 2;
    if (max_lag > 900) max_lag = 900;
    int w = seg_len - max_lag;
    if (w > 512) w = 512;
    if (w < 32 || max_lag < 8) return -1.0f;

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
        if (cmndf[tau] < 0.16f && cmndf[tau] <= cmndf[tau - 1] && cmndf[tau] <= cmndf[tau + 1]) {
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
        if (min_v > 0.28f) return -1.0f;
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
    float freq = 32000.0f / tau_f;
    return 69.0f + 12.0f * log2f(freq / 440.0f);
}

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
    memset(g_spc_voices, 0, sizeof(g_spc_voices));
    memset(g_brr_cache, 0, sizeof(g_brr_cache));
    g_spc_ram = nullptr;
    memset(g_ym_voices, 0, sizeof(g_ym_voices));
    memset(g_sms_psg, 0, sizeof(g_sms_psg));
    memset(g_nes_tones, 0, sizeof(g_nes_tones));
    memset(g_gb_tones, 0, sizeof(g_gb_tones));
    memset(g_vrc6_tones, 0, sizeof(g_vrc6_tones));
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

void gme_scope_spc_voice(
    int ch, int srcn, int pitch, int env, int vol_l, int vol_r, int is_noise, int is_kon, int dir_page, const uint8_t *ram
) {
    if (ch < 0 || ch >= 8) return;
    if (is_kon) g_spc_voices[ch].note_gen = (g_spc_voices[ch].note_gen + 1u) & 0xFFFFu;
    g_spc_voices[ch].srcn = srcn & 0xFF;
    g_spc_voices[ch].pitch = pitch & 0x3FFF;
    g_spc_voices[ch].env = env;
    g_spc_voices[ch].vol_l = vol_l;
    g_spc_voices[ch].vol_r = vol_r;
    g_spc_voices[ch].is_noise = is_noise;
    g_spc_voices[ch].dir_page = dir_page & 0xFF00;
    g_spc_ram = ram;
}

int gme_scope_spc_get_notes(float *out_notes, int max_channels) {
    if (!out_notes || max_channels <= 0) return 0;
    int n = max_channels < 8 ? max_channels : 8;
    const uint8_t *ram = g_spc_ram;
    for (int ch = 0; ch < n; ++ch) {
        const SpcVoiceState &vs = g_spc_voices[ch];
        int vl = vs.vol_l < 0 ? -vs.vol_l : vs.vol_l;
        int vr = vs.vol_r < 0 ? -vs.vol_r : vs.vol_r;
        int vmax = vl > vr ? vl : vr;
        if (!ram || vs.env <= 24 || vs.pitch <= 0 || vs.is_noise || vmax < 4) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }
        int ent = (vs.dir_page + vs.srcn * 4) & 0xFFFF;
        if (ent + 4 > 0x10000) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }
        uint16_t s_addr = (uint16_t)(ram[ent] | ((uint16_t)ram[ent + 1] << 8));
        uint16_t l_addr = (uint16_t)(ram[ent + 2] | ((uint16_t)ram[ent + 3] << 8));
        BrrPitchCacheEntry &ce = g_brr_cache[vs.srcn];
        if (!ce.valid || ce.s_addr != s_addr || ce.l_addr != l_addr) {
            ce.s_addr = s_addr;
            ce.l_addr = l_addr;
            ce.base_midi = calibrate_brr_base_midi(ram, s_addr, l_addr);
            ce.valid = 1;
        }
        if (ce.base_midi < 0.0f) {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
            continue;
        }
        float midi = ce.base_midi + 12.0f * log2f((float)vs.pitch / 4096.0f);
        if (midi < 12.0f) midi = 12.0f;
        if (midi > 115.0f) midi = 115.0f;
        float env_n = (float)vs.env / 2047.0f;
        float vol_n = (float)vmax / 127.0f;
        float vel = env_n * vol_n;
        if (vel < 0.12f) vel = 0.12f;
        if (vel > 1.0f) vel = 1.0f;
        out_notes[ch * 3] = midi;
        out_notes[ch * 3 + 1] = vel;
        out_notes[ch * 3 + 2] = (float)(vs.note_gen + 1u);
    }
    return n;
}

void gme_scope_ym2612_key_on(int ch) {
    if (ch >= 0 && ch < 6) {
        g_ym_voices[ch].note_gen = (g_ym_voices[ch].note_gen + 1u) & 0xFFFFu;
    }
}

void gme_scope_ym2612_voice(int ch, int fnum, int block, int active, int level_1024) {
    if (ch < 0 || ch >= 6) return;
    g_ym_voices[ch].fnum = fnum;
    g_ym_voices[ch].block = block;
    g_ym_voices[ch].active = active;
    g_ym_voices[ch].level_1024 = level_1024;
}

void gme_scope_sms_psg_state(int p0, int v0, int p1, int v1, int p2, int v2) {
    int ps[3] = { p0, p1, p2 };
    int vs[3] = { v0, v1, v2 };
    for (int i = 0; i < 3; ++i) {
        bool act = (vs[i] > 0 && ps[i] > 128);
        float freq = act ? (3579545.0f / (2.0f * (float)ps[i])) : 0.0f;
        update_simple_tone(g_sms_psg[i], act, freq, vs[i], 64);
    }
}

void gme_scope_nes_state(
    int p1_len, int p1_vol, int p1_per,
    int p2_len, int p2_vol, int p2_per,
    int tri_len, int tri_lin, int tri_per
) {
    bool a1 = (p1_len > 0 && p1_vol > 0 && p1_per >= 8 && p1_per <= 0x7FF);
    float f1 = a1 ? (1789772.727f / (16.0f * (float)(p1_per + 1))) : 0.0f;
    update_simple_tone(g_nes_tones[0], a1, f1, p1_vol, 15);

    bool a2 = (p2_len > 0 && p2_vol > 0 && p2_per >= 8 && p2_per <= 0x7FF);
    float f2 = a2 ? (1789772.727f / (16.0f * (float)(p2_per + 1))) : 0.0f;
    update_simple_tone(g_nes_tones[1], a2, f2, p2_vol, 15);

    bool a3 = (tri_len > 0 && tri_lin > 0 && tri_per >= 2 && tri_per <= 0x7FF);
    float f3 = a3 ? (1789772.727f / (32.0f * (float)(tri_per + 1))) : 0.0f;
    update_simple_tone(g_nes_tones[2], a3, f3, a3 ? 12 : 0, 15);
}

void gme_scope_gb_state(
    int en1, int vol1, int f1,
    int en2, int vol2, int f2,
    int en3, int vcode3, int f3,
    int nr51
) {
    int ens[3] = { en1, en2, en3 };
    int vols[3] = { vol1, vol2, (vcode3 == 1 ? 15 : (vcode3 == 2 ? 8 : (vcode3 == 3 ? 4 : 0))) };
    int fs[3] = { f1, f2, f3 };
    for (int i = 0; i < 3; ++i) {
        bool routed = ((nr51 & (1 << i)) != 0) || ((nr51 & (1 << (i + 4))) != 0);
        bool act = (ens[i] != 0) && routed && (vols[i] > 0) && (fs[i] >= 0 && fs[i] < 2048);
        float freq = act ? ((i < 2 ? 131072.0f : 65536.0f) / (float)(2048 - fs[i])) : 0.0f;
        update_simple_tone(g_gb_tones[i], act, freq, vols[i], 15);
    }
}

int gme_scope_vgm_get_notes(float *out_notes, int max_channels) {
    if (!out_notes || max_channels <= 0) return 0;
    int n = max_channels < 10 ? max_channels : 10;
    // Slots 0..5: YM2612 FM 1..6
    for (int ch = 0; ch < 6 && ch < n; ++ch) {
        const YmVoiceState &v = g_ym_voices[ch];
        if (v.active && v.fnum > 0) {
            float freq = (float)v.fnum * 53267.034f * (float)(1 << (v.block & 7)) / 2097152.0f;
            if (freq >= 27.5f && freq <= 12544.0f) {
                float midi = 69.0f + 12.0f * log2f(freq / 440.0f);
                if (midi < 12.0f) midi = 12.0f;
                if (midi > 115.0f) midi = 115.0f;
                float vel = (float)v.level_1024 / 1024.0f;
                if (vel < 0.18f) vel = 0.18f;
                if (vel > 1.0f) vel = 1.0f;
                out_notes[ch * 3] = midi;
                out_notes[ch * 3 + 1] = vel;
                out_notes[ch * 3 + 2] = (float)(v.note_gen + 1u);
                continue;
            }
        }
        out_notes[ch * 3] = -1.0f;
        out_notes[ch * 3 + 1] = 0.0f;
        out_notes[ch * 3 + 2] = 0.0f;
    }
    // Slot 6: DAC/PCM (unpitched)
    if (6 < n) {
        out_notes[6 * 3] = -1.0f;
        out_notes[6 * 3 + 1] = 0.0f;
        out_notes[6 * 3 + 2] = 0.0f;
    }
    // Slots 7..9: SN76489 PSG Tone 1..3
    for (int i = 0; i < 3 && (7 + i) < n; ++i) {
        int slot = 7 + i;
        if (g_sms_psg[i].active) {
            out_notes[slot * 3] = g_sms_psg[i].midi;
            out_notes[slot * 3 + 1] = g_sms_psg[i].vel;
            out_notes[slot * 3 + 2] = (float)(g_sms_psg[i].note_gen + 1u);
        } else {
            out_notes[slot * 3] = -1.0f;
            out_notes[slot * 3 + 1] = 0.0f;
            out_notes[slot * 3 + 2] = 0.0f;
        }
    }
    return n;
}

int gme_scope_nes_get_notes(float *out_notes, int max_channels) {
    if (!out_notes || max_channels <= 0) return 0;
    int n = max_channels < 3 ? max_channels : 3;
    for (int i = 0; i < n; ++i) {
        if (g_nes_tones[i].active) {
            out_notes[i * 3] = g_nes_tones[i].midi;
            out_notes[i * 3 + 1] = g_nes_tones[i].vel;
            out_notes[i * 3 + 2] = (float)(g_nes_tones[i].note_gen + 1u);
        } else {
            out_notes[i * 3] = -1.0f;
            out_notes[i * 3 + 1] = 0.0f;
            out_notes[i * 3 + 2] = 0.0f;
        }
    }
    return n;
}

int gme_scope_gb_get_notes(float *out_notes, int max_channels) {
    if (!out_notes || max_channels <= 0) return 0;
    int n = max_channels < 3 ? max_channels : 3;
    for (int i = 0; i < n; ++i) {
        if (g_gb_tones[i].active) {
            out_notes[i * 3] = g_gb_tones[i].midi;
            out_notes[i * 3 + 1] = g_gb_tones[i].vel;
            out_notes[i * 3 + 2] = (float)(g_gb_tones[i].note_gen + 1u);
        } else {
            out_notes[i * 3] = -1.0f;
            out_notes[i * 3 + 1] = 0.0f;
            out_notes[i * 3 + 2] = 0.0f;
        }
    }
    return n;
}

void gme_scope_vrc6_state(
    int saw_en, int saw_vol, int saw_per,
    int sq1_en, int sq1_vol, int sq1_per,
    int sq2_en, int sq2_vol, int sq2_per
) {
    // Slot 0: VRC6 Saw Wave (14 steps per cycle)
    bool a0 = (saw_en != 0 && saw_vol > 0 && saw_per > 4 && saw_per <= 0x1000);
    float f0 = a0 ? (1789772.727f / (14.0f * (float)saw_per)) : 0.0f;
    update_simple_tone(g_vrc6_tones[0], a0, f0, saw_vol, 36);

    // Slot 1: VRC6 Square 3 (oscs[0], 16 steps per cycle)
    bool a1 = (sq1_en != 0 && sq1_vol > 0 && sq1_per > 4 && sq1_per <= 0x1000);
    float f1 = a1 ? (1789772.727f / (16.0f * (float)sq1_per)) : 0.0f;
    update_simple_tone(g_vrc6_tones[1], a1, f1, sq1_vol, 15);

    // Slot 2: VRC6 Square 4 (oscs[1], 16 steps per cycle)
    bool a2 = (sq2_en != 0 && sq2_vol > 0 && sq2_per > 4 && sq2_per <= 0x1000);
    float f2 = a2 ? (1789772.727f / (16.0f * (float)sq2_per)) : 0.0f;
    update_simple_tone(g_vrc6_tones[2], a2, f2, sq2_vol, 15);
}

int gme_scope_vrc6_get_notes(float *out_notes, int max_channels) {
    if (!out_notes || max_channels <= 0) return 0;
    int n = max_channels < 3 ? max_channels : 3;
    for (int i = 0; i < n; ++i) {
        if (g_vrc6_tones[i].active) {
            out_notes[i * 3] = g_vrc6_tones[i].midi;
            out_notes[i * 3 + 1] = g_vrc6_tones[i].vel;
            out_notes[i * 3 + 2] = (float)(g_vrc6_tones[i].note_gen + 1u);
        } else {
            out_notes[i * 3] = -1.0f;
            out_notes[i * 3 + 1] = 0.0f;
            out_notes[i * 3 + 2] = 0.0f;
        }
    }
    return n;
}
}
