/*
 * Fixed SVS (Square SeqVagStream) meta parser for Formatune.
 * Upstream vgmstream/src/meta/svs.c has `h.loop_start` commented out,
 * which disables looping on all SVS tracks. This restores proper loop_flag,
 * loop_start, and loop_end handling from the SVS header without modifying the submodule.
 */

#include "meta.h"
#include "coding.h"
#include "meta_utils.h"
#include "spu_utils.h"

VGMSTREAM* init_vgmstream_svs(STREAMFILE* sf) {
    if (!is_id32be(0x00, sf, "SVS\0"))
        return NULL;

    if (!check_extensions(sf, "bgm,svs"))
        return NULL;

    meta_header_t h = {
        .meta = meta_SVS,
    };

    uint32_t flags           = read_u32le(0x04, sf); /* bit 0: stereo?, bit 1: loop */
    int32_t loop_start_frame = read_s32le(0x08, sf); /* frame count (0x10 * ch) */
    int32_t loop_end_frame   = read_s32le(0x0c, sf); /* frame count */
    int pitch                = read_s32le(0x10, sf); /* usually 0x1000 = 48000 */

    h.stream_offset = 0x20;
    h.stream_size = get_streamfile_size(sf) - h.stream_offset;

    h.channels = 2;
    h.sample_rate = spu2_pitch_to_sample_rate_rounded(pitch);
    h.num_samples = ps_bytes_to_samples(h.stream_size, h.channels);

    h.loop_start = loop_start_frame * 28;
    h.loop_end   = loop_end_frame * 28;
    if (h.loop_end > h.num_samples) {
        h.loop_end = h.num_samples;
    }

    bool has_loop = ((flags & 0x02) != 0) || (loop_start_frame > 0);
    if (has_loop) {
        if (h.loop_start < 0) h.loop_start = 0;
        if (h.loop_end <= h.loop_start) {
            h.loop_end = h.num_samples;
        }
        h.loop_flag = (h.loop_end > h.loop_start);
    } else {
        h.loop_flag = false;
    }

    h.coding = coding_PSX;
    h.layout = layout_interleave;
    h.interleave = 0x10;

    h.sf = sf;
    h.open_stream = true;
    return alloc_metastream(&h);
}
