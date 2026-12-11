/*
 * Direct dr_flac C bridge for standalone .flac playback in Formatune.
 * Backed by dr_libs/dr_flac.h (Public Domain / MIT-0).
 */
#define DR_FLAC_IMPLEMENTATION
#include "dr_flac.h"

#include <stddef.h>
#include <stdint.h>

void *drflac_bridge_open(
    const uint8_t *data,
    size_t size,
    uint32_t *out_sample_rate,
    uint32_t *out_channels,
    uint32_t *out_bits_per_sample,
    uint64_t *out_total_frames
) {
    if (!data || size < 4) return NULL;
    drflac *flac = drflac_open_memory(data, size, NULL);
    if (!flac) return NULL;
    if (out_sample_rate) *out_sample_rate = flac->sampleRate;
    if (out_channels) *out_channels = flac->channels;
    if (out_bits_per_sample) *out_bits_per_sample = flac->bitsPerSample;
    if (out_total_frames) *out_total_frames = (uint64_t)flac->totalPCMFrameCount;
    return flac;
}

uint64_t drflac_bridge_read_f32(void *handle, float *out, uint64_t frames) {
    if (!handle || !out || frames == 0) return 0;
    return (uint64_t)drflac_read_pcm_frames_f32((drflac *)handle, (drflac_uint64)frames, out);
}

int drflac_bridge_seek(void *handle, uint64_t frame_index) {
    if (!handle) return 0;
    return drflac_seek_to_pcm_frame((drflac *)handle, (drflac_uint64)frame_index) ? 1 : 0;
}

void drflac_bridge_close(void *handle) {
    if (!handle) return;
    drflac_close((drflac *)handle);
}