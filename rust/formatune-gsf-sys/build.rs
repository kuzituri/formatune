use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vbam_dir = manifest_dir
        .join("..")
        .join("vendor")
        .join("viogsf")
        .join("vbam");

    println!("cargo:rerun-if-changed={}", vbam_dir.display());
    println!("cargo:rerun-if-changed=gsf_bridge.cpp");

    let cpp_files = [
        "apu/Blip_Buffer.cpp",
        "apu/Effects_Buffer.cpp",
        "apu/Gb_Apu.cpp",
        "apu/Gb_Oscs.cpp",
        "apu/Multi_Buffer.cpp",
        "gba/bios.cpp",
        "gba/GBA.cpp",
        "gba/GBA-arm.cpp",
        "gba/GBA-thumb.cpp",
        "gba/Sound.cpp",
    ];

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(&vbam_dir)
        .include(vbam_dir.join("apu"))
        .include(vbam_dir.join("common"))
        .include(vbam_dir.join("gba"))
        .warnings(false);

    if is_msvc {
        build
            .flag("/std:c++14")
            .flag("/EHsc")
            .define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build.flag("-std=c++14").flag("-fwrapv");
    }

    if is_android {
        build.cpp_link_stdlib("c++_static");
    }
    if target.contains("aarch64") || target.contains("arm") {
        // viogsf's GBAcpu.h emits __attribute__((regparm(2))) unconditionally under __GNUC__,
        // which is x86-only; neutralize regparm on ARM targets without patching the submodule.
        build.flag("-Dregparm(x)=");
    }

    for f in &cpp_files {
        build.file(vbam_dir.join(f));
    }
    build.file(manifest_dir.join("gsf_bridge.cpp"));

    build.compile("viogsf");
}
