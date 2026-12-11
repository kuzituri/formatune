/*
 * Direct FFmpeg (libavformat + libavcodec + libswresample) C bridge
 * for standalone audio playback in Formatune (FLAC, MP3, M4A/AAC/ALAC, Opus,
 * Vorbis, WMA, AIFF, CAF, APE, WavPack, TTA, TAK, etc.).
 */

#ifdef _MSC_VER
#define _CRT_SECURE_NO_WARNINGS
#pragma warning(disable: 4018 4101 4244 4267 4996)
#endif

#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/dict.h>
#include <libavutil/log.h>
#include <libavutil/mathematics.h>
#include <libavutil/samplefmt.h>
#include <libswresample/swresample.h>

#define FFMPEG_IO_BUF_SIZE 32768

typedef struct {
    uint32_t sample_rate;
    uint32_t channels;
    uint32_t bits_per_sample;
    uint64_t duration_ms;
    char codec_name[64];
    char format_name[64];
} FormatuneFfmpegInfo;

typedef struct {
    const uint8_t *data;
    size_t size;
    size_t pos;

    AVIOContext *avio;
    AVFormatContext *fmt_ctx;
    AVCodecContext *dec_ctx;
    SwrContext *swr;
    AVPacket *pkt;
    AVFrame *frame;

    int stream_index;
    uint32_t sample_rate;
    uint32_t channels;
    uint32_t bits_per_sample;
    uint64_t duration_ms;

    enum AVSampleFormat swr_in_fmt;
    int swr_in_rate;
    int swr_in_channels;

    float *pcm;
    size_t pcm_pos;
    size_t pcm_len;
    size_t pcm_cap;

    int eof;
} FormatuneFfmpeg;

static int mem_read_packet(void *opaque, uint8_t *buf, int buf_size) {
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)opaque;
    if (!ctx || buf_size <= 0) return AVERROR_EOF;
    if (ctx->pos >= ctx->size) return AVERROR_EOF;
    size_t rem = ctx->size - ctx->pos;
    size_t to_read = ((size_t)buf_size < rem) ? (size_t)buf_size : rem;
    memcpy(buf, ctx->data + ctx->pos, to_read);
    ctx->pos += to_read;
    return (int)to_read;
}

static int64_t mem_seek(void *opaque, int64_t offset, int whence) {
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)opaque;
    if (!ctx) return -1;
    if (whence == AVSEEK_SIZE) return (int64_t)ctx->size;
    int64_t base = 0;
    switch (whence & ~AVSEEK_FORCE) {
        case SEEK_SET: base = 0; break;
        case SEEK_CUR: base = (int64_t)ctx->pos; break;
        case SEEK_END: base = (int64_t)ctx->size; break;
        default: return -1;
    }
    int64_t next = base + offset;
    if (next < 0) return -1;
    if ((uint64_t)next > (uint64_t)ctx->size) next = (int64_t)ctx->size;
    ctx->pos = (size_t)next;
    return next;
}

static int pcm_reserve_and_append(FormatuneFfmpeg *ctx, const float *interleaved, size_t frames) {
    if (!interleaved || frames == 0) return 0;
    size_t ch = ctx->channels;
    if (ctx->pcm_pos > 0) {
        size_t rem = ctx->pcm_len - ctx->pcm_pos;
        if (rem > 0) memmove(ctx->pcm, ctx->pcm + ctx->pcm_pos * ch, rem * ch * sizeof(float));
        ctx->pcm_len = rem;
        ctx->pcm_pos = 0;
    }
    if (ctx->pcm_len + frames > ctx->pcm_cap) {
        size_t new_cap = ctx->pcm_cap ? ctx->pcm_cap * 2 : 4096;
        while (new_cap < ctx->pcm_len + frames) new_cap *= 2;
        float *p = (float *)realloc(ctx->pcm, new_cap * ch * sizeof(float));
        if (!p) return -1;
        ctx->pcm = p;
        ctx->pcm_cap = new_cap;
    }
    memcpy(ctx->pcm + ctx->pcm_len * ch, interleaved, frames * ch * sizeof(float));
    ctx->pcm_len += frames;
    return 0;
}

