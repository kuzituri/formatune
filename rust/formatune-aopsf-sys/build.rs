use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let aopsf_root = manifest_dir.join("..").join("vendor").join("aopsf");
    let prefix_hdr = manifest_dir.join("aopsf_prefix.h");

    println!("cargo:rerun-if-changed=aopsf_prefix.h");
    println!("cargo:rerun-if-changed=aopsf_bridge.c");
    println!("cargo:rerun-if-changed={}", aopsf_root.display());

    let c_files = [
        "eng_psf.c",
        "eng_psf2.c",
        "psx_hw.c",
        "psx.c",
        "r3000dis.c",
        "spu/spu.c",
        "spu/spucore.c",
    ];

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let is_msvc = target_env == "msvc";

    let mut build = cc::Build::new();
    build
        .include(&aopsf_root)
        .include(aopsf_root.join("spu"))
        .define("LSB_FIRST", "1")
        .define("EMU_COMPILE", None)
        .define("EMU_LITTLE_ENDIAN", None)
        .warnings(false);

    if is_msvc {
        build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .flag(format!("/FI{}", prefix_hdr.display()));
    } else {
        build
            .flag("-std=gnu99")
            .flag("-fgnu89-inline")
            .flag("-fwrapv")
            .flag("-Wno-implicit-function-declaration")
            .flag("-Wno-incompatible-pointer-types")
            .flag("-include")
            .flag(&prefix_hdr);
    }

    for f in &c_files {
        build.file(aopsf_root.join(f));
    }
    build.file(manifest_dir.join("aopsf_bridge.c"));

    build.compile("formatune_aopsf");
}
