/*
 * Minimal libmpg123-compatible C shim backed by dr_mp3 (Public Domain / MIT-0)
 * for vgmstream's VGM_USE_MPEG (FSB4/FSB5 MP3, standalone MP3, console MPEG streams).
 */

#ifdef _MSC_VER
#define _CRT_SECURE_NO_WARNINGS
#pragma warning(disable: 4018 4101 4244 4267 4996)
#endif

#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#define DR_MP3_IMPLEMENTATION
#define DR_MP3_FLOAT_OUTPUT
#define DR_MP3_NO_STDIO
#include "dr_mp3.h"

#include <mpg123.h>

struct mpg123_handle_struct {
    drmp3dec dec;
    uint8_t *feed;
    size_t feed_pos;
    size_t feed_len;
    size_t feed_cap;

    float *pcm;
    size_t pcm_pos; /* in floats */
    size_t pcm_len; /* in floats */
    size_t pcm_cap; /* in floats */

    long rate;
    int channels;
    int bitrate;
    int layer;
    int samples_per_frame;
    int format_announced;
};

static void feed_reset(mpg123_handle *h) {
    h->feed_pos = 0;
    h->feed_len = 0;
    h->pcm_pos = 0;
    h->pcm_len = 0;
    h->format_announced = 0;
    drmp3dec_init(&h->dec);
}

static int feed_push(mpg123_handle *h, const unsigned char *data, size_t len) {
    if (!data || len == 0) return 0;
    if (h->feed_pos > 0) {
        size_t rem = h->feed_len - h->feed_pos;
        if (rem > 0) {
            memmove(h->feed, h->feed + h->feed_pos, rem);
        }
        h->feed_len = rem;
        h->feed_pos = 0;
    }
    if (h->feed_len + len > h->feed_cap) {
        size_t new_cap = h->feed_cap ? h->feed_cap * 2 : 16384;
        while (new_cap < h->feed_len + len) new_cap *= 2;
        uint8_t *p = (uint8_t *)realloc(h->feed, new_cap);
        if (!p) return -1;
        h->feed = p;
        h->feed_cap = new_cap;
    }
    memcpy(h->feed + h->feed_len, data, len);
    h->feed_len += len;
    return 0;
}

static int pcm_push(mpg123_handle *h, const float *samples, size_t count) {
    if (!samples || count == 0) return 0;
    if (h->pcm_pos > 0) {
        size_t rem = h->pcm_len - h->pcm_pos;
        if (rem > 0) {
            memmove(h->pcm, h->pcm + h->pcm_pos, rem * sizeof(float));
        }
        h->pcm_len = rem;
        h->pcm_pos = 0;
    }
    if (h->pcm_len + count > h->pcm_cap) {
        size_t new_cap = h->pcm_cap ? h->pcm_cap * 2 : 8192;
        while (new_cap < h->pcm_len + count) new_cap *= 2;
        float *p = (float *)realloc(h->pcm, new_cap * sizeof(float));
        if (!p) return -1;
        h->pcm = p;
        h->pcm_cap = new_cap;
    }
    memcpy(h->pcm + h->pcm_len, samples, count * sizeof(float));
    h->pcm_len += count;
    return 0;
}

int mpg123_init(void) {
    return MPG123_OK;
}

void mpg123_exit(void) {
}

mpg123_handle *mpg123_new(const char *decoder, int *error) {
    (void)decoder;
    mpg123_handle *h = (mpg123_handle *)calloc(1, sizeof(mpg123_handle));
    if (!h) {
        if (error) *error = MPG123_OUT_OF_MEM;
        return NULL;
    }
    drmp3dec_init(&h->dec);
    if (error) *error = MPG123_OK;
    return h;
}

void mpg123_delete(mpg123_handle *mh) {
    if (!mh) return;
    free(mh->feed);
    free(mh->pcm);
    free(mh);
}

int mpg123_param(mpg123_handle *mh, int type, long value, double fvalue) {
    (void)mh;
    (void)type;
    (void)value;
    (void)fvalue;
    return MPG123_OK;
}

int mpg123_open_feed(mpg123_handle *mh) {
    if (!mh) return MPG123_BAD_HANDLE;
    feed_reset(mh);
    return MPG123_OK;
}

int mpg123_getformat(mpg123_handle *mh, long *rate, int *channels, int *encoding) {
    if (!mh) return MPG123_BAD_HANDLE;
    if (mh->rate <= 0 || mh->channels <= 0) return MPG123_NEED_MORE;
    if (rate) *rate = mh->rate;
    if (channels) *channels = mh->channels;
    if (encoding) *encoding = MPG123_ENC_FLOAT_32;
    return MPG123_OK;
}

int mpg123_info(mpg123_handle *mh, struct mpg123_frameinfo *mi) {
    if (!mh || !mi) return MPG123_BAD_HANDLE;
    memset(mi, 0, sizeof(*mi));
    mi->version = (mh->samples_per_frame == 1152 || mh->rate >= 32000) ? MPG123_1_0 : MPG123_2_0;
    mi->layer = (mh->layer >= 1 && mh->layer <= 3) ? mh->layer : 3;
    mi->rate = mh->rate;
    mi->mode = (mh->channels == 1) ? MPG123_M_MONO : MPG123_M_STEREO;
    mi->bitrate = mh->bitrate;
    mi->vbr = MPG123_CBR;
    return MPG123_OK;
}

