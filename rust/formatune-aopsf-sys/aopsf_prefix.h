#ifndef AOPSF_PREFIX_H
#define AOPSF_PREFIX_H

/* Prefix all external symbols in aopsf so it links alongside highly_experimental & sexypsf without collision */
#define psf_load_section              aopsf_psf_load_section
#define psf_start                     aopsf_psf_start
#define psf_gen                       aopsf_psf_gen
#define psf_stop                      aopsf_psf_stop
#define psf_command                   aopsf_psf_command

#define psf2_load_elf                 aopsf_psf2_load_elf
#define psf2_load_file                aopsf_psf2_load_file
#define psf2_start                    aopsf_psf2_start
#define psf2_gen                      aopsf_psf2_gen
#define psf2_stop                     aopsf_psf2_stop
#define psf2_command                  aopsf_psf2_command
#define psf2_get_loadaddr             aopsf_psf2_get_loadaddr
#define psf2_set_loadaddr             aopsf_psf2_set_loadaddr
#define psf2_register_readfile        aopsf_psf2_register_readfile

#define psx_get_state_size            aopsf_psx_get_state_size
#define psx_set_refresh               aopsf_psx_set_refresh
#define psx_get_last_error            aopsf_psx_get_last_error
#define psx_register_console_callback aopsf_psx_register_console_callback
#define psx_hw_init                   aopsf_psx_hw_init
#define psx_hw_slice                  aopsf_psx_hw_slice
#define ps2_hw_slice                  aopsf_ps2_hw_slice
#define psx_hw_frame                  aopsf_psx_hw_frame
#define ps2_hw_frame                  aopsf_ps2_hw_frame
#define psx_hw_runcounters            aopsf_psx_hw_runcounters
#define psx_hw_read                   aopsf_psx_hw_read
#define psx_hw_write                  aopsf_psx_hw_write
#define ps2_reschedule                aopsf_ps2_reschedule
#define psx_irq_set                   aopsf_psx_irq_set
#define psx_bios_hle                  aopsf_psx_bios_hle
#define psx_bios_exception            aopsf_psx_bios_exception
#define psx_iop_call                  aopsf_psx_iop_call
#define ProcessEventFlag              aopsf_ProcessEventFlag
#define printlog                      aopsf_printlog

#define ioptimer_lw                   aopsf_ioptimer_lw
#define ioptimer_sw                   aopsf_ioptimer_sw
#define ioptimer_set_rates            aopsf_ioptimer_set_rates
#define ioptimer_cycles_until_interrupt aopsf_ioptimer_cycles_until_interrupt
#define ioptimer_advance              aopsf_ioptimer_advance

#define mips_init                     aopsf_mips_init
#define mips_reset                    aopsf_mips_reset
#define mips_execute                  aopsf_mips_execute
#define mips_set_info                 aopsf_mips_set_info
#define mips_get_info                 aopsf_mips_get_info
#define mips_get_cause                aopsf_mips_get_cause
#define mips_get_status               aopsf_mips_get_status
#define mips_set_status               aopsf_mips_set_status
#define mips_get_ePC                  aopsf_mips_get_ePC
#define mips_get_icount               aopsf_mips_get_icount
#define mips_set_icount               aopsf_mips_set_icount
#define mips_shorten_frame            aopsf_mips_shorten_frame
#define mips_exception                aopsf_mips_exception
#define mips_stop                     aopsf_mips_stop
#define mips_set_cp0r                 aopsf_mips_set_cp0r
#define mips_commit_delayed_load      aopsf_mips_commit_delayed_load
#define mips_delayed_branch           aopsf_mips_delayed_branch
#define mips_set_pc                   aopsf_mips_set_pc
#define mips_advance_pc               aopsf_mips_advance_pc
#define mips_load                     aopsf_mips_load
#define mips_delayed_load             aopsf_mips_delayed_load
#define LIM                           aopsf_LIM
#define BOUNDS                        aopsf_BOUNDS
#define Lm_E                          aopsf_Lm_E
#define mips_dasm                     aopsf_mips_dasm
#define psxcpu_get_info               aopsf_psxcpu_get_info
#define DasmMIPS                      aopsf_DasmMIPS
#define logerror                      aopsf_logerror
#define GTELOG                        aopsf_GTELOG
#define r3000dis                      aopsf_r3000dis

#define program_read_byte_32le        aopsf_program_read_byte_32le
#define program_read_word_32le        aopsf_program_read_word_32le
#define program_read_dword_32le       aopsf_program_read_dword_32le
#define program_write_byte_32le       aopsf_program_write_byte_32le
#define program_write_word_32le       aopsf_program_write_word_32le
#define program_write_dword_32le      aopsf_program_write_dword_32le

#define spu_init                      aopsf_spu_init
#define spu_get_state_size            aopsf_spu_get_state_size
#define spu_clear_state               aopsf_spu_clear_state
#define spu_enable_reverb             aopsf_spu_enable_reverb
#define spu_enable_main               aopsf_spu_enable_main
#define spu_dma                       aopsf_spu_dma
#define spu_lh                        aopsf_spu_lh
#define spu_sh                        aopsf_spu_sh
#define spu_set_buffer                aopsf_spu_set_buffer
#define spu_advance                   aopsf_spu_advance
#define spu_flush                     aopsf_spu_flush
#define spu_render_ext                aopsf_spu_render_ext
#define spu_cycles_until_interrupt    aopsf_spu_cycles_until_interrupt
#define spu_interrupt_dma4            aopsf_spu_interrupt_dma4
#define spu_interrupt_dma7            aopsf_spu_interrupt_dma7

#define spucore_init                  aopsf_spucore_init
#define spucore_get_state_size        aopsf_spucore_get_state_size
#define spucore_clear_state           aopsf_spucore_clear_state
#define spucore_set_mem_size          aopsf_spucore_set_mem_size
#define spucore_render                aopsf_spucore_render
#define spucore_getflag               aopsf_spucore_getflag
#define spucore_setflag               aopsf_spucore_setflag
#define spucore_getreg                aopsf_spucore_getreg
#define spucore_setreg                aopsf_spucore_setreg
#define spucore_getreg_voice          aopsf_spucore_getreg_voice
#define spucore_setreg_voice          aopsf_spucore_setreg_voice
#define spucore_cycles_until_interrupt aopsf_spucore_cycles_until_interrupt

#endif /* AOPSF_PREFIX_H */
