/* Namespace Blip_Buffer and emu2413 (OPLL_*) inside formatune-ftm-sys to avoid
 * linker collisions with libgme's copies of Blip_Buffer and emu2413. */
#ifndef FORMATUNE_FTM_PREFIX_H
#define FORMATUNE_FTM_PREFIX_H

#define Blip_Buffer Ftm_Blip_Buffer
#define Blip_Synth_ Ftm_Blip_Synth_
#define Blip_Synth  Ftm_Blip_Synth
#define Blip_Reader Ftm_Blip_Reader
#define blip_eq_t   Ftm_blip_eq_t

#define OPLL_calc            Ftm_OPLL_calc
#define OPLL_calc_stereo     Ftm_OPLL_calc_stereo
#define OPLL_copyPatch       Ftm_OPLL_copyPatch
#define OPLL_delete          Ftm_OPLL_delete
#define OPLL_dump2patch      Ftm_OPLL_dump2patch
#define OPLL_forceRefresh    Ftm_OPLL_forceRefresh
#define OPLL_getchanvol      Ftm_OPLL_getchanvol
#define OPLL_getDefaultPatch Ftm_OPLL_getDefaultPatch
#define OPLL_new             Ftm_OPLL_new
#define OPLL_patch2dump      Ftm_OPLL_patch2dump
#define OPLL_reset           Ftm_OPLL_reset
#define OPLL_reset_patch     Ftm_OPLL_reset_patch
#define OPLL_set_pan         Ftm_OPLL_set_pan
#define OPLL_set_quality     Ftm_OPLL_set_quality
#define OPLL_set_rate        Ftm_OPLL_set_rate
#define OPLL_setMask         Ftm_OPLL_setMask
#define OPLL_setPatch        Ftm_OPLL_setPatch
#define OPLL_toggleMask      Ftm_OPLL_toggleMask
#define OPLL_writeIO         Ftm_OPLL_writeIO
#define OPLL_writeReg        Ftm_OPLL_writeReg

#ifdef __cplusplus
extern "C" {
bool ftm_groove_init_track(const void *doc, unsigned int track, unsigned int frame_speed, unsigned int *out_speed);
bool ftm_groove_select(const void *doc, unsigned int groove_idx, unsigned int *out_speed);
void ftm_groove_disable(const void *doc);
bool ftm_groove_next_speed(const void *doc, unsigned int *out_speed);
void ftm_mark_natural_wrap(const void *doc);
bool ftm_take_natural_wrap(const void *doc);
}
#endif

#endif
