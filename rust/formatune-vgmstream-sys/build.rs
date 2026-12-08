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
    let vgm_root = manifest_dir.join("..").join("vendor").join("vgmstream");
    let src_dir = vgm_root.join("src");

    println!("cargo:rerun-if-changed={}", src_dir.display());

    let mut c_files = Vec::new();
    collect_c_files(&src_dir, &mut c_files);
    collect_c_files(&src_dir.join("base"), &mut c_files);
    collect_c_files(&src_dir.join("coding"), &mut c_files);
    collect_c_files(&src_dir.join("coding").join("libs"), &mut c_files);
    collect_c_files(&src_dir.join("layout"), &mut c_files);
    collect_c_files(&src_dir.join("meta"), &mut c_files);
    collect_c_files(&src_dir.join("util"), &mut c_files);

    let target = env::var("TARGET").unwrap_or_default();
    let is_msvc = target.contains("msvc");

    let mut build = cc::Build::new();
    build
        .include(vgm_root.join("ext_includes"))
        .include(&src_dir)
        .include(src_dir.join("base"))
        .include(src_dir.join("coding"))
        .include(src_dir.join("layout"))
        .include(src_dir.join("meta"))
        .include(src_dir.join("util"))
        .warnings(false);

    if is_msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build.flag("-std=c99");
    }

    for f in &c_files {
        build.file(f);
    }

    build.compile("vgmstream");
}
