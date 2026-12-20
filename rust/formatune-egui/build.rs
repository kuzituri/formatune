use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn find_windows_ffmpeg_bin() -> Option<PathBuf> {
    if let Ok(dir) = env::var("FFMPEG_DIR") {
        let bin = PathBuf::from(dir).join("bin");
        if bin.is_dir() {
            return Some(bin);
        }
    }
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        let winget_pkgs = PathBuf::from(local_app_data)
            .join("Microsoft")
            .join("WinGet")
            .join("Packages");
        if let Ok(entries) = fs::read_dir(&winget_pkgs) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("Gyan.FFmpeg.Shared") {
                    if let Ok(subs) = fs::read_dir(entry.path()) {
                        for sub in subs.flatten() {
                            let bin = sub.path().join("bin");
                            if bin.is_dir() {
                                return Some(bin);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn copy_dlls(src_dir: &Path, dst_dir: &Path) {
    let Ok(entries) = fs::read_dir(src_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("dll"))
            .unwrap_or(false)
        {
            if let Some(file_name) = path.file_name() {
                let dst = dst_dir.join(file_name);
                if !dst.exists() {
                    let _ = fs::copy(&path, &dst);
                }
            }
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    if let Some(bin_dir) = find_windows_ffmpeg_bin() {
        // OUT_DIR is typically target/<profile>/build/<crate>-<hash>/out
        if let Ok(out_dir) = env::var("OUT_DIR") {
            let out_path = PathBuf::from(out_dir);
            if let Some(profile_dir) = out_path.ancestors().nth(3) {
                copy_dlls(&bin_dir, profile_dir);
            }
        }
    }
}
