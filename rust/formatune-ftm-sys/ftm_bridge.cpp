/*
 * Headless, pull-based C bridge for famitracker-cx (FamiTracker .ftm player, GPL-2.0).
 */

#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <algorithm>
#include <exception>
#include <mutex>
#include <unordered_map>
#include <vector>

#include "core/io.hpp"
#include "core/soundsink.hpp"
#include "famitracker-core/FtmDocument.hpp"
#include "famitracker-core/SoundGen.hpp"
#include "famitracker-core/TrackerChannel.h"
#include "famitracker-core/TrackerController.hpp"

#ifndef EF_GROOVE
#define EF_GROOVE 37
#endif

static const int FTM_MAX_GROOVES = 32;
static const int FTM_MAX_GROOVE_SIZE = 128;

/* Threadless core::SoundSink implementation replacing core/soundsink.cpp */
namespace core {

SoundSink::SoundSink()
    : m_soundCallback(nullptr),
      m_timeCallback(nullptr),
      m_callbackData(nullptr),
      m_playing(false),
      m_timeidxsz(0),
      m_threading(nullptr),
      m_timeidx_ringbuffer(nullptr) {}

SoundSink::~SoundSink() {}

void SoundSink::setPlaying(bool playing) {
    m_playing = playing;
}

void SoundSink::performSoundCallback(core::s16 *buf, core::u32 sz) {
    if (m_soundCallback && buf && sz > 0) {
        core::u32 dummy[MAX_TIMEIDX];
        m_soundCallback(buf, sz, m_callbackData, dummy);
    }
}

void SoundSink::applyTime(core::s32) {}
void SoundSink::blockUntilStopped() {}
void SoundSink::blockUntilTimerEmpty() {}

} // namespace core

namespace {

struct DocGrooveData {
    std::vector<uint8_t> grooves[FTM_MAX_GROOVES];
    bool track_uses_groove[MAX_TRACKS];
    bool active;
    int current_groove;
    int groove_pos;
    bool natural_wrap;

    DocGrooveData() : active(false), current_groove(0), groove_pos(-1), natural_wrap(false) {
        memset(track_uses_groove, 0, sizeof(track_uses_groove));
    }
};

static std::mutex g_groove_mutex;
static std::unordered_map<const void *, DocGrooveData> g_groove_registry;

static uint32_t read_le32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static void parse_grooves_block(const uint8_t *data, size_t size, DocGrooveData *out) {
    if (!data || size < 22 || !out) return;
    size_t pos = 22; // skip "FamiTracker Module" (18) + uint32 version (4)
    while (pos + 24 <= size) {
        const char *id = reinterpret_cast<const char *>(data + pos);
        if (memcmp(id, "END", 3) == 0 && (id[3] == '\0' || id[3] == ' ')) {
            break;
        }
        uint32_t bsz = read_le32(data + pos + 20);
        pos += 24;
        if (bsz > size - pos) break;
        if (memcmp(id, "GROOVES", 7) == 0 && (id[7] == '\0' || id[7] == ' ')) {
            const uint8_t *p = data + pos;
            size_t gp = 0;
            if (gp < bsz) {
                uint8_t count = p[gp++];
                for (uint8_t i = 0; i < count && gp + 2 <= bsz; ++i) {
                    uint8_t gidx = p[gp++];
                    uint8_t gsize = p[gp++];
                    size_t avail = bsz - gp;
                    size_t take = gsize < avail ? (size_t)gsize : avail;
                    if (gidx < FTM_MAX_GROOVES && take > 0) {
                        out->grooves[gidx].clear();
                        size_t clamped = take < (size_t)FTM_MAX_GROOVE_SIZE ? take : (size_t)FTM_MAX_GROOVE_SIZE;
                        out->grooves[gidx].reserve(clamped);
                        for (size_t k = 0; k < clamped; ++k) {
                            uint8_t v = p[gp + k];
                            out->grooves[gidx].push_back(v > 0 ? v : 1);
                        }
                    }
                    gp += take;
                }
            }
            if (gp < bsz) {
                uint8_t tracks = p[gp++];
                for (uint8_t t = 0; t < tracks && gp < bsz; ++t) {
                    uint8_t flag = p[gp++];
                    if (t < MAX_TRACKS) {
                        out->track_uses_groove[t] = (flag == 1);
                    }
                }
            }
            break;
        }
        pos += bsz;
    }
}

static int compute_sim_decrement(unsigned int tempo, unsigned int speed, unsigned int frame_rate) {
    if (speed == 0) speed = 1;
    if (frame_rate == 0) frame_rate = 60;
    int dec = (tempo == 0)
        ? (int)((60u * frame_rate) / speed)
        : (int)((tempo * 24u) / speed);
    return dec > 0 ? dec : 1;
}

class MemIO : public core::IO {
public:
    MemIO(const uint8_t *data, size_t size) : m_data(data), m_size(size), m_pos(0) {}

    core::Quantity read(void *buf, core::Quantity sz) override {
        if (!buf || m_pos >= m_size) return 0;
        size_t avail = m_size - m_pos;
        size_t to_read = avail < (size_t)sz ? avail : (size_t)sz;
        memcpy(buf, m_data + m_pos, to_read);
        m_pos += to_read;
        return (core::Quantity)to_read;
    }

