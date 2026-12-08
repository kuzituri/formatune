use std::collections::{HashMap, HashSet};
use std::io::Read;

use flate2::read::ZlibDecoder;

/// Parsed PSF family container (PSF1, PSF2, GSF, 2SF, USF, SSF, DSF, etc.).
/// Implements the PSF specification cleanly in pure Rust without fixed 1KB tag limits,
/// UTF-8 offset bugs, or broken timestamp parsing.
#[derive(Debug, Clone)]
pub struct PsfContainer {
    pub version: u8,
    pub reserved: Vec<u8>,
    pub program: Vec<u8>,
    /// Case-folded (lowercase) tag keys -> trimmed values.
    pub tags: HashMap<String, String>,
}

impl PsfContainer {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        if data.len() < 16 {
            return Err("File too small for PSF header".to_string());
        }
        if &data[0..3] != b"PSF" {
            return Err("Missing PSF magic header".to_string());
        }

        let version = data[3];
        let reserved_len = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let compressed_len = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;

        let reserved_end = 16usize
            .checked_add(reserved_len)
            .ok_or_else(|| "PSF reserved_len overflow".to_string())?;
        let program_end = reserved_end
            .checked_add(compressed_len)
            .ok_or_else(|| "PSF compressed_len overflow".to_string())?;

        if program_end > data.len() {
            return Err("PSF container truncated before end of program data".to_string());
        }

        let reserved = data[16..reserved_end].to_vec();

        let program = if compressed_len > 0 {
            let mut z = ZlibDecoder::new(&data[reserved_end..program_end]);
            let mut out = Vec::new();
            z.read_to_end(&mut out)
                .map_err(|e| format!("PSF zlib inflate failed: {e}"))?;
            out
        } else {
            Vec::new()
        };

        let tags = parse_psf_tags(&data[program_end..]);

        Ok(Self {
            version,
            reserved,
            program,
            tags,
        })
    }

    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags.get(&key.to_ascii_lowercase()).map(|s| s.as_str())
    }

    pub fn length_ms(&self) -> Option<u64> {
        self.tag("length").and_then(parse_psf_time_ms)
    }

    pub fn fade_ms(&self) -> Option<u64> {
        self.tag("fade").and_then(parse_psf_time_ms)
    }

    pub fn refresh_hz(&self) -> Option<u32> {
        self.tag("_refresh").and_then(|v| v.parse::<u32>().ok())
    }
}

/// Parses an arbitrary-length PSF `[TAG]` block with accurate `utf8=1` handling,
/// case-insensitive keys, and `split_once('=')` so '=' inside values is preserved.
pub fn parse_psf_tags(tail: &[u8]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if tail.len() < 5 || &tail[0..5] != b"[TAG]" {
        return map;
    }
    let raw = &tail[5..];

    // First scan ASCII lines for `utf8=1` (case-insensitive) before decoding full text
    let ascii_probe = String::from_utf8_lossy(raw);
    let is_utf8 = ascii_probe.lines().any(|line| {
        if let Some((k, v)) = line.split_once('=') {
            k.trim().eq_ignore_ascii_case("utf8") && v.trim() == "1"
        } else {
            false
        }
    });

    let decoded = if is_utf8 {
        String::from_utf8_lossy(raw).into_owned()
    } else {
        // Check if valid UTF-8 anyway; otherwise map bytes safely (Latin-1/ASCII fallback)
        match std::str::from_utf8(raw) {
            Ok(s) => s.to_string(),
            Err(_) => raw.iter().map(|&b| b as char).collect(),
        }
    };

    for line in decoded.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if !key.is_empty() {
                map.entry(key)
                    .and_modify(|existing: &mut String| {
                        existing.push('\n');
                        existing.push_str(val);
                    })
                    .or_insert_with(|| val.to_string());
            }
        }
    }

    map
}

