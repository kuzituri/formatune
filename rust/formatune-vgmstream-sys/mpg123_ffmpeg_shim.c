/*
 * Minimal libmpg123-compatible C shim backed by FFmpeg (libavcodec + libswresample)
 * for vgmstream's VGM_USE_MPEG (FSB3/4/5 MP3 and console MPEG streams).
 */

#ifdef _MSC_VER
#define _CRT_SECURE_NO_WARNINGS
#pragma warning(disable: 4018 4101 4244 4267 4996)
#endif

#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <libavutil/samplefmt.h>
#include <libswresample/swresample.h>

#include <mpg123.h>

struct mpg123_handle_struct {
    const AVCodec *codec;
    AVCodecContext *ctx;
    AVCodecParserContext *parser;
    AVPacket *pkt;
    AVFrame *frame;
    SwrContext *swr;
    int swr_rate;
    int swr_channels;
    enum AVSampleFormat swr_fmt;

    uint8_t *feed;
    size_t feed_pos;
    size_t feed_len;
    size_t feed_cap;

    float *pcm;
    size_t pcm_pos;
    size_t pcm_len;
    size_t pcm_cap;

    long rate;
    int channels;
    int bitrate;
    int layer;
    int samples_per_frame;
    int format_announced;
};

static int init_decoder(mpg123_handle *h) {
    if (!h->codec) {
        h->codec = avcodec_find_decoder(AV_CODEC_ID_MP3);
        if (!h->codec) return -1;
    }
    if (h->ctx) avcodec_free_context(&h->ctx);
    if (h->parser) {
        av_parser_close(h->parser);
        h->parser = NULL;
    }
    if (h->swr) swr_free(&h->swr);

    h->ctx = avcodec_alloc_context3(h->codec);
    if (!h->ctx) return -1;
    if (avcodec_open2(h->ctx, h->codec, NULL) < 0) {
        avcodec_free_context(&h->ctx);
        return -1;
    }
    h->parser = av_parser_init(AV_CODEC_ID_MP3);
    if (!h->parser) {
        avcodec_free_context(&h->ctx);
        return -1;
    }
    if (!h->pkt) h->pkt = av_packet_alloc();
    if (!h->frame) h->frame = av_frame_alloc();
    h->swr_rate = 0;
    h->swr_channels = 0;
    h->swr_fmt = AV_SAMPLE_FMT_NONE;
    return (h->pkt && h->frame) ? 0 : -1;
}

static void feed_reset(mpg123_handle *h) {
    h->feed_pos = 0;
    h->feed_len = 0;
    h->pcm_pos = 0;
    h->pcm_len = 0;
    h->format_announced = 0;
    init_decoder(h);
}

static int feed_push(mpg123_handle *h, const unsigned char *data, size_t len) {
    if (!data || len == 0) return 0;
    if (h->feed_pos > 0) {
        size_t rem = h->feed_len - h->feed_pos;
        if (rem > 0) memmove(h->feed, h->feed + h->feed_pos, rem);
        h->feed_len = rem;
        h->feed_pos = 0;
    }
    if (h->feed_len + len > h->feed_cap) {
        size_t new_cap = h->feed_cap ? h->feed_cap * 2 : 16384;
        while (new_cap < h->feed_len + len) new_cap *= 2;
        uint8_t *p = (uint8_t *)realloc(h->feed, new_cap + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!p) return -1;
        h->feed = p;
        h->feed_cap = new_cap;
    }
    memcpy(h->feed + h->feed_len, data, len);
    h->feed_len += len;
    memset(h->feed + h->feed_len, 0, AV_INPUT_BUFFER_PADDING_SIZE);
    return 0;
}

