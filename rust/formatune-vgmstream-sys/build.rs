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

struct FfmpegPaths {
    include_dir: PathBuf,
    lib_dir: PathBuf,
    is_static: bool,
}

fn find_ffmpeg_paths(manifest_dir: &Path, target: &str) -> FfmpegPaths {
    if let Ok(dir) = env::var("FFMPEG_DIR") {
        let root = PathBuf::from(dir);
        let inc = root.join("include");
        let lib = root.join("lib");
        if inc.is_dir() && lib.is_dir() {
            let is_static = target.contains("android") || lib.join("libavcodec.a").is_file();
            return FfmpegPaths { include_dir: inc, lib_dir: lib, is_static };
        }
    }

    if target.contains("android") {
        let abi = if target.starts_with("aarch64") {
            "arm64-v8a"
        } else if target.starts_with("x86_64") {
            "x86_64"
        } else if target.starts_with("armv7") {
            "armeabi-v7a"
        } else {
            "x86"
        };
        let root = manifest_dir.join("..").join("prebuilt").join("ffmpeg").join(abi);
        let inc = root.join("include");
        let lib = root.join("lib");
        if inc.is_dir() && lib.is_dir() {
            return FfmpegPaths { include_dir: inc, lib_dir: lib, is_static: true };
        }
        panic!(
            "Prebuilt FFmpeg for Android ABI '{}' not found at {}. Run scripts/build-ffmpeg-android.sh first.",
            abi, root.display()
        );
    }

    if target.contains("windows") {
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            let winget_pkgs = PathBuf::from(local_app_data).join("Microsoft").join("WinGet").join("Packages");
            if let Ok(entries) = fs::read_dir(&winget_pkgs) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with("Gyan.FFmpeg.Shared") {
                        if let Ok(subs) = fs::read_dir(entry.path()) {
                            for sub in subs.flatten() {
                                let inc = sub.path().join("include");
                                let lib = sub.path().join("lib");
                                if inc.is_dir() && lib.is_dir() {
                                    return FfmpegPaths { include_dir: inc, lib_dir: lib, is_static: false };
                                }
                            }
                        }
                    }
                }
            }
        }
        panic!("FFmpeg development files not found on Windows. Set FFMPEG_DIR or install Gyan.FFmpeg.Shared.");
    }

    let linux_candidates = [
        ("/usr/include/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu"),
        ("/usr/include/aarch64-linux-gnu", "/usr/lib/aarch64-linux-gnu"),
        ("/usr/include", "/usr/lib/x86_64-linux-gnu"),
        ("/usr/include", "/usr/lib"),
        ("/opt/homebrew/include", "/opt/homebrew/lib"),
        ("/usr/local/include", "/usr/local/lib"),
    ];
    for (inc_s, lib_s) in linux_candidates {
        let inc = PathBuf::from(inc_s);
        let lib = PathBuf::from(lib_s);
        if inc.join("libavcodec").join("avcodec.h").is_file() && lib.is_dir() {
            return FfmpegPaths { include_dir: inc, lib_dir: lib, is_static: false };
        }
    }
    FfmpegPaths { include_dir: PathBuf::from("/usr/include"), lib_dir: PathBuf::from("/usr/lib"), is_static: false }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor_dir = manifest_dir.join("..").join("vendor");
    let vgm_root = vendor_dir.join("vgmstream");
    let src_dir = vgm_root.join("src");
    let ogg_root = vendor_dir.join("ogg");
    let vorbis_root = vendor_dir.join("vorbis");

    println!("cargo:rerun-if-changed={}", src_dir.display());
    println!("cargo:rerun-if-changed=mpg123_ffmpeg_shim.c");
    println!("cargo:rerun-if-changed=ffmpeg_bridge.c");
    println!("cargo:rerun-if-changed=vorbis_enc_bridge.c");
    println!("cargo:rerun-if-changed=svs_fixed.c");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");
    let ffmpeg = find_ffmpeg_paths(&manifest_dir, &target);

    // 1. Build libogg + libvorbis + FFmpeg bridges (mpg123 shim + standalone audio bridge)
    let mut codec_build = cc::Build::new();
    codec_build
        .include(vgm_root.join("ext_includes"))
        .include(ogg_root.join("include"))
        .include(vorbis_root.join("include"))
        .include(vorbis_root.join("lib"))
        .include(&ffmpeg.include_dir)
        .warnings(false);

    if is_msvc {
        codec_build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        codec_build.flag("-std=gnu99");
    }

    codec_build.file(ogg_root.join("src").join("bitwise.c"));
    codec_build.file(ogg_root.join("src").join("framing.c"));

    let mut vorbis_files = Vec::new();
    collect_c_files(&vorbis_root.join("lib"), &mut vorbis_files);
    for f in &vorbis_files {
        let fname = f.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(fname, "barkmel.c" | "misc.c" | "psytune.c" | "tone.c") {
            continue;
        }
        codec_build.file(f);
    }

    codec_build.file(manifest_dir.join("mpg123_ffmpeg_shim.c"));
    codec_build.file(manifest_dir.join("ffmpeg_bridge.c"));
    codec_build.file(manifest_dir.join("vorbis_enc_bridge.c"));
    codec_build.compile("vgmstream_codecs");

    // 2. Build vgmstream with VGM_USE_VORBIS, VGM_USE_MPEG & VGM_USE_FFMPEG enabled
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
        .include(&ffmpeg.include_dir)
        .include(&src_dir)
        .include(src_dir.join("base"))
        .include(src_dir.join("coding"))
        .include(src_dir.join("layout"))
        .include(src_dir.join("meta"))
        .include(src_dir.join("util"))
        .define("VGM_USE_VORBIS", None)
        .define("VGM_USE_MPEG", None)
        .define("VGM_USE_FFMPEG", None)
        .warnings(false);

    if is_msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build.flag("-std=gnu99");
        build.flag_if_supported("-Wno-incompatible-pointer-types");
    }

    for f in &c_files {
        if f.file_name().and_then(|s| s.to_str()) == Some("svs.c") {
            continue;
        }
        build.file(f);
    }
    build.file(manifest_dir.join("svs_fixed.c"));
    build.compile("vgmstream");

    // 3. Link FFmpeg libraries
    println!("cargo:rustc-link-search=native={}", ffmpeg.lib_dir.display());
    if ffmpeg.is_static {
        println!("cargo:rustc-link-lib=static=avformat");
        println!("cargo:rustc-link-lib=static=avcodec");
        println!("cargo:rustc-link-lib=static=swresample");
        println!("cargo:rustc-link-lib=static=avutil");
        println!("cargo:rustc-link-lib=z");
        println!("cargo:rustc-link-lib=m");
    } else {
        println!("cargo:rustc-link-lib=avformat");
        println!("cargo:rustc-link-lib=avcodec");
        println!("cargo:rustc-link-lib=swresample");
        println!("cargo:rustc-link-lib=avutil");
    }
}