/// Parses PSF timestamp strings into milliseconds:
/// Supports `HH:MM:SS.mmm`, `MM:SS.mmm`, `MM:SS`, `SS.mmm`, `SS` (with `.` or `,` decimal).
pub fn parse_psf_time_ms(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Split optional fractional seconds (.mmm or ,mmm)
    let (main_part, frac_ms) = if let Some(dot_idx) = trimmed.rfind(['.', ',']) {
        let frac_str = &trimmed[dot_idx + 1..];
        let digits: String = frac_str.chars().take_while(|c| c.is_ascii_digit()).collect();
        let ms = match digits.len() {
            0 => 0u64,
            1 => digits.parse::<u64>().ok()? * 100,
            2 => digits.parse::<u64>().ok()? * 10,
            _ => digits[..3].parse::<u64>().ok()?,
        };
        (&trimmed[..dot_idx], ms)
    } else {
        (trimmed, 0u64)
    };

    let parts: Vec<&str> = main_part.split(':').collect();
    let total_secs: u64 = match parts.len() {
        1 => parts[0].trim().parse::<u64>().ok()?,
        2 => {
            let m = parts[0].trim().parse::<u64>().ok()?;
            let sec = parts[1].trim().parse::<u64>().ok()?;
            m.saturating_mul(60).saturating_add(sec)
        }
        3 => {
            let h = parts[0].trim().parse::<u64>().ok()?;
            let m = parts[1].trim().parse::<u64>().ok()?;
            let sec = parts[2].trim().parse::<u64>().ok()?;
            h.saturating_mul(3600)
                .saturating_add(m.saturating_mul(60))
                .saturating_add(sec)
        }
        _ => return None,
    };

    Some(total_secs.saturating_mul(1000).saturating_add(frac_ms))
}

/// Resolves `_lib` and `_lib2`..`_libN` chains in PSF specification load order:
/// deepest `_lib` first -> ... -> main container -> `_lib2` -> `_lib3` ...
/// Guards against cycles and excessive nesting depth.
pub fn resolve_psf_chain<F>(
    main_name: &str,
    main_bytes: &[u8],
    expected_version: Option<u8>,
    mut fetch_lib: F,
) -> Result<(PsfContainer, Vec<PsfContainer>), String>
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let main = PsfContainer::parse(main_bytes)?;
    if let Some(ver) = expected_version {
        if main.version != ver {
            return Err(format!(
                "Unexpected PSF version 0x{:02X} (expected 0x{:02X})",
                main.version, ver
            ));
        }
    }

    let mut visited = HashSet::new();
    visited.insert(main_name.to_ascii_lowercase());

    let mut ordered = Vec::new();
    collect_chain(&main, 0, &mut visited, &mut fetch_lib, &mut ordered)?;
    Ok((main, ordered))
}

fn collect_chain<F>(
    node: &PsfContainer,
    depth: usize,
    visited: &mut HashSet<String>,
    fetch_lib: &mut F,
    out: &mut Vec<PsfContainer>,
) -> Result<(), String>
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    if depth > 10 {
        return Err("PSF _lib nesting depth exceeded".to_string());
    }

    // 1. Primary `_lib` loads BEFORE current node
    if let Some(lib_name) = node.tag("_lib") {
        let key = lib_name.to_ascii_lowercase();
        if visited.insert(key) {
            let bytes = fetch_lib(lib_name)
                .ok_or_else(|| format!("Missing required PSF library file: {lib_name}"))?;
            let lib_container = PsfContainer::parse(&bytes)?;
            collect_chain(&lib_container, depth + 1, visited, fetch_lib, out)?;
        }
    }

    // 2. Current node itself
    out.push(node.clone());

    // 3. Numbered `_lib2`, `_lib3`, ... load AFTER current node
    for n in 2..=16 {
        let tag_key = format!("_lib{n}");
        if let Some(lib_name) = node.tag(&tag_key) {
            let key = lib_name.to_ascii_lowercase();
            if visited.insert(key) {
                let bytes = fetch_lib(lib_name)
                    .ok_or_else(|| format!("Missing required PSF library file: {lib_name}"))?;
                let lib_container = PsfContainer::parse(&bytes)?;
                collect_chain(&lib_container, depth + 1, visited, fetch_lib, out)?;
            }
        } else {
            break;
        }
    }

    Ok(())
}

/// Pure-Rust PSF2 Virtual File System (PSF2FS) parsed from PSF2 `reserved` sections.
#[derive(Debug, Default)]
pub struct Psf2Vfs {
    /// Lowercase normalized path (e.g. "/sound/bgm.sq") -> uncompressed file contents
    files: HashMap<String, Vec<u8>>,
}