static int ensure_swr(FormatuneFfmpeg *ctx, const AVFrame *frame) {
    enum AVSampleFormat in_fmt = (enum AVSampleFormat)frame->format;
    int in_rate = frame->sample_rate > 0 ? frame->sample_rate : (int)ctx->sample_rate;
    int in_ch = frame->ch_layout.nb_channels > 0 ? frame->ch_layout.nb_channels : (int)ctx->channels;

    if (ctx->swr && ctx->swr_in_fmt == in_fmt && ctx->swr_in_rate == in_rate && ctx->swr_in_channels == in_ch) {
        return 0;
    }
    if (ctx->swr) swr_free(&ctx->swr);

    AVChannelLayout out_layout;
    av_channel_layout_default(&out_layout, (int)ctx->channels);

    AVChannelLayout in_layout;
    if (frame->ch_layout.nb_channels > 0) {
        av_channel_layout_copy(&in_layout, &frame->ch_layout);
    } else {
        av_channel_layout_default(&in_layout, in_ch);
    }

    int rc = swr_alloc_set_opts2(
        &ctx->swr, &out_layout, AV_SAMPLE_FMT_FLT, (int)ctx->sample_rate,
        &in_layout, in_fmt, in_rate, 0, NULL
    );
    av_channel_layout_uninit(&out_layout);
    av_channel_layout_uninit(&in_layout);

    if (rc < 0 || !ctx->swr || swr_init(ctx->swr) < 0) {
        if (ctx->swr) swr_free(&ctx->swr);
        return -1;
    }
    ctx->swr_in_fmt = in_fmt;
    ctx->swr_in_rate = in_rate;
    ctx->swr_in_channels = in_ch;
    return 0;
}

static int decode_more_frames(FormatuneFfmpeg *ctx) {
    while (1) {
        int rc = avcodec_receive_frame(ctx->dec_ctx, ctx->frame);
        if (rc == 0) {
            int nb = ctx->frame->nb_samples;
            if (nb > 0 && ensure_swr(ctx, ctx->frame) == 0) {
                int max_out = swr_get_out_samples(ctx->swr, nb);
                if (max_out < nb) max_out = nb;
                float *tmp = (float *)malloc((size_t)max_out * (size_t)ctx->channels * sizeof(float));
                if (!tmp) {
                    av_frame_unref(ctx->frame);
                    return -1;
                }
                uint8_t *out_planes[1] = { (uint8_t *)tmp };
                int converted = swr_convert(
                    ctx->swr, out_planes, max_out,
                    (const uint8_t **)ctx->frame->extended_data, nb
                );
                if (converted > 0) pcm_reserve_and_append(ctx, tmp, (size_t)converted);
                free(tmp);
            }
            av_frame_unref(ctx->frame);
            if (ctx->pcm_len > ctx->pcm_pos) return 1;
            continue;
        }
        if (rc == AVERROR_EOF) {
            ctx->eof = 1;
            return 0;
        }
        if (rc != AVERROR(EAGAIN)) return -1;
        if (ctx->eof) return 0;

        int read_rc = av_read_frame(ctx->fmt_ctx, ctx->pkt);
        if (read_rc < 0) {
            avcodec_send_packet(ctx->dec_ctx, NULL);
            ctx->eof = 1;
            continue;
        }
        if (ctx->pkt->stream_index == ctx->stream_index) {
            avcodec_send_packet(ctx->dec_ctx, ctx->pkt);
        }
        av_packet_unref(ctx->pkt);
    }
}

static void copy_str_trunc(char *dst, size_t cap, const char *src) {
    if (!dst || cap == 0) return;
    if (!src) { dst[0] = '\0'; return; }
    size_t n = strlen(src);
    if (n >= cap) n = cap - 1;
    memcpy(dst, src, n);
    dst[n] = '\0';
}

void ffmpeg_bridge_close(void *handle) {
    if (!handle) return;
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)handle;
    if (ctx->swr) swr_free(&ctx->swr);
    if (ctx->frame) av_frame_free(&ctx->frame);
    if (ctx->pkt) av_packet_free(&ctx->pkt);
    if (ctx->dec_ctx) avcodec_free_context(&ctx->dec_ctx);
    if (ctx->fmt_ctx) avformat_close_input(&ctx->fmt_ctx);
    if (ctx->avio) {
        av_freep(&ctx->avio->buffer);
        avio_context_free(&ctx->avio);
    }
    free(ctx->pcm);
    free(ctx);
}

