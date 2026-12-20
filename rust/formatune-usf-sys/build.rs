use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let usf_root = manifest_dir.join("../vendor/lazyusf2");
    let shim_dir = manifest_dir.join("shim_include");

    let target = env::var("TARGET").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let is_msvc = target.contains("msvc");

    let c_files = [
        "ai/ai_controller.c",
        "api/callbacks.c",
        "debugger/dbg_decoder.c",
        "main/main.c",
        "main/rom.c",
        "main/savestates.c",
        "main/util.c",
        "memory/memory.c",
        "pi/cart_rom.c",
        "pi/pi_controller.c",
        "r4300/cached_interp.c",
        "r4300/cp0.c",
        "r4300/cp1.c",
        "r4300/empty_dynarec.c",
        "r4300/exception.c",
        "r4300/interupt.c",
        "r4300/mi_controller.c",
        "r4300/pure_interp.c",
        "r4300/r4300.c",
        "r4300/r4300_core.c",
        "r4300/recomp.c",
        "r4300/reset.c",
        "r4300/tlb.c",
        "rdp/rdp_core.c",
        "ri/rdram.c",
        "ri/rdram_detection_hack.c",
        "ri/ri_controller.c",
        "rsp/rsp_core.c",
        "rsp_hle/alist.c",
        "rsp_hle/alist_audio.c",
        "rsp_hle/alist_naudio.c",
        "rsp_hle/alist_nead.c",
        "rsp_hle/audio.c",
        "rsp_hle/cicx105.c",
        "rsp_hle/hle.c",
        "rsp_hle/hvqm.c",
        "rsp_hle/jpeg.c",
        "rsp_hle/memory.c",
        "rsp_hle/mp3.c",
        "rsp_hle/musyx.c",
        "rsp_hle/plugin.c",
        "rsp_hle/re2.c",
        "rsp_lle/rsp.c",
        "si/cic.c",
        "si/game_controller.c",
        "si/n64_cic_nus_6105.c",
        "si/pif.c",
        "si/si_controller.c",
        "usf/usf.c",
        "usf/barray.c",
        "usf/resampler.c",
        "vi/vi_controller.c",
    ];

    let mut build = cc::Build::new();
    build
        .include(&shim_dir)
        .include(&usf_root)
        .define("BARRAY_DECORATE", "usf")
        .define("RESAMPLER_DECORATE", "usf")
        .warnings(false);

    if target_arch == "aarch64" {
        build.define("ARCH_MIN_ARM_NEON", None);
    } else if target_arch == "x86_64" && !is_msvc {
        build.define("ARCH_MIN_SSE2", None);
    }

    if is_msvc {
        build
            .define("WIN32", None)
            .define("_CRT_SECURE_NO_WARNINGS", None);
        if target_arch == "x86_64" {
            build.file(manifest_dir.join("msvc_x64_shim.c"));
        }
    } else {
        build.flag("-Wno-implicit-function-declaration");
        build.flag("-Wno-incompatible-pointer-types");
        build.flag("-Wno-error=return-mismatch");
        build.flag("-Wno-return-mismatch");
    }

    for f in &c_files {
        build.file(usf_root.join(f));
    }

    build.compile("lazyusf2");
}
