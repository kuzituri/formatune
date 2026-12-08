#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "ao.h"
#include "cpuintrf.h"
#include "psx.h"
#include "psx_external.h"
#include "psx_internal.h"
#include "spu/spu.h"

typedef int (*fm_aopsf_readfile_cb)(void *ctx, const char *path, int offset, char *buf, int len);

typedef struct {
    PSX_STATE *psx;
} fm_aopsf_t;

static void copy_cstr(char *dst, size_t dst_cap, const char *src) {
    if (!dst || dst_cap == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    size_t len = strlen(src);
    if (len >= dst_cap) len = dst_cap - 1;
    memcpy(dst, src, len);
    dst[len] = '\0';
}

void *fm_aopsf_open(
    fm_aopsf_readfile_cb read_cb,
    void *read_ctx,
    uint32_t refresh_hz,
    char *err_out,
    size_t err_cap
) {
    if (err_out && err_cap > 0) err_out[0] = '\0';
    if (!read_cb) {
        copy_cstr(err_out, err_cap, "Missing VFS read callback");
        return NULL;
    }

    uint32_t state_size = psx_get_state_size(2);
    if (state_size < sizeof(PSX_STATE)) {
        copy_cstr(err_out, err_cap, "Invalid aopsf PSX_STATE size");
        return NULL;
    }

    PSX_STATE *psx = (PSX_STATE *)calloc(1, state_size);
    if (!psx) {
        copy_cstr(err_out, err_cap, "Out of memory allocating aopsf PSX_STATE");
        return NULL;
    }

    if (refresh_hz == 50 || refresh_hz == 60) {
        psx_set_refresh(psx, refresh_hz);
    }
    psf2_register_readfile(psx, read_cb, read_ctx);

    if (read_cb(read_ctx, "psf2.irx", 0, NULL, 0) < 0) {
        copy_cstr(err_out, err_cap, "Invalid psf2.irx (missing from PSF2 filesystem)");
        free(psx);
        return NULL;
    }

    if (psf2_start(psx) != AO_SUCCESS) {
        const char *err = psx_get_last_error(psx);
        copy_cstr(err_out, err_cap, (err && err[0]) ? err : "psf2_start failed");
        psf2_stop(psx);
        free(psx);
        return NULL;
    }

    fm_aopsf_t *ctx = (fm_aopsf_t *)calloc(1, sizeof(fm_aopsf_t));
    if (!ctx) {
        psf2_stop(psx);
        free(psx);
        copy_cstr(err_out, err_cap, "Out of memory");
        return NULL;
    }
    ctx->psx = psx;
    return ctx;
}

void fm_aopsf_close(void *h) {
    if (!h) return;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    if (ctx->psx) {
        psf2_stop(ctx->psx);
        free(ctx->psx);
        ctx->psx = NULL;
    }
    free(ctx);
}

int fm_aopsf_render(void *h, int16_t *out_stereo, uint32_t frames) {
    if (!h || !out_stereo || frames == 0) return -1;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    int32_t rc = psf2_gen(ctx->psx, out_stereo, frames);
    return (rc == AO_SUCCESS) ? 0 : -1;
}

int fm_aopsf_restart(void *h) {
    if (!h) return -1;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    return (psf2_command(ctx->psx, COMMAND_RESTART, 0) == AO_SUCCESS) ? 0 : -1;
}

void fm_aopsf_set_reverb(void *h, int enabled) {
    if (!h) return;
    fm_aopsf_t *ctx = (fm_aopsf_t *)h;
    PSX_STATE *psx = ctx->psx;
    if (psx && psx->offset_to_spu > 0) {
        spu_enable_reverb(SPUSTATE, enabled ? 1 : 0);
    }
}