void *ffmpeg_bridge_open(
    const uint8_t *data,
    size_t size,
    const char *file_name,
    FormatuneFfmpegInfo *out_info
) {
    if (!data || size < 4) return NULL;
    av_log_set_level(AV_LOG_QUIET);

    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)calloc(1, sizeof(FormatuneFfmpeg));
    if (!ctx) return NULL;
    ctx->data = data;
    ctx->size = size;
    ctx->pos = 0;
    ctx->stream_index = -1;
    ctx->swr_in_fmt = AV_SAMPLE_FMT_NONE;

    uint8_t *io_buf = (uint8_t *)av_malloc(FFMPEG_IO_BUF_SIZE);
    if (!io_buf) { ffmpeg_bridge_close(ctx); return NULL; }
    ctx->avio = avio_alloc_context(io_buf, FFMPEG_IO_BUF_SIZE, 0, ctx, mem_read_packet, NULL, mem_seek);
    if (!ctx->avio) { av_free(io_buf); ffmpeg_bridge_close(ctx); return NULL; }

    ctx->fmt_ctx = avformat_alloc_context();
    if (!ctx->fmt_ctx) { ffmpeg_bridge_close(ctx); return NULL; }
    ctx->fmt_ctx->pb = ctx->avio;
    ctx->fmt_ctx->flags |= AVFMT_FLAG_CUSTOM_IO;

    const char *url = (file_name && file_name[0]) ? file_name : "memory";
    if (avformat_open_input(&ctx->fmt_ctx, url, NULL, NULL) < 0) {
        ctx->fmt_ctx = NULL;
        ffmpeg_bridge_close(ctx);
        return NULL;
    }
    if (avformat_find_stream_info(ctx->fmt_ctx, NULL) < 0) {
        ffmpeg_bridge_close(ctx);
        return NULL;
    }

    const AVCodec *codec = NULL;
    int sidx = av_find_best_stream(ctx->fmt_ctx, AVMEDIA_TYPE_AUDIO, -1, -1, &codec, 0);
    if (sidx < 0 || !codec) { ffmpeg_bridge_close(ctx); return NULL; }
    ctx->stream_index = sidx;
    AVStream *st = ctx->fmt_ctx->streams[sidx];

    ctx->dec_ctx = avcodec_alloc_context3(codec);
    if (!ctx->dec_ctx) { ffmpeg_bridge_close(ctx); return NULL; }
    if (avcodec_parameters_to_context(ctx->dec_ctx, st->codecpar) < 0) {
        ffmpeg_bridge_close(ctx);
        return NULL;
    }
    if (avcodec_open2(ctx->dec_ctx, codec, NULL) < 0) {
        ffmpeg_bridge_close(ctx);
        return NULL;
    }

    ctx->pkt = av_packet_alloc();
    ctx->frame = av_frame_alloc();
    if (!ctx->pkt || !ctx->frame) { ffmpeg_bridge_close(ctx); return NULL; }

    int sr = ctx->dec_ctx->sample_rate > 0 ? ctx->dec_ctx->sample_rate : st->codecpar->sample_rate;
    int ch = ctx->dec_ctx->ch_layout.nb_channels > 0
        ? ctx->dec_ctx->ch_layout.nb_channels
        : st->codecpar->ch_layout.nb_channels;
    if (sr <= 0 || ch <= 0) { ffmpeg_bridge_close(ctx); return NULL; }
    if (ch > 8) ch = 8;

    ctx->sample_rate = (uint32_t)sr;
    ctx->channels = (uint32_t)ch;

    int bps = st->codecpar->bits_per_raw_sample;
    if (bps <= 0) bps = st->codecpar->bits_per_coded_sample;
    if (bps <= 0) bps = av_get_bits_per_sample(st->codecpar->codec_id);
    ctx->bits_per_sample = (bps > 0) ? (uint32_t)bps : 0;

    uint64_t dur_ms = 0;
    if (ctx->fmt_ctx->duration != AV_NOPTS_VALUE && ctx->fmt_ctx->duration > 0) {
        dur_ms = (uint64_t)(ctx->fmt_ctx->duration / 1000);
    } else if (st->duration != AV_NOPTS_VALUE && st->duration > 0 && st->time_base.den > 0) {
        AVRational ms_tb;
        ms_tb.num = 1;
        ms_tb.den = 1000;
        int64_t ms = av_rescale_q(st->duration, st->time_base, ms_tb);
        if (ms > 0) dur_ms = (uint64_t)ms;
    }
    ctx->duration_ms = dur_ms;

    if (out_info) {
        memset(out_info, 0, sizeof(*out_info));
        out_info->sample_rate = ctx->sample_rate;
        out_info->channels = ctx->channels;
        out_info->bits_per_sample = ctx->bits_per_sample;
        out_info->duration_ms = ctx->duration_ms;
        copy_str_trunc(out_info->codec_name, sizeof(out_info->codec_name), codec->name);
        copy_str_trunc(
            out_info->format_name,
            sizeof(out_info->format_name),
            ctx->fmt_ctx->iformat ? ctx->fmt_ctx->iformat->name : ""
        );
    }
    return ctx;
}

