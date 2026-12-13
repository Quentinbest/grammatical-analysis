use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct GroupedMdictPaths {
    pub mdx_pairs: Vec<(PathBuf, Option<PathBuf>)>,
    pub standalone_mdds: Vec<PathBuf>,
}

pub fn group_dropped_mdx_files(paths: &[String]) -> GroupedMdictPaths {
    let mut mdx_files: Vec<PathBuf> = Vec::new();
    let mut mdd_files: Vec<PathBuf> = Vec::new();

    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "mdx" {
            mdx_files.push(path);
        } else if ext == "mdd" {
            mdd_files.push(path);
        }
    }

    let mut used_mdds: HashMap<String, PathBuf> = HashMap::new();
    for mdd in &mdd_files {
        if let Some(stem) = mdd.file_stem().and_then(|s| s.to_str()) {
            used_mdds.insert(stem.to_ascii_lowercase(), mdd.clone());
        }
    }

    let mut matched_stems = HashSet::new();
    let mdx_pairs: Vec<(PathBuf, Option<PathBuf>)> = mdx_files
        .into_iter()
        .map(|mdx| {
            let stem_key = mdx
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let paired_mdd = used_mdds.get(&stem_key).cloned();
            if paired_mdd.is_some() {
                matched_stems.insert(stem_key);
            }
            (mdx, paired_mdd)
        })
        .collect();

    let standalone_mdds = mdd_files
        .into_iter()
        .filter(|mdd| {
            let stem = mdd
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            !matched_stems.contains(&stem)
        })
        .collect();

    GroupedMdictPaths {
        mdx_pairs,
        standalone_mdds,
    }
}

pub fn pair_dropped_mdx_files(paths: &[String]) -> Vec<(PathBuf, Option<PathBuf>)> {
    group_dropped_mdx_files(paths).mdx_pairs
}

fn is_allowed_sibling_asset_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "css"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "svg"
            | "webp"
            | "bmp"
            | "ico"
            | "mp3"
            | "wav"
            | "ogg"
            | "spx"
            | "m4a"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "eot"
    )
}

pub(super) fn read_sibling_mdx_asset(mdx_path: &Path, asset_path: &str) -> Option<Vec<u8>> {
    let parent = mdx_path.parent()?;
    let canonical_parent = std::fs::canonicalize(parent).ok()?;
    let clean_rel = asset_path
        .split('?')
        .next()
        .unwrap_or(asset_path)
        .trim()
        .replace('\\', "/");
    let mut trimmed = clean_rel.as_str();
    loop {
        if let Some(rest) = trimmed.strip_prefix('/') {
            trimmed = rest;
        } else if let Some(rest) = trimmed.strip_prefix("./") {
            trimmed = rest;
        } else {
            break;
        }
    }
    if trimmed.is_empty() || trimmed.contains("..") {
        return None;
    }
    let candidate = canonical_parent.join(trimmed);
    let canonical_candidate = std::fs::canonicalize(&candidate).ok()?;
    if !canonical_candidate.starts_with(&canonical_parent)
        || !canonical_candidate.is_file()
        || !is_allowed_sibling_asset_ext(&canonical_candidate)
    {
        return None;
    }
    std::fs::read(&canonical_candidate).ok()
}

pub fn normalize_mdd_key(asset_path: &str) -> String {
    let cleaned = asset_path
        .split('?')
        .next()
        .unwrap_or(asset_path)
        .trim()
        .replace('/', "\\");
    let mut normalized = cleaned.as_str();
    loop {
        if let Some(rest) = normalized.strip_prefix('\\') {
            normalized = rest;
        } else if let Some(rest) = normalized.strip_prefix(".\\") {
            normalized = rest;
        } else {
            break;
        }
    }
    let lower = normalized.to_ascii_lowercase();
    format!("\\{lower}")
}

pub fn guess_mime_type(path: &str) -> &'static str {
    let clean = path.split('?').next().unwrap_or(path);
    let ext = Path::new(clean)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "spx" => "audio/ogg",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

fn find_ascii_ci(haystack: &str, needle_lower: &str, start: usize) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || start + n.len() > h.len() {
        return None;
    }
    for i in start..=(h.len() - n.len()) {
        if h[i..i + n.len()]
            .iter()
            .zip(n.iter())
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return Some(i);
        }
    }
    None
}