off_t mpg123_feedseek(mpg123_handle *mh, off_t sampleoff, int whence, off_t *input_offset) {
    (void)sampleoff;
    (void)whence;
    if (!mh) return MPG123_ERR;
    feed_reset(mh);
    if (input_offset) *input_offset = 0;
    return 0;
}

int mpg123_decode(
    mpg123_handle *mh,
    const unsigned char *inmemory,
    size_t inmemsize,
    void *outmemory,
    size_t outmemsize,
    size_t *done
) {
    if (done) *done = 0;
    if (!mh) return MPG123_BAD_HANDLE;

    if (inmemory && inmemsize > 0) {
        if (feed_push(mh, inmemory, inmemsize) != 0) {
            return MPG123_OUT_OF_MEM;
        }
    }

    /* Decode frames if we haven't announced format or don't have enough PCM yet */
    while (!mh->format_announced || (outmemory && outmemsize > 0 && (mh->pcm_len - mh->pcm_pos) * sizeof(float) < outmemsize)) {
        size_t avail = mh->feed_len - mh->feed_pos;
        if (avail == 0) {
            break;
        }

        float frame_pcm[DRMP3_MAX_SAMPLES_PER_FRAME];
        drmp3dec_frame_info info;
        memset(&info, 0, sizeof(info));

        int samples = drmp3dec_decode_frame(
            &mh->dec,
            mh->feed + mh->feed_pos,
            (int)avail,
            frame_pcm,
            &info
        );

        if (info.frame_bytes <= 0) {
            /* Need more bytes to complete a frame */
            break;
        }

        mh->feed_pos += (size_t)info.frame_bytes;

        if (samples > 0 && info.channels > 0 && info.sample_rate > 0) {
            int first_format = !mh->format_announced;
            mh->rate = (long)info.sample_rate;
            mh->channels = info.channels;
            mh->bitrate = info.bitrate_kbps;
            mh->layer = (info.layer >= 1 && info.layer <= 3) ? info.layer : 3;
            mh->samples_per_frame = samples;

            if (pcm_push(mh, frame_pcm, (size_t)samples * (size_t)info.channels) != 0) {
                return MPG123_OUT_OF_MEM;
            }

            if (first_format) {
                mh->format_announced = 1;
                return MPG123_NEW_FORMAT;
            }
        }
    }

    if (outmemory && outmemsize > 0) {
        size_t avail_bytes = (mh->pcm_len - mh->pcm_pos) * sizeof(float);
        if (avail_bytes == 0) {
            return MPG123_NEED_MORE;
        }
        size_t to_copy = avail_bytes < outmemsize ? avail_bytes : outmemsize;
        /* Keep float alignment */
        to_copy -= (to_copy % sizeof(float));
        if (to_copy > 0) {
            memcpy(outmemory, mh->pcm + mh->pcm_pos, to_copy);
            mh->pcm_pos += to_copy / sizeof(float);
            if (done) *done = to_copy;
        }
        return MPG123_OK;
    }

    return mh->format_announced ? MPG123_OK : MPG123_NEED_MORE;
}

/* -------------------------------------------------------------------------
 * Direct dr_mp3 C bridge for standalone .mp3 playback in Formatune
 * ------------------------------------------------------------------------- */

typedef struct {
    drmp3 mp3;
    uint32_t sample_rate;
    uint32_t channels;
    uint64_t total_frames;
} FormatuneMp3;

void *drmp3_bridge_open(
    const uint8_t *data,
    size_t size,
    uint32_t *out_sample_rate,
    uint32_t *out_channels,
    uint64_t *out_total_frames
) {
    if (!data || size < 16) return NULL;
    FormatuneMp3 *ctx = (FormatuneMp3 *)calloc(1, sizeof(FormatuneMp3));
    if (!ctx) return NULL;
    if (!drmp3_init_memory(&ctx->mp3, data, size, NULL)) {
        free(ctx);
        return NULL;
    }
    ctx->sample_rate = ctx->mp3.sampleRate;
    ctx->channels = ctx->mp3.channels;
    ctx->total_frames = (uint64_t)drmp3_get_pcm_frame_count(&ctx->mp3);
    if (out_sample_rate) *out_sample_rate = ctx->sample_rate;
    if (out_channels) *out_channels = ctx->channels;
    if (out_total_frames) *out_total_frames = ctx->total_frames;
    return ctx;
}

uint64_t drmp3_bridge_read_f32(void *handle, float *out, uint64_t frames) {
    if (!handle || !out || frames == 0) return 0;
    FormatuneMp3 *ctx = (FormatuneMp3 *)handle;
    return (uint64_t)drmp3_read_pcm_frames_f32(&ctx->mp3, (drmp3_uint64)frames, out);
}

int drmp3_bridge_seek(void *handle, uint64_t frame_index) {
    if (!handle) return 0;
    FormatuneMp3 *ctx = (FormatuneMp3 *)handle;
    return drmp3_seek_to_pcm_frame(&ctx->mp3, (drmp3_uint64)frame_index) ? 1 : 0;
}

void drmp3_bridge_close(void *handle) {
    if (!handle) return;
    FormatuneMp3 *ctx = (FormatuneMp3 *)handle;
    drmp3_uninit(&ctx->mp3);
    free(ctx);
}
