use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vio_root = manifest_dir.join("../vendor/vio2sf/src/vio2sf");
    let desmume = vio_root.join("desmume");

    println!("cargo:rerun-if-changed=twosf_bridge.c");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let is_android = target.contains("android");

    let c_files = [
        "FIFO.c",
        "GPU.c",
        "MMU.c",
        "NDSSystem.c",
        "arm_instructions.c",
        "armcpu.c",
        "barray.c",
        "bios.c",
        "cp15.c",
        "isqrt.c",
        "matrix.c",
        "mc.c",
        "resampler.c",
        "state.c",
        "thumb_instructions.c",
    ];

    // 1. C sources
    let mut c_build = cc::Build::new();
    c_build
        .include(&vio_root)
        .include(&desmume)
        .warnings(false);

    if is_msvc {
        c_build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        c_build.flag("-Wno-implicit-function-declaration");
        c_build.flag("-Wno-incompatible-pointer-types");
    }

    for f in &c_files {
        c_build.file(desmume.join(f));
    }
    c_build.file(manifest_dir.join("twosf_bridge.c"));
    c_build.compile("vio2sf_c");

    // 2. C++ source (SPU.cpp)
    let mut cpp_build = cc::Build::new();
    cpp_build
        .cpp(true)
        .include(&vio_root)
        .include(&desmume)
        .warnings(false);

    if is_msvc {
        cpp_build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else if is_android {
        cpp_build.cpp_link_stdlib("c++_static");
    }

    cpp_build.file(desmume.join("SPU.cpp"));
    cpp_build.compile("vio2sf_cpp");
}
