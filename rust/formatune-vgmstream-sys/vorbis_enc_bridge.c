#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#include <ogg/ogg.h>
#include <vorbis/codec.h>
#include <vorbis/vorbisenc.h>

typedef int (*formatune_vorbis_write_cb)(void *user_data, const uint8_t *data, size_t len);

typedef struct {
    ogg_stream_state os;
    vorbis_info vi;
    vorbis_comment vc;
    vorbis_dsp_state vd;
    vorbis_block vb;
    int channels;
    int initialized_dsp;
    int initialized_ogg;
    formatune_vorbis_write_cb write_cb;
    void *user_data;
} FormatuneVorbisEnc;

static int flush_ogg_pages(FormatuneVorbisEnc *enc, int force_flush) {
    ogg_page og;
    for (;;) {
        int res = force_flush ? ogg_stream_flush(&enc->os, &og) : ogg_stream_pageout(&enc->os, &og);
        if (res == 0) {
            break;
        }
        if (og.header_len > 0) {
            if (enc->write_cb(enc->user_data, og.header, (size_t)og.header_len) != 0) {
                return -1;
            }
        }
        if (og.body_len > 0) {
            if (enc->write_cb(enc->user_data, og.body, (size_t)og.body_len) != 0) {
                return -1;
            }
        }
    }
    return 0;
}

static int drain_vorbis_blocks(FormatuneVorbisEnc *enc) {
    ogg_packet op;
    while (vorbis_analysis_blockout(&enc->vd, &enc->vb) == 1) {
        vorbis_analysis(&enc->vb, NULL);
        vorbis_bitrate_addblock(&enc->vb);

        while (vorbis_bitrate_flushpacket(&enc->vd, &op)) {
            ogg_stream_packetin(&enc->os, &op);
            if (flush_ogg_pages(enc, 0) != 0) {
                return -1;
            }
        }
    }
    return 0;
}

void *formatune_vorbis_enc_create(
    int sample_rate,
    int channels,
    float quality,
    const char *title,
    const char *artist,
    const char *album,
    formatune_vorbis_write_cb write_cb,
    void *user_data
) {
    if (!write_cb || sample_rate <= 0 || channels <= 0 || channels > 2) {
        return NULL;
    }

    FormatuneVorbisEnc *enc = (FormatuneVorbisEnc *)calloc(1, sizeof(FormatuneVorbisEnc));
    if (!enc) {
        return NULL;
    }
    enc->channels = channels;
    enc->write_cb = write_cb;
    enc->user_data = user_data;

    vorbis_info_init(&enc->vi);
    if (quality < -0.1f) quality = -0.1f;
    if (quality > 1.0f) quality = 1.0f;

    if (vorbis_encode_init_vbr(&enc->vi, (long)channels, (long)sample_rate, quality) != 0) {
        vorbis_info_clear(&enc->vi);
        free(enc);
        return NULL;
    }

    vorbis_comment_init(&enc->vc);
    vorbis_comment_add_tag(&enc->vc, "ENCODER", "Formatune");
    if (title && title[0] != '\0') {
        vorbis_comment_add_tag(&enc->vc, "TITLE", title);
    }
    if (artist && artist[0] != '\0') {
        vorbis_comment_add_tag(&enc->vc, "ARTIST", artist);
    }
    if (album && album[0] != '\0') {
        vorbis_comment_add_tag(&enc->vc, "ALBUM", album);
    }

    if (vorbis_analysis_init(&enc->vd, &enc->vi) != 0) {
        vorbis_comment_clear(&enc->vc);
        vorbis_info_clear(&enc->vi);
        free(enc);
        return NULL;
    }
    vorbis_block_init(&enc->vd, &enc->vb);
    enc->initialized_dsp = 1;

    /* Deterministic non-zero serial number for Ogg logical bitstream */
    ogg_stream_init(&enc->os, 0x46544E31);
    enc->initialized_ogg = 1;

    ogg_packet header;
    ogg_packet header_comm;
    ogg_packet header_code;
    vorbis_analysis_headerout(&enc->vd, &enc->vc, &header, &header_comm, &header_code);
    ogg_stream_packetin(&enc->os, &header);
    ogg_stream_packetin(&enc->os, &header_comm);
    ogg_stream_packetin(&enc->os, &header_code);

    if (flush_ogg_pages(enc, 1) != 0) {
        ogg_stream_clear(&enc->os);
        vorbis_block_clear(&enc->vb);
        vorbis_dsp_clear(&enc->vd);
        vorbis_comment_clear(&enc->vc);
        vorbis_info_clear(&enc->vi);
        free(enc);
        return NULL;
    }

    return enc;
}

int formatune_vorbis_enc_write_i16(void *handle, const int16_t *pcm, size_t frames) {
    if (!handle || !pcm || frames == 0) {
        return 0;
    }
    FormatuneVorbisEnc *enc = (FormatuneVorbisEnc *)handle;
    float **buffer = vorbis_analysis_buffer(&enc->vd, (int)frames);
    if (!buffer) {
        return -1;
    }

    const float scale = 1.0f / 32768.0f;
    if (enc->channels == 2) {
        for (size_t i = 0; i < frames; i++) {
            buffer[0][i] = (float)pcm[i * 2] * scale;
            buffer[1][i] = (float)pcm[i * 2 + 1] * scale;
        }
    } else {
        for (size_t i = 0; i < frames; i++) {
            buffer[0][i] = (float)pcm[i] * scale;
        }
    }

    vorbis_analysis_wrote(&enc->vd, (int)frames);
    return drain_vorbis_blocks(enc);
}

int formatune_vorbis_enc_finish(void *handle) {
    if (!handle) {
        return -1;
    }
    FormatuneVorbisEnc *enc = (FormatuneVorbisEnc *)handle;
    vorbis_analysis_wrote(&enc->vd, 0);
    if (drain_vorbis_blocks(enc) != 0) {
        return -1;
    }
    return flush_ogg_pages(enc, 1);
}

void formatune_vorbis_enc_destroy(void *handle) {
    if (!handle) {
        return;
    }
    FormatuneVorbisEnc *enc = (FormatuneVorbisEnc *)handle;
    if (enc->initialized_ogg) {
        ogg_stream_clear(&enc->os);
    }
    if (enc->initialized_dsp) {
        vorbis_block_clear(&enc->vb);
        vorbis_dsp_clear(&enc->vd);
    }
    vorbis_comment_clear(&enc->vc);
    vorbis_info_clear(&enc->vi);
    free(enc);
}
