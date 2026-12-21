use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::domain::types::RetrievalHit;

use super::loader::{build_excerpt, load_book_dir, load_corpus_dir, LoadedCorpus};
use super::tokenizer::{is_english_stopword, tokenize};
use super::triggers::extract_grammar_triggers;
use super::{BookRetriever, RetrievalError};

const BM25_K1: f32 = 1.5;
const BM25_B: f32 = 0.75;
const HEADING_TERM_WEIGHT: u32 = 3;
const ROUTE_TERM_WEIGHT: u32 = 2;
const EXCERPT_MAX_CHARS: usize = 320;

#[derive(Debug, Clone)]
struct SectionDoc {
    chapter: String,
    topic: Option<String>,
    section: String,
    passage_id: Option<String>,
    excerpt: String,
    doc_len: u32,
}

#[derive(Debug, Clone)]
struct Posting {
    doc_id: usize,
    tf: u32,
}

#[derive(Debug)]
pub struct Bm25BookRetriever {
    docs: Vec<SectionDoc>,
    postings: HashMap<String, Vec<Posting>>,
    idf: HashMap<String, f32>,
    avg_doc_len: f32,
    chapter_routes: HashMap<String, Vec<String>>,
    is_legacy_book: bool,
}

impl Bm25BookRetriever {
    pub fn from_book_dir(book_dir: &Path) -> Result<Self, RetrievalError> {
        let corpus = load_book_dir(book_dir)?;
        Self::build_from_corpus(corpus, book_dir)
    }

    pub fn from_corpus_dir(corpus_dir: &Path) -> Result<Self, RetrievalError> {
        let corpus = load_corpus_dir(corpus_dir)?;
        Self::build_from_corpus(corpus, corpus_dir)
    }

    fn build_from_corpus(corpus: LoadedCorpus, root_dir: &Path) -> Result<Self, RetrievalError> {
        let LoadedCorpus {
            sections,
            chapter_routes,
            is_legacy_book,
        } = corpus;

        let mut docs = Vec::with_capacity(sections.len());
        let mut postings: HashMap<String, Vec<Posting>> = HashMap::with_capacity(8192);
        let mut total_doc_len: u64 = 0;

        for raw in sections {
            let route_terms = chapter_routes
                .get(&raw.doc_key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);

            let mut tf_map: HashMap<String, u32> = HashMap::new();

            for token in tokenize(&raw.body_plain) {
                *tf_map.entry(token).or_insert(0) += 1;
            }
            for token in tokenize(&raw.section_title) {
                *tf_map.entry(token).or_insert(0) += HEADING_TERM_WEIGHT;
            }
            for token in tokenize(&raw.chapter_title) {
                *tf_map.entry(token).or_insert(0) += 1;
            }
            // Include document/chapter identifier itself so explicit queries like "ch19" match.
            *tf_map.entry(raw.doc_key.to_ascii_lowercase()).or_insert(0) += HEADING_TERM_WEIGHT;

            // Attach route terms with light weight so document-level topic keywords match sections.
            for route_token in route_terms {
                *tf_map.entry(route_token.clone()).or_insert(0) += 1;
            }

            let doc_len: u32 = tf_map.values().sum();
            if doc_len == 0 {
                continue;
            }

            let doc_id = docs.len();
            total_doc_len += u64::from(doc_len);

            for (term, tf) in tf_map {
                postings.entry(term).or_default().push(Posting { doc_id, tf });
            }

            docs.push(SectionDoc {
                chapter: raw.doc_key,
                topic: raw.topic.map(|t| t.to_ascii_lowercase()),
                section: raw.section_title,
                passage_id: raw.passage_id,
                excerpt: build_excerpt(&raw.body_plain, EXCERPT_MAX_CHARS),
                doc_len,
            });
        }

        if docs.is_empty() {
            return Err(RetrievalError::EmptyCorpus {
                book_dir: root_dir.to_path_buf(),
            });
        }

        let num_docs = docs.len() as f32;
        let avg_doc_len = (total_doc_len as f32) / num_docs;

        let mut idf = HashMap::with_capacity(postings.len());
        for (term, list) in &postings {
            let df = list.len() as f32;
            let score = ((num_docs - df + 0.5) / (df + 0.5) + 1.0).ln();
            idf.insert(term.clone(), score);
        }

        Ok(Self {
            docs,
            postings,
            idf,
            avg_doc_len,
            chapter_routes,
            is_legacy_book,
        })
    }

    pub fn document_count(&self) -> usize {
        self.docs.len()
    }

    pub fn route_count(&self) -> usize {
        self.chapter_routes.len()
    }
}

