//! M3U playlist normalization, Shift-JIS/UTF-8 text decoding, and NSF2 chunk metadata parsing.

use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub(crate) struct Nsf2Metadata {
    pub game: Option<String>,
    pub author: Option<String>,
    pub copyright: Option<String>,
    pub ripper: Option<String>,
    pub track_labels: Vec<String>,
    pub track_authors: Vec<String>,
    pub track_times_ms: Vec<i32>,
    pub track_fades_ms: Vec<i32>,
    pub playlist: Vec<usize>,
}

pub(crate) fn decode_text_bytes(raw: &[u8]) -> String {
    let bytes = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    let bytes = &bytes[..end];
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_string();
    }
    let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    decoded
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

pub(crate) fn decode_m3u_to_utf8(raw: &[u8]) -> String {
    let text = if let Some(rest) = raw.strip_prefix(&[0xFF, 0xFE]) {
        encoding_rs::UTF_16LE.decode(rest).0.into_owned()
    } else if let Some(rest) = raw.strip_prefix(&[0xFE, 0xFF]) {
        encoding_rs::UTF_16BE.decode(rest).0.into_owned()
    } else if let Some(rest) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        match std::str::from_utf8(rest) {
            Ok(s) => s.to_owned(),
            Err(_) => encoding_rs::SHIFT_JIS.decode(rest).0.into_owned(),
        }
    } else if let Ok(s) = std::str::from_utf8(raw) {
        s.to_owned()
    } else {
        encoding_rs::SHIFT_JIS.decode(raw).0.into_owned()
    };

    // Strip embedded NUL bytes (M3u_Playlist rejects NULs inside lines) and normalize EOLs.
    let no_nul = if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text
    };
    no_nul.replace("\r\n", "\n").replace('\r', "\n")
}

fn extract_m3u_entry_basenames(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut raw_slice_end = bytes.len();
    let mut unescaped = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b':' && i + 2 < bytes.len() && bytes[i + 1] == b':' && bytes[i + 2] != b',' {
            raw_slice_end = i;
            break;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'$' || bytes[j].is_ascii_digit()) {
                raw_slice_end = i;
                break;
            }
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            let rest = &line[i..];
            if let Some(ch) = rest.chars().next() {
                unescaped.push(ch);
                i += ch.len_utf8();
                continue;
            }
        }
        let rest = &line[i..];
        if let Some(ch) = rest.chars().next() {
            unescaped.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    let mut out = Vec::new();
    let raw_field = line[..raw_slice_end].trim();
    if let Some(base) = raw_field.rsplit(['/', '\\']).next().map(str::trim) {
        if !base.is_empty() {
            out.push(base.to_ascii_lowercase());
        }
    }
    let unescaped_trimmed = unescaped.trim();
    if let Some(base) = unescaped_trimmed.rsplit(['/', '\\']).next().map(str::trim) {
        if !base.is_empty() {
            let lower = base.to_ascii_lowercase();
            if !out.contains(&lower) {
                out.push(lower);
            }
        }
    }
    out
}

fn parse_m3u_track_token(line: &str) -> Option<(usize, usize, bool, usize, Option<&str>)> {
    let bytes = line.as_bytes();
    let skip_spaces = |mut pos: usize| -> usize {
        while pos < bytes.len() && bytes[pos] == b' ' {
            pos += 1;
        }
        pos
    };

    let mut i = 0;
    let mut track_start: Option<usize> = None;
    let mut type_tag: Option<&str> = None;

    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if b == b',' {
            let p = skip_spaces(i);
            if p < bytes.len() && (bytes[p] == b'$' || bytes[p].is_ascii_digit()) {
                track_start = Some(p);
                break;
            }
        }
        if b == b':' && i + 1 < bytes.len() && bytes[i] == b':' {
            // Match GME M3u_Playlist::parse_filename ::type delimiter
            if i + 2 >= bytes.len() || bytes[i + 2] != b',' {
                let tag_start = i + 1;
                let mut j = tag_start;
                while j < bytes.len() && bytes[j] != b',' {
                    j += 1;
                }
                type_tag = Some(&line[tag_start..j]);
                if j < bytes.len() && bytes[j] == b',' {
                    track_start = Some(skip_spaces(j + 1));
                }
                break;
            }
        }
        if b == b'\\' && i < bytes.len() {
            i += 1;
        }
    }

    let start = track_start?;
    if start >= bytes.len() {
        return None;
    }

    if bytes[start] == b'$' {
        let mut end = start + 1;
        while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
            end += 1;
        }
        if end == start + 1 {
            return None;
        }
        let val = usize::from_str_radix(&line[start + 1..end], 16).ok()?;
        Some((start, end, true, val, type_tag))
    } else if bytes[start].is_ascii_digit() {
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let val = line[start..end].parse::<usize>().ok()?;
        Some((start, end, false, val, type_tag))
    } else {
        None
    }
}

