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
