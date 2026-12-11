use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn collect_c_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("c") {
            out.push(path);
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("..").join("vendor");
    let vgm_root = vendor_dir.join("vgmstream");
    let src_dir = vgm_root.join("src");
    let ogg_root = vendor_dir.join("ogg");
    let vorbis_root = vendor_dir.join("vorbis");
    let dr_libs_root = vendor_dir.join("dr_libs");

    println!("cargo:rerun-if-changed={}", src_dir.display());
    println!("cargo:rerun-if-changed=mpg123_drmp3_shim.c");
    println!("cargo:rerun-if-changed=drflac_bridge.c");
    println!("cargo:rerun-if-changed=svs_fixed.c");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");

    // 1. Build libogg + libvorbis + dr_mp3 mpg123 shim
    let mut codec_build = cc::Build::new();
    codec_build
        .include(vgm_root.join("ext_includes"))
        .include(ogg_root.join("include"))
        .include(vorbis_root.join("include"))
        .include(vorbis_root.join("lib"))
        .include(&dr_libs_root)
        .warnings(false);

    if is_msvc {
        codec_build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        codec_build.flag("-std=gnu99");
    }

    // ogg
    codec_build.file(ogg_root.join("src").join("bitwise.c"));
    codec_build.file(ogg_root.join("src").join("framing.c"));

    // vorbis (decoder + vorbisfile, excluding encoder/test utilities)
    let mut vorbis_files = Vec::new();
    collect_c_files(&vorbis_root.join("lib"), &mut vorbis_files);
    for f in &vorbis_files {
        let fname = f.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(fname, "barkmel.c" | "misc.c" | "psytune.c" | "tone.c" | "vorbisenc.c") {
            continue;
        }
        codec_build.file(f);
    }

    // dr_mp3-backed mpg123 shim
    codec_build.file(manifest_dir.join("mpg123_drmp3_shim.c"));
    // dr_flac bridge for standalone FLAC playback
    codec_build.file(manifest_dir.join("drflac_bridge.c"));
    codec_build.compile("vgmstream_codecs");

    // 2. Build vgmstream with VGM_USE_VORBIS & VGM_USE_MPEG enabled
    let mut c_files = Vec::new();
    collect_c_files(&src_dir, &mut c_files);
    collect_c_files(&src_dir.join("base"), &mut c_files);
    collect_c_files(&src_dir.join("coding"), &mut c_files);
    collect_c_files(&src_dir.join("coding").join("libs"), &mut c_files);
    collect_c_files(&src_dir.join("layout"), &mut c_files);
    collect_c_files(&src_dir.join("meta"), &mut c_files);
    collect_c_files(&src_dir.join("util"), &mut c_files);

    let mut build = cc::Build::new();
    build
        .include(vgm_root.join("ext_includes"))
        .include(ogg_root.join("include"))
        .include(vorbis_root.join("include"))
        .include(&src_dir)
        .include(src_dir.join("base"))
        .include(src_dir.join("coding"))
        .include(src_dir.join("layout"))
        .include(src_dir.join("meta"))
        .include(src_dir.join("util"))
        .define("VGM_USE_VORBIS", None)
        .define("VGM_USE_MPEG", None)
        .warnings(false);

    if is_msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build.flag("-std=gnu99");
    }

    for f in &c_files {
        // Replace upstream svs.c with svs_fixed.c (restores SVS loop_start / loop_flag)
        if f.file_name().and_then(|s| s.to_str()) == Some("svs.c") {
            continue;
        }
        build.file(f);
    }
    build.file(manifest_dir.join("svs_fixed.c"));

    build.compile("vgmstream");
}
