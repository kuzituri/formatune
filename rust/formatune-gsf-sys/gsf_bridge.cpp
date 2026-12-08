#include <stdint.h>
#include <stdlib.h>
#include <string.h>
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
};

} // namespace

extern "C" {

void *gsf_create(const uint8_t *rom_data, uint32_t rom_size, uint32_t entry_point, uint32_t sample_rate) {
    if (!rom_data || rom_size == 0) return nullptr;
    GsfContext *ctx = new (std::nothrow) GsfContext();
    if (!ctx) return nullptr;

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

    int guard = 0;
    while (ctx->out.samples.size() < sample_count && guard < 128) {
        CPULoop(&ctx->gba, 250000);
        guard++;
    }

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

} // extern "C"
