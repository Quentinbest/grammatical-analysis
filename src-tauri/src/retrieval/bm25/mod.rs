mod index;
mod loader;
pub mod tokenizer;
mod triggers;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use crate::domain::types::RetrievalHit;

pub use index::Bm25BookRetriever;
pub use tokenizer::tokenize;

pub trait BookRetriever: Send + Sync {
    fn retrieve(&self, source_text: &str, limit: usize) -> Vec<RetrievalHit>;
}

#[derive(Debug)]
pub enum RetrievalError {
    Io { path: PathBuf, source: io::Error },
    EmptyCorpus { book_dir: PathBuf },
}

impl fmt::Display for RetrievalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "failed to read {}: {}", path.display(), source)
            }
            Self::EmptyCorpus { book_dir } => {
                write!(f, "no textbook chunks found under {}", book_dir.display())
            }
        }
    }
}

impl std::error::Error for RetrievalError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CorpusSource {
    BundledCards(PathBuf),
    UserMarkdownDir(PathBuf),
}

impl CorpusSource {
    pub fn path(&self) -> &Path {
        match self {
            Self::BundledCards(p) | Self::UserMarkdownDir(p) => p.as_path(),
        }
    }
}

pub struct KnowledgeService {
    default_dir: Option<PathBuf>,
    active: RwLock<Option<Arc<dyn BookRetriever>>>,
    initialized: AtomicBool,
}

impl KnowledgeService {
    pub fn new(default_dir: Option<PathBuf>) -> Self {
        Self {
            default_dir,
            active: RwLock::new(None),
            initialized: AtomicBool::new(false),
        }
    }

    pub fn retrieve(&self, source_text: &str, limit: usize) -> Vec<RetrievalHit> {
        if limit == 0 || source_text.trim().is_empty() {
            return Vec::new();
        }

        let retriever = if self.initialized.load(Ordering::Acquire) {
            self.active
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        } else {
            let mut guard = self.active.write().unwrap_or_else(|e| e.into_inner());
            if !self.initialized.load(Ordering::Acquire) {
                if let Some(dir) = &self.default_dir {
                    if let Ok(loaded) = Bm25BookRetriever::from_corpus_dir(dir) {
                        *guard = Some(Arc::new(loaded));
                    }
                }
                self.initialized.store(true, Ordering::Release);
            }
            guard.clone()
        };

        match retriever {
            Some(index) => index.retrieve(source_text, limit),
            None => Vec::new(),
        }
    }

