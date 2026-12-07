//! sfnt — minimal TrueType/OpenType font parser.
//!
//! Detects sfnt-based font files (TTF, OTF/CFF, TTC collections) and
//! extracts family/subfamily/full-name/PostScript-name metadata from the
//! `name` table. No glyph parsing — cataloging metadata only.

use crate::{FontFile, FontFormat, FontMetadata, FontStyle};
use std::path::Path;

/// Detected sfnt flavor from the first four bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SfntKind {
    /// TrueType outlines (`\x00\x01\x00\x00`)
    TrueType,
    /// CFF/OpenType outlines (`OTTO`)
    OpenTypeCff,
    /// TrueType collection (`ttcf`)
    Collection,
    /// Old-style Mac TrueType (`true`)
    MacTrueType,
}

/// Detect the sfnt kind from raw file bytes.
pub fn detect_kind(data: &[u8]) -> Option<SfntKind> {
    match data.get(..4)? {
        [0x00, 0x01, 0x00, 0x00] => Some(SfntKind::TrueType),
        b"OTTO" => Some(SfntKind::OpenTypeCff),
        b"ttcf" => Some(SfntKind::Collection),
        b"true" => Some(SfntKind::MacTrueType),
        _ => None,
    }
}

fn be_u16(d: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(off)?, *d.get(off + 1)?]))
}

fn be_u32(d: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *d.get(off)?,
        *d.get(off + 1)?,
        *d.get(off + 2)?,
        *d.get(off + 3)?,
    ]))
}

/// Locate a table's (offset, length) inside an sfnt directory.
fn find_table(data: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
    let num_tables = be_u16(data, 4)? as usize;
    let dir_start = 12usize;
    for i in 0..num_tables {
        let rec = dir_start + i * 16;
        if data.get(rec..rec + 4)? == tag {
            let off = be_u32(data, rec + 8)? as usize;
            let len = be_u32(data, rec + 12)? as usize;
            return Some((off, len));
        }
    }
    None
}

