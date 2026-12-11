use std::env;
use std::path::{Path, PathBuf};

fn patch_to_out_dir(src: &Path, dst: &Path, patch_fn: impl FnOnce(String) -> String) {
    let orig = std::fs::read_to_string(src)
        .unwrap_or_else(|e| panic!("read {}: {}", src.display(), e))
        .replace("\r\n", "\n");
    let updated = patch_fn(orig);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).expect("create patched_gme dir");
    }
    std::fs::write(dst, updated)
        .unwrap_or_else(|e| panic!("write {}: {}", dst.display(), e));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let gme_dir = manifest_dir
        .join("..")
        .join("vendor")
        .join("game-music-emu")
        .join("gme");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let patched_dir = out_dir.join("patched_gme");

    println!("cargo:rerun-if-changed={}", gme_dir.display());
    println!("cargo:rerun-if-changed=gme_scope_bridge.cpp");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    // 1. Compile C extension (emu2413.c for VRC7 / YM2413)
    let mut c_build = cc::Build::new();
    c_build
        .file(gme_dir.join("ext").join("emu2413.c"))
        .include(&gme_dir)
        .include(gme_dir.join("ext"))
        .define("BLARGG_LITTLE_ENDIAN", Some("1"))
        .warnings(false);

    if !is_msvc {
        c_build.flag("-fwrapv");
    }
    c_build.compile("gme_emu2413");

    // 2. Compile libgme C++ sources
    let cpp_files = [
        // Core
        "Blip_Buffer.cpp",
        "Classic_Emu.cpp",
        "Data_Reader.cpp",
        "Dual_Resampler.cpp",
        "Effects_Buffer.cpp",
        "Fir_Resampler.cpp",
        "gme.cpp",
        "Gme_File.cpp",
        "M3u_Playlist.cpp",
        "Multi_Buffer.cpp",
        "Music_Emu.cpp",
        // Shared APUs
        "Ay_Apu.cpp",
        "Sms_Apu.cpp",
        "Ym2612_GENS.cpp",
        // AY
        "Ay_Cpu.cpp",
        "Ay_Emu.cpp",
        // GBS (Game Boy)
        "Gb_Apu.cpp",
        "Gb_Cpu.cpp",
        "Gb_Oscs.cpp",
        "Gbs_Emu.cpp",
        // GYM (Genesis)
        "Gym_Emu.cpp",
        // HES (PC Engine)
        "Hes_Apu.cpp",
        "Hes_Apu_Adpcm.cpp",
        "Hes_Cpu.cpp",
        "Hes_Emu.cpp",
        // KSS (MSX)
        "Kss_Cpu.cpp",
        "Kss_Emu.cpp",
        "Kss_Scc_Apu.cpp",
        // NSF / NSFE (NES / Famicom)
        "Nes_Apu.cpp",
        "Nes_Cpu.cpp",
        "Nes_Fme7_Apu.cpp",
        "Nes_Namco_Apu.cpp",
        "Nes_Oscs.cpp",
        "Nes_Vrc6_Apu.cpp",
        "Nes_Fds_Apu.cpp",
        "Nes_Vrc7_Apu.cpp",
        "Nsf_Emu.cpp",
        "Nsfe_Emu.cpp",
        // SAP (Atari)
        "Sap_Apu.cpp",
        "Sap_Cpu.cpp",
        "Sap_Emu.cpp",
        // SPC / SP2 (SNES / Super Famicom)
        "Spc_Emu.cpp",
        "Sp2_Emu.cpp",
        "Snes_Spc.cpp",
        "Spc_Cpu.cpp",
        "Spc_Dsp.cpp",
        "Spc_Filter.cpp",
        // VGM / VGZ
        "Vgm_Emu.cpp",
        "Vgm_Emu_Impl.cpp",
        "Ym2413_Emu.cpp",
    ];

    let mut cpp_build = cc::Build::new();
    cpp_build
        .cpp(true)
        .include(&gme_dir)
        .include(gme_dir.join(".."))
        .define("BLARGG_LITTLE_ENDIAN", Some("1"))
        .define("VGM_YM2612_GENS", None)
        .warnings(false);

    if is_msvc {
        cpp_build.flag("/std:c++14").flag("/EHsc");
    } else {
        cpp_build.flag("-std=c++14").flag("-fwrapv");
    }

    if is_android {
        cpp_build.cpp_link_stdlib("c++_static");
    }

    // Patch internal-mixing DSP/APU units in OUT_DIR without touching vendor submodule
    patch_to_out_dir(&gme_dir.join("Spc_Emu.cpp"), &patched_dir.join("Spc_Emu.cpp"), |s| {
        let out = s.replace(
            "\tRETURN_ERR( resampler.buffer_size( native_sample_rate / 20 * 2 ) );",
            "\tRETURN_ERR( resampler.buffer_size( 384 ) );",
        );
        assert!(
            out.contains("resampler.buffer_size( 384 )"),
            "Spc_Emu.cpp patch did not apply"
        );
        out
    });

    patch_to_out_dir(&gme_dir.join("Spc_Dsp.cpp"), &patched_dir.join("Spc_Dsp.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Spc_Dsp.h\"\n",
                "#include \"Spc_Dsp.h\"\nextern \"C\" void gme_scope_spc_record(int ch, int sample);\nextern \"C\" void gme_scope_spc_voice(int ch, int srcn, int pitch, int env, int vol_l, int vol_r, int is_noise, int is_kon, int dir_page, const uint8_t *ram);\n",
            )
            .replace(
                "\t\t\t\tVREG(v_regs,outx) = (uint8_t) (output >> 8);\n\t\t\t}",
                "\t\t\t\tVREG(v_regs,outx) = (uint8_t) (output >> 8);\n\t\t\t\tgme_scope_spc_record((int)(v - m.voices), env ? ((output * (v->volume[0] + v->volume[1])) >> 8) : 0);\n\t\t\t\tgme_scope_spc_voice((int)(v - m.voices), (int)VREG(v_regs,srcn), pitch, env, v->volume[0], v->volume[1], (REG(non) & vbit) ? 1 : 0, (kon_delay == 4) ? 1 : 0, (int)REG(dir) * 0x100, ram);\n\t\t\t}",
            );
        assert!(out.contains("gme_scope_spc_record("), "Spc_Dsp.cpp patch did not apply");
        out
    });

    patch_to_out_dir(&gme_dir.join("Ym2612_GENS.cpp"), &patched_dir.join("Ym2612_GENS.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Ym2612_GENS.h\"\n",
                "#include \"Ym2612_GENS.h\"\nextern \"C\" void gme_scope_ym2612_set_ch(int ch);\nextern \"C\" void gme_scope_ym2612_record(int sample);\nextern \"C\" void gme_scope_ym2612_silence_ch(int ch, int count);\nextern \"C\" void gme_scope_ym2612_key_on(int ch);\nextern \"C\" void gme_scope_ym2612_voice(int ch, int fnum, int block, int active, int level_1024);\n",
            )
            .replace(
                "\tif ( !not_end )\n\t\treturn;",
                "\tif ( !not_end ) {\n\t\tgme_scope_ym2612_silence_ch( -1, length );\n\t\treturn;\n\t}",
            )
            .replace(
                "\t\tint t0 = buf [0] + (CH_OUTd & ch.LEFT);\n\t\tint t1 = buf [1] + (CH_OUTd & ch.RIGHT);",
                "\t\tint t0 = buf [0] + (CH_OUTd & ch.LEFT);\n\t\tint t1 = buf [1] + (CH_OUTd & ch.RIGHT);\n\t\tgme_scope_ym2612_record( CH_OUTd & (ch.LEFT | ch.RIGHT) );",
            )
            .replace(
                "\tfor ( int i = 0; i < channel_count; i++ )\n\t{\n\t\tif ( !(mute_mask & (1 << i)) && (i != 5 || !YM2612.DAC) )\n\t\t\tUPDATE_CHAN [YM2612.CHANNEL [i].ALGO]( g, YM2612.CHANNEL [i], out, pair_count );\n\t}",
                "\tfor ( int i = 0; i < channel_count; i++ )\n\t{\n\t\tchannel_t &fm_c = YM2612.CHANNEL [i];\n\t\tif ( !(mute_mask & (1 << i)) && (i != 5 || !YM2612.DAC) ) {\n\t\t\tgme_scope_ym2612_set_ch( i );\n\t\t\tUPDATE_CHAN [fm_c.ALGO]( g, fm_c, out, pair_count );\n\t\t\tint best_lvl = 0;\n\t\t\tint algo = fm_c.ALGO;\n\t\t\tfor ( int s = 0; s < 4; ++s ) {\n\t\t\t\tbool is_car = (s == 3) || (algo == 4 && s == 1) || (algo >= 5 && (s == 1 || s == 2)) || (algo == 7 && s == 0);\n\t\t\t\tif ( !is_car ) continue;\n\t\t\t\tslot_t &sl = fm_c.SLOT [s];\n\t\t\t\tint lvl = 0;\n\t\t\t\tif ( sl.Ecurp == ATTACK ) lvl = 1024;\n\t\t\t\telse if ( sl.Ecnt < ENV_END ) lvl = (int)(((long long)(ENV_END - sl.Ecnt) * 1024LL) / (long long)(ENV_END - ENV_DECAY));\n\t\t\t\tif ( lvl > best_lvl ) best_lvl = lvl;\n\t\t\t}\n\t\t\tint fm_act = ((fm_c.LEFT || fm_c.RIGHT) && best_lvl > 48) ? 1 : 0;\n\t\t\tgme_scope_ym2612_voice( i, fm_c.FNUM [0], fm_c.FOCT [0], fm_act, fm_act ? best_lvl : 0 );\n\t\t} else {\n\t\t\tif ( i != 5 || !YM2612.DAC ) gme_scope_ym2612_silence_ch( i, pair_count );\n\t\t\tgme_scope_ym2612_voice( i, 0, 0, 0, 0 );\n\t\t}\n\t}",
            );
        assert!(
            out.contains("gme_scope_ym2612_record(") && out.contains("gme_scope_ym2612_silence_ch("),
            "Ym2612_GENS.cpp patch did not apply"
        );
        out
    });

    patch_to_out_dir(&gme_dir.join("Vgm_Emu_Impl.cpp"), &patched_dir.join("Vgm_Emu_Impl.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Vgm_Emu.h\"\n",
                "#include \"Vgm_Emu.h\"\nextern \"C\" void gme_scope_pcm_record(int amp);\n",
            )
            .replace(
                "\tdac_amp = amp;\n\tif ( old >= 0 )",
                "\tdac_amp = amp;\n\tgme_scope_pcm_record( amp );\n\tif ( old >= 0 )",
            );
        assert!(out.contains("gme_scope_pcm_record("), "Vgm_Emu_Impl.cpp patch did not apply");
        out
    });

    patch_to_out_dir(&gme_dir.join("Gym_Emu.cpp"), &patched_dir.join("Gym_Emu.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Gym_Emu.h\"\n",
                "#include \"Gym_Emu.h\"\nextern \"C\" void gme_scope_pcm_record(int amp);\n",
            )
            .replace(
                "\t\tdac_amp += delta;\n\t\tdac_synth.offset_resampled( time, delta, &blip_buf );",
                "\t\tdac_amp += delta;\n\t\tgme_scope_pcm_record( dac_amp );\n\t\tdac_synth.offset_resampled( time, delta, &blip_buf );",
            );
        assert!(out.contains("gme_scope_pcm_record("), "Gym_Emu.cpp patch did not apply");
        out
    });

    patch_to_out_dir(&gme_dir.join("Sms_Apu.cpp"), &patched_dir.join("Sms_Apu.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Sms_Apu.h\"\n",
                "#include \"Sms_Apu.h\"\nextern \"C\" void gme_scope_psg_set_osc(int osc, int start_time, int end_time);\nextern \"C\" void gme_scope_psg_init_amp(int time, int amp);\nextern \"C\" void gme_scope_psg_step(int time, int amp);\nextern \"C\" void gme_scope_psg_fill(int amp, int time, int end_time);\nextern \"C\" void gme_scope_psg_end_frame(int end_time);\nextern \"C\" void gme_scope_sms_psg_state(int p0, int v0, int p1, int v1, int p2, int v2);\n",
            )
            .replace(
                "\t\t// ignore 16kHz and higher\n\t\tif ( last_amp )",
                "\t\tgme_scope_psg_fill( 0, (int)time, (int)end_time );\n\t\t// ignore 16kHz and higher\n\t\tif ( last_amp )",
            )
            .replace(
                "\t\tint amp = phase ? volume : -volume;",
                "\t\tint amp = phase ? volume : -volume;\n\t\tgme_scope_psg_init_amp( (int)time, amp );",
            )
            .replace(
                "\t\t\t\tsynth->offset_inline( time, delta, output );\n\t\t\t\ttime += period;\n\t\t\t\tphase ^= 1;",
                "\t\t\t\tsynth->offset_inline( time, delta, output );\n\t\t\t\tphase ^= 1;\n\t\t\t\tgme_scope_psg_step( (int)time, phase ? volume : -volume );\n\t\t\t\ttime += period;",
            )
            .replace(
                "\tint amp = volume;\n\tif ( shifter & 1 )\n\t\tamp = -amp;",
                "\tint amp = volume;\n\tif ( shifter & 1 )\n\t\tamp = -amp;\n\tgme_scope_psg_init_amp( (int)time, amp );",
            )
            .replace(
                "\tif ( !volume )\n\t\ttime = end_time;",
                "\tif ( !volume ) {\n\t\tgme_scope_psg_fill( 0, (int)time, (int)end_time );\n\t\ttime = end_time;\n\t}",
            )
            .replace(
                "\t\t\t\tdelta = -delta;\n\t\t\t\tsynth.offset_inline( time, delta, output );",
                "\t\t\t\tdelta = -delta;\n\t\t\t\tsynth.offset_inline( time, delta, output );\n\t\t\t\tgme_scope_psg_step( (int)time, delta >> 1 );",
            )
            .replace(
                "\t\t\t\tif ( i < 3 )\n\t\t\t\t\tsquares [i].run( last_time, end_time );\n\t\t\t\telse\n\t\t\t\t\tnoise.run( last_time, end_time );\n\t\t\t}\n\t\t}",
                "\t\t\t\tgme_scope_psg_set_osc( i, (int)last_time, (int)end_time );\n\t\t\t\tif ( i < 3 )\n\t\t\t\t\tsquares [i].run( last_time, end_time );\n\t\t\t\telse\n\t\t\t\t\tnoise.run( last_time, end_time );\n\t\t\t} else {\n\t\t\t\tgme_scope_psg_set_osc( i, (int)last_time, (int)end_time );\n\t\t\t\tgme_scope_psg_fill( 0, (int)last_time, (int)end_time );\n\t\t\t}\n\t\t}",
            )
            .replace(
                "\tassert( last_time >= end_time );\n\tlast_time -= end_time;",
                "\tassert( last_time >= end_time );\n\tgme_scope_sms_psg_state( squares [0].period, squares [0].volume, squares [1].period, squares [1].volume, squares [2].period, squares [2].volume );\n\tgme_scope_psg_end_frame( (int)end_time );\n\tlast_time -= end_time;",
            );
        assert!(
            out.contains("gme_scope_psg_end_frame(") && out.contains("gme_scope_psg_step("),
            "Sms_Apu.cpp patch did not apply"
        );
        out
    });

    patch_to_out_dir(&gme_dir.join("Nes_Apu.cpp"), &patched_dir.join("Nes_Apu.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Nes_Apu.h\"\n",
                "#include \"Nes_Apu.h\"\nextern \"C\" void gme_scope_nes_state(int p1_len, int p1_vol, int p1_per, int p2_len, int p2_vol, int p2_per, int tri_len, int tri_lin, int tri_per);\n",
            )
            .replace(
                "\tif ( end_time > last_time )\n\t\trun_until_( end_time );",
                "\tif ( end_time > last_time )\n\t\trun_until_( end_time );\n\tgme_scope_nes_state( square1.length_counter, square1.volume(), square1.period(), square2.length_counter, square2.volume(), square2.period(), triangle.length_counter, triangle.linear_counter, triangle.period() );",
            );
        assert!(out.contains("gme_scope_nes_state("), "Nes_Apu.cpp patch did not apply");
        out
    });

    patch_to_out_dir(&gme_dir.join("Gb_Apu.cpp"), &patched_dir.join("Gb_Apu.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Gb_Apu.h\"\n",
                "#include \"Gb_Apu.h\"\nextern \"C\" void gme_scope_gb_state(int en1, int vol1, int f1, int en2, int vol2, int f2, int en3, int vcode3, int f3, int nr51);\n",
            )
            .replace(
                "\tif ( end_time > last_time )\n\t\trun_until( end_time );",
                "\tif ( end_time > last_time )\n\t\trun_until( end_time );\n\tgme_scope_gb_state( square1.enabled ? 1 : 0, square1.volume, square1.frequency(), square2.enabled ? 1 : 0, square2.volume, square2.frequency(), wave.enabled ? 1 : 0, (regs [10] & 0x80) ? ((regs [12] >> 5) & 3) : 0, wave.frequency(), regs [0x15] );",
            );
        assert!(out.contains("gme_scope_gb_state("), "Gb_Apu.cpp patch did not apply");
        out
    });

    patch_to_out_dir(&gme_dir.join("Nes_Vrc6_Apu.cpp"), &patched_dir.join("Nes_Vrc6_Apu.cpp"), |s| {
        let out = s
            .replace(
                "#include \"Nes_Vrc6_Apu.h\"\n",
                "#include \"Nes_Vrc6_Apu.h\"\nextern \"C\" void gme_scope_vrc6_state(int saw_en, int saw_vol, int saw_per, int sq1_en, int sq1_vol, int sq1_per, int sq2_en, int sq2_vol, int sq2_per);\n",
            )
            .replace(
                "\tif ( time > last_time )\n\t\trun_until( time );",
                "\tif ( time > last_time )\n\t\trun_until( time );\n\tgme_scope_vrc6_state( (oscs [2].regs [2] & 0x80) ? 1 : 0, oscs [2].regs [0] & 0x3F, oscs [2].period(), ((oscs [0].regs [2] & 0x80) && !(oscs [0].regs [0] & 0x80)) ? 1 : 0, oscs [0].regs [0] & 15, oscs [0].period(), ((oscs [1].regs [2] & 0x80) && !(oscs [1].regs [0] & 0x80)) ? 1 : 0, oscs [1].regs [0] & 15, oscs [1].period() );",
            );
        assert!(out.contains("gme_scope_vrc6_state("), "Nes_Vrc6_Apu.cpp patch did not apply");
        out
    });

    for f in &cpp_files {
        let patched = patched_dir.join(f);
        if patched.exists() {
            cpp_build.file(patched);
        } else {
            cpp_build.file(gme_dir.join(f));
        }
    }
    cpp_build.file(manifest_dir.join("gme_scope_bridge.cpp"));

    cpp_build.compile("gme");

    if is_android {
        println!("cargo:rustc-link-lib=c++abi");
    }
}
