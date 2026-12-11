#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <algorithm>
#include <vector>
#include <deque>

#include "gba/GBA.h"
#include "gba/Sound.h"

namespace {

struct RingSoundOut : public GBASoundOut {
    std::deque<int16_t> samples;

    void write(const void *buf, unsigned long bytes) override {
        if (!buf || bytes == 0) return;
        const int16_t *p = reinterpret_cast<const int16_t *>(buf);
        size_t count = bytes / sizeof(int16_t);
        samples.insert(samples.end(), p, p + count);
    }
};

struct GsfContext {
    GBASystem gba;
    RingSoundOut out;
    uint32_t sample_rate;
    int32_t mp2k_info_loc = -1; // >=0: IWRAM offset, <= -2: -(EWRAM offset + 2)
    uint32_t mp2k_note_gen[12]{};
    uint8_t mp2k_prev_status[12]{};
    uint8_t mp2k_prev_key[12]{};
    bool mp2k_prev_active[12]{};
    uint32_t mp2k_prev_wav[12]{};
    uint32_t psg_note_gen[3]{};
    int psg_prev_midi[3]{-1, -1, -1};
    int psg_prev_vol[3]{0, 0, 0};
};

constexpr int GSF_SCOPE_CHANNELS = 6;
constexpr uint32_t GSF_SCOPE_RING = 1024;

struct GsfScopeEvent {
    int32_t time;
    float amp;
};

struct GsfScopeState {
    float ring[GSF_SCOPE_CHANNELS][GSF_SCOPE_RING]{};
    uint32_t pos[GSF_SCOPE_CHANNELS]{};
    float cur_amp[GSF_SCOPE_CHANNELS]{};
    double frac_ticks = 0.0;
    double sample_rate = 44100.0;
    int cur_gb_osc = -1;
    bool active = false;
    std::vector<GsfScopeEvent> events[GSF_SCOPE_CHANNELS];
    int psg_en[3]{};
    int psg_vol[3]{};
    int psg_freq_reg[3]{};
    int psg_nr51 = 0;

    void reset(uint32_t sr) {
        memset(ring, 0, sizeof(ring));
        memset(pos, 0, sizeof(pos));
        memset(cur_amp, 0, sizeof(cur_amp));
        frac_ticks = 0.0;
        sample_rate = sr > 0 ? (double)sr : 44100.0;
        cur_gb_osc = -1;
        active = false;
        for (int ch = 0; ch < GSF_SCOPE_CHANNELS; ++ch) {
            events[ch].clear();
        }
    }
};

static thread_local GsfScopeState g_gsf_scope;

} // namespace

