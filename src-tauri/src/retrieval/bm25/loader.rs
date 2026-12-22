use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::tokenizer::tokenize;
use super::RetrievalError;

pub(super) struct LoadedSection {
    pub doc_key: String,
    pub topic: Option<String>,
    pub chapter_title: String,
    pub section_title: String,
    pub passage_id: Option<String>,
    pub body_plain: String,
}

pub(super) struct LoadedCorpus {
    pub sections: Vec<LoadedSection>,
    pub chapter_routes: HashMap<String, Vec<String>>,
    pub is_legacy_book: bool,
}

#[derive(Debug, Default)]
struct CardFrontmatter {
    id: Option<String>,
    topic: Option<String>,
    triggers: Vec<String>,
}

pub(super) fn load_book_dir(book_dir: &Path) -> Result<LoadedCorpus, RetrievalError> {
    let index_path = book_dir.join("index.md");
    let index_content = fs::read_to_string(&index_path).map_err(|source| RetrievalError::Io {
        path: index_path.clone(),
        source,
    })?;
    let chapter_routes = parse_index_topic_routes(&index_content);

    let chapters_dir = book_dir.join("chapters");
    let mut chapter_paths: Vec<PathBuf> = fs::read_dir(&chapters_dir)
        .map_err(|source| RetrievalError::Io {
            path: chapters_dir.clone(),
            source,
        })?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect();
    chapter_paths.sort();

    let mut sections = Vec::with_capacity(600);
    for chapter_path in chapter_paths {
        let chapter_id = chapter_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();

        let content = fs::read_to_string(&chapter_path).map_err(|source| RetrievalError::Io {
            path: chapter_path.clone(),
            source,
        })?;

        for raw in parse_chapter_sections(&chapter_id, &content) {
            sections.push(LoadedSection {
                doc_key: chapter_id.clone(),
                topic: None,
                chapter_title: raw.chapter_title,
                section_title: raw.section_title,
                passage_id: raw.passage_id,
                body_plain: raw.body_plain,
            });
        }
    }

    if sections.is_empty() {
        return Err(RetrievalError::EmptyCorpus {
            book_dir: book_dir.to_path_buf(),
        });
    }

    Ok(LoadedCorpus {
        sections,
        chapter_routes,
        is_legacy_book: true,
    })
}

pub(super) fn load_corpus_dir(corpus_dir: &Path) -> Result<LoadedCorpus, RetrievalError> {
    if corpus_dir.join("index.md").is_file() && corpus_dir.join("chapters").is_dir() {
        return load_book_dir(corpus_dir);
    }

    let mut md_paths = Vec::new();
    collect_markdown_files(corpus_dir, &mut md_paths)?;
    md_paths.sort();

    let mut sections = Vec::new();
    let mut chapter_routes: HashMap<String, Vec<String>> = HashMap::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    for path in md_paths {
        let content = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(source) if source.kind() == io::ErrorKind::InvalidData => {
                eprintln!(
                    "skipping non-UTF-8 markdown file {}: {source}",
                    path.display()
                );
                continue;
            }
            Err(source) => {
                return Err(RetrievalError::Io {
                    path: path.clone(),
                    source,
                });
            }
        };
        let (frontmatter, body) = parse_frontmatter(&content);
        let base_key = frontmatter
            .id
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| derive_doc_key(corpus_dir, &path));
        let doc_key = disambiguate_doc_key(&base_key, &mut seen_ids);

        let mut route_tokens = Vec::new();
        if let Some(topic) = &frontmatter.topic {
            route_tokens.extend(tokenize(topic));
        }
        for trigger in &frontmatter.triggers {
            route_tokens.extend(tokenize(trigger));
        }
        if !route_tokens.is_empty() {
            let entry = chapter_routes.entry(doc_key.clone()).or_default();
            entry.extend(route_tokens);
            entry.sort();
            entry.dedup();
        }

        let default_title = frontmatter
            .topic
            .as_deref()
            .filter(|t| !t.is_empty())
            .unwrap_or(&doc_key);

        for raw in parse_chapter_sections(default_title, body) {
            sections.push(LoadedSection {
                doc_key: doc_key.clone(),
                topic: frontmatter.topic.clone(),
                chapter_title: raw.chapter_title,
                section_title: raw.section_title,
                passage_id: raw.passage_id,
                body_plain: raw.body_plain,
            });
        }
    }

    if sections.is_empty() {
        return Err(RetrievalError::EmptyCorpus {
            book_dir: corpus_dir.to_path_buf(),
        });
    }

    Ok(LoadedCorpus {
        sections,
        chapter_routes,
        is_legacy_book: false,
    })
}