fn decode_html_entities(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel_semi) = bytes[i + 1..].iter().take(12).position(|&b| b == b';') {
                let entity = &input[i + 1..i + 1 + rel_semi];
                let decoded = match entity {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    "lsquo" | "rsquo" => Some('\''),
                    "ldquo" | "rdquo" => Some('"'),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => {
                        entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                    }
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += rel_semi + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_leading_headword_and_ipa(text: &str, headword: Option<&str>) -> String {
    let mut rest = text.trim();

    if let Some(hw) = headword.map(str::trim).filter(|s| !s.is_empty()) {
        let rest_lower = rest.to_ascii_lowercase();
        let hw_lower = hw.to_ascii_lowercase();
        if rest_lower.starts_with(&hw_lower) {
            let after_idx = hw.len();
            if rest.is_char_boundary(after_idx) {
                let after = &rest[after_idx..];
                let ok_boundary = after.is_empty()
                    || after.starts_with(|c: char| {
                        c.is_whitespace() || matches!(c, '/' | '[' | '(' | '·' | '|' | ':' | '•' | '1'..='9')
                    });
                if ok_boundary {
                    rest = after.trim_start_matches(|c: char| {
                        c.is_whitespace() || matches!(c, '·' | '|' | ':' | '•')
                    });
                }
            }
        }
    }

    loop {
        let before = rest;
        for prefix in ["BrE ", "NAmE ", "UK ", "US ", "AmE ", "RP "] {
            if let Some(stripped) = rest.strip_prefix(prefix) {
                rest = stripped.trim_start();
            }
        }
        if let Some(after_slash) = rest.strip_prefix('/') {
            if let Some(close) = after_slash.find('/') {
                if close > 0 && close <= 48 {
                    rest = after_slash[close + 1..].trim_start();
                }
            }
        } else if let Some(after_bracket) = rest.strip_prefix('[') {
            if let Some(close) = after_bracket.find(']') {
                if close > 0 && close <= 48 {
                    let inner = &after_bracket[..close];
                    let looks_phonetic = inner.chars().any(|c| {
                        matches!(
                            c,
                            'ˈ' | 'ˌ' | 'ə' | 'ɪ' | 'ʊ' | 'æ' | 'ɑ' | 'ɔ' | 'ɛ' | 'ɜ' | 'ʃ' | 'ʒ'
                                | 'θ' | 'ð' | 'ŋ' | 'ː'
                        )
                    });
                    if looks_phonetic {
                        rest = after_bracket[close + 1..].trim_start();
                    }
                }
            }
        }
        if rest == before {
            break;
        }
    }

    rest.trim().to_string()
}

pub fn strip_mdict_html_to_plain_text(html: &str, headword: Option<&str>) -> String {
    let bytes = html.as_bytes();
    let mut raw_text = String::with_capacity(html.len().min(4096));
    let mut i = 0;
    let mut no_more_closing_a = false;
    let mut no_more_closing_style = false;
    let mut no_more_closing_script = false;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'>') else {
                break;
            };
            let tag_end = i + 1 + rel_end;
            let tag_inner = html[i + 1..tag_end].trim();
            let is_closing = tag_inner.starts_with('/');
            let is_self_closing = tag_inner.ends_with('/');
            let tag_lower = tag_inner.to_ascii_lowercase();
            let tag_name = tag_lower
                .split(|c: char| c.is_ascii_whitespace() || c == '/')
                .find(|s| !s.is_empty())
                .unwrap_or("");

            if !is_closing && !is_self_closing && (tag_name == "style" || tag_name == "script") {
                let no_more_closing = if tag_name == "style" {
                    &mut no_more_closing_style
                } else {
                    &mut no_more_closing_script
                };
                if !*no_more_closing {
                    let close_tag = format!("</{tag_name}");
                    if let Some(close_start) = find_ascii_ci(html, &close_tag, tag_end + 1) {
                        if let Some(rel_close_end) =
                            bytes[close_start..].iter().position(|&b| b == b'>')
                        {
                            i = close_start + rel_close_end + 1;
                            continue;
                        }
                    }
                    *no_more_closing = true;
                }
                break;
            }

            if !is_closing && !is_self_closing && tag_name == "a" && tag_lower.contains("sound://") {
                if !no_more_closing_a {
                    if let Some(close_start) = find_ascii_ci(html, "</a", tag_end + 1) {
                        if let Some(rel_close_end) =
                            bytes[close_start..].iter().position(|&b| b == b'>')
                        {
                            i = close_start + rel_close_end + 1;
                            continue;
                        }
                    }
                    no_more_closing_a = true;
                }
                i = tag_end + 1;
                continue;
            }

            if matches!(
                tag_name,
                "br" | "p" | "div" | "li" | "tr" | "dd" | "dt" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            ) {
                raw_text.push(' ');
            }

            i = tag_end + 1;
            continue;
        }

        let ch = html[i..].chars().next().unwrap();
        raw_text.push(ch);
        i += ch.len_utf8();
    }

    let decoded = decode_html_entities(&raw_text);
    let mut collapsed = String::with_capacity(decoded.len());
    let mut prev_space = true;
    for ch in decoded.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    let cleaned = collapsed.trim();
    strip_leading_headword_and_ipa(cleaned, headword)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::strip_mdict_html_to_plain_text;

    #[test]
    fn strip_mdict_html_preserves_text_after_self_closing_and_stray_tags() {
        assert_eq!(
            strip_mdict_html_to_plain_text(
                r#"<script src="entry.js"/><p>official permission</p>"#,
                None
            ),
            "official permission"
        );
        assert_eq!(
            strip_mdict_html_to_plain_text("</style><p>after stray style</p>", None),
            "after stray style"
        );
        assert_eq!(
            strip_mdict_html_to_plain_text(
                r#"<a href="sound://foo.mp3"/><span>meaning kept</span>"#,
                None
            ),
            "meaning kept"
        );
    }

    #[test]
    fn strip_mdict_html_avoids_quadratic_scan_on_unclosed_sound_links() {
        let html = format!(
            "{}<p>final sense</p>",
            r#"<a href="sound://clip.mp3">"#.repeat(2_000)
        );
        let start = Instant::now();
        let plain = strip_mdict_html_to_plain_text(&html, None);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(plain, "final sense");
        assert!(
            elapsed_ms < 50.0,
            "unclosed sound links took too long: {elapsed_ms:.2} ms"
        );
    }
}
