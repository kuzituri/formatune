use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let gme_dir = manifest_dir
        .join("..")
        .join("vendor")
        .join("game-music-emu")
        .join("gme");

    println!("cargo:rerun-if-changed={}", gme_dir.display());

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

    for f in &cpp_files {
        cpp_build.file(gme_dir.join(f));
    }

    cpp_build.compile("gme");

    if is_android {
        println!("cargo:rustc-link-lib=c++abi");
    }
}