uint64_t ffmpeg_bridge_read_f32(void *handle, float *out, uint64_t frames) {
    if (!handle || !out || frames == 0) return 0;
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)handle;
    size_t ch = ctx->channels;
    uint64_t written = 0;
    while (written < frames) {
        size_t avail = ctx->pcm_len - ctx->pcm_pos;
        if (avail == 0) {
            int got = decode_more_frames(ctx);
            if (got <= 0) break;
            avail = ctx->pcm_len - ctx->pcm_pos;
            if (avail == 0) break;
        }
        uint64_t need = frames - written;
        size_t take = ((uint64_t)avail < need) ? avail : (size_t)need;
        memcpy(out + written * ch, ctx->pcm + ctx->pcm_pos * ch, take * ch * sizeof(float));
        ctx->pcm_pos += take;
        written += take;
    }
    return written;
}

int ffmpeg_bridge_seek_ms(void *handle, uint64_t ms) {
    if (!handle) return 0;
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)handle;
    int64_t target_ts = (int64_t)ms * 1000;
    int rc = avformat_seek_file(ctx->fmt_ctx, -1, INT64_MIN, target_ts, target_ts, AVSEEK_FLAG_BACKWARD);
    if (rc < 0 && ms == 0) {
        rc = av_seek_frame(ctx->fmt_ctx, ctx->stream_index, 0, AVSEEK_FLAG_BACKWARD);
    }
    avcodec_flush_buffers(ctx->dec_ctx);
    ctx->pcm_pos = 0;
    ctx->pcm_len = 0;
    ctx->eof = 0;
    return rc >= 0 ? 1 : 0;
}

