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
    int32_t mp2k_info_loc = -1; // >=0: IWRAM offset, < -1: -(EWRAM offset + 2)
    uint32_t mp2k_note_gen[12]{};
    uint8_t mp2k_prev_status[12]{};
    uint8_t mp2k_prev_key[12]{};
    uint32_t mp2k_prev_wav[12]{};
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

static int32_t find_mp2k_sound_info(GsfContext *ctx) {
    if (!ctx) return -1;
    // Check cached location first
    if (ctx->mp2k_info_loc >= 0 && ctx->gba.internalRAM && ctx->mp2k_info_loc + 0x350 <= 0x8000) {
        const uint8_t *p = ctx->gba.internalRAM + ctx->mp2k_info_loc;
        if (p[0] == 'S' && p[1] == 'm' && p[2] == 's' && p[3] == 'h') return ctx->mp2k_info_loc;
    } else if (ctx->mp2k_info_loc <= -2 && ctx->gba.workRAM) {
        int32_t off = -(ctx->mp2k_info_loc + 2);
        if (off + 0x350 <= 0x40000) {
            const uint8_t *p = ctx->gba.workRAM + off;
            if (p[0] == 'S' && p[1] == 'm' && p[2] == 's' && p[3] == 'h') return ctx->mp2k_info_loc;
        }
    }
    // Scan 32KB IWRAM (most MP2K games place SoundInfo here)
    if (ctx->gba.internalRAM) {
        for (int32_t off = 0; off + 0x350 <= 0x8000; off += 4) {
            const uint8_t *p = ctx->gba.internalRAM + off;
            if (p[0] == 'S' && p[1] == 'm' && p[2] == 's' && p[3] == 'h') {
                uint8_t max_ch = p[6];
                if (max_ch >= 1 && max_ch <= 12) {
                    ctx->mp2k_info_loc = off;
                    return off;
                }
            }
        }
    }
    // Fallback: scan 256KB EWRAM
    if (ctx->gba.workRAM) {
        for (int32_t off = 0; off + 0x350 <= 0x40000; off += 4) {
            const uint8_t *p = ctx->gba.workRAM + off;
            if (p[0] == 'S' && p[1] == 'm' && p[2] == 's' && p[3] == 'h') {
                uint8_t max_ch = p[6];
                if (max_ch >= 1 && max_ch <= 12) {
                    ctx->mp2k_info_loc = -(off + 2);
                    return ctx->mp2k_info_loc;
                }
            }
        }
    }
    return -1;
}

int32_t gsf_get_mp2k_notes(void *handle, float *out_notes, int32_t max_channels) {
    if (!handle || !out_notes || max_channels <= 0) return 0;
    GsfContext *ctx = static_cast<GsfContext *>(handle);
    int32_t loc = find_mp2k_sound_info(ctx);
    if (loc == -1) return 0;

    const uint8_t *info = (loc >= 0) ? (ctx->gba.internalRAM + loc) : (ctx->gba.workRAM + (-(loc + 2)));
    int32_t max_ch = (int32_t)info[6];
    if (max_ch < 1) max_ch = 1;
    if (max_ch > 12) max_ch = 12;
    if (max_ch > max_channels) max_ch = max_channels;

    // MP2K SoundInfo::chans[12] starts at offset +0x50, each SoundChannel is 0x40 (64) bytes
    const uint8_t *chans = info + 0x50;
    for (int32_t ch = 0; ch < max_ch; ++ch) {
        const uint8_t *c = chans + ch * 0x40;
        uint8_t status = c[0];
        uint8_t rvol = c[2];
        uint8_t lvol = c[3];
        uint8_t key = c[8];
        uint8_t env = c[9];
        uint32_t wav = (uint32_t)c[0x18] | ((uint32_t)c[0x19] << 8) | ((uint32_t)c[0x1A] << 16) | ((uint32_t)c[0x1B] << 24);

        bool active = (status != 0) && ((status & 0xC7) != 0) && (env > 4) && (lvol > 0 || rvol > 0) && (key >= 12 && key <= 115);
        // Detect retrigger: new start flag (0x80), inactive->active transition, key change, or wav change
        if (active) {
            bool was_active = (ctx->mp2k_prev_status[ch] != 0) && ((ctx->mp2k_prev_status[ch] & 0x40) == 0);
            bool started = ((status & 0x80) != 0) && ((ctx->mp2k_prev_status[ch] & 0x80) == 0);
            if (!was_active || started || key != ctx->mp2k_prev_key[ch] || wav != ctx->mp2k_prev_wav[ch]) {
                ctx->mp2k_note_gen[ch] = (ctx->mp2k_note_gen[ch] + 1u) & 0xFFFFu;
            }
            float vmax = (float)(lvol > rvol ? lvol : rvol) / 127.0f;
            float env_f = (float)env / 255.0f;
            float vel = vmax * env_f;
            if (vel < 0.18f) vel = 0.18f;
            if (vel > 1.0f) vel = 1.0f;
            out_notes[ch * 3] = (float)key;
            out_notes[ch * 3 + 1] = vel;
            out_notes[ch * 3 + 2] = (float)(ctx->mp2k_note_gen[ch] + 1u);
        } else {
            out_notes[ch * 3] = -1.0f;
            out_notes[ch * 3 + 1] = 0.0f;
            out_notes[ch * 3 + 2] = 0.0f;
        }
        ctx->mp2k_prev_status[ch] = status;
        ctx->mp2k_prev_key[ch] = key;
        ctx->mp2k_prev_wav[ch] = wav;
    }
    return max_ch;
}
}
