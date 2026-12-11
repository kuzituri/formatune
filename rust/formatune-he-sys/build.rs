use std::env;
use std::path::{Path, PathBuf};

fn patch_to_out_dir(src: &Path, dst: &Path, patch_fn: impl FnOnce(String) -> String) {
    let orig = std::fs::read_to_string(src)
        .unwrap_or_else(|e| panic!("read {}: {}", src.display(), e))
        .replace("\r\n", "\n");
    let updated = patch_fn(orig);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).expect("create patched_he dir");
    }
    std::fs::write(dst, updated)
        .unwrap_or_else(|e| panic!("write {}: {}", dst.display(), e));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let he_core = manifest_dir
        .join("..")
        .join("vendor")
        .join("highly_experimental")
        .join("Core");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let patched_dir = out_dir.join("patched_he");

    println!("cargo:rerun-if-changed={}", he_core.display());
    println!("cargo:rerun-if-changed=he_bridge.c");

    patch_to_out_dir(&he_core.join("spu.c"), &patched_dir.join("spu.c"), |s| {
        let out = s
            .replace(
                "#include \"spucore.h\"\n",
                "#include \"spucore.h\"\nextern void he_scope_set_core(int core);\n",
            )
            .replace(
                "\n    spucore_render(CORESTATE(0),",
                "\n    he_scope_set_core(0);\n    spucore_render(CORESTATE(0),",
            )
            .replace(
                "\n    spucore_render(CORESTATE(1),",
                "\n    he_scope_set_core(1);\n    spucore_render(CORESTATE(1),",
            );
        assert!(
            out.contains("he_scope_set_core(0);") && out.contains("he_scope_set_core(1);"),
            "he spu.c patch did not apply"
        );
        out
    });

    patch_to_out_dir(&he_core.join("spucore.c"), &patched_dir.join("spucore.c"), |s| {
        let out = s
            .replace(
                "#include \"spucore.h\"\n",
                "#include \"spucore.h\"\nextern void he_scope_record_chan(int ch, const sint32 *ibuf, int r, int total, sint32 v_l, sint32 v_r);\nextern void he_scope_voice_on(int ch);\nextern void he_scope_voice_state(int ch, int active, uint32 pitch, uint32 start_off, uint32 loop_off, sint32 env_lvl, sint32 v_l, sint32 v_r, const uint8 *ram, uint32 ram_size);\n",
            )
            .replace(
                "      voice_on(state->chan + a);",
                "      he_scope_voice_on(a);\n      voice_on(state->chan + a);",
            )
            .replace(
                "    if(!b) {\n      memset(ibuffm, 0, 4 * samples);\n      continue;\n    }",
                "    if(!b) {\n      he_scope_record_chan(ch, NULL, 0, samples, 0, 0);\n      he_scope_voice_state(ch, 0, 0, 0, 0, 0, 0, 0, NULL, 0);\n      memset(ibuffm, 0, 4 * samples);\n      continue;\n    }",
            )
            .replace(
                "    v_l = volume_getlevel(state->chan[ch].vol+0);\n    v_r = volume_getlevel(state->chan[ch].vol+1);",
                "    v_l = volume_getlevel(state->chan[ch].vol+0);\n    v_r = volume_getlevel(state->chan[ch].vol+1);\n    he_scope_record_chan(ch, ibuf, r, samples, v_l, v_r);\n    he_scope_voice_state(ch, (state->chan[ch].sample.state != SAMPLE_STATE_OFF && state->chan[ch].env.state != ENVELOPE_STATE_OFF && !noise) ? 1 : 0, state->chan[ch].voice_pitch, state->chan[ch].sample.start_block_addr, state->chan[ch].sample.loop_block_addr, (state->chan[ch].env.level >> 16), v_l, v_r, (const uint8 *)ram, (uint32)state->memsize);",
            );
        assert!(
            out.contains("he_scope_record_chan(ch, ibuf, r, samples, v_l, v_r);"),
            "he spucore.c patch did not apply"
        );
        out
    });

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
        build
            .flag("-std=gnu99")
            .flag("-fwrapv")
            .flag("-include")
            .flag("strings.h")
            .flag("-Wno-implicit-function-declaration")
            .flag("-Wno-incompatible-pointer-types");
    }

    for f in &c_files {
        let patched = patched_dir.join(f);
        if patched.exists() {
            build.file(patched);
        } else {
            build.file(he_core.join(f));
        }
    }
    build.file(manifest_dir.join("he_bridge.c"));

    build.compile("highly_experimental");
}
