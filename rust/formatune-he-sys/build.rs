use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let he_core = manifest_dir
        .join("..")
        .join("vendor")
        .join("highly_experimental")
        .join("Core");

    println!("cargo:rerun-if-changed={}", he_core.display());
    println!("cargo:rerun-if-changed=he_bridge.c");

    let c_files = [
        "bios.c",
        "iop.c",
        "ioptimer.c",
        "mkhebios.c",
        "psx.c",
        "r3000.c",
        "spu.c",
        "spucore.c",
        "vfs.c",
    ];

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");

    let mut build = cc::Build::new();
    build
        .include(&he_core)
        .define("EMU_COMPILE", None)
        .define("EMU_LITTLE_ENDIAN", None)
        .define("HAVE_STDINT_H", None)
        .warnings(false);

    if is_msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build.flag("-std=c99").flag("-fwrapv");
    }

    for f in &c_files {
        build.file(he_core.join(f));
    }
    build.file(manifest_dir.join("he_bridge.c"));

    build.compile("highly_experimental");
}