    core::Quantity write(const void *, core::Quantity) override { return 0; }
    core::Quantity size() override { return (core::Quantity)m_size; }

    bool seek(int offset, core::SeekOrigin o) override {
        int64_t next = 0;
        switch (o) {
            case core::IO_SEEK_SET: next = offset; break;
            case core::IO_SEEK_CUR: next = (int64_t)m_pos + offset; break;
            case core::IO_SEEK_END: next = (int64_t)m_size + offset; break;
            default: return false;
        }
        if (next < 0 || (size_t)next > m_size) return false;
        m_pos = (size_t)next;
        return true;
    }

    bool isReadable() override { return true; }
    bool isWritable() override { return false; }

private:
    const uint8_t *m_data;
    size_t m_size;
    size_t m_pos;
};

class PullSoundSink : public core::SoundSink {
public:
    explicit PullSoundSink(int sr) : m_sr(sr) {}
    int sampleRate() const override { return m_sr; }
    void pull(core::s16 *buf, core::u32 sz) { performSoundCallback(buf, sz); }

private:
    int m_sr;
};

struct FtmContext {
    FtmDocument doc;
    PullSoundSink sink;
    SoundGen sg;
    std::vector<int16_t> mono_scratch;
    int current_track;
    uint32_t last_mute_mask;