pub(crate) fn prepare_m3u_for_file(
    raw: &[u8],
    file_name: &str,
    raw_track_count: usize,
) -> Option<Vec<u8>> {
    let utf8_text = decode_m3u_to_utf8(raw);
    let target_basename = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .trim()
        .to_ascii_lowercase();

    let lines: Vec<&str> = utf8_text.lines().collect();
    let has_target_match = !target_basename.is_empty()
        && lines.iter().any(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty()
                && !trimmed.starts_with('#')
                && extract_m3u_entry_basenames(trimmed)
                    .iter()
                    .any(|b| b == &target_basename)
        });

    let mut kept_lines: Vec<&str> = Vec::with_capacity(lines.len());
    let mut entry_count = 0usize;
    let mut is_gbs = target_basename.ends_with(".gbs");
    let mut has_decimal = false;
    let mut has_zero_decimal = false;
    let mut max_decimal = 0usize;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            kept_lines.push(trimmed);
            continue;
        }
        if has_target_match
            && !extract_m3u_entry_basenames(trimmed)
                .iter()
                .any(|b| b == &target_basename)
        {
            continue;
        }
        if let Some((_, _, is_hex, val, tag)) = parse_m3u_track_token(trimmed) {
            if tag.is_some_and(|t| t.eq_ignore_ascii_case("GBS")) {
                is_gbs = true;
            }
            if !is_hex {
                has_decimal = true;
                if val == 0 {
                    has_zero_decimal = true;
                }
                max_decimal = max_decimal.max(val);
            }
        }
        kept_lines.push(trimmed);
        entry_count += 1;
    }

    if entry_count == 0 {
        return None;
    }

    // GME's M3U parser treats decimal track numbers as 1-based for formats without the
    // 0-based flag (including GBS), whereas standard NEZplug GBS M3U files are 0-based.
    // Rewriting 0-based decimal tokens as `$HEX` keeps GME's 0-based track index intact.
    let rewrite_decimal_to_zero_based_hex = if is_gbs {
        has_decimal && (has_zero_decimal || max_decimal < raw_track_count)
    } else {
        has_decimal && has_zero_decimal
    };

    let mut out = String::with_capacity(utf8_text.len() + 16);
    for trimmed in kept_lines {
        if !trimmed.starts_with('#') && rewrite_decimal_to_zero_based_hex {
            if let Some((start, end, is_hex, val, _)) = parse_m3u_track_token(trimmed) {
                if !is_hex {
                    out.push_str(&trimmed[..start]);
                    out.push_str(&format!("${val:X}"));
                    out.push_str(&trimmed[end..]);
                    out.push('\n');
                    continue;
                }
            }
        }
        out.push_str(trimmed);
        out.push('\n');
    }

    Some(out.into_bytes())
}

fn split_nul_strings(body: &[u8]) -> Vec<String> {
    let trimmed = body.strip_suffix(&[0]).unwrap_or(body);
    trimmed.split(|&b| b == 0).map(decode_text_bytes).collect()
}