extern "C" {

void gsf_scope_set_gb_osc(int osc) {
    g_gsf_scope.cur_gb_osc = osc;
}

void gsf_scope_gb_record(int32_t time, int new_amp) {
    int osc = g_gsf_scope.cur_gb_osc;
    if (!g_gsf_scope.active || osc < 0 || osc >= 4) return;
    auto &ev = g_gsf_scope.events[osc];
    if (ev.size() < 4096) {
        ev.push_back({time, (float)new_amp * (1.0f / 16.0f)});
    }
}

void gsf_scope_pcm_record(int ch, int32_t time, int amp) {
    if (!g_gsf_scope.active || ch < 4 || ch >= GSF_SCOPE_CHANNELS) return;
    auto &ev = g_gsf_scope.events[ch];
    if (ev.size() < 4096) {
        ev.push_back({time, (float)amp * (1.0f / 128.0f)});
    }
}

void gsf_scope_record_psg_state(int en1, int vol1, int freq1, int en2, int vol2, int freq2, int en3, int vol3, int freq3, int nr51) {
    g_gsf_scope.psg_en[0] = en1; g_gsf_scope.psg_vol[0] = vol1; g_gsf_scope.psg_freq_reg[0] = freq1;
    g_gsf_scope.psg_en[1] = en2; g_gsf_scope.psg_vol[1] = vol2; g_gsf_scope.psg_freq_reg[1] = freq2;
    g_gsf_scope.psg_en[2] = en3; g_gsf_scope.psg_vol[2] = vol3; g_gsf_scope.psg_freq_reg[2] = freq3;
    g_gsf_scope.psg_nr51 = nr51;
}

void gsf_scope_finish_gb_frame(int32_t end_time) {
    if (!g_gsf_scope.active || end_time <= 0) {
        for (int ch = 0; ch < GSF_SCOPE_CHANNELS; ++ch) {
            g_gsf_scope.events[ch].clear();
        }
        return;
    }
    const double ticks_per_sample = 16777216.0 / (g_gsf_scope.sample_rate > 0.0 ? g_gsf_scope.sample_rate : 44100.0);
    size_t idx[GSF_SCOPE_CHANNELS]{};
    for (int ch = 0; ch < GSF_SCOPE_CHANNELS; ++ch) {
        auto &ev = g_gsf_scope.events[ch];
        if (!std::is_sorted(ev.begin(), ev.end(), [](const GsfScopeEvent &a, const GsfScopeEvent &b) { return a.time < b.time; })) {
            std::stable_sort(ev.begin(), ev.end(), [](const GsfScopeEvent &a, const GsfScopeEvent &b) { return a.time < b.time; });
        }
    }
    double t = g_gsf_scope.frac_ticks;
    while (t < (double)end_time) {
        for (int ch = 0; ch < GSF_SCOPE_CHANNELS; ++ch) {
            const auto &ev = g_gsf_scope.events[ch];
            while (idx[ch] < ev.size() && (double)ev[idx[ch]].time <= t) {
                g_gsf_scope.cur_amp[ch] = ev[idx[ch]].amp;
                ++idx[ch];
            }
            uint32_t p = g_gsf_scope.pos[ch]++ & (GSF_SCOPE_RING - 1);
            g_gsf_scope.ring[ch][p] = g_gsf_scope.cur_amp[ch];
        }
        t += ticks_per_sample;
    }
    for (int ch = 0; ch < GSF_SCOPE_CHANNELS; ++ch) {
        const auto &ev = g_gsf_scope.events[ch];
        while (idx[ch] < ev.size()) {
            g_gsf_scope.cur_amp[ch] = ev[idx[ch]].amp;
            ++idx[ch];
        }
        g_gsf_scope.events[ch].clear();
    }
    g_gsf_scope.frac_ticks = t - (double)end_time;
    if (g_gsf_scope.frac_ticks < 0.0) g_gsf_scope.frac_ticks = 0.0;
}

void gsf_scope_reset(uint32_t sample_rate) {
    g_gsf_scope.reset(sample_rate);
}

void *gsf_create(const uint8_t *rom_data, uint32_t rom_size, uint32_t entry_point, uint32_t sample_rate) {
    if (!rom_data || rom_size == 0) return nullptr;
    GsfContext *ctx = new (std::nothrow) GsfContext();
    if (!ctx) return nullptr;
    g_gsf_scope.reset(sample_rate);

    ctx->sample_rate = sample_rate;
    ctx->gba.soundSampleRate = (long)sample_rate;
    ctx->gba.soundInterpolation = true;
    ctx->gba.soundDeclicking = true;
    ctx->gba.soundFiltering = 0.5f;
    ctx->gba.cpuIsMultiBoot = ((entry_point >> 24) == 0x02);

    if (CPULoadRom(&ctx->gba, rom_data, rom_size) == 0) {
        delete ctx;
        return nullptr;
    }

    soundInit(&ctx->gba, &ctx->out);
    soundSetSampleRate(&ctx->gba, (long)sample_rate);
    soundReset(&ctx->gba);
    soundSetEnable(&ctx->gba, 0x30F);

    CPUInit(&ctx->gba);
    CPUReset(&ctx->gba);

    return ctx;
}

void gsf_destroy(void *handle) {
    if (!handle) return;
    GsfContext *ctx = reinterpret_cast<GsfContext *>(handle);
    soundShutdown(&ctx->gba);
    CPUCleanUp(&ctx->gba);
    delete ctx;
}

void gsf_set_mute_mask(void *handle, uint32_t mute_mask) {
    if (!handle) return;
    GsfContext *ctx = reinterpret_cast<GsfContext *>(handle);
    int enable = 0;
    if ((mute_mask & (1u << 0)) == 0) enable |= 0x001; // Pulse 1
    if ((mute_mask & (1u << 1)) == 0) enable |= 0x002; // Pulse 2
    if ((mute_mask & (1u << 2)) == 0) enable |= 0x004; // Wave
    if ((mute_mask & (1u << 3)) == 0) enable |= 0x008; // Noise
    if ((mute_mask & (1u << 4)) == 0) enable |= 0x100; // DirectSound A (FIFO A)
    if ((mute_mask & (1u << 5)) == 0) enable |= 0x200; // DirectSound B (FIFO B)
    soundSetEnable(&ctx->gba, enable);
}

void gsf_set_options(void *handle, int interpolation, int declicking, float filtering) {
    if (!handle) return;
    GsfContext *ctx = reinterpret_cast<GsfContext *>(handle);
    ctx->gba.soundInterpolation = (interpolation != 0);
    ctx->gba.soundDeclicking = (declicking != 0);
    if (ctx->gba.gb_apu) {
        ctx->gba.gb_apu->reduce_clicks(ctx->gba.soundDeclicking);
    }
    if (filtering < 0.0f) filtering = 0.0f;
    if (filtering > 1.0f) filtering = 1.0f;
    ctx->gba.soundFiltering = filtering;
}

int32_t gsf_render(void *handle, int16_t *out_buf, uint32_t sample_count) {
    if (!handle || !out_buf) return -1;
    GsfContext *ctx = reinterpret_cast<GsfContext *>(handle);

    g_gsf_scope.sample_rate = ctx->sample_rate > 0 ? (double)ctx->sample_rate : 44100.0;
    g_gsf_scope.active = true;
    int guard = 0;
    while (ctx->out.samples.size() < sample_count && guard < 128) {
        CPULoop(&ctx->gba, 250000);
        guard++;
    }
    g_gsf_scope.active = false;

    size_t avail = ctx->out.samples.size();
    size_t to_copy = avail < sample_count ? avail : sample_count;
    for (size_t i = 0; i < to_copy; ++i) {
        out_buf[i] = ctx->out.samples.front();
        ctx->out.samples.pop_front();
    }
    if (to_copy < sample_count) {
        memset(out_buf + to_copy, 0, (sample_count - to_copy) * sizeof(int16_t));
    }
    return 0;
}

void gsf_get_channel_waveforms(void *handle, float *out, uint32_t samples_per_ch) {
    (void)handle;
    if (!out || samples_per_ch == 0) return;
    uint32_t n = samples_per_ch > GSF_SCOPE_RING ? GSF_SCOPE_RING : samples_per_ch;
    for (int ch = 0; ch < GSF_SCOPE_CHANNELS; ++ch) {
        uint32_t end_pos = g_gsf_scope.pos[ch];
        uint32_t start_pos = end_pos - n;
        float *dst = out + (size_t)ch * n;
        double sum = 0.0;
        for (uint32_t i = 0; i < n; ++i) {
            float v = g_gsf_scope.ring[ch][(start_pos + i) & (GSF_SCOPE_RING - 1)];
            dst[i] = v;
            sum += (double)v;
        }
        if (ch < 4) {
            float mean = (float)(sum / (double)n);
            for (uint32_t i = 0; i < n; ++i) {
                float centered = dst[i] - mean;
                if (centered > 1.0f) centered = 1.0f;
                else if (centered < -1.0f) centered = -1.0f;
                dst[i] = centered;
            }
        }
    }
}


int32_t gsf_get_channel_ring(int32_t ch, float *out, int32_t max_len) {
    if (!out || ch < 0 || ch >= GSF_SCOPE_CHANNELS || max_len <= 0) return 0;
    int32_t n = (int32_t)GSF_SCOPE_RING < max_len ? (int32_t)GSF_SCOPE_RING : max_len;
    uint32_t wp = g_gsf_scope.pos[ch];
    uint32_t start = (wp + GSF_SCOPE_RING - (uint32_t)n) & (GSF_SCOPE_RING - 1u);
    for (int32_t i = 0; i < n; ++i) {
        out[i] = g_gsf_scope.ring[ch][(start + (uint32_t)i) & (GSF_SCOPE_RING - 1u)];
    }
    return n;
}

static inline uint32_t read_u32_le(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static bool is_valid_mp2k_sound_info(const uint8_t *p) {
    if ((p[0] != 'S' && p[0] != 'T') || p[1] != 'm' || p[2] != 's' || p[3] != 'h') return false;
    uint8_t pcm_dma_cnt = p[4];
    uint8_t max_ch = p[6];
    uint8_t master_vol = p[7];
    // Reject literal "Smsh" constants inside code/pointer tables (e.g. followed by 0x08xxxxxx ROM ptr)
    if (pcm_dma_cnt > 16) return false;
    if (max_ch < 1 || max_ch > 12) return false;
    if (master_vol == 0 || master_vol > 15) return false;
    return true;
}

static int32_t find_mp2k_sound_info(GsfContext *ctx) {
    if (!ctx) return -1;
    // Once SoundInfo is located in IWRAM/EWRAM, its address never moves during playback;
    // keep using it even while SoundMain temporarily mutates ident/counters during mixing.
    if (ctx->mp2k_info_loc >= 0 && ctx->gba.internalRAM && ctx->mp2k_info_loc + 0x350 <= 0x8000) {
        const uint8_t *p = ctx->gba.internalRAM + ctx->mp2k_info_loc;
        if (p[6] >= 1 && p[6] <= 12) return ctx->mp2k_info_loc;
        ctx->mp2k_info_loc = -1;
    } else if (ctx->mp2k_info_loc <= -2 && ctx->gba.workRAM) {
        int32_t off = -(ctx->mp2k_info_loc + 2);
        if (off + 0x350 <= 0x40000) {
            const uint8_t *p = ctx->gba.workRAM + off;
            if (p[6] >= 1 && p[6] <= 12) return ctx->mp2k_info_loc;
        }
        ctx->mp2k_info_loc = -1;
    }
    // Scan 32KB IWRAM
    if (ctx->gba.internalRAM) {
        for (int32_t off = 0; off + 0x350 <= 0x8000; off += 4) {
            if (is_valid_mp2k_sound_info(ctx->gba.internalRAM + off)) {
                ctx->mp2k_info_loc = off;
                return off;
            }
        }
    }
    // Scan 256KB EWRAM
    if (ctx->gba.workRAM) {
        for (int32_t off = 0; off + 0x350 <= 0x40000; off += 4) {
            if (is_valid_mp2k_sound_info(ctx->gba.workRAM + off)) {
                ctx->mp2k_info_loc = -(off + 2);
                return ctx->mp2k_info_loc;
            }
        }
    }
    return -1;
}

static void read_gba_psg_notes(GsfContext *ctx, float *out_notes, uint32_t mute_mask) {
    for (int ch = 0; ch < 3; ++ch) {
        out_notes[ch * 3] = -1.0f;
        out_notes[ch * 3 + 1] = 0.0f;
        out_notes[ch * 3 + 2] = 0.0f;
    }
    if (!ctx) return;

    int nr51 = g_gsf_scope.psg_nr51;
    for (int ch = 0; ch < 3; ++ch) {
        if (((mute_mask >> ch) & 1u) != 0) {
            ctx->psg_prev_midi[ch] = -1;
            ctx->psg_prev_vol[ch] = 0;
            continue;
        }
        bool routed = ((nr51 & (1 << ch)) != 0) || ((nr51 & (1 << (ch + 4))) != 0);
        bool enabled = (g_gsf_scope.psg_en[ch] != 0) && routed;
        int vol = g_gsf_scope.psg_vol[ch];
        int x = g_gsf_scope.psg_freq_reg[ch];
        float freq = 0.0f;
        if (enabled && vol > 0 && x >= 0 && x < 2048) {
            freq = (ch < 2 ? 131072.0f : 65536.0f) / (float)(2048 - x);
        }

        if (freq >= 27.5f && freq <= 12544.0f && vol > 0) {
            float midi = 69.0f + 12.0f * log2f(freq / 440.0f);
            if (midi < 12.0f) midi = 12.0f;
            if (midi > 115.0f) midi = 115.0f;
            int midi_i = (int)(midi + 0.5f);
            if (ctx->psg_prev_midi[ch] < 0 || midi_i != ctx->psg_prev_midi[ch] || vol > ctx->psg_prev_vol[ch] + 2) {
                ctx->psg_note_gen[ch] = (ctx->psg_note_gen[ch] + 1u) & 0xFFFFu;
            }
            float vel = (float)vol / 15.0f;
            if (vel < 0.2f) vel = 0.2f;
            if (vel > 1.0f) vel = 1.0f;
            out_notes[ch * 3] = midi;
            out_notes[ch * 3 + 1] = vel;
            out_notes[ch * 3 + 2] = (float)(ctx->psg_note_gen[ch] + 1u);
            ctx->psg_prev_midi[ch] = midi_i;
            ctx->psg_prev_vol[ch] = vol;
        } else {
            ctx->psg_prev_midi[ch] = -1;
            ctx->psg_prev_vol[ch] = 0;
        }
    }
}
int32_t gsf_get_live_notes(void *handle, float *out_notes, int32_t max_channels, uint32_t mute_mask, int32_t *out_has_mp2k) {
    if (out_has_mp2k) *out_has_mp2k = 0;
    if (!handle || !out_notes || max_channels < 3) return 0;
    GsfContext *ctx = static_cast<GsfContext *>(handle);

    // Slots 0..2: Hardware GBA PSG (Pulse 1, Pulse 2, Wave)
    read_gba_psg_notes(ctx, out_notes, mute_mask);

    int32_t loc = find_mp2k_sound_info(ctx);
    if (loc == -1) {
        return 3;
    }

    if (out_has_mp2k) *out_has_mp2k = 1;
    const uint8_t *info = (loc >= 0) ? (ctx->gba.internalRAM + loc) : (ctx->gba.workRAM + (-(loc + 2)));
    int32_t max_ch = (int32_t)info[6];
    if (max_ch < 1) max_ch = 1;
    if (max_ch > 12) max_ch = 12;
    int32_t avail = max_channels - 3;
    if (max_ch > avail) max_ch = avail;

    bool ds_muted = (((mute_mask >> 4) & 1u) != 0) && (((mute_mask >> 5) & 1u) != 0);

    // MP2K SoundInfo::chans[12] at offset +0x50, each SoundChannel is 0x40 bytes
    const uint8_t *chans = info + 0x50;
    for (int32_t ch = 0; ch < max_ch; ++ch) {
        int32_t out_idx = (3 + ch) * 3;
        const uint8_t *c = chans + ch * 0x40;
        uint8_t status = c[0x00];
        uint8_t type = c[0x01];
        uint8_t rvol = c[0x02];
        uint8_t lvol = c[0x03];
        uint8_t key = c[0x08];
        uint8_t env = c[0x09];
        uint32_t wav = read_u32_le(c + 0x24);

        // Exclude fixed-frequency percussion/SFX (type & 0x08) and faded-out release tails
        bool is_fixed_freq = (type & 0x08) != 0;
        bool in_release = (status & 0x40) != 0;
        bool active = !ds_muted
            && !is_fixed_freq
            && (status != 0)
            && ((status & 0xC7) != 0)
            && (wav != 0)
            && (lvol > 0 || rvol > 0)
            && (in_release ? (env >= 20) : (env > 4))
            && (key >= 12 && key <= 115);

        if (active) {
            uint8_t prev_st = ctx->mp2k_prev_status[ch];
            bool started = ((status & 0x80) != 0) && ((prev_st & 0x80) == 0);
            bool exited_release = !in_release && ((prev_st & 0x40) != 0);
            bool reentered_attack = ((status & 0x03) == 3) && ((prev_st & 0x03) < 3);
            if (!ctx->mp2k_prev_active[ch] || started || exited_release || reentered_attack || key != ctx->mp2k_prev_key[ch] || wav != ctx->mp2k_prev_wav[ch]) {
                ctx->mp2k_note_gen[ch] = (ctx->mp2k_note_gen[ch] + 1u) & 0xFFFFu;
            }
            float vmax = (float)(lvol > rvol ? lvol : rvol) / 127.0f;
            float env_f = (float)env / 255.0f;
            float vel = vmax * env_f;
            if (vel < 0.18f) vel = 0.18f;
            if (vel > 1.0f) vel = 1.0f;
            out_notes[out_idx] = (float)key;
            out_notes[out_idx + 1] = vel;
            out_notes[out_idx + 2] = (float)(ctx->mp2k_note_gen[ch] + 1u);
        } else {
            out_notes[out_idx] = -1.0f;
            out_notes[out_idx + 1] = 0.0f;
            out_notes[out_idx + 2] = 0.0f;
        }
        ctx->mp2k_prev_active[ch] = active;
        ctx->mp2k_prev_status[ch] = status;
        ctx->mp2k_prev_key[ch] = key;
        ctx->mp2k_prev_wav[ch] = wav;
    }
    return 3 + max_ch;
}
}