    explicit FtmContext(int sr) : sink(sr), current_track(0), last_mute_mask(0) {}
};

static const int FTM_SCOPE_MAX_CHANS = 32;
static const int FTM_SCOPE_SAMPLES = 64;

struct FtmScopeState {
    float cur_raw[FTM_SCOPE_MAX_CHANS][FTM_SCOPE_SAMPLES];
    int last_bin[FTM_SCOPE_MAX_CHANS];
    float last_val[FTM_SCOPE_MAX_CHANS];
    float latest_norm[FTM_SCOPE_MAX_CHANS][FTM_SCOPE_SAMPLES];
    float vrc7_phase[6];
    float latched_midi[MAX_CHANNELS];
    float latched_vel[MAX_CHANNELS];
    uint32_t note_gen[MAX_CHANNELS];
};

static FtmScopeState g_scope = {};

static void ftm_scope_reset() {
    memset(&g_scope, 0, sizeof(g_scope));
    for (int i = 0; i < MAX_CHANNELS; ++i) { g_scope.latched_midi[i] = -1.0f; g_scope.latched_vel[i] = 0.0f; }
}

static float ftm_chan_full_scale(int chan_id) {
    if (chan_id == CHANID_DPCM) return 96.0f;
    if (chan_id == CHANID_FDS) return 768.0f;
    if (chan_id == CHANID_VRC6_PULSE1 || chan_id == CHANID_VRC6_PULSE2) return 15.0f;
    if (chan_id == CHANID_VRC6_SAWTOOTH) return 42.0f;
    if (chan_id >= CHANID_N106_CHAN1 && chan_id <= CHANID_N106_CHAN8) return 225.0f;
    return 15.0f;
}

static void copy_cstr(char *dst, size_t dst_size, const char *src) {
    if (!dst || dst_size == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    size_t len = strlen(src);
    if (len >= dst_size) len = dst_size - 1;
    memcpy(dst, src, len);
    dst[len] = '\0';
}

} // namespace

extern "C" {

void ftm_scope_record_value(int chan_id, int abs_value, int frame_cycles) {
    if (chan_id < 0 || chan_id >= FTM_SCOPE_MAX_CHANS) return;
    int bin = (frame_cycles * FTM_SCOPE_SAMPLES) / 29780;
    if (bin < 0) bin = 0;
    if (bin >= FTM_SCOPE_SAMPLES) bin = FTM_SCOPE_SAMPLES - 1;
    int prev_bin = g_scope.last_bin[chan_id];
    float prev_val = g_scope.last_val[chan_id];
    for (int b = prev_bin; b <= bin; ++b) {
        g_scope.cur_raw[chan_id][b] = prev_val;
    }
    float cur = (float)abs_value;
    g_scope.cur_raw[chan_id][bin] = cur;
    g_scope.last_bin[chan_id] = bin;
    g_scope.last_val[chan_id] = cur;
}

void ftm_scope_record_vrc7(int ch_idx, int vol) {
    if (ch_idx < 0 || ch_idx >= 6) return;
    int chan_id = CHANID_VRC7_CH1 + ch_idx;
    if (chan_id < 0 || chan_id >= FTM_SCOPE_MAX_CHANS) return;
    float norm_amp = (float)(vol < 0 ? 0 : (vol > 15 ? 15 : vol)) / 15.0f;
    if (norm_amp <= 0.01f) {
        memset(g_scope.latest_norm[chan_id], 0, sizeof(g_scope.latest_norm[chan_id]));
        return;
    }
    float phase = g_scope.vrc7_phase[ch_idx];
    float freq_mult = 2.0f + 0.35f * (float)ch_idx;
    for (int i = 0; i < FTM_SCOPE_SAMPLES; ++i) {
        float t = phase + (float)i * (freq_mult * 2.0f * 3.14159265f / (float)FTM_SCOPE_SAMPLES);
        float w = sinf(t + 0.65f * sinf(t * 2.0f));
        g_scope.latest_norm[chan_id][i] = w * norm_amp;
    }
    g_scope.vrc7_phase[ch_idx] = fmodf(phase + 0.55f, 2.0f * 3.14159265f);
}

void ftm_scope_finish_frame(int total_cycles) {
    (void)total_cycles;
    for (int c = 0; c < FTM_SCOPE_MAX_CHANS; ++c) {
        if (c >= CHANID_VRC7_CH1 && c <= CHANID_VRC7_CH6) {
            continue;
        }
        int prev_bin = g_scope.last_bin[c];
        float prev_val = g_scope.last_val[c];
        for (int b = prev_bin; b < FTM_SCOPE_SAMPLES; ++b) {
            g_scope.cur_raw[c][b] = prev_val;
        }
        float min_v = g_scope.cur_raw[c][0];
        float max_v = min_v;
        for (int b = 1; b < FTM_SCOPE_SAMPLES; ++b) {
            float v = g_scope.cur_raw[c][b];
            if (v < min_v) min_v = v;
            if (v > max_v) max_v = v;
        }
        float span = max_v - min_v;
        if (span < 0.001f) {
            memset(g_scope.latest_norm[c], 0, sizeof(g_scope.latest_norm[c]));
        } else {
            float mid = (min_v + max_v) * 0.5f;
            float base_scale = ftm_chan_full_scale(c) * 0.5f;
            float half_span = span * 0.55f;
            float scale = half_span > base_scale ? half_span : base_scale;
            for (int b = 0; b < FTM_SCOPE_SAMPLES; ++b) {
                float s = (g_scope.cur_raw[c][b] - mid) / scale;
                if (s > 1.0f) s = 1.0f;
                if (s < -1.0f) s = -1.0f;
                g_scope.latest_norm[c][b] = s;
            }
        }
        g_scope.last_bin[c] = 0;
    }
}

bool ftm_groove_init_track(const void *doc, unsigned int track, unsigned int frame_speed, unsigned int *out_speed) {
    if (out_speed) *out_speed = (frame_speed == 0) ? 6 : frame_speed;
    if (!doc) return false;
    std::lock_guard<std::mutex> lock(g_groove_mutex);
    auto it = g_groove_registry.find(doc);
    if (it == g_groove_registry.end()) return false;
    DocGrooveData &g = it->second;
    g.active = false;
    g.current_groove = 0;
    g.groove_pos = -1;
    g.natural_wrap = false;
    if (track < MAX_TRACKS && g.track_uses_groove[track] && frame_speed < (unsigned int)FTM_MAX_GROOVES) {
        const auto &vec = g.grooves[frame_speed];
        if (!vec.empty()) {
            g.active = true;
            g.current_groove = (int)frame_speed;
            g.groove_pos = -1;
            if (out_speed) *out_speed = (unsigned int)vec[0];
            return true;
        }
    }
    return false;
}

bool ftm_groove_select(const void *doc, unsigned int groove_idx, unsigned int *out_speed) {
    if (!doc || groove_idx >= (unsigned int)FTM_MAX_GROOVES) return false;
    std::lock_guard<std::mutex> lock(g_groove_mutex);
    auto it = g_groove_registry.find(doc);
    if (it == g_groove_registry.end()) return false;
    DocGrooveData &g = it->second;
    const auto &vec = g.grooves[groove_idx];
    if (vec.empty()) return false;
    g.active = true;
    g.current_groove = (int)groove_idx;
    g.groove_pos = 0;
    if (out_speed) *out_speed = (unsigned int)vec[0];
    return true;
}

void ftm_groove_disable(const void *doc) {
    if (!doc) return;
    std::lock_guard<std::mutex> lock(g_groove_mutex);
    auto it = g_groove_registry.find(doc);
    if (it != g_groove_registry.end()) {
        it->second.active = false;
    }
}

bool ftm_groove_next_speed(const void *doc, unsigned int *out_speed) {
    if (!doc) return false;
    std::lock_guard<std::mutex> lock(g_groove_mutex);
    auto it = g_groove_registry.find(doc);
    if (it == g_groove_registry.end()) return false;
    DocGrooveData &g = it->second;
    if (!g.active || g.current_groove < 0 || g.current_groove >= FTM_MAX_GROOVES) return false;
    const auto &vec = g.grooves[g.current_groove];
    if (vec.empty()) {
        g.active = false;
        return false;
    }
    g.groove_pos = (g.groove_pos + 1) % (int)vec.size();
    if (out_speed) *out_speed = (unsigned int)vec[(size_t)g.groove_pos];
    return true;
}

void ftm_mark_natural_wrap(const void *doc) {
    if (!doc) return;
    std::lock_guard<std::mutex> lock(g_groove_mutex);
    auto it = g_groove_registry.find(doc);
    if (it != g_groove_registry.end()) {
        it->second.natural_wrap = true;
    }
}

bool ftm_take_natural_wrap(const void *doc) {
    if (!doc) return false;
    std::lock_guard<std::mutex> lock(g_groove_mutex);
    auto it = g_groove_registry.find(doc);
    if (it == g_groove_registry.end() || !it->second.natural_wrap) return false;
    it->second.natural_wrap = false;
    return true;
}

void *ftm_open(
    const uint8_t *data,
    uint32_t size,
    uint32_t sample_rate,
    char *err_out,
    size_t err_cap
) {
    if (err_out && err_cap > 0) err_out[0] = '\0';
    if (!data || size < 18) {
        copy_cstr(err_out, err_cap, "Data too small");
        return nullptr;
    }
    FtmContext *ctx = new (std::nothrow) FtmContext((int)sample_rate);
    if (!ctx) {
        copy_cstr(err_out, err_cap, "Out of memory");
        return nullptr;
    }

    try {
        MemIO io(data, size);
        ctx->doc.read(&io);
        {
            DocGrooveData groove_data;
            parse_grooves_block(data, (size_t)size, &groove_data);
            std::lock_guard<std::mutex> lock(g_groove_mutex);
            g_groove_registry[&ctx->doc] = std::move(groove_data);
        }
        ctx->doc.SelectTrack(0);
        ftm_scope_reset();
        ctx->sg.setSoundSink(&ctx->sink);
        ctx->sg.setDocument(&ctx->doc);
        ctx->sg.trackerController()->startAt(0, 0);
        ctx->sg.startTracker();
        ctx->current_track = 0;
        return ctx;
    } catch (const std::exception &e) {
        {
            std::lock_guard<std::mutex> lock(g_groove_mutex);
            g_groove_registry.erase(&ctx->doc);
        }
        copy_cstr(err_out, err_cap, e.what());
        delete ctx;
        return nullptr;
    } catch (...) {
        {
            std::lock_guard<std::mutex> lock(g_groove_mutex);
            g_groove_registry.erase(&ctx->doc);
        }
        copy_cstr(err_out, err_cap, "Unknown C++ exception");
        delete ctx;
        return nullptr;
    }
}

void ftm_close(void *handle) {
    if (!handle) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    ctx->sg.stopTracker();
    {
        std::lock_guard<std::mutex> lock(g_groove_mutex);
        g_groove_registry.erase(&ctx->doc);
    }
    delete ctx;
}

int ftm_track_count(void *handle) {
    if (!handle) return 1;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    int c = (int)ctx->doc.GetTrackCount();
    return c > 0 ? c : 1;
}

int ftm_select_track(void *handle, int track_index) {
    if (!handle) return -1;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    int count = ftm_track_count(handle);
    if (track_index < 0 || track_index >= count) track_index = 0;
    try {
        ctx->sg.stopTracker();
        ftm_scope_reset();
        ctx->doc.SelectTrack((unsigned int)track_index);
        ctx->sg.setDocument(&ctx->doc);
        ctx->sg.trackerController()->startAt(0, 0);
        ctx->sg.startTracker();
        ctx->current_track = track_index;
        return 0;
    } catch (...) {
        return -1;
    }
}

void ftm_get_info(
    void *handle,
    char *name_out, size_t name_cap,
    char *artist_out, size_t artist_cap,
    char *copyright_out, size_t copyright_cap
) {
    if (!handle) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    copy_cstr(name_out, name_cap, ctx->doc.GetSongName());
    copy_cstr(artist_out, artist_cap, ctx->doc.GetSongArtist());
    copy_cstr(copyright_out, copyright_cap, ctx->doc.GetSongCopyright());
}

void ftm_get_track_title(void *handle, int track_index, char *out, size_t cap) {
    if (!handle || !out || cap == 0) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    int count = ftm_track_count(handle);
    if (track_index < 0 || track_index >= count) {
        out[0] = '\0';
        return;
    }
    copy_cstr(out, cap, ctx->doc.GetTrackTitle((unsigned int)track_index));
}

int ftm_channel_count(void *handle) {
    if (!handle) return 0;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    int n = ctx->doc.GetAvailableChannels();
    return n < 0 ? 0 : (n > 32 ? 32 : n);
}

static const char *channel_type_name(int ch_type) {
    switch (ch_type) {
        case CHANID_SQUARE1: return "2A03 Pulse 1";
        case CHANID_SQUARE2: return "2A03 Pulse 2";
        case CHANID_TRIANGLE: return "2A03 Triangle";
        case CHANID_NOISE: return "2A03 Noise";
        case CHANID_DPCM: return "2A03 DPCM";
        case CHANID_VRC6_PULSE1: return "VRC6 Pulse 1";
        case CHANID_VRC6_PULSE2: return "VRC6 Pulse 2";
        case CHANID_VRC6_SAWTOOTH: return "VRC6 Sawtooth";
        case CHANID_MMC5_SQUARE1: return "MMC5 Pulse 1";
        case CHANID_MMC5_SQUARE2: return "MMC5 Pulse 2";
        case CHANID_MMC5_VOICE: return "MMC5 PCM";
        case CHANID_FDS: return "FDS Wave";
        case CHANID_VRC7_CH1: return "VRC7 FM 1";
        case CHANID_VRC7_CH2: return "VRC7 FM 2";
        case CHANID_VRC7_CH3: return "VRC7 FM 3";
        case CHANID_VRC7_CH4: return "VRC7 FM 4";
        case CHANID_VRC7_CH5: return "VRC7 FM 5";
        case CHANID_VRC7_CH6: return "VRC7 FM 6";
        default: return "Expansion Ch";
    }
}

void ftm_channel_name(void *handle, int ch_index, char *out, size_t cap) {
    if (!handle || !out || cap == 0) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    const std::vector<int> &chs = ctx->doc.getChannelsFromChip();
    if (ch_index < 0 || (size_t)ch_index >= chs.size()) {
        out[0] = '\0';
        return;
    }
    copy_cstr(out, cap, channel_type_name(chs[(size_t)ch_index]));
}

void ftm_set_mute_mask(void *handle, uint32_t mask) {
    if (!handle) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    ctx->last_mute_mask = mask;
    int n = ftm_channel_count(handle);
    TrackerController *tc = ctx->sg.trackerController();
    if (!tc) return;
    for (int i = 0; i < n; ++i) {
        bool muted = ((mask >> i) & 1u) != 0;
        tc->setMuted(i, muted);
    }
}

int ftm_is_halted(void *handle) {
    if (!handle) return 0;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    TrackerController *tc = ctx->sg.trackerController();
    return (tc && tc->isHalted()) ? 1 : 0;
}

int ftm_estimate_timing(
    void *handle,
    int track_index,
    uint64_t *intro_ms_out,
    uint64_t *loop_ms_out,
    uint64_t *total_ms_out,
    int *is_looping_out
) {
    if (!handle || !intro_ms_out || !loop_ms_out || !total_ms_out || !is_looping_out) return -1;
    *intro_ms_out = 0;
    *loop_ms_out = 0;
    *total_ms_out = 0;
    *is_looping_out = 0;

    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    int track_count = ftm_track_count(handle);
    if (track_index < 0 || track_index >= track_count) track_index = 0;

    unsigned int orig_track = ctx->doc.GetSelectedTrack();
    try {
        ctx->doc.SelectTrack((unsigned int)track_index);

        unsigned int num_frames = ctx->doc.GetFrameCount();
        unsigned int pat_len = ctx->doc.GetPatternLength();
        int channels = ctx->doc.GetAvailableChannels();
        if (channels < 0) channels = 0;
        if (channels > MAX_CHANNELS) channels = MAX_CHANNELS;
        unsigned int frame_rate = ctx->doc.GetFrameRate();
        if (frame_rate == 0) frame_rate = 60;
        unsigned int split_point = ctx->doc.GetSpeedSplitPoint();

        if (num_frames == 0 || pat_len == 0) {
            ctx->doc.SelectTrack(orig_track);
            return -1;
        }

        // Snapshot groove config locally so live playback state is never disturbed
        DocGrooveData local_groove;
        {
            std::lock_guard<std::mutex> lock(g_groove_mutex);
            auto it = g_groove_registry.find(&ctx->doc);
            if (it != g_groove_registry.end()) {
                local_groove = it->second;
            }
        }

        unsigned int tempo = ctx->doc.GetSongTempo();
        unsigned int speed = ctx->doc.GetSongSpeed();
        bool g_active = false;
        int g_idx = 0;
        int g_pos = -1;
        if ((unsigned int)track_index < MAX_TRACKS && local_groove.track_uses_groove[track_index]
            && speed < (unsigned int)FTM_MAX_GROOVES && !local_groove.grooves[speed].empty()) {
            g_active = true;
            g_idx = (int)speed;
            speed = (unsigned int)local_groove.grooves[g_idx][0];
        } else if (speed == 0) {
            speed = 6;
        }

        long accum = 0;
        double elapsed_ms = 0.0;
        const double ms_per_tick = 1000.0 / (double)frame_rate;

        std::unordered_map<uint32_t, double> visited;
        visited.reserve((size_t)num_frames * (size_t)pat_len);

        unsigned int frame = 0;
        unsigned int row = 0;
        const int MAX_STEPS = 100000;

        for (int step = 0; step < MAX_STEPS; ++step) {
            uint32_t key = ((uint32_t)frame << 16) | (uint32_t)row;
            auto seen = visited.find(key);
            if (seen != visited.end()) {
                double first_ms = seen->second;
                double lms = elapsed_ms - first_ms;
                if (lms > 1.0) {
                    *intro_ms_out = (uint64_t)llround(first_ms);
                    *loop_ms_out = (uint64_t)llround(lms);
                    *total_ms_out = (uint64_t)llround(elapsed_ms);
                    *is_looping_out = 1;
                    ctx->doc.SelectTrack(orig_track);
                    return 0;
                }
                break;
            }
            visited.emplace(key, elapsed_ms);

            if (g_active && !local_groove.grooves[g_idx].empty()) {
                g_pos = (g_pos + 1) % (int)local_groove.grooves[g_idx].size();
                speed = (unsigned int)local_groove.grooves[g_idx][(size_t)g_pos];
            }

            int jump_target = -1;
            int skip_target = -1;
            bool halted = false;

            for (int ch = 0; ch < channels; ++ch) {
                stChanNote note;
                unsigned int pat = ctx->doc.GetPatternAtFrame(frame, ch);
                ctx->doc.GetDataAtPattern((unsigned int)track_index, pat, ch, row, &note);
                int eff_cols = (int)ctx->doc.GetEffColumns(ch) + 1;
                if (eff_cols > MAX_EFFECT_COLUMNS) eff_cols = MAX_EFFECT_COLUMNS;
                for (int c = 0; c < eff_cols; ++c) {
                    unsigned char en = note.EffNumber[c];
                    unsigned char ep = note.EffParam[c];
                    switch (en) {
                        case EF_SPEED:
                            if (ep == 0) ep = 1;
                            if (ep >= split_point) {
                                tempo = ep;
                            } else {
                                g_active = false;
                                speed = ep;
                            }
                            break;
                        case EF_GROOVE:
                            if (ep < (unsigned char)FTM_MAX_GROOVES && !local_groove.grooves[ep].empty()) {
                                g_active = true;
                                g_idx = (int)ep;
                                g_pos = 0;
                                speed = (unsigned int)local_groove.grooves[g_idx][0];
                            }
                            break;
                        case EF_JUMP:
                            jump_target = (int)ep;
                            break;
                        case EF_SKIP:
                            skip_target = (int)ep;
                            break;
                        case EF_HALT:
                            halted = true;
                            break;
                        default:
                            break;
                    }
                }
            }

            accum += 60L * (long)frame_rate;
            int dec = compute_sim_decrement(tempo, speed, frame_rate);
            int row_ticks = 0;
            do {
                accum -= dec;
                row_ticks++;
            } while (accum > 0 && row_ticks < 10000);
            elapsed_ms += (double)row_ticks * ms_per_tick;

            if (halted) {
                *intro_ms_out = 0;
                *loop_ms_out = 0;
                *total_ms_out = (uint64_t)llround(elapsed_ms);
                *is_looping_out = 0;
                ctx->doc.SelectTrack(orig_track);
                return 0;
            }

            if (jump_target >= 0) {
                frame = ((unsigned int)jump_target < num_frames) ? (unsigned int)jump_target : 0;
                row = (skip_target >= 0 && (unsigned int)skip_target < pat_len) ? (unsigned int)skip_target : 0;
            } else if (skip_target >= 0) {
                frame = (frame + 1 < num_frames) ? (frame + 1) : 0;
                row = ((unsigned int)skip_target < pat_len) ? (unsigned int)skip_target : 0;
            } else {
                row++;
                if (row >= pat_len) {
                    row = 0;
                    frame = (frame + 1 < num_frames) ? (frame + 1) : 0;
                }
            }
        }

        ctx->doc.SelectTrack(orig_track);
        return -1;
    } catch (...) {
        ctx->doc.SelectTrack(orig_track);
        return -1;
    }
}

void ftm_render_stereo(void *handle, int16_t *out_stereo, uint32_t stereo_frames) {
    if (!handle || !out_stereo || stereo_frames == 0) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    const uint32_t MAX_PULL_CHUNK = 512;
    if (ctx->mono_scratch.size() < MAX_PULL_CHUNK) {
        ctx->mono_scratch.resize(MAX_PULL_CHUNK, 0);
    }

    uint32_t done = 0;
    while (done < stereo_frames) {
        if (ctx->sg.trackerController() && ctx->sg.trackerController()->isHalted()) {
            try {
                ctx->sg.stopTracker();
                ctx->doc.SelectTrack((unsigned int)ctx->current_track);
                ctx->sg.setDocument(&ctx->doc);
                ctx->sg.trackerController()->startAt(0, 0);
                ftm_set_mute_mask(ctx, ctx->last_mute_mask);
                ctx->sg.startTracker();
            } catch (...) {
            }
        }
        uint32_t chunk = stereo_frames - done;
        if (chunk > MAX_PULL_CHUNK) chunk = MAX_PULL_CHUNK;
        memset(ctx->mono_scratch.data(), 0, chunk * sizeof(int16_t));
        try {
            ctx->sink.pull(ctx->mono_scratch.data(), chunk);
        } catch (...) {
            memset(ctx->mono_scratch.data(), 0, chunk * sizeof(int16_t));
        }
        for (uint32_t i = 0; i < chunk; ++i) {
            int16_t s = ctx->mono_scratch[i];
            out_stereo[(done + i) * 2] = s;
            out_stereo[(done + i) * 2 + 1] = s;
        }
        done += chunk;
    }
}

int ftm_get_channel_waveforms(void *handle, float *out, int max_channels, int samples_per_ch) {
    if (!handle || !out || max_channels <= 0 || samples_per_ch <= 0) return 0;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    const std::vector<int> &chs = ctx->doc.getChannelsFromChip();
    int n = (int)chs.size();
    if (n > max_channels) n = max_channels;
    int copy_n = samples_per_ch < FTM_SCOPE_SAMPLES ? samples_per_ch : FTM_SCOPE_SAMPLES;
    for (int i = 0; i < n; ++i) {
        float *row = out + (size_t)i * (size_t)samples_per_ch;
        bool muted = (i < 32) && (((ctx->last_mute_mask >> i) & 1u) != 0);
        int chan_id = chs[(size_t)i];
        if (muted || chan_id < 0 || chan_id >= FTM_SCOPE_MAX_CHANS) {
            memset(row, 0, (size_t)samples_per_ch * sizeof(float));
        } else {
            memcpy(row, g_scope.latest_norm[chan_id], (size_t)copy_n * sizeof(float));
            if (samples_per_ch > copy_n) {
                memset(row + copy_n, 0, (size_t)(samples_per_ch - copy_n) * sizeof(float));
            }
        }
    }
    return n;
}


void ftm_scope_record_note(int ch, int note, int octave, int vol) {
    if (ch < 0 || ch >= MAX_CHANNELS) return;
    /* FamiTrackerTypes.h: NONE=0, C=1..B=12, RELEASE=13, HALT=14 */
    if (note >= 1 && note <= 12) {
        int midi = (octave + 1) * 12 + (note - 1);
        if (midi < 12) midi = 12;
        if (midi > 115) midi = 115;
        float v = (vol >= 0 && vol < 16) ? ((float)vol / 15.0f) : 0.85f;
        if (v < 0.25f) v = 0.25f;
        if (v > 1.0f) v = 1.0f;
        g_scope.latched_midi[ch] = (float)midi;
        g_scope.latched_vel[ch] = v;
        g_scope.note_gen[ch] = (g_scope.note_gen[ch] + 1u) & 0xFFFFu;
    } else if (note == 13 || note == 14) {
        g_scope.latched_midi[ch] = -1.0f;
        g_scope.latched_vel[ch] = 0.0f;
    } else if (vol >= 0 && vol < 16 && g_scope.latched_midi[ch] >= 12.0f) {
        if (vol == 0) {
            g_scope.latched_midi[ch] = -1.0f;
            g_scope.latched_vel[ch] = 0.0f;
        } else {
            g_scope.latched_vel[ch] = ((float)vol / 15.0f);
        }
    }
}
int ftm_get_channel_notes(void *handle, float *out, int max_channels) {
    if (!handle || !out || max_channels <= 0) return 0;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    const std::vector<int> &chs = ctx->doc.getChannelsFromChip();
    int n = (int)chs.size();
    if (n > max_channels) n = max_channels;
    if (n > MAX_CHANNELS) n = MAX_CHANNELS;

    for (int i = 0; i < n; ++i) {
        bool muted = (i < 32) && (((ctx->last_mute_mask >> i) & 1u) != 0);
        if (muted || g_scope.latched_midi[i] < 12.0f) {
            out[i * 3] = -1.0f;
            out[i * 3 + 1] = 0.0f;
            out[i * 3 + 2] = 0.0f;
        } else {
            out[i * 3] = g_scope.latched_midi[i];
            out[i * 3 + 1] = g_scope.latched_vel[i];
            out[i * 3 + 2] = (float)(g_scope.note_gen[i] + 1u);
        }
    }
    return n;
}

int ftm_extract_notes(
    void *handle,
    int track_index,
    float *out_events,
    int max_events,
    uint64_t *loop_start_ms_out,
    uint64_t *total_ms_out
) {
    if (!handle || !out_events || max_events <= 0 || !loop_start_ms_out || !total_ms_out) return 0;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    if (track_index < 0 || track_index >= (int)ctx->doc.GetTrackCount()) return 0;

    unsigned int orig_track = ctx->doc.GetSelectedTrack();
    try {
        ctx->doc.SelectTrack((unsigned int)track_index);

        unsigned int num_frames = ctx->doc.GetFrameCount();
        unsigned int pat_len = ctx->doc.GetPatternLength();
        int channels = ctx->doc.GetAvailableChannels();
        if (channels < 0) channels = 0;
        if (channels > MAX_CHANNELS) channels = MAX_CHANNELS;
        unsigned int frame_rate = ctx->doc.GetFrameRate();
        if (frame_rate == 0) frame_rate = 60;
        unsigned int split_point = ctx->doc.GetSpeedSplitPoint();

        if (num_frames == 0 || pat_len == 0) {
            ctx->doc.SelectTrack(orig_track);
            return 0;
        }

        const std::vector<int> &chs = ctx->doc.getChannelsFromChip();

        DocGrooveData local_groove;
        {
            std::lock_guard<std::mutex> lock(g_groove_mutex);
            auto it = g_groove_registry.find(&ctx->doc);
            if (it != g_groove_registry.end()) {
                local_groove = it->second;
            }
        }
        bool g_active = false;
        int g_idx = 0;
        int g_pos = -1;
        unsigned int tempo = ctx->doc.GetSongTempo();
        unsigned int speed = ctx->doc.GetSongSpeed();
        if (speed == 0) speed = 6;
        if ((unsigned int)track_index < MAX_TRACKS
            && local_groove.track_uses_groove[track_index]
            && speed < (unsigned int)FTM_MAX_GROOVES
            && !local_groove.grooves[speed].empty()) {
            g_active = true;
            g_idx = (int)speed;
            g_pos = -1;
            speed = (unsigned int)local_groove.grooves[g_idx][0];
        }

        const double ms_per_tick = 1000.0 / (double)frame_rate;
        double elapsed_ms = 0.0;
        long accum = 0;
        unsigned int frame = 0;
        unsigned int row = 0;

        struct ActiveNote {
            bool on = false;
            int midi = 0;
            float vel = 0.8f;
            double start_ms = 0.0;
        };
        ActiveNote active[MAX_CHANNELS];
        int out_count = 0;

        auto flush_note = [&](int ch, double end_ms) {
            if (!active[ch].on) return;
            active[ch].on = false;
            if (out_count >= max_events) return;
            double dur = end_ms - active[ch].start_ms;
            if (dur < 15.0) end_ms = active[ch].start_ms + 15.0;
            out_events[out_count * 5 + 0] = (float)ch;
            out_events[out_count * 5 + 1] = (float)active[ch].midi;
            out_events[out_count * 5 + 2] = active[ch].vel;
            out_events[out_count * 5 + 3] = (float)active[ch].start_ms;
            out_events[out_count * 5 + 4] = (float)end_ms;
            out_count++;
        };

        std::unordered_map<uint64_t, double> visited;
        visited.reserve(2048);

        uint64_t loop_start_ms = 0;
        const int max_rows = 24000;
        for (int step = 0; step < max_rows; ++step) {
            uint64_t key = ((uint64_t)frame << 16) | (uint64_t)row;
            auto seen = visited.find(key);
            if (seen != visited.end()) {
                loop_start_ms = (uint64_t)llround(seen->second);
                break;
            }
            visited.emplace(key, elapsed_ms);

            if (g_active && !local_groove.grooves[g_idx].empty()) {
                g_pos = (g_pos + 1) % (int)local_groove.grooves[g_idx].size();
                speed = (unsigned int)local_groove.grooves[g_idx][(size_t)g_pos];
            }

            int jump_target = -1;
            int skip_target = -1;
            bool halted = false;

            for (int ch = 0; ch < channels; ++ch) {
                stChanNote note;
                unsigned int pat = ctx->doc.GetPatternAtFrame(frame, ch);
                ctx->doc.GetDataAtPattern((unsigned int)track_index, pat, ch, row, &note);

                bool is_noise = ((size_t)ch < chs.size() && chs[(size_t)ch] == CHANID_NOISE);
                if (!is_noise) {
                    if (note.Note >= 1 && note.Note <= 12) {
                        flush_note(ch, elapsed_ms);
                        int midi = ((int)note.Octave + 1) * 12 + ((int)note.Note - 1);
                        if (midi < 12) midi = 12;
                        if (midi > 115) midi = 115;
                        float vel = (note.Vol < 16) ? ((float)note.Vol / 15.0f) : active[ch].vel;
                        if (vel < 0.25f) vel = 0.25f;
                        if (vel > 1.0f) vel = 1.0f;
                        active[ch].on = true;
                        active[ch].midi = midi;
                        active[ch].vel = vel;
                        active[ch].start_ms = elapsed_ms;
                    } else if (note.Note == 13 || note.Note == 14) {
                        flush_note(ch, elapsed_ms);
                    } else if (note.Vol < 16) {
                        if (note.Vol == 0) {
                            flush_note(ch, elapsed_ms);
                        } else {
                            active[ch].vel = ((float)note.Vol / 15.0f);
                        }
                    }
                }

                int eff_cols = (int)ctx->doc.GetEffColumns(ch) + 1;
                if (eff_cols > MAX_EFFECT_COLUMNS) eff_cols = MAX_EFFECT_COLUMNS;
                for (int c = 0; c < eff_cols; ++c) {
                    unsigned char en = note.EffNumber[c];
                    unsigned char ep = note.EffParam[c];
                    switch (en) {
                        case EF_SPEED:
                            if (ep == 0) ep = 1;
                            if (ep >= split_point) tempo = ep;
                            else { g_active = false; speed = ep; }
                            break;
                        case EF_GROOVE:
                            if (ep < (unsigned char)FTM_MAX_GROOVES && !local_groove.grooves[ep].empty()) {
                                g_active = true;
                                g_idx = (int)ep;
                                g_pos = 0;
                                speed = (unsigned int)local_groove.grooves[g_idx][0];
                            }
                            break;
                        case EF_JUMP: jump_target = (int)ep; break;
                        case EF_SKIP: skip_target = (int)ep; break;
                        case EF_HALT: halted = true; break;
                        default: break;
                    }
                }
            }

            accum += 60L * (long)frame_rate;
            int dec = compute_sim_decrement(tempo, speed, frame_rate);
            int row_ticks = 0;
            do {
                accum -= dec;
                row_ticks++;
            } while (accum > 0 && row_ticks < 10000);
            elapsed_ms += (double)row_ticks * ms_per_tick;

            if (halted) break;

            if (jump_target >= 0) {
                frame = ((unsigned int)jump_target < num_frames) ? (unsigned int)jump_target : 0;
                row = (skip_target >= 0 && (unsigned int)skip_target < pat_len) ? (unsigned int)skip_target : 0;
            } else if (skip_target >= 0) {
                frame = (frame + 1 < num_frames) ? (frame + 1) : 0;
                row = ((unsigned int)skip_target < pat_len) ? (unsigned int)skip_target : 0;
            } else {
                row++;
                if (row >= pat_len) {
                    row = 0;
                    frame++;
                    if (frame >= num_frames) {
                        frame = 0;
                    }
                }
            }
        }

        for (int ch = 0; ch < channels; ++ch) {
            flush_note(ch, elapsed_ms);
        }

        *loop_start_ms_out = loop_start_ms;
        *total_ms_out = (uint64_t)llround(elapsed_ms);
        ctx->doc.SelectTrack(orig_track);
        return out_count;
    } catch (...) {
        ctx->doc.SelectTrack(orig_track);
        return 0;
    }
}
}
