#![forbid(unsafe_code)]
//! sigmaos-adobe-fonts — font catalog CLI with real sfnt scanning.
//!
//! Usage:
//!   sigmaos-adobe-fonts [--store f] init
//!   sigmaos-adobe-fonts [--store f] scan <dir> [collection-name] |
//!                       scan-file <path> [collection-name]
//!   sigmaos-adobe-fonts [--store f] list | families | search <query> |
//!                       get <path> | by-style <style> | by-format <format>
//!   sigmaos-adobe-fonts [--store f] collection list | collection get <name>
//!   sigmaos-adobe-fonts [--store f] stats
//!
//! Store: --store > $SIGMAOS_FONTS_STORE > XDG state sigmaos-adobe-fonts/fonts.json.
//! Default scan roots when <dir> omitted: /usr/share/fonts, ~/.local/share/fonts,
//! /usr/local/share/fonts.

use sigmaos_adobe_fonts::{FontFormat, FontManager, FontStyle};
use std::path::PathBuf;
use std::process::ExitCode;

fn store_path(args: &[String]) -> PathBuf {
    if let Some(i) = args.iter().position(|a| a == "--store") {
        if let Some(p) = args.get(i + 1) {
            return PathBuf::from(p);
        }
    }
    if let Ok(p) = std::env::var("SIGMAOS_FONTS_STORE") {
        return PathBuf::from(p);
    }
    let base = std::env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|_| PathBuf::from("/tmp"));
    base.join("sigmaos-adobe-fonts").join("fonts.json")
}

fn strip_store(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if a == "--store" {
            skip = true;
            continue;
        }
        out.push(a.clone());
    }
    out
}

/// EPIPE-safe print — ignores broken-pipe so `| head` does not panic.
macro_rules! p {
    ($($a:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout().lock(), $($a)*);
    }};
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-adobe-fonts: {msg}");
    ExitCode::FAILURE
}

fn usage() -> ! {
    eprintln!("usage: sigmaos-adobe-fonts [--store f] init|scan|scan-file|list|families|search|get|by-style|by-format|collection|stats");
    std::process::exit(2);
}

fn default_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".local/share/fonts"));
        roots.push(home.join(".fonts"));
    }
    roots.retain(|p| p.exists());
    roots
}

fn parse_style(s: &str) -> Option<FontStyle> {
    Some(match s.to_ascii_lowercase().as_str() {
        "regular" => FontStyle::Regular,
        "bold" => FontStyle::Bold,
        "italic" => FontStyle::Italic,
        "bolditalic" | "bold-italic" => FontStyle::BoldItalic,
        "light" => FontStyle::Light,
        "medium" => FontStyle::Medium,
        "black" => FontStyle::Black,
        _ => return None,
    })
}

fn parse_format(s: &str) -> Option<FontFormat> {
    Some(match s.to_ascii_lowercase().as_str() {
        "truetype" | "ttf" => FontFormat::TrueType,
        "opentype" | "otf" => FontFormat::OpenType,
        "postscript" | "type1" | "pfb" => FontFormat::PostScript,
        "afm" => FontFormat::AFM,
        "multiplemaster" | "mm" => FontFormat::MultipleMaster,
        "unknown" => FontFormat::Unknown,
        _ => return None,
    })
}

