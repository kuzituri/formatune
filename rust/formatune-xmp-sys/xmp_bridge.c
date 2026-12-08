#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "xmp.h"

typedef struct {
    char name[XMP_NAME_SIZE];
    char type[XMP_NAME_SIZE];
    int channels;
    int num_sequences;
    int total_time_ms;
    int bpm;
    int speed;
    int patterns;
} xmp_summary_t;

int xmp_bridge_get_summary(xmp_context ctx, int seq_index, xmp_summary_t *out) {
    if (!ctx || !out) return -1;
    memset(out, 0, sizeof(*out));
    struct xmp_module_info mi;
    xmp_get_module_info(ctx, &mi);
    if (!mi.mod) return -1;

    strncpy(out->name, mi.mod->name, XMP_NAME_SIZE - 1);
    strncpy(out->type, mi.mod->type, XMP_NAME_SIZE - 1);
    out->channels = mi.mod->chn;
    out->num_sequences = mi.num_sequences > 0 ? mi.num_sequences : 1;
    out->bpm = mi.mod->bpm;
    out->speed = mi.mod->spd;
    out->patterns = mi.mod->pat;
    if (mi.seq_data && seq_index >= 0 && seq_index < mi.num_sequences) {
        out->total_time_ms = mi.seq_data[seq_index].duration;
    } else {
        struct xmp_frame_info fi;
        xmp_get_frame_info(ctx, &fi);
        out->total_time_ms = fi.total_time;
    }
    return 0;
}

int xmp_bridge_get_seq_entry(xmp_context ctx, int seq_index) {
    if (!ctx) return 0;
    struct xmp_module_info mi;
    xmp_get_module_info(ctx, &mi);
    if (mi.seq_data && seq_index >= 0 && seq_index < mi.num_sequences) {
        return mi.seq_data[seq_index].entry_point;
    }
    return 0;
}
