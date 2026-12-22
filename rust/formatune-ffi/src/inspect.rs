use std::collections::HashMap;
use std::fs;
use std::path::Path;

use formatune_core::FormatuneEngine;

const LIB_EXTS: &[&str] = &[
    "psflib", "psf2lib", "usflib", "2sflib", "gsflib", "m3u", "m3u8", "txt", "txth",
];

pub(crate) fn collect_companion_libs(path: &Path) -> HashMap<String, Vec<u8>> {
    let mut libs = HashMap::new();
    let Some(parent) = path.parent() else {
        return libs;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return libs;
    };
    let target_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let target_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower_name = name.to_ascii_lowercase();
        if lower_name == target_name {
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let is_lib_ext = LIB_EXTS.iter().any(|&e| e.eq_ignore_ascii_case(ext));
        let is_same_stem_companion = !target_stem.is_empty() && stem == target_stem;
        let is_dot_txth = lower_name == ".txth" || lower_name.ends_with(".txth");

        if is_lib_ext || is_same_stem_companion || is_dot_txth {
            if let Ok(meta) = p.metadata() {
                if meta.len() > 64 * 1024 * 1024 {
                    continue;
                }
            }
            if let Ok(bytes) = fs::read(&p) {
                libs.insert(name.to_string(), bytes);
            }
        }
    }
    libs
}

pub(crate) fn parse_psf_tag_quick(data: &[u8]) -> Option<(String, u64)> {
    let needle = b"[TAG]";
    let start = data.windows(needle.len()).rposition(|w| w == needle)?;
    let tag_text = String::from_utf8_lossy(&data[start + needle.len()..]);
    let mut title = String::new();
    let mut dur_ms = 0u64;
    for line in tag_text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "title" && !val.is_empty() {
                title = val.to_string();
            } else if key == "length" && !val.is_empty() {
                let parts: Vec<&str> = val.split(':').collect();
                let secs: f64 = match parts.as_slice() {
                    [m, s] => {
                        m.trim().parse::<f64>().unwrap_or(0.0) * 60.0
                            + s.trim().parse::<f64>().unwrap_or(0.0)
                    }
                    [h, m, s] => {
                        h.trim().parse::<f64>().unwrap_or(0.0) * 3600.0
                            + m.trim().parse::<f64>().unwrap_or(0.0) * 60.0
                            + s.trim().parse::<f64>().unwrap_or(0.0)
                    }
                    [s] => s.trim().parse::<f64>().unwrap_or(0.0),
                    _ => 0.0,
                };
                if secs > 0.0 {
                    dur_ms = (secs * 1000.0).round() as u64;
                }
            }
        }
    }
    Some((title, dur_ms))
}

pub(crate) fn inspect_subtracks_json(path: &Path) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| format!("Failed to read file: {e}"))?;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");
    let libs = collect_companion_libs(path);
    let list = FormatuneEngine::inspect_subtracks_with_libs(&data, file_name, &libs)?;
    Ok(serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string()))
}

pub(crate) fn inspect_file_meta_json(path: &Path) -> Result<String, String> {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = fs::read(path).map_err(|e| format!("Failed to read file: {e}"))?;

    // Fast path 1: xSF / PSF family — parse [TAG] directly without booting emulators
    if matches!(
        ext.as_str(),
        "psf" | "minipsf" | "psf2" | "minipsf2" | "2sf" | "mini2sf" | "gsf" | "minigsf" | "usf"
            | "miniusf"
    ) {
        let (title, dur_ms) = parse_psf_tag_quick(&data).unwrap_or_default();
        return Ok(serde_json::json!({
            "title": title,
            "durationMs": dur_ms,
            "subtracks": [],
        })
        .to_string());
    }

    // Fast path 2: GME / FTM / FSB — inspect_subtracks_with_libs gives tags + subtracks
    if matches!(
        ext.as_str(),
        "gbs" | "nsf" | "nsfe" | "spc" | "vgm" | "vgz" | "hes" | "ay" | "gym" | "kss" | "sap"
            | "ftm" | "0cc" | "dnm" | "fsb"
    ) {
        let libs = collect_companion_libs(path);
        if let Ok(list) = FormatuneEngine::inspect_subtracks_with_libs(&data, file_name, &libs) {
            let title = list.first().map(|s| s.title.clone()).unwrap_or_default();
            let dur_ms = list.first().map(|s| s.duration_ms).unwrap_or(0);
            return Ok(serde_json::json!({
                "title": title,
                "durationMs": dur_ms,
                "subtracks": list,
            })
            .to_string());
        }
    }

    // Fallback: temporary engine probe for FFmpeg / Tracker / MIDI tags
    let mut eng = FormatuneEngine::new(44_100);
    let libs = HashMap::new();
    match eng.load_bytes_with_libs(&data, file_name, &libs) {
        Ok(snap) => Ok(serde_json::json!({
            "title": snap.metadata.song,
            "durationMs": snap.effective_duration_ms,
            "subtracks": snap.subtracks,
        })
        .to_string()),
        Err(_) => Ok("{\"title\":\"\",\"durationMs\":0,\"subtracks\":[]}".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_psf_tag_title_and_duration() {
        let bytes = b"PSF\x01dummy[TAG]title=Main Theme\nlength=2:05.5\n";
        let (title, dur_ms) = parse_psf_tag_quick(bytes).expect("tag should parse");
        assert_eq!(title, "Main Theme");
        assert_eq!(dur_ms, 125_500);
    }
}
