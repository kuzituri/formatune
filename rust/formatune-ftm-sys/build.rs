use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src_root = manifest_dir.join("../vendor/famitracker-cx/src");
    let core_dir = src_root.join("famitracker-core");
    let apu_dir = core_dir.join("APU");
    let shim_dir = manifest_dir.join("shim_include");
    let prefix_hdr = manifest_dir.join("ftm_prefix.h");

    println!("cargo:rerun-if-changed=ftm_bridge.cpp");
    println!("cargo:rerun-if-changed=ftm_prefix.h");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    // 1. C file (emu2413.c)
    let mut c_build = cc::Build::new();
    c_build
        .include(&shim_dir)
        .include(&src_root)
        .include(&core_dir)
        .include(&apu_dir)
        .warnings(false)
        .file(apu_dir.join("emu2413.c"));
    if is_msvc {
        c_build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .flag(format!("/FI{}", prefix_hdr.display()));
    } else {
        c_build.flag("-include").flag(&prefix_hdr);
    }
    c_build.compile("ftm_emu2413");

    // 2. C++ sources
    let cpp_files = [
        "exceptions.cpp",
        "SoundGen.cpp",
        "App.cpp",
        "ChannelHandler.cpp",
        "Channels2A03.cpp",
        "ChannelsFDS.cpp",
        "ChannelsMMC5.cpp",
        "ChannelsVRC6.cpp",
        "ChannelsVRC7.cpp",
        "ChannelMap.cpp",
        "Document.cpp",
        "FtmDocument.cpp",
        "Instrument.cpp",
        "Instrument2A03.cpp",
        "InstrumentFDS.cpp",
        "InstrumentVRC6.cpp",
        "InstrumentVRC7.cpp",
        "PatternData.cpp",
        "Sequence.cpp",
        "TrackerChannel.cpp",
        "TrackerController.cpp",
        "Settings.cpp",
        "APU/Blip_Buffer/Blip_Buffer.cpp",
        "APU/APU.cpp",
        "APU/Mixer.cpp",
        "APU/DPCM.cpp",
        "APU/Noise.cpp",
        "APU/Square.cpp",
        "APU/Triangle.cpp",
        "APU/FDS.cpp",
        "APU/MMC5.cpp",
        "APU/N106.cpp",
        "APU/VRC6.cpp",
        "APU/VRC7.cpp",
        "APU/FDSSound.cpp",
    ];

    let mut cpp_build = cc::Build::new();
    cpp_build
        .cpp(true)
        .include(&shim_dir)
        .include(&src_root)
        .include(&core_dir)
        .include(&apu_dir)
        .define("FAMICORE_ISLIB", None)
        .define("CORE_ISLIB", None)
        .warnings(false);

    if is_msvc {
        cpp_build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .flag("/std:c++17")
            .flag("/EHsc")
            .flag(format!("/FI{}", prefix_hdr.display()));
    } else {
        cpp_build
            .flag("-std=c++17")
            .flag("-include")
            .flag("unistd.h")
            .flag("-include")
            .flag(&prefix_hdr);
        if is_android {
            cpp_build.cpp_link_stdlib("c++_static");
        }
    }

    for f in &cpp_files {
        cpp_build.file(core_dir.join(f));
    }
    cpp_build.file(manifest_dir.join("ftm_bridge.cpp"));
    cpp_build.compile("ftm_core");
}