fn collect_markdown_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), RetrievalError> {
    let entries = fs::read_dir(dir).map_err(|source| RetrievalError::Io {
        path: dir.to_path_buf(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| RetrievalError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_markdown_files(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("md")
            && !path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|name| name.starts_with("._"))
        {
            out.push(path);
        }
    }
    Ok(())
}

fn derive_doc_key(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let without_ext = rel.with_extension("");
    let parts: Vec<String> = without_ext
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        "unknown".to_string()
    } else {
        parts.join("/")
    }
}

fn disambiguate_doc_key(base: &str, seen: &mut HashSet<String>) -> String {
    if seen.insert(base.to_string()) {
        return base.to_string();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}-{suffix}");
        if seen.insert(candidate.clone()) {
            eprintln!("duplicate corpus card id `{base}`; disambiguated to `{candidate}`");
            return candidate;
        }
        suffix += 1;
    }
}

fn parse_frontmatter(content: &str) -> (CardFrontmatter, &str) {
    let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let rest = if let Some(stripped) = content.strip_prefix("---\r\n") {
        stripped
    } else if let Some(stripped) = content.strip_prefix("---\n") {
        stripped
    } else {
        return (CardFrontmatter::default(), content);
    };

    let mut offset = 0usize;
    let mut closing_end = None;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "---" {
            closing_end = Some((offset, offset + line.len()));
            break;
        }
        offset += line.len();
    }

    let Some((block_end, body_start)) = closing_end else {
        return (CardFrontmatter::default(), content);
    };

    let header = &rest[..block_end];
    let body = &rest[body_start..];
    let mut fm = CardFrontmatter::default();
    let mut in_triggers_list = false;

    for line in header.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if in_triggers_list {
            if let Some(item) = trimmed.strip_prefix('-') {
                let clean = unquote(item.trim());
                if !clean.is_empty() {
                    fm.triggers.push(clean.to_string());
                }
                continue;
            }
            in_triggers_list = false;
        }
        let Some((key, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let val = unquote(raw_val.trim());
        match key.as_str() {
            "id" if !val.is_empty() => fm.id = Some(val.to_string()),
            "topic" if !val.is_empty() => fm.topic = Some(val.to_string()),
            "triggers" => {
                if val.is_empty() {
                    in_triggers_list = true;
                } else {
                    let inner = val.trim_start_matches('[').trim_end_matches(']');
                    for item in inner.split(',') {
                        let clean = unquote(item.trim());
                        if !clean.is_empty() {
                            fm.triggers.push(clean.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    (fm, body)
}

fn unquote(value: &str) -> &str {
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        &value[1..value.len() - 1]
    } else {
        value
    }
}

struct RawSection {
    chapter_title: String,
    section_title: String,
    passage_id: Option<String>,
    body_plain: String,
}

fn parse_index_topic_routes(index_md: &str) -> HashMap<String, Vec<String>> {
    let mut routes: HashMap<String, Vec<String>> = HashMap::new();
    let mut in_table = false;

    for line in index_md.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("## Topic routes") {
            in_table = true;
            continue;
        }
        if in_table && trimmed.starts_with("## ") {
            break;
        }
        if !in_table || !trimmed.starts_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cols.len() < 2 {
            continue;
        }
        if cols[0].starts_with("---") || cols[0].contains("主题、关键词") {
            continue;
        }
        if let Some(chapter_id) = extract_chapter_id_from_link(cols[1]) {
            let mut tokens = tokenize(cols[0]);
            if let Some(notes) = cols.get(2) {
                tokens.extend(tokenize(notes));
            }
            tokens.sort();
            tokens.dedup();
            routes.entry(chapter_id).or_default().extend(tokens);
        }
    }

    for tokens in routes.values_mut() {
        tokens.sort();
        tokens.dedup();
    }

    routes
}

fn extract_chapter_id_from_link(cell: &str) -> Option<String> {
    // Matches `[ch19](chapters/ch19.md)`
    let start = cell.find("chapters/")? + "chapters/".len();
    let rest = &cell[start..];
    let end = rest.find(".md")?;
    let id = rest[..end].trim();
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

fn parse_chapter_sections(chapter_id: &str, content: &str) -> Vec<RawSection> {
    let mut sections = Vec::new();
    let mut chapter_title = chapter_id.to_string();
    let mut h2_title: Option<String> = None;
    let mut h3_title: Option<String> = None;

    let mut current_title = chapter_id.to_string();
    let mut current_passage_id: Option<String> = None;
    let mut current_body = String::new();
    let mut pending_passage_id: Option<String> = None;
    let mut in_code_fence = false;

    let flush = |sections: &mut Vec<RawSection>,
                 chapter_title: &str,
                 section_title: &str,
                 passage_id: &Option<String>,
                 body: &mut String| {
        let trimmed = body.trim();
        if !trimmed.is_empty() {
            sections.push(RawSection {
                chapter_title: chapter_title.to_string(),
                section_title: section_title.to_string(),
                passage_id: passage_id.clone(),
                body_plain: trimmed.to_string(),
            });
        }
        body.clear();
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if !in_code_fence {
            if trimmed.starts_with("> 教材原文") {
                continue;
            }
            if let Some(pid) = parse_passage_anchor(trimmed) {
                pending_passage_id = Some(pid);
                continue;
            }
            if trimmed.starts_with("<!-- ") && trimmed.ends_with(" -->") {
                continue;
            }

            if let Some((level, heading_text)) = parse_markdown_heading(trimmed) {
                flush(
                    &mut sections,
                    &chapter_title,
                    &current_title,
                    &current_passage_id,
                    &mut current_body,
                );

                let clean_heading = strip_html_tags(heading_text);
                match level {
                    1 => {
                        chapter_title = clean_heading.clone();
                        h2_title = None;
                        h3_title = None;
                        current_title = clean_heading;
                    }
                    2 => {
                        h2_title = Some(clean_heading.clone());
                        h3_title = None;
                        current_title = clean_heading;
                    }
                    3 => {
                        h3_title = Some(clean_heading.clone());
                        current_title = match &h2_title {
                            Some(p) => format!("{p} > {clean_heading}"),
                            None => clean_heading,
                        };
                    }
                    _ => {
                        current_title = match (&h2_title, &h3_title) {
                            (_, Some(p3)) => format!("{p3} > {clean_heading}"),
                            (Some(p2), None) => format!("{p2} > {clean_heading}"),
                            (None, None) => clean_heading,
                        };
                    }
                }
                current_passage_id = pending_passage_id.take();
                continue;
            }
        }

        if current_passage_id.is_none() {
            current_passage_id = pending_passage_id.take();
        } else {
            pending_passage_id = None;
        }

        let plain = strip_html_tags(trimmed);
        if !plain.is_empty() {
            if !current_body.is_empty() {
                current_body.push('\n');
            }
            current_body.push_str(&plain);
        }
    }

    flush(
        &mut sections,
        &chapter_title,
        &current_title,
        &current_passage_id,
        &mut current_body,
    );

    sections
}

fn parse_passage_anchor(line: &str) -> Option<String> {
    let prefix = "<a id=\"";
    if !line.starts_with(prefix) {
        return None;
    }
    let rest = &line[prefix.len()..];
    let end = rest.find("\"></a>")?;
    let id = &rest[..end];
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

fn parse_markdown_heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line.get(hashes..)?;
    if !rest.starts_with(' ') {
        return None;
    }
    Some((hashes, rest.trim()))
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn build_excerpt(body: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in body.chars().enumerate() {
        if idx >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}