static int pcm_push(mpg123_handle *h, const float *samples, size_t count) {
    if (!samples || count == 0) return 0;
    if (h->pcm_pos > 0) {
        size_t rem = h->pcm_len - h->pcm_pos;
        if (rem > 0) memmove(h->pcm, h->pcm + h->pcm_pos, rem * sizeof(float));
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

static int drain_frames(mpg123_handle *h) {
    int got_any = 0;
    while (avcodec_receive_frame(h->ctx, h->frame) == 0) {
        int ch = h->frame->ch_layout.nb_channels;
        int sr = h->frame->sample_rate;
        int nb = h->frame->nb_samples;
        if (ch <= 0 || sr <= 0 || nb <= 0) {
            av_frame_unref(h->frame);
            continue;
        }
        if (!h->swr || h->swr_rate != sr || h->swr_channels != ch || h->swr_fmt != (enum AVSampleFormat)h->frame->format) {
            if (h->swr) swr_free(&h->swr);
            AVChannelLayout out_layout;
            av_channel_layout_default(&out_layout, ch);
            int rc = swr_alloc_set_opts2(
                &h->swr, &out_layout, AV_SAMPLE_FMT_FLT, sr,
                &h->frame->ch_layout, (enum AVSampleFormat)h->frame->format, sr, 0, NULL
            );
            av_channel_layout_uninit(&out_layout);
            if (rc < 0 || !h->swr || swr_init(h->swr) < 0) {
                av_frame_unref(h->frame);
                return -1;
            }
            h->swr_rate = sr;
            h->swr_channels = ch;
            h->swr_fmt = (enum AVSampleFormat)h->frame->format;
        }
        float *tmp = (float *)malloc((size_t)nb * (size_t)ch * sizeof(float));
        if (!tmp) {
            av_frame_unref(h->frame);
            return -1;
        }
        uint8_t *out_planes[1] = { (uint8_t *)tmp };
        int converted = swr_convert(h->swr, out_planes, nb, (const uint8_t **)h->frame->extended_data, nb);
        if (converted > 0) {
            h->rate = (long)sr;
            h->channels = ch;
            h->bitrate = (int)(h->ctx->bit_rate / 1000);
            h->layer = 3;
            h->samples_per_frame = converted;
            if (pcm_push(h, tmp, (size_t)converted * (size_t)ch) != 0) {
                free(tmp);
                av_frame_unref(h->frame);
                return -1;
            }
            got_any = 1;
        }
        free(tmp);
        av_frame_unref(h->frame);
    }
    return got_any;
}

int mpg123_init(void) { return MPG123_OK; }
void mpg123_exit(void) {}

mpg123_handle *mpg123_new(const char *decoder, int *error) {
    (void)decoder;
    mpg123_handle *h = (mpg123_handle *)calloc(1, sizeof(mpg123_handle));
    if (!h) {
        if (error) *error = MPG123_OUT_OF_MEM;
        return NULL;
    }
    if (init_decoder(h) != 0) {
        mpg123_delete(h);
        if (error) *error = MPG123_ERR;
        return NULL;
    }
    if (error) *error = MPG123_OK;
    return h;
}

void mpg123_delete(mpg123_handle *mh) {
    if (!mh) return;
    if (mh->swr) swr_free(&mh->swr);
    if (mh->frame) av_frame_free(&mh->frame);
    if (mh->pkt) av_packet_free(&mh->pkt);
    if (mh->parser) av_parser_close(mh->parser);
    if (mh->ctx) avcodec_free_context(&mh->ctx);
    free(mh->feed);
    free(mh->pcm);
    free(mh);
}

int mpg123_param(mpg123_handle *mh, int type, long value, double fvalue) {
    (void)mh; (void)type; (void)value; (void)fvalue;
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
    (void)sampleoff; (void)whence;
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
    if (!mh || !mh->ctx || !mh->parser) return MPG123_BAD_HANDLE;
    if (inmemory && inmemsize > 0) {
        if (feed_push(mh, inmemory, inmemsize) != 0) return MPG123_OUT_OF_MEM;
    }
    while (!mh->format_announced || (outmemory && outmemsize > 0 && (mh->pcm_len - mh->pcm_pos) * sizeof(float) < outmemsize)) {
        size_t avail = mh->feed_len - mh->feed_pos;
        if (avail == 0) break;
        uint8_t *pkt_data = NULL;
        int pkt_size = 0;
        int consumed = av_parser_parse2(
            mh->parser, mh->ctx, &pkt_data, &pkt_size,
            mh->feed + mh->feed_pos, (int)avail, AV_NOPTS_VALUE, AV_NOPTS_VALUE, 0
        );
        if (consumed < 0) break;
        mh->feed_pos += (size_t)consumed;
        if (pkt_size > 0 && pkt_data) {
            mh->pkt->data = pkt_data;
            mh->pkt->size = pkt_size;
            if (avcodec_send_packet(mh->ctx, mh->pkt) >= 0) {
                int got = drain_frames(mh);
                if (got < 0) return MPG123_OUT_OF_MEM;
                if (got > 0 && !mh->format_announced && mh->rate > 0 && mh->channels > 0) {
                    mh->format_announced = 1;
                    return MPG123_NEW_FORMAT;
                }
            }
        }
        if (consumed == 0 && pkt_size == 0) break;
    }
    if (outmemory && outmemsize > 0) {
        size_t avail_bytes = (mh->pcm_len - mh->pcm_pos) * sizeof(float);
        if (avail_bytes == 0) return MPG123_NEED_MORE;
        size_t to_copy = avail_bytes < outmemsize ? avail_bytes : outmemsize;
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