use std::env;
use std::path::{Path, PathBuf};

fn patch_to_out_dir(src: &Path, dst: &Path, patch_fn: impl FnOnce(String) -> String) {
    let orig = std::fs::read_to_string(src)
        .unwrap_or_else(|e| panic!("read {}: {}", src.display(), e))
        .replace("\r\n", "\n");
    let updated = patch_fn(orig);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).expect("create patched_aopsf dir");
    }
    std::fs::write(dst, updated)
        .unwrap_or_else(|e| panic!("write {}: {}", dst.display(), e));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let aopsf_root = manifest_dir.join("..").join("vendor").join("aopsf");
    let prefix_hdr = manifest_dir.join("aopsf_prefix.h");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let patched_spu_dir = out_dir.join("patched_aopsf").join("spu");

    println!("cargo:rerun-if-changed=aopsf_prefix.h");
    println!("cargo:rerun-if-changed=aopsf_bridge.c");
    println!("cargo:rerun-if-changed={}", aopsf_root.display());

    patch_to_out_dir(
        &aopsf_root.join("spu").join("spu.c"),
        &patched_spu_dir.join("spu.c"),
        |s| {
            let out = s
                .replace(
                    "#include \"spucore.h\"\n",
                    "#include \"spucore.h\"\nextern void aopsf_scope_set_core(int core);\n",
                )
                .replace(
                    "\n    spucore_render(CORESTATE(0),",
                    "\n    aopsf_scope_set_core(0);\n    spucore_render(CORESTATE(0),",
                )
                .replace(
                    "\n    spucore_render(CORESTATE(1),",
                    "\n    aopsf_scope_set_core(1);\n    spucore_render(CORESTATE(1),",
                );
            assert!(
                out.contains("aopsf_scope_set_core(0);") && out.contains("aopsf_scope_set_core(1);"),
                "aopsf spu.c patch did not apply"
            );
            out
        },
    );

    patch_to_out_dir(
        &aopsf_root.join("spu").join("spucore.c"),
        &patched_spu_dir.join("spucore.c"),
        |s| {
            let out = s
                .replace(
                    "#include \"spucore.h\"\n",
                    "#include \"spucore.h\"\nextern void aopsf_scope_record_chan(int ch, const int32_t *ibuf, int r, int total, int32_t v_l, int32_t v_r);\n",
                )
                .replace(
                    "    if(!b) {\n      memset(ibuffm, 0, 4 * samples);\n      continue;\n    }",
                    "    if(!b) {\n      aopsf_scope_record_chan(ch, NULL, 0, samples, 0, 0);\n      memset(ibuffm, 0, 4 * samples);\n      continue;\n    }",
                )
                .replace(
                    "    v_l = volume_getlevel(state->chan[ch].vol+0);\n    v_r = volume_getlevel(state->chan[ch].vol+1);",
                    "    v_l = volume_getlevel(state->chan[ch].vol+0);\n    v_r = volume_getlevel(state->chan[ch].vol+1);\n    aopsf_scope_record_chan(ch, ibuf, r, samples, v_l, v_r);",
                );
            assert!(
                out.contains("aopsf_scope_record_chan(ch, ibuf, r, samples, v_l, v_r);"),
                "aopsf spucore.c patch did not apply"
            );
            out
        },
    );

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
        if *f == "spu/spu.c" {
            build.file(patched_spu_dir.join("spu.c"));
        } else if *f == "spu/spucore.c" {
            build.file(patched_spu_dir.join("spucore.c"));
        } else {
            build.file(aopsf_root.join(f));
        }
    }
    build.file(manifest_dir.join("aopsf_bridge.c"));

    build.compile("formatune_aopsf");
}
