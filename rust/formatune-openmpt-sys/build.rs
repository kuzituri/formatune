use std::env;
use std::path::{Path, PathBuf};

fn collect_cpp_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("Failed to read directory {}: {}", dir.display(), e))
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("cpp"))
        .collect();
    entries.sort();
    out.extend(entries);
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let openmpt_root = manifest_dir.join("..").join("vendor").join("openmpt");
    let src_dir = openmpt_root.join("src");
    let common_dir = openmpt_root.join("common");
    let include_dir = openmpt_root.join("include");

    println!("cargo:rerun-if-changed=openmpt_bridge.c");
    println!("cargo:rerun-if-changed={}", common_dir.display());
    println!("cargo:rerun-if-changed={}", openmpt_root.join("libopenmpt").display());
    println!("cargo:rerun-if-changed={}", openmpt_root.join("soundlib").display());
    println!("cargo:rerun-if-changed={}", openmpt_root.join("sounddsp").display());

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let is_msvc = target_env == "msvc";
    let is_android = target_os == "android";

    let mut cpp_sources = Vec::new();
    collect_cpp_files(&common_dir, &mut cpp_sources);
    collect_cpp_files(&openmpt_root.join("soundlib"), &mut cpp_sources);
    collect_cpp_files(&openmpt_root.join("soundlib").join("plugins"), &mut cpp_sources);
    collect_cpp_files(
        &openmpt_root.join("soundlib").join("plugins").join("dmo"),
        &mut cpp_sources,
    );
    collect_cpp_files(&openmpt_root.join("sounddsp"), &mut cpp_sources);
    collect_cpp_files(&openmpt_root.join("libopenmpt"), &mut cpp_sources);

    let mut cpp_build = cc::Build::new();
    cpp_build
        .cpp(true)
        .include(&openmpt_root)
        .include(&src_dir)
        .include(&common_dir)
        .include(&include_dir)
        .define("LIBOPENMPT_BUILD", None)
        .define("MPT_WITH_MINIZ", None)
        .define("MPT_WITH_MINIMP3", None)
        .define("mp3dec_init", "fm_openmpt_mp3dec_init")
        .define("mp3dec_decode_frame", "fm_openmpt_mp3dec_decode_frame")
        .define("mp3dec_f32_to_s16", "fm_openmpt_mp3dec_f32_to_s16")
        .define("MPT_WITH_STBVORBIS", None)
        .define("STB_VORBIS_NO_PULLDATA_API", None)
        .define("STB_VORBIS_NO_STDIO", None)
        .warnings(false);

    if is_msvc {
        cpp_build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None)
            .define("WIN32_LEAN_AND_MEAN", None)
            .flag("/std:c++20")
            .flag("/EHsc")
            .flag("/bigobj")
            .flag("/utf-8");
    } else {
        cpp_build
            .flag("-std=c++20")
            .flag("-fexceptions")
            .flag("-frtti");
        if is_android {
            cpp_build.cpp_link_stdlib("c++_static");
        }
    }

    for src in &cpp_sources {
        cpp_build.file(src);
    }
    cpp_build.compile("openmpt_cpp");

    let mut c_build = cc::Build::new();
    c_build
        .include(&openmpt_root)
        .include(&include_dir)
        .define("MPT_WITH_MINIZ", None)
        .define("MPT_WITH_MINIMP3", None)
        .define("mp3dec_init", "fm_openmpt_mp3dec_init")
        .define("mp3dec_decode_frame", "fm_openmpt_mp3dec_decode_frame")
        .define("mp3dec_f32_to_s16", "fm_openmpt_mp3dec_f32_to_s16")
        .define("MPT_WITH_STBVORBIS", None)
        .define("STB_VORBIS_NO_PULLDATA_API", None)
        .define("STB_VORBIS_NO_STDIO", None)
        .warnings(false);

    if is_msvc {
        c_build
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None)
            .define("WIN32_LEAN_AND_MEAN", None)
            .flag("/utf-8");
    }

    c_build
        .file(include_dir.join("miniz").join("miniz.c"))
        .file(include_dir.join("minimp3").join("minimp3.c"))
        .file(include_dir.join("stb_vorbis").join("stb_vorbis.c"))
        .file(manifest_dir.join("openmpt_bridge.c"))
        .compile("openmpt_bridge");
}
