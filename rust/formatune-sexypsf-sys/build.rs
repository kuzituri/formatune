use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("../vendor/sexypsf");
    let shim_dir = manifest_dir.join("shim_include");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    // Patch vendor/sexypsf/spu/spu.c into OUT_DIR/spu_patched.c for per-voice mute & waveforms
    let spu_orig = std::fs::read_to_string(vendor_dir.join("spu/spu.c"))
        .expect("read sexypsf spu/spu.c")
        .replace("\r\n", "\n");
    let spu_patched = spu_orig
        .replace(
            "#include \"registers.h\"\n",
            "#include \"registers.h\"\nextern void spsf_scope_record(int ch, int sample);\nextern void spsf_scope_note_on(int ch);\nextern uint32_t spsf_get_mute_mask(void);\n",
        )
        .replace(
            "       if(!s_chan[ch].bOn) { spsf_scope_record(ch, 0); continue; }",
            "       if(!s_chan[ch].bOn) { spsf_scope_record(ch, 0); continue; }",
        )
        .replace(
            "\t   sl+=tmpl;\n\t   sr+=tmpr;",
            "\t   if ((spsf_get_mute_mask() >> ch) & 1u) { tmpl = 0; tmpr = 0; }\n\t   spsf_scope_record(ch, (tmpl + tmpr) >> 1);\n\t   sl+=tmpl;\n\t   sr+=tmpr;",
        );
    assert!(
        spu_patched.contains("spsf_scope_record(ch, (tmpl + tmpr) >> 1);")
            && spu_patched.contains("spsf_get_mute_mask()"),
        "sexypsf spu.c scope patch did not apply"
    );
    std::fs::write(out_dir.join("spu_patched.c"), spu_patched)
        .expect("write spu_patched.c");

    let mut build = cc::Build::new();
    build
        .include(&out_dir)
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