impl Psf2Vfs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_reserved_section(&mut self, reserved: &[u8]) -> Result<(), String> {
        if reserved.len() < 4 {
            return Ok(());
        }
        self.parse_dir(reserved, 0, "")
    }

    fn parse_dir(&mut self, data: &[u8], offset: usize, prefix: &str) -> Result<(), String> {
        if offset + 4 > data.len() {
            return Ok(());
        }
        let count = u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]) as usize;

        let mut cursor = offset + 4;
        for _ in 0..count {
            if cursor + 48 > data.len() {
                break;
            }
            let name_raw = &data[cursor..cursor + 36];
            let name_len = name_raw.iter().position(|&b| b == 0).unwrap_or(36);
            let name = String::from_utf8_lossy(&name_raw[..name_len]).to_string();
            let entry_offset = u32::from_le_bytes([
                data[cursor + 36],
                data[cursor + 37],
                data[cursor + 38],
                data[cursor + 39],
            ]) as usize;
            let uncomp_size = u32::from_le_bytes([
                data[cursor + 40],
                data[cursor + 41],
                data[cursor + 42],
                data[cursor + 43],
            ]) as usize;
            let block_size = u32::from_le_bytes([
                data[cursor + 44],
                data[cursor + 45],
                data[cursor + 46],
                data[cursor + 47],
            ]) as usize;
            cursor += 48;

            let full_path = if prefix.is_empty() {
                format!("/{}", name.to_ascii_lowercase())
            } else {
                format!("{}/{}", prefix, name.to_ascii_lowercase())
            };

            if entry_offset == 0 && uncomp_size == 0 && block_size == 0 {
                // Empty file
                self.files.insert(full_path, Vec::new());
            } else if uncomp_size == 0 && block_size == 0 {
                // Subdirectory
                if entry_offset > offset {
                    self.parse_dir(data, entry_offset, &full_path)?;
                }
            } else if block_size > 0 {
                // Chunked zlib-compressed file
                let num_blocks = (uncomp_size + block_size - 1) / block_size;
                let table_end = entry_offset.saturating_add(num_blocks * 4);
                if table_end > data.len() {
                    continue;
                }
                let mut block_sizes = Vec::with_capacity(num_blocks);
                for b in 0..num_blocks {
                    let o = entry_offset + b * 4;
                    block_sizes.push(u32::from_le_bytes([
                        data[o],
                        data[o + 1],
                        data[o + 2],
                        data[o + 3],
                    ]) as usize);
                }
                let mut file_bytes = Vec::with_capacity(uncomp_size);
                let mut z_cursor = table_end;
                for csize in block_sizes {
                    if z_cursor + csize > data.len() {
                        break;
                    }
                    let mut dec = ZlibDecoder::new(&data[z_cursor..z_cursor + csize]);
                    let _ = dec.read_to_end(&mut file_bytes);
                    z_cursor += csize;
                }
                file_bytes.truncate(uncomp_size);
                self.files.insert(full_path, file_bytes);
            }
        }
        Ok(())
    }

    /// Reads bytes for `he_set_readfile` callback (matches `psf2fs_virtual_readfile` semantics).
    pub fn read_file(&self, path: &str, offset: i32, out: &mut [u8]) -> i32 {
        let normalized = format!(
            "/{}",
            path.trim()
                .replace('\\', "/")
                .trim_start_matches('/')
                .to_ascii_lowercase()
        );
        let Some(content) = self.files.get(&normalized) else {
            return -1;
        };
        if out.is_empty() {
            // Length query
            return content.len() as i32;
        }
        if offset < 0 {
            return -1;
        }
        let off = offset as usize;
        if off >= content.len() {
            return 0;
        }
        let n = (content.len() - off).min(out.len());
        out[..n].copy_from_slice(&content[off..off + n]);
        n as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn psf_time_parser_handles_all_formats() {
        assert_eq!(parse_psf_time_ms("2:30"), Some(150_000));
        assert_eq!(parse_psf_time_ms("2:30.500"), Some(150_500));
        assert_eq!(parse_psf_time_ms("2:30.5"), Some(150_500));
        assert_eq!(parse_psf_time_ms("1:02:03.25"), Some(3_723_250));
        assert_eq!(parse_psf_time_ms("10.5"), Some(10_500));
        assert_eq!(parse_psf_time_ms("8"), Some(8_000));
    }

    #[test]
    fn psf_tag_parser_handles_utf8_long_values_and_equals() {
        let mut raw = b"[TAG]utf8=1\nTitle=Boss Battle = Phase 2\nLength=3:15.250\nFade=10\nComment=".to_vec();
        raw.extend_from_slice("日本語コメントテスト".repeat(80).as_bytes());
        let tags = parse_psf_tags(&raw);
        assert_eq!(tags.get("title").map(|s| s.as_str()), Some("Boss Battle = Phase 2"));
        assert_eq!(tags.get("length").and_then(|s| parse_psf_time_ms(s)), Some(195_250));
        assert!(tags.get("comment").unwrap().len() > 1500);
    }
}
