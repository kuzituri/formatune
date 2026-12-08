/*
 * Headless, pull-based C bridge for famitracker-cx (FamiTracker .ftm player, GPL-2.0).
 */

#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <algorithm>
#include <exception>
#include <vector>

#include "core/io.hpp"
#include "core/soundsink.hpp"
#include "famitracker-core/FtmDocument.hpp"
#include "famitracker-core/SoundGen.hpp"
#include "famitracker-core/TrackerChannel.h"
#include "famitracker-core/TrackerController.hpp"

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

    explicit FtmContext(int sr) : sink(sr), current_track(0) {}
};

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
        ctx->doc.SelectTrack(0);
        ctx->sg.setSoundSink(&ctx->sink);
        ctx->sg.setDocument(&ctx->doc);
        ctx->sg.trackerController()->startAt(0, 0);
        ctx->sg.startTracker();
        ctx->current_track = 0;
        return ctx;
    } catch (const std::exception &e) {
        copy_cstr(err_out, err_cap, e.what());
        delete ctx;
        return nullptr;
    } catch (...) {
        copy_cstr(err_out, err_cap, "Unknown C++ exception");
        delete ctx;
        return nullptr;
    }
}

void ftm_close(void *handle) {
    if (!handle) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    ctx->sg.stopTracker();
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
    int n = ftm_channel_count(handle);
    TrackerController *tc = ctx->sg.trackerController();
    if (!tc) return;
    for (int i = 0; i < n; ++i) {
        bool muted = ((mask >> i) & 1u) != 0;
        tc->setMuted(i, muted);
    }
}

void ftm_render_stereo(void *handle, int16_t *out_stereo, uint32_t stereo_frames) {
    if (!handle || !out_stereo || stereo_frames == 0) return;
    FtmContext *ctx = reinterpret_cast<FtmContext *>(handle);
    if (ctx->mono_scratch.size() < stereo_frames) {
        ctx->mono_scratch.resize(stereo_frames, 0);
    }
    memset(ctx->mono_scratch.data(), 0, stereo_frames * sizeof(int16_t));
    try {
        ctx->sink.pull(ctx->mono_scratch.data(), stereo_frames);
    } catch (...) {
        memset(ctx->mono_scratch.data(), 0, stereo_frames * sizeof(int16_t));
    }
    for (uint32_t i = 0; i < stereo_frames; ++i) {
        int16_t s = ctx->mono_scratch[i];
        out_stereo[i * 2] = s;
        out_stereo[i * 2 + 1] = s;
    }
}

} // extern "C"