fn print_font(f: &sigmaos_adobe_fonts::FontFile) {
    p!(
        "{}\t{}\t{:?}\t{}",
        f.path,
        f.metadata.family_name,
        f.format,
        f.size
    );
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let path = store_path(&raw);
    let args = strip_store(&raw);
    let Some(cmd) = args.first() else { usage() };
    let rest = &args[1..];

    let mut m = FontManager::new();
    if let Err(e) = m.load_from(&path) {
        return fail(format!("load {}: {e}", path.display()));
    }

    let mut dirty = true;
    let result: Result<(), String> = match cmd.as_str() {
        "init" => {
            m = FontManager::new();
            m.initialize();
            p!("initialized font manager");
            Ok(())
        }
        "scan" => {
            let dir_args: Vec<&String> = rest.iter().filter(|a| !a.starts_with("--")).collect();
            let roots: Vec<PathBuf> = if dir_args.is_empty() {
                default_roots()
            } else {
                dir_args.iter().map(PathBuf::from).collect()
            };
            let collection = rest
                .iter()
                .find(|a| a.starts_with("--collection="))
                .map(|a| a.trim_start_matches("--collection=").to_string())
                .unwrap_or_else(|| "System Fonts".into());
            let mut total_added = 0;
            let mut total_skipped = 0;
            for root in &roots {
                let (a, s) = m.scan_dir(root, &collection);
                p!("{}: +{a} fonts ({s} skipped)", root.display());
                total_added += a;
                total_skipped += s;
            }
            p!("total: +{total_added} ({total_skipped} skipped)");
            Ok(())
        }
        "scan-file" => {
            let (Some(file), coll) = (rest.first(), {
                rest.iter()
                    .find(|a| a.starts_with("--collection="))
                    .map(|a| a.trim_start_matches("--collection=").to_string())
                    .unwrap_or_else(|| "Scanned".into())
            }) else {
                usage()
            };
            match m.scan_file(std::path::Path::new(file), &coll) {
                Some(f) => {
                    p!("{}\t{}", f.path, f.metadata.family_name);
                    Ok(())
                }
                None => Err(format!("{file}: not a recognized font file")),
            }
        }
        "list" => {
            for f in m.get_all_font_files() {
                print_font(f);
            }
            dirty = false;
            Ok(())
        }
        "families" => {
            // families index is private; derive from font files
            let mut fams: Vec<String> = m
                .get_all_font_files()
                .iter()
                .map(|f| f.metadata.family_name.clone())
                .collect();
            fams.sort();
            fams.dedup();
            for f in fams {
                p!("{f}");
            }
            dirty = false;
            Ok(())
        }
        "search" => {
            let Some(q) = rest.first() else { usage() };
            for f in m.search_fonts(q) {
                print_font(f);
            }
            dirty = false;
            Ok(())
        }
        "get" => {
            let Some(p) = rest.first() else { usage() };
            match m.get_font_file(p) {
                Some(f) => {
                    p!("path: {}", f.path);
                    p!("size: {}", f.size);
                    p!("format: {:?}", f.format);
                    p!("checksum: {:#010x}", f.checksum);
                    p!("family: {}", f.metadata.family_name);
                    p!("subfamily: {}", f.metadata.subfamily_name);
                    p!("full_name: {}", f.metadata.full_name);
                    p!("postscript: {}", f.metadata.postscript_name);
                    p!("style: {:?}", f.metadata.style);
                    dirty = false;
                    Ok(())
                }
                None => Err(format!("font '{p}' not found")),
            }
        }
        "by-style" => {
            let Some(s) = rest.first().and_then(|s| parse_style(s)) else {
                return fail("bad style (regular|bold|italic|bolditalic|light|medium|black)");
            };
            for f in m.get_fonts_by_style(&s) {
                print_font(f);
            }
            dirty = false;
            Ok(())
        }
        "by-format" => {
            let Some(fmt) = rest.first().and_then(|s| parse_format(s)) else {
                return fail("bad format (truetype|opentype|postscript|afm|multiplemaster)");
            };
            for f in m.get_fonts_by_format(&fmt) {
                print_font(f);
            }
            dirty = false;
            Ok(())
        }
        "collection" => match rest.first().map(String::as_str) {
            Some("list") => {
                for c in m.get_all_collections() {
                    p!("{}\t{} fonts\t{}", c.name, c.fonts.len(), c.description);
                }
                dirty = false;
                Ok(())
            }
            Some("get") => {
                let Some(name) = rest.get(1) else { usage() };
                match m.get_collection(name) {
                    Some(c) => {
                        p!("name: {}", c.name);
                        p!("description: {}", c.description);
                        p!("version: {}", c.version);
                        for f in &c.fonts {
                            p!("  {}", f.path);
                        }
                        dirty = false;
                        Ok(())
                    }
                    None => Err(format!("collection '{name}' not found")),
                }
            }
            _ => usage(),
        },
        "stats" => {
            let s = m.get_statistics();
            p!("fonts: {}", s.total_fonts);
            p!("collections: {}", s.total_collections);
            p!("families: {}", s.total_families);
            p!("total_size: {}", s.total_size);
            for (fmt, n) in &s.formats {
                p!("format {:?}: {}", fmt, n);
            }
            dirty = false;
            Ok(())
        }
        _ => usage(),
    };

    match result {
        Ok(()) => {
            if dirty {
                if let Some(p) = path.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                if let Err(e) = m.save_to(&path) {
                    return fail(format!("save: {e}"));
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}