impl BookRetriever for Bm25BookRetriever {
    fn retrieve(&self, source_text: &str, limit: usize) -> Vec<RetrievalHit> {
        if limit == 0 || source_text.trim().is_empty() || self.docs.is_empty() {
            return Vec::new();
        }

        let mut weighted_query_terms: HashMap<String, f32> = HashMap::new();

        // 1. Direct tokens from the user's input text.
        for token in tokenize(source_text) {
            if !is_english_stopword(&token) {
                *weighted_query_terms.entry(token).or_insert(0.0) += 1.0;
            }
        }

        // 2. Bilingual grammar pattern triggers derived from English surface syntax.
        let triggers = extract_grammar_triggers(source_text);
        let mut chapter_boosts: HashMap<&'static str, f32> = HashMap::new();
        let mut topic_boosts: HashMap<&'static str, f32> = HashMap::new();
        for trigger in triggers {
            for token in tokenize(trigger.term) {
                *weighted_query_terms.entry(token).or_insert(0.0) += trigger.weight;
            }
            if let Some(ch) = trigger.chapter_hint {
                *chapter_boosts.entry(ch).or_insert(0.0) += trigger.chapter_boost;
            }
            if let Some(topic) = trigger.topic_hint {
                *topic_boosts.entry(topic).or_insert(0.0) += trigger.chapter_boost;
            }
        }

        // 3. Topic-route document boost when query tokens overlap route keywords.
        let mut route_chapter_boosts: HashMap<&str, f32> = HashMap::new();
        for (chapter, route_tokens) in &self.chapter_routes {
            let mut matched = 0u32;
            for rt in route_tokens {
                if let Some(&w) = weighted_query_terms.get(rt) {
                    if w > 0.0 {
                        matched += 1;
                    }
                }
            }
            if matched > 0 {
                route_chapter_boosts.insert(
                    chapter.as_str(),
                    (matched as f32).min(6.0) * (ROUTE_TERM_WEIGHT as f32) * 0.35,
                );
            }
        }

        // 4. Accumulate BM25 scores across postings.
        let mut scores: Vec<f32> = vec![0.0; self.docs.len()];
        for (term, query_weight) in &weighted_query_terms {
            let Some(list) = self.postings.get(term) else {
                continue;
            };
            let idf = *self.idf.get(term).unwrap_or(&0.0);
            if idf <= 0.0 {
                continue;
            }
            for posting in list {
                let doc_len = self.docs[posting.doc_id].doc_len as f32;
                let tf = posting.tf as f32;
                let denom = tf + BM25_K1 * (1.0 - BM25_B + BM25_B * (doc_len / self.avg_doc_len));
                let bm25 = idf * ((tf * (BM25_K1 + 1.0)) / denom);
                scores[posting.doc_id] += bm25 * query_weight;
            }
        }

        // 5. Apply chapter/topic grammar trigger & route boosts, and downweight legacy frontmatter.
        let mut ranked: Vec<(usize, f32)> = Vec::with_capacity(self.docs.len());
        for (doc_id, base_score) in scores.into_iter().enumerate() {
            let doc = &self.docs[doc_id];
            let mut score = base_score;

            let trigger_boost = if self.is_legacy_book {
                chapter_boosts.get(doc.chapter.as_str()).copied()
            } else {
                doc.topic
                    .as_deref()
                    .and_then(|t| topic_boosts.get(t).copied())
                    .or_else(|| topic_boosts.get(doc.chapter.as_str()).copied())
            };

            if let Some(boost) = trigger_boost {
                if score > 0.0 {
                    score += boost;
                } else {
                    score += boost * 0.25;
                }
            }
            if let Some(&rboost) = route_chapter_boosts.get(doc.chapter.as_str()) {
                if score > 0.0 {
                    score += rboost;
                }
            }

            // Slightly downweight legacy frontmatter/appendix unless explicitly targeted.
            if self.is_legacy_book && !doc.chapter.starts_with("ch") {
                score *= 0.35;
            }

            if score > 0.0 {
                ranked.push((doc_id, score));
            }
        }

        // Deterministic sort: score descending, then chapter, then passage_id, then doc_id.
        ranked.sort_by(|(id_a, score_a), (id_b, score_b)| {
            score_b
                .total_cmp(score_a)
                .then_with(|| self.docs[*id_a].chapter.cmp(&self.docs[*id_b].chapter))
                .then_with(|| self.docs[*id_a].passage_id.cmp(&self.docs[*id_b].passage_id))
                .then_with(|| id_a.cmp(id_b))
        });

        // Deduplicate by (chapter, section) and keep chapter diversity (max 2 per chapter on pass 1)
        // so multi-phenomenon sentences surface both relevant chapters.
        let mut hits = Vec::with_capacity(limit);
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        let mut chapter_counts: HashMap<&str, usize> = HashMap::new();
        let max_per_chapter = if limit >= 3 { 2 } else { limit };
        let mut overflow: Vec<(usize, f32)> = Vec::new();

        for (doc_id, score) in ranked {
            let doc = &self.docs[doc_id];
            if !seen.insert((doc.chapter.as_str(), doc.section.as_str())) {
                continue;
            }
            let count = chapter_counts.entry(doc.chapter.as_str()).or_insert(0);
            if *count >= max_per_chapter {
                overflow.push((doc_id, score));
                continue;
            }
            *count += 1;
            hits.push(RetrievalHit {
                chapter: doc.chapter.clone(),
                section: doc.section.clone(),
                passage_id: doc.passage_id.clone(),
                excerpt: doc.excerpt.clone(),
                score: (score * 1000.0).round() / 1000.0,
            });
            if hits.len() >= limit {
                break;
            }
        }

        if hits.len() < limit {
            for (doc_id, score) in overflow {
                let doc = &self.docs[doc_id];
                hits.push(RetrievalHit {
                    chapter: doc.chapter.clone(),
                    section: doc.section.clone(),
                    passage_id: doc.passage_id.clone(),
                    excerpt: doc.excerpt.clone(),
                    score: (score * 1000.0).round() / 1000.0,
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }

        hits
    }
}