fn decode_name_string(_data: &[u8], platform: u16, bytes: &[u8]) -> String {
    match platform {
        // Unicode platforms: UTF-16BE
        0 | 3 => {
            let mut out = String::new();
            for chunk in bytes.as_chunks::<2>().0 {
                out.push(char::from_u32(u16::from_be_bytes(*chunk) as u32).unwrap_or('\u{fffd}'));
            }
            out
        }
        // Macintosh platform: bytes are MacRoman; ASCII subset covers
        // virtually all real font names.
        _ => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// Parse the `name` table into nameID -> best string.
///
/// Preference order: Windows Unicode English (3,1,0x409) > Unicode any
/// (0,*) > Windows any (3,*) > Macintosh English (1,0,0) > first seen.
fn parse_name_table(data: &[u8]) -> std::collections::HashMap<u16, String> {
    let Some((start, len)) = find_table(data, b"name") else {
        return std::collections::HashMap::new();
    };
    let table = &data[start..start + len];
    let Some(count) = be_u16(table, 2) else {
        return std::collections::HashMap::new();
    };
    let Some(storage_off) = be_u16(table, 4).map(|v| v as usize) else {
        return std::collections::HashMap::new();
    };

    // Collect candidate strings per nameID with a preference rank.
    let mut best: std::collections::HashMap<u16, (u8, String)> = std::collections::HashMap::new();
    for i in 0..count as usize {
        let rec = 6 + i * 12;
        let (Some(platform), Some(_enc), Some(lang), Some(name_id), Some(sl), Some(so)) = (
            be_u16(table, rec),
            be_u16(table, rec + 2),
            be_u16(table, rec + 4),
            be_u16(table, rec + 6),
            be_u16(table, rec + 8),
            be_u16(table, rec + 10),
        ) else {
            continue;
        };
        let sstart = storage_off + so as usize;
        let send = sstart + sl as usize;
        let Some(bytes) = table.get(sstart..send) else {
            continue;
        };
        let rank = match (platform, lang) {
            (3, 0x409) => 0,
            (0, _) => 1,
            (3, _) => 2,
            (1, 0) => 3,
            _ => 4,
        };
        let s = decode_name_string(data, platform, bytes);
        if s.trim().is_empty() {
            continue;
        }
        match best.get(&name_id) {
            Some((r, _)) if *r <= rank => {}
            _ => {
                best.insert(name_id, (rank, s));
            }
        }
    }
    best.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

/// Extract preferred name-table strings (family, subfamily, full, PS name).
fn extract_names(data: &[u8]) -> (String, String, String, String) {
    let names = parse_name_table(data);
    let get = |id: u16, fallback: &str| {
        names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    };
    (get(1, "Unknown"), get(2, "Regular"), get(4, ""), get(6, ""))
}

fn style_from_subfamily(sub: &str) -> FontStyle {
    let s = sub.to_lowercase();
    match () {
        _ if s.contains("bold") && s.contains("italic") => FontStyle::BoldItalic,
        _ if s.contains("bold") => FontStyle::Bold,
        _ if s.contains("italic") || s.contains("oblique") => FontStyle::Italic,
        _ if s.contains("black") || s.contains("heavy") => FontStyle::Black,
        _ if s.contains("light") || s.contains("thin") => FontStyle::Light,
        _ if s.contains("medium") => FontStyle::Medium,
        _ => FontStyle::Regular,
    }
}

/// Parse a font file from disk into a `FontFile` with real metadata.
/// Returns `None` when the file is not a recognized sfnt font.
pub fn font_file_from_path(path: &Path) -> Option<FontFile> {
    let data = std::fs::read(path).ok()?;
    let kind = detect_kind(&data)?;
    let format = match kind {
        SfntKind::TrueType | SfntKind::MacTrueType => FontFormat::TrueType,
        SfntKind::OpenTypeCff => FontFormat::OpenType,
        // Collections contain multiple fonts; catalog as OpenType.
        SfntKind::Collection => FontFormat::OpenType,
    };

    let (family, subfamily, full_name, ps_name) = extract_names(&data);
    let style = style_from_subfamily(&subfamily);
    let meta = FontMetadata {
        family_name: family.clone(),
        subfamily_name: subfamily.clone(),
        full_name: if full_name.is_empty() {
            format!("{family} {subfamily}")
        } else {
            full_name
        },
        version: String::new(),
        copyright: String::new(),
        trademark: String::new(),
        vendor: String::new(),
        designer: String::new(),
        description: String::new(),
        format: format.clone(),
        style,
        units_per_em: 0,
        ascent: 0,
        descent: 0,
        line_gap: 0,
        cap_height: 0,
        x_height: 0,
        italic_angle: 0,
        weight_class: 0,
        width_class: 0,
        charset: String::new(),
        encoding: String::new(),
        postscript_name: if ps_name.is_empty() {
            format!("{}-{}", family.replace(' ', ""), subfamily.replace(' ', ""))
        } else {
            ps_name
        },
    };

    let meta_md = std::fs::metadata(path).ok()?;
    Some(FontFile {
        path: path.to_string_lossy().into_owned(),
        size: meta_md.len(),
        format,
        metadata: meta,
        checksum: simple_checksum(&data),
        modified_at: meta_md
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    })
}

fn simple_checksum(data: &[u8]) -> u32 {
    // FNV-1a — cheap integrity tag for cataloging, not cryptographic.
    let mut h: u32 = 0x811c9dc5;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// True when the path has a font-file extension worth probing.
pub fn looks_like_font(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "pfb" | "pcf" | "bdf"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sfnt_kinds() {
        assert_eq!(
            detect_kind(b"\x00\x01\x00\x00xxxx"),
            Some(SfntKind::TrueType)
        );
        assert_eq!(detect_kind(b"OTTOxxxx"), Some(SfntKind::OpenTypeCff));
        assert_eq!(detect_kind(b"ttcfxxxx"), Some(SfntKind::Collection));
        assert_eq!(detect_kind(b"truexxxx"), Some(SfntKind::MacTrueType));
        assert_eq!(detect_kind(b"notafont"), None);
        assert_eq!(detect_kind(b""), None);
    }

    #[test]
    fn parses_real_system_font() {
        // Any font under /usr/share/fonts works; skip when absent.
        let dir = Path::new("/usr/share/fonts");
        if !dir.exists() {
            return;
        }
        let mut found = None;
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if looks_like_font(&p) {
                        found = Some(p);
                        break;
                    }
                }
            }
            if found.is_some() {
                break;
            }
        }
        let Some(p) = found else { return };
        let ff = font_file_from_path(&p).expect("font should parse");
        assert!(!ff.metadata.family_name.is_empty());
        assert!(ff.size > 0);
    }
}