pub(crate) fn parse_nsf2_metadata(payload: &[u8], raw_track_count: usize) -> Option<Nsf2Metadata> {
    if payload.len() < 0x80 || &payload[0..5] != b"NESM\x1A" || payload[5] != 2 {
        return None;
    }
    let flags = payload[0x7C];
    if (flags & 0x80) == 0 {
        return None;
    }
    let prg_len = (payload[0x7D] as usize)
        | ((payload[0x7E] as usize) << 8)
        | ((payload[0x7F] as usize) << 16);
    let mut pos = 0x80usize.saturating_add(prg_len);
    if pos >= payload.len() {
        return None;
    }

    let mut meta = Nsf2Metadata::default();
    let mut has_any = false;

    while pos + 8 <= payload.len() {
        let chunk_len = u32::from_le_bytes([
            payload[pos],
            payload[pos + 1],
            payload[pos + 2],
            payload[pos + 3],
        ]) as usize;
        let tag = &payload[pos + 4..pos + 8];
        pos += 8;

        if tag == b"NEND" {
            break;
        }
        if pos.saturating_add(chunk_len) > payload.len() {
            break;
        }
        let body = &payload[pos..pos + chunk_len];
        pos += chunk_len;

        match tag {
            b"tlbl" => {
                meta.track_labels = split_nul_strings(body);
                has_any = true;
            }
            b"taut" => {
                meta.track_authors = split_nul_strings(body);
                has_any = true;
            }
            b"auth" => {
                let parts = split_nul_strings(body);
                if let Some(v) = parts.first().filter(|s| !s.is_empty()) {
                    meta.game = Some(v.clone());
                }
                if let Some(v) = parts.get(1).filter(|s| !s.is_empty()) {
                    meta.author = Some(v.clone());
                }
                if let Some(v) = parts.get(2).filter(|s| !s.is_empty()) {
                    meta.copyright = Some(v.clone());
                }
                if let Some(v) = parts.get(3).filter(|s| !s.is_empty()) {
                    meta.ripper = Some(v.clone());
                }
                has_any = true;
            }
            b"time" => {
                meta.track_times_ms = body
                    .chunks_exact(4)
                    .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                has_any = true;
            }
            b"fade" => {
                meta.track_fades_ms = body
                    .chunks_exact(4)
                    .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                has_any = true;
            }
            b"plst" => {
                meta.playlist = body
                    .iter()
                    .map(|&idx| idx as usize)
                    .filter(|&idx| idx < raw_track_count)
                    .collect();
                has_any = true;
            }
            _ => {}
        }
    }

    if has_any {
        Some(meta)
    } else {
        None
    }
}

fn count_m3u_lines(bytes: &[u8], target_base_lower: &str) -> (usize, usize) {
    let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes));
    let mut matching = 0usize;
    let mut total = 0usize;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        total += 1;
        let head = line.split("::").next().unwrap_or(line);
        let head = head.split(',').next().unwrap_or(head).trim();
        let entry_base = head
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(head)
            .to_ascii_lowercase();
        if entry_base == target_base_lower {
            matching += 1;
        }
    }
    (matching, total)
}

pub(crate) fn find_m3u_for_file(
    file_name: &str,
    libs: &HashMap<String, Vec<u8>>,
) -> Option<Vec<u8>> {
    if libs.is_empty() {
        return None;
    }
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let base_lower = base.to_ascii_lowercase();
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    let target_m3u = format!("{stem}.m3u").to_ascii_lowercase();
    let target_m3u8 = format!("{stem}.m3u8").to_ascii_lowercase();

    let mut m3us: Vec<(&str, &[u8], usize, usize)> = libs
        .iter()
        .filter_map(|(k, v)| {
            let lower = k.to_ascii_lowercase();
            if lower.ends_with(".m3u") || lower.ends_with(".m3u8") {
                let (matching, total) = count_m3u_lines(v, &base_lower);
                Some((k.as_str(), v.as_slice(), matching, total))
            } else {
                None
            }
        })
        .collect();
    if m3us.is_empty() {
        return None;
    }
    m3us.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    // 1. Exact stem match (<game>.m3u) with multiple entries
    if let Some((_, bytes, _, _)) = m3us.iter().find(|(k, _, _, total)| {
        let lower = k.to_ascii_lowercase();
        (lower == target_m3u || lower == target_m3u8) && *total >= 2
    }) {
        return Some(bytes.to_vec());
    }

    // 2. Any multi-entry playlist referencing this file (pick the most complete one)
    if let Some((_, bytes, _, _)) = m3us
        .iter()
        .filter(|(_, _, matching, _)| *matching >= 2)
        .max_by_key(|(_, _, matching, _)| *matching)
    {
        return Some(bytes.to_vec());
    }

    // 3. Multiple per-track .m3u files (e.g. "01 Title.m3u", "02 Stage.m3u" for GBS/NSF rips)
    let per_track: Vec<&[u8]> = m3us
        .iter()
        .filter(|(_, _, matching, _)| *matching >= 1)
        .map(|(_, bytes, _, _)| *bytes)
        .collect();
    if per_track.len() >= 2 {
        let mut merged = Vec::new();
        for bytes in per_track {
            let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            merged.extend_from_slice(clean);
            if !merged.ends_with(b"\n") {
                merged.push(b'\n');
            }
        }
        return Some(merged);
    }

    // 4. Fallback: exact stem match or single multi-entry M3U
    if let Some((_, bytes, _, _)) = m3us.iter().find(|(k, _, _, _)| {
        let lower = k.to_ascii_lowercase();
        lower == target_m3u || lower == target_m3u8
    }) {
        return Some(bytes.to_vec());
    }
    m3us.iter()
        .filter(|(_, _, _, total)| *total >= 2)
        .max_by_key(|(_, _, _, total)| *total)
        .map(|(_, bytes, _, _)| bytes.to_vec())
}
