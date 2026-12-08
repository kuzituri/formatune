use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("../vendor/sexypsf");
    let shim_dir = manifest_dir.join("shim_include");

    let mut build = cc::Build::new();
    build
        .include(&shim_dir)
        .include(&vendor_dir)
        .include(vendor_dir.join("spu"))
        .file(manifest_dir.join("sexypsf_unity.c"))
        .define("PSS_STYLE", "1")
        .define("SPSFVERSION", "\"0.4.8\"")
        .warnings(false);

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env != "msvc" {
        build.flag("-Wno-implicit-function-declaration");
        build.flag("-Wno-incompatible-pointer-types");
        build.flag("-Wno-int-conversion");
    }

    build.compile("formatune_sexypsf");

    println!("cargo:rerun-if-changed=sexypsf_unity.c");
    println!("cargo:rerun-if-changed=psx_mem_fixed.c");
    println!("cargo:rerun-if-changed=shim_include/zlib.h");
}