    pub fn reload_from(&self, source: CorpusSource) -> Result<usize, RetrievalError> {
        let loaded = Bm25BookRetriever::from_corpus_dir(source.path())?;
        let count = loaded.document_count();
        let mut guard = self.active.write().unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::new(loaded));
        self.initialized.store(true, Ordering::Release);
        Ok(count)
    }

    pub fn clear(&self) {
        let mut guard = self.active.write().unwrap_or_else(|e| e.into_inner());
        *guard = None;
        self.initialized.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn workspace_cards_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("repo root")
            .join("knowledge")
            .join("cards")
    }

    fn make_temp_corpus_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ga-bm25-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp corpus dir");
        dir
    }

    fn write_synthetic_cards(dir: &Path) {
        fs::create_dir_all(dir.join("clauses")).expect("create clauses subdir");
        fs::write(
            dir.join("clauses").join("relative.md"),
            r#"---
id: card-relative-clause
topic: relative-clause
triggers: zero relative, 关系子句, 先行词, omitted object pronoun
---
# Relative Clauses

## Zero Object Relative Clause
<a id="rel-zero-1"></a>
When the relative pronoun functions as the <em>object</em> of the embedded verb, English allows omitting <code>which</code> or <code>that</code>, as in "The book Maya recommended won a prize."

## Non-Restrictive Which
A comma followed by <strong>which</strong> can take the entire main clause as its antecedent.
"#,
        )
        .expect("write relative card");

        fs::write(
            dir.join("participle.md"),
            r#"---
id: card-reduced-adverbial
topic: reduced-adverbial
triggers: dangling modifier, 分词构句, while walking
---
# Reduced Adverbial Clauses

## Dangling Modifier Trap
When reducing an adverbial clause to a participle phrase, the implied subject must match the main clause subject.
"#,
        )
        .expect("write participle card");
    }

    #[test]
    fn loads_clean_room_cards_corpus() {
        let retriever =
            Bm25BookRetriever::from_corpus_dir(&workspace_cards_dir()).expect("load cards corpus");
        assert!(
            retriever.document_count() >= 20,
            "expected >= 20 sections, got {}",
            retriever.document_count()
        );
        assert!(
            retriever.route_count() >= 10,
            "expected >= 10 topic routes, got {}",
            retriever.route_count()
        );
    }

    #[test]
    fn top_3_recall_on_ten_curated_grammar_queries() {
        let retriever =
            Bm25BookRetriever::from_corpus_dir(&workspace_cards_dir()).expect("load cards corpus");

        let cases: &[(&str, &[&str])] = &[
            ("While walking home, the rain started.", &["card-reduced-adverbial"]),
            ("The book Maya recommended won a prize.", &["card-relative-clause"]),
            ("He resigned, which surprised everyone on the team.", &["card-relative-clause"]),
            ("The quarterly report was written by the committee.", &["card-passive-voice"]),
            ("He stopped smoking after the doctor warned him.", &["card-gerund-infinitive"]),
            ("She is used to working late on Fridays.", &["card-gerund-infinitive"]),
            ("If I were you, I would accept the fellowship.", &["card-subjunctive"]),
            ("Never have I seen such a clear explanation.", &["card-inversion"]),
            ("Neither the manager nor the engineers were informed.", &["card-subject-verb-agreement"]),
            ("What he said during the meeting surprised everyone.", &["card-noun-clause"]),
            ("Those apples I bought at the supermarket look fresh.", &["card-relative-clause"]),
        ];

        for &(query, expected_cards) in cases {
            let hits = retriever.retrieve(query, 3);
            assert!(
                !hits.is_empty(),
                "query `{query}` returned no retrieval hits"
            );
            let found_cards: Vec<&str> = hits.iter().map(|h| h.chapter.as_str()).collect();
            let matched = hits
                .iter()
                .any(|h| expected_cards.contains(&h.chapter.as_str()));
            assert!(
                matched,
                "query `{query}` expected one of {:?} in top-3, got {:?}",
                expected_cards, found_cards
            );
            assert!(
                hits[0].passage_id.is_some(),
                "query `{query}` top hit missing passage_id: {:?}",
                hits[0]
            );
        }
    }

    #[test]
    fn chinese_grammar_queries_match_expected_cards() {
        let retriever =
            Bm25BookRetriever::from_corpus_dir(&workspace_cards_dir()).expect("load cards corpus");

        let hits = retriever.retrieve("关系从句 省略 受词位置", 3);
        assert!(
            hits.iter().any(|h| h.chapter == "card-relative-clause"),
            "hits: {:?}",
            hits
        );

        let hits = retriever.retrieve("副词子句减化 悬垂修饰语", 3);
        assert!(
            hits.iter().any(|h| h.chapter == "card-reduced-adverbial"),
            "hits: {:?}",
            hits
        );
    }

    #[test]
    fn empty_query_or_zero_limit_returns_empty() {
        let retriever =
            Bm25BookRetriever::from_corpus_dir(&workspace_cards_dir()).expect("load cards corpus");
        assert!(retriever.retrieve("   ", 3).is_empty());
        assert!(retriever
            .retrieve("While walking home, the rain started.", 0)
            .is_empty());
    }

    #[test]
    fn from_corpus_dir_indexes_generic_frontmatter_markdown_cards() {
        let dir = make_temp_corpus_dir("generic");
        write_synthetic_cards(&dir);

        let retriever =
            Bm25BookRetriever::from_corpus_dir(&dir).expect("load generic markdown corpus");
        assert_eq!(retriever.document_count(), 3);
        assert_eq!(retriever.route_count(), 2);

        let rel_hits = retriever.retrieve("The book Maya recommended won a prize.", 2);
        assert!(!rel_hits.is_empty());
        assert_eq!(rel_hits[0].chapter, "card-relative-clause");
        assert_eq!(rel_hits[0].passage_id.as_deref(), Some("rel-zero-1"));
        assert!(
            !rel_hits[0].excerpt.contains("<em>") && !rel_hits[0].excerpt.contains("<code>"),
            "HTML tags should be stripped from excerpts: {}",
            rel_hits[0].excerpt
        );

        let adv_hits = retriever.retrieve("While walking home, the rain started.", 2);
        assert!(!adv_hits.is_empty());
        assert_eq!(adv_hits[0].chapter, "card-reduced-adverbial");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn from_corpus_dir_delegates_to_legacy_book_layout_and_rejects_empty_dir() {
        let legacy_dir = make_temp_corpus_dir("legacy");
        fs::create_dir_all(legacy_dir.join("chapters")).expect("create chapters dir");
        fs::write(
            legacy_dir.join("index.md"),
            "## Topic routes\n| Topic | Chapters |\n|---|---|\n| relative clause | [ch19](chapters/ch19.md) |\n",
        )
        .expect("write legacy index");
        fs::write(
            legacy_dir.join("chapters").join("ch19.md"),
            "# Relative Clauses\n\n## Zero Relative\n<a id=\"ch19-b0001\"></a>\nOmitted object pronoun.\n",
        )
        .expect("write legacy chapter");

        let legacy = Bm25BookRetriever::from_corpus_dir(&legacy_dir)
            .expect("from_corpus_dir should delegate to legacy book layout");
        assert_eq!(legacy.document_count(), 1);
        let _ = fs::remove_dir_all(&legacy_dir);

        let empty_dir = make_temp_corpus_dir("empty");
        let err = Bm25BookRetriever::from_corpus_dir(&empty_dir).unwrap_err();
        assert!(matches!(err, RetrievalError::EmptyCorpus { .. }));
        let _ = fs::remove_dir_all(&empty_dir);
    }

    #[test]
    fn knowledge_service_supports_lazy_init_reload_and_clear() {
        let dir_a = make_temp_corpus_dir("svc-a");
        write_synthetic_cards(&dir_a);

        let dir_b = make_temp_corpus_dir("svc-b");
        fs::write(
            dir_b.join("inversion.md"),
            r#"---
id: card-inversion
topic: inversion
triggers: negative adverb inversion, 倒装句
---
# Inversion

## Negative Adverb Fronting
Fronting negative adverbs like never triggers auxiliary inversion.
"#,
        )
        .expect("write inversion card");

        let service = KnowledgeService::new(Some(dir_a.clone()));
        let initial_hits = service.retrieve("The book Maya recommended won a prize.", 2);
        assert!(!initial_hits.is_empty());
        assert_eq!(initial_hits[0].chapter, "card-relative-clause");

        let reloaded_count = service
            .reload_from(CorpusSource::UserMarkdownDir(dir_b.clone()))
            .expect("reload from user dir");
        assert_eq!(reloaded_count, 1);

        let inv_hits = service.retrieve("Never have I seen such clarity.", 2);
        assert_eq!(inv_hits.len(), 1);
        assert_eq!(inv_hits[0].chapter, "card-inversion");

        let missing_dir = dir_b.join("does-not-exist");
        assert!(service
            .reload_from(CorpusSource::BundledCards(missing_dir))
            .is_err());
        assert_eq!(
            service.retrieve("Never have I seen such clarity.", 2).len(),
            1
        );

        service.clear();
        assert!(service
            .retrieve("The book Maya recommended won a prize.", 2)
            .is_empty());

        let _ = fs::remove_dir_all(&dir_a);
        let _ = fs::remove_dir_all(&dir_b);
    }

    #[test]
    fn loader_skips_non_utf8_and_parses_bom_duplicate_ids_and_code_fences() {
        let dir = make_temp_corpus_dir("edge-cases");
        fs::write(dir.join("._appledouble.md"), [0xFF, 0xFE, 0x00, 0x01]).expect("appledouble");
        fs::write(dir.join("broken.md"), [0xFF, 0xFE, 0xFD]).expect("non-utf8");
        fs::write(
            dir.join("bom.md"),
            "\u{FEFF}---\r\nid: card-dup\r\ntopic: relative-clause\r\ntriggers: bomunique\r\n---\r\n# BOM Card\r\n\r\n## Overview\r\n```python\r\n# not a heading\r\nx = 1\r\n```\r\nAlpha body.\r\n",
        )
        .expect("bom card");
        fs::write(
            dir.join("second.md"),
            "---\nid: card-dup\ntopic: inversion\ntriggers:\n  - dupunique\n  - yamlseqtoken\n---\n# Second Card\n\n## Overview\nBeta body.\n",
        )
        .expect("dup card");

        let retriever = Bm25BookRetriever::from_corpus_dir(&dir).expect("load resilient corpus");
        assert_eq!(retriever.document_count(), 2);
        assert_eq!(retriever.route_count(), 2);
        assert!(!retriever.retrieve("yamlseqtoken", 2).is_empty());
        let hits = retriever.retrieve("Overview Alpha Beta", 5);
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|h| h.section == "Overview"));
        let _ = fs::remove_dir_all(&dir);
    }
}