int ffmpeg_bridge_seek_sample(void *handle, uint64_t target_sample) {
    if (!handle) return 0;
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)handle;
    if (!ctx->fmt_ctx || ctx->stream_index < 0 || ctx->sample_rate == 0) return 0;

    AVStream *st = ctx->fmt_ctx->streams[ctx->stream_index];
    AVRational sample_tb;
    sample_tb.num = 1;
    sample_tb.den = (int)ctx->sample_rate;

    int rc = -1;
    if (st && st->time_base.num > 0 && st->time_base.den > 0) {
        int64_t target_pts = av_rescale_q((int64_t)target_sample, sample_tb, st->time_base);
        rc = avformat_seek_file(ctx->fmt_ctx, ctx->stream_index, INT64_MIN, target_pts, target_pts, AVSEEK_FLAG_BACKWARD);
    }
    if (rc < 0) {
        int64_t target_us = av_rescale_q((int64_t)target_sample, sample_tb, AV_TIME_BASE_Q);
        rc = avformat_seek_file(ctx->fmt_ctx, -1, INT64_MIN, target_us, target_us, AVSEEK_FLAG_BACKWARD);
    }
    if (rc < 0) {
        rc = av_seek_frame(ctx->fmt_ctx, ctx->stream_index, 0, AVSEEK_FLAG_BACKWARD);
    }

    avcodec_flush_buffers(ctx->dec_ctx);
    ctx->pcm_pos = 0;
    ctx->pcm_len = 0;
    ctx->eof = 0;

    if (target_sample == 0) {
        return rc >= 0 ? 1 : 0;
    }

    /* Fine-align to exact target_sample by trimming any pre-roll decoded before target_sample */
    int64_t cur_sample = -1;
    while (!ctx->eof) {
        int got = avcodec_receive_frame(ctx->dec_ctx, ctx->frame);
        if (got == 0) {
            int nb = ctx->frame->nb_samples;
            if (cur_sample < 0) {
                int64_t pts = ctx->frame->best_effort_timestamp;
                if (pts != AV_NOPTS_VALUE && st && st->time_base.num > 0 && st->time_base.den > 0) {
                    cur_sample = av_rescale_q(pts, st->time_base, sample_tb);
                    if (cur_sample < 0) cur_sample = 0;
                } else {
                    cur_sample = 0;
                }
            }
            if (nb > 0 && (uint64_t)(cur_sample + nb) <= target_sample) {
                cur_sample += nb;
                av_frame_unref(ctx->frame);
                continue;
            }
            if (nb > 0 && ensure_swr(ctx, ctx->frame) == 0) {
                int max_out = swr_get_out_samples(ctx->swr, nb);
                if (max_out < nb) max_out = nb;
                float *tmp = (float *)malloc((size_t)max_out * (size_t)ctx->channels * sizeof(float));
                if (tmp) {
                    uint8_t *out_planes[1] = { (uint8_t *)tmp };
                    int converted = swr_convert(
                        ctx->swr,
                        out_planes,
                        max_out,
                        (const uint8_t **)ctx->frame->extended_data,
                        nb
                    );
                    if (converted > 0) {
                        size_t skip = 0;
                        if (cur_sample >= 0 && (uint64_t)cur_sample < target_sample) {
                            uint64_t diff = target_sample - (uint64_t)cur_sample;
                            skip = (diff < (uint64_t)converted) ? (size_t)diff : (size_t)converted;
                        }
                        size_t keep = (size_t)converted - skip;
                        if (keep > 0) {
                            size_t need = keep * (size_t)ctx->channels;
                            if (ctx->pcm_cap < need) {
                                float *grown = (float *)realloc(ctx->pcm, need * sizeof(float));
                                if (grown) {
                                    ctx->pcm = grown;
                                    ctx->pcm_cap = need;
                                }
                            }
                            if (ctx->pcm && ctx->pcm_cap >= need) {
                                memcpy(ctx->pcm, tmp + skip * (size_t)ctx->channels, need * sizeof(float));
                                ctx->pcm_pos = 0;
                                ctx->pcm_len = keep;
                            }
                        }
                    }
                    free(tmp);
                }
            }
            av_frame_unref(ctx->frame);
            break;
        }
        if (got == AVERROR_EOF) {
            ctx->eof = 1;
            break;
        }
        if (got != AVERROR(EAGAIN)) {
            break;
        }
        int rrc = av_read_frame(ctx->fmt_ctx, ctx->pkt);
        if (rrc < 0) {
            avcodec_send_packet(ctx->dec_ctx, NULL);
            continue;
        }
        if (ctx->pkt->stream_index == ctx->stream_index) {
            avcodec_send_packet(ctx->dec_ctx, ctx->pkt);
        }
        av_packet_unref(ctx->pkt);
    }

    return 1;
}

int ffmpeg_bridge_get_meta(void *handle, const char *key, char *out_buf, size_t out_cap) {
    if (!handle || !key || !out_buf || out_cap == 0) return 0;
    out_buf[0] = '\0';
    FormatuneFfmpeg *ctx = (FormatuneFfmpeg *)handle;
    AVDictionaryEntry *entry = NULL;
    if (ctx->fmt_ctx && ctx->fmt_ctx->metadata) {
        entry = av_dict_get(ctx->fmt_ctx->metadata, key, NULL, 0);
    }
    if (!entry && ctx->fmt_ctx && ctx->stream_index >= 0) {
        AVStream *st = ctx->fmt_ctx->streams[ctx->stream_index];
        if (st && st->metadata) {
            entry = av_dict_get(st->metadata, key, NULL, 0);
        }
    }
    if (!entry || !entry->value || !entry->value[0]) return 0;
    copy_str_trunc(out_buf, out_cap, entry->value);
    return 1;
}