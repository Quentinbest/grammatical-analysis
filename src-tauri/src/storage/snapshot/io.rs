use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering;

use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::types::{CustomAction, ProviderConfig, RenderMode};
use crate::storage::{
    unix_timestamp_secs, FsrsCardState, HistoryEntry, ReviewLogEntry, StorageError,
    WordLookupContextEntry, WordLookupEntry, CARD_ID_COUNTER,
};

use super::flashcards_io::{apply_flashcards_tx, read_flashcards_from_conn};
use super::{
    is_non_portable_preference_key, PortableSnapshot, SnapshotCounts, SnapshotImportMode,
    SNAPSHOT_SCHEMA_VERSION,
};

fn split_provider(config: &ProviderConfig) -> (&str, &str, &str, &str, &str, &str) {
    match config {
        ProviderConfig::Ollama {
            id,
            name,
            base_url,
            model,
        } => (id, "ollama", name, base_url, "", model),
        ProviderConfig::OpenaiCompatible {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        } => (id, "openai-compatible", name, base_url, api_key_ref, model),
        ProviderConfig::Anthropic {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        } => (id, "anthropic", name, base_url, api_key_ref, model),
    }
}

fn build_provider_row(
    id: String,
    kind: &str,
    name: String,
    base_url: String,
    api_key_ref: String,
    model: String,
) -> Result<ProviderConfig, StorageError> {
    match kind {
        "ollama" => Ok(ProviderConfig::Ollama {
            id,
            name,
            base_url,
            model,
        }),
        "openai-compatible" => Ok(ProviderConfig::OpenaiCompatible {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        }),
        "anthropic" => Ok(ProviderConfig::Anthropic {
            id,
            name,
            base_url,
            api_key_ref,
            model,
        }),
        other => Err(StorageError::CorruptData(format!(
            "unknown provider kind: {other}"
        ))),
    }
}

fn render_mode_str(mode: RenderMode) -> &'static str {
    match mode {
        RenderMode::Unified3Layer => "unified-3layer",
        RenderMode::CustomHtml => "custom-html",
    }
}

pub(super) fn read_snapshot_from_conn(
    conn: &Connection,
    app_version: &str,
) -> Result<PortableSnapshot, StorageError> {
    let mut providers = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, kind, name, base_url, api_key_ref, model FROM providers ORDER BY rowid ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (id, kind, name, base_url, api_key_ref, model) = row?;
            providers.push(build_provider_row(
                id,
                &kind,
                name,
                base_url,
                api_key_ref,
                model,
            )?);
        }
    }

    let mut custom_actions = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, name, system_prompt, is_built_in, render_mode, html_template, css_template
             FROM custom_actions ORDER BY rowid ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)? != 0,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?;
        for row in rows {
            let (id, name, system_prompt, is_built_in, mode_raw, html_template, css_template) =
                row?;
            let render_mode = match mode_raw.as_str() {
                "unified-3layer" => RenderMode::Unified3Layer,
                "custom-html" => RenderMode::CustomHtml,
                other => {
                    return Err(StorageError::CorruptData(format!(
                        "unknown render_mode: {other}"
                    )))
                }
            };
            custom_actions.push(CustomAction {
                id,
                name,
                system_prompt,
                is_built_in,
                render_mode,
                html_template,
                css_template,
            });
        }
    }

    let mut preferences = BTreeMap::new();
    {
        let mut stmt = conn.prepare("SELECT key, value FROM app_preferences ORDER BY key ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (key, value) = row?;
            if !is_non_portable_preference_key(&key) {
                preferences.insert(key, value);
            }
        }
    }

    let mut history = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, source_text, provider_id, action_id, raw_json, latency_ms, created_at
             FROM history ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                source_text: row.get(1)?,
                provider_id: row.get(2)?,
                action_id: row.get(3)?,
                raw_json: row.get(4)?,
                latency_ms: row.get::<_, i64>(5)?.max(0) as u64,
                created_at: row.get(6)?,
            })
        })?;
        for row in rows {
            history.push(row?);
        }
    }

    let mut word_lookups = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, word, word_lower, lemma, context_note, source_sentence, source_app,
                    lookup_count, first_looked_up_at, last_looked_up_at
             FROM word_lookups ORDER BY first_looked_up_at ASC, word_lower ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(WordLookupEntry {
                id: row.get(0)?,
                word: row.get(1)?,
                word_lower: row.get(2)?,
                lemma: row.get(3)?,
                context_note: row.get(4)?,
                source_sentence: row.get(5)?,
                source_app: row.get(6)?,
                lookup_count: row.get::<_, i64>(7)?.max(0) as u64,
                first_looked_up_at: row.get(8)?,
                last_looked_up_at: row.get(9)?,
            })
        })?;
        for row in rows {
            word_lookups.push(row?);
        }
    }

    let mut word_lookup_contexts = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, word_lower, context_hash, source_sentence, context_note, source_app,
                    seen_count, first_seen_at, last_seen_at
             FROM word_lookup_contexts ORDER BY first_seen_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(WordLookupContextEntry {
                id: row.get(0)?,
                word_lower: row.get(1)?,
                context_hash: row.get(2)?,
                source_sentence: row.get(3)?,
                context_note: row.get(4)?,
                source_app: row.get(5)?,
                seen_count: row.get::<_, i64>(6)?.max(0) as u64,
                first_seen_at: row.get(7)?,
                last_seen_at: row.get(8)?,
            })
        })?;
        for row in rows {
            word_lookup_contexts.push(row?);
        }
    }

    let mut fsrs_state = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT card_id, stability, difficulty, due_at, reps, lapses, updated_at
             FROM fsrs_state ORDER BY card_id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(FsrsCardState {
                card_id: row.get(0)?,
                stability: row.get(1)?,
                difficulty: row.get(2)?,
                due_at: row.get(3)?,
                reps: row.get::<_, i64>(4)?.max(0) as u64,
                lapses: row.get::<_, i64>(5)?.max(0) as u64,
                updated_at: row.get(6)?,
            })
        })?;
        for row in rows {
            fsrs_state.push(row?);
        }
    }

    let mut review_logs = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, card_id, rating, elapsed_days, scheduled_days, prev_stability,
                    prev_difficulty, new_stability, new_difficulty, desired_retention, reviewed_at
             FROM review_logs ORDER BY reviewed_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ReviewLogEntry {
                id: row.get(0)?,
                card_id: row.get(1)?,
                rating: row.get::<_, i64>(2)?.clamp(1, 4) as u8,
                elapsed_days: row.get(3)?,
                scheduled_days: row.get(4)?,
                prev_stability: row.get(5)?,
                prev_difficulty: row.get(6)?,
                new_stability: row.get(7)?,
                new_difficulty: row.get(8)?,
                desired_retention: row.get(9)?,
                reviewed_at: row.get(10)?,
            })
        })?;
        for row in rows {
            review_logs.push(row?);
        }
    }

    let flashcards = read_flashcards_from_conn(conn)?;

    Ok(PortableSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        app_version: app_version.to_string(),
        exported_at_unix_secs: unix_timestamp_secs(),
        providers,
        custom_actions,
        preferences,
        history,
        word_lookups,
        word_lookup_contexts,
        fsrs_state,
        review_logs,
        flashcards,
    })
}

pub(super) fn apply_snapshot_tx(
    conn: &Connection,
    snapshot: &PortableSnapshot,
    mode: SnapshotImportMode,
) -> Result<(SnapshotCounts, SnapshotCounts), StorageError> {
    let now = unix_timestamp_secs();
    let mut applied = SnapshotCounts::default();
    let mut skipped = SnapshotCounts::default();

    if matches!(mode, SnapshotImportMode::Replace) {
        conn.execute_batch(
            "DELETE FROM flashcards;
             DELETE FROM word_lookup_contexts;
             DELETE FROM word_lookups;
             DELETE FROM review_logs;
             DELETE FROM fsrs_state;
             DELETE FROM history;
             DELETE FROM custom_actions;
             DELETE FROM providers;
             DELETE FROM app_preferences WHERE key NOT IN (
               'secrets_migrated_v1',
               'migration_003_v030_backfill_done',
               'accessibility_prompted_version',
               'snapshot_dir'
             );",
        )?;
    }

    for provider in &snapshot.providers {
        let (id, kind, name, base_url, api_key_ref, model) = split_provider(provider);
        let changed = conn.execute(
            "INSERT OR IGNORE INTO providers (id, kind, name, base_url, api_key_ref, model, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, kind, name, base_url, api_key_ref, model, now],
        )?;
        if changed > 0 {
            applied.providers += 1;
        } else {
            skipped.providers += 1;
        }
    }

    for action in &snapshot.custom_actions {
        let changed = conn.execute(
            "INSERT OR IGNORE INTO custom_actions
               (id, name, system_prompt, is_built_in, render_mode, html_template, css_template, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                action.id,
                action.name,
                action.system_prompt,
                i64::from(action.is_built_in),
                render_mode_str(action.render_mode),
                action.html_template,
                action.css_template,
                now
            ],
        )?;
        if changed > 0 {
            applied.custom_actions += 1;
        } else {
            skipped.custom_actions += 1;
        }
    }

    for (key, value) in &snapshot.preferences {
        if is_non_portable_preference_key(key) {
            skipped.preferences += 1;
            continue;
        }
        let changed = conn.execute(
            "INSERT OR IGNORE INTO app_preferences (key, value, updated_at)
             VALUES (?1, ?2, ?3)",
            params![key, value, now],
        )?;
        if changed > 0 {
            applied.preferences += 1;
        } else {
            skipped.preferences += 1;
        }
    }

    for entry in &snapshot.history {
        let changed = conn.execute(
            "INSERT OR IGNORE INTO history
               (id, source_text, provider_id, action_id, raw_json, latency_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.id,
                entry.source_text,
                entry.provider_id,
                entry.action_id,
                entry.raw_json,
                entry.latency_ms as i64,
                entry.created_at
            ],
        )?;
        if changed > 0 {
            applied.history += 1;
        } else {
            skipped.history += 1;
        }
    }

    for word in &snapshot.word_lookups {
        let existing: Option<(u64, i64, i64)> = conn
            .query_row(
                "SELECT lookup_count, first_looked_up_at, last_looked_up_at
                 FROM word_lookups WHERE word_lower = ?1",
                params![word.word_lower],
                |row| Ok((row.get::<_, i64>(0)?.max(0) as u64, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        match existing {
            None => {
                let id_taken = conn
                    .query_row(
                        "SELECT 1 FROM word_lookups WHERE id = ?1 LIMIT 1",
                        params![word.id],
                        |row| row.get::<_, i64>(0),
                    )
                    .optional()?
                    .is_some();
                let resolved_id = if id_taken {
                    let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
                    format!("wl-import-{now}-{seq:06}")
                } else {
                    word.id.clone()
                };
                conn.execute(
                    "INSERT INTO word_lookups
                       (id, word, word_lower, lemma, context_note, source_sentence, source_app,
                        lookup_count, first_looked_up_at, last_looked_up_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        resolved_id,
                        word.word,
                        word.word_lower,
                        word.lemma,
                        word.context_note,
                        word.source_sentence,
                        word.source_app,
                        word.lookup_count as i64,
                        word.first_looked_up_at,
                        word.last_looked_up_at
                    ],
                )?;
                applied.word_lookups += 1;
            }
            Some((cur_count, cur_first, cur_last)) => {
                let next_count = cur_count.max(word.lookup_count);
                let next_first = cur_first.min(word.first_looked_up_at);
                let next_last = cur_last.max(word.last_looked_up_at);
                if word.last_looked_up_at > cur_last {
                    conn.execute(
                        "UPDATE word_lookups
                         SET word = CASE WHEN trim(?2) != '' THEN ?2 ELSE word END,
                             lemma = CASE WHEN trim(?3) != '' THEN ?3 ELSE lemma END,
                             context_note = CASE WHEN trim(?4) != '' THEN ?4 ELSE context_note END,
                             source_sentence = CASE
                               WHEN ?5 IS NOT NULL AND trim(?5) != '' THEN ?5
                               ELSE source_sentence
                             END,
                             source_app = CASE WHEN trim(?6) != '' THEN ?6 ELSE source_app END,
                             lookup_count = ?7,
                             first_looked_up_at = ?8,
                             last_looked_up_at = ?9
                         WHERE word_lower = ?1",
                        params![
                            word.word_lower,
                            word.word,
                            word.lemma,
                            word.context_note,
                            word.source_sentence,
                            word.source_app,
                            next_count as i64,
                            next_first,
                            next_last
                        ],
                    )?;
                    applied.word_lookups += 1;
                } else if next_count != cur_count || next_first != cur_first {
                    conn.execute(
                        "UPDATE word_lookups
                         SET lookup_count = ?2, first_looked_up_at = ?3
                         WHERE word_lower = ?1",
                        params![word.word_lower, next_count as i64, next_first],
                    )?;
                    applied.word_lookups += 1;
                } else {
                    skipped.word_lookups += 1;
                }
            }
        }
    }

    let known_words: HashSet<String> = {
        let mut stmt = conn.prepare("SELECT word_lower FROM word_lookups")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut set = HashSet::new();
        for row in rows {
            set.insert(row?);
        }
        set
    };

    for ctx in &snapshot.word_lookup_contexts {
        if !known_words.contains(&ctx.word_lower) {
            skipped.word_lookup_contexts += 1;
            continue;
        }
        let existing: Option<(u64, i64, i64)> = conn
            .query_row(
                "SELECT seen_count, first_seen_at, last_seen_at
                 FROM word_lookup_contexts WHERE word_lower = ?1 AND context_hash = ?2",
                params![ctx.word_lower, ctx.context_hash],
                |row| Ok((row.get::<_, i64>(0)?.max(0) as u64, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        match existing {
            None => {
                let id_taken = conn
                    .query_row(
                        "SELECT 1 FROM word_lookup_contexts WHERE id = ?1 LIMIT 1",
                        params![ctx.id],
                        |row| row.get::<_, i64>(0),
                    )
                    .optional()?
                    .is_some();
                let resolved_id = if id_taken {
                    let seq = CARD_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
                    format!("wlc-import-{now}-{seq:06}")
                } else {
                    ctx.id.clone()
                };
                conn.execute(
                    "INSERT INTO word_lookup_contexts
                       (id, word_lower, context_hash, source_sentence, context_note, source_app,
                        seen_count, first_seen_at, last_seen_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        resolved_id,
                        ctx.word_lower,
                        ctx.context_hash,
                        ctx.source_sentence,
                        ctx.context_note,
                        ctx.source_app,
                        ctx.seen_count as i64,
                        ctx.first_seen_at,
                        ctx.last_seen_at
                    ],
                )?;
                applied.word_lookup_contexts += 1;
            }
            Some((cur_seen, cur_first, cur_last)) => {
                let next_seen = cur_seen.max(ctx.seen_count);
                let next_first = cur_first.min(ctx.first_seen_at);
                let next_last = cur_last.max(ctx.last_seen_at);
                if ctx.last_seen_at > cur_last {
                    conn.execute(
                        "UPDATE word_lookup_contexts
                         SET source_sentence = CASE WHEN trim(?3) != '' THEN ?3 ELSE source_sentence END,
                             context_note = CASE WHEN trim(?4) != '' THEN ?4 ELSE context_note END,
                             source_app = CASE WHEN trim(?5) != '' THEN ?5 ELSE source_app END,
                             seen_count = ?6,
                             first_seen_at = ?7,
                             last_seen_at = ?8
                         WHERE word_lower = ?1 AND context_hash = ?2",
                        params![
                            ctx.word_lower,
                            ctx.context_hash,
                            ctx.source_sentence,
                            ctx.context_note,
                            ctx.source_app,
                            next_seen as i64,
                            next_first,
                            next_last
                        ],
                    )?;
                    applied.word_lookup_contexts += 1;
                } else if next_seen != cur_seen || next_first != cur_first {
                    conn.execute(
                        "UPDATE word_lookup_contexts
                         SET seen_count = ?3, first_seen_at = ?4
                         WHERE word_lower = ?1 AND context_hash = ?2",
                        params![ctx.word_lower, ctx.context_hash, next_seen as i64, next_first],
                    )?;
                    applied.word_lookup_contexts += 1;
                } else {
                    skipped.word_lookup_contexts += 1;
                }
            }
        }
    }

    // Apply flashcards before fsrs_state so Merge compares against pre-merge local fsrs_state.
    let (fc_applied, fc_skipped) =
        apply_flashcards_tx(conn, &snapshot.flashcards, &snapshot.fsrs_state)?;
    applied.flashcards = fc_applied;
    skipped.flashcards = fc_skipped;

    for card in &snapshot.fsrs_state {
        let existing: Option<(i64, u64)> = conn
            .query_row(
                "SELECT updated_at, reps FROM fsrs_state WHERE card_id = ?1",
                params![card.card_id],
                |row| Ok((row.get(0)?, row.get::<_, i64>(1)?.max(0) as u64)),
            )
            .optional()?;
        let should_write = match existing {
            None => true,
            Some((cur_updated, cur_reps)) => (card.updated_at, card.reps) > (cur_updated, cur_reps),
        };
        if should_write {
            conn.execute(
                "INSERT INTO fsrs_state
                   (card_id, stability, difficulty, due_at, reps, lapses, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(card_id) DO UPDATE SET
                   stability = excluded.stability,
                   difficulty = excluded.difficulty,
                   due_at = excluded.due_at,
                   reps = excluded.reps,
                   lapses = excluded.lapses,
                   updated_at = excluded.updated_at",
                params![
                    card.card_id,
                    card.stability,
                    card.difficulty,
                    card.due_at,
                    card.reps as i64,
                    card.lapses as i64,
                    card.updated_at
                ],
            )?;
            applied.fsrs_state += 1;
        } else {
            skipped.fsrs_state += 1;
        }
    }

    for log in &snapshot.review_logs {
        if matches!(mode, SnapshotImportMode::Merge) {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM review_logs
                     WHERE card_id = ?1 AND reviewed_at = ?2 AND rating = ?3
                     LIMIT 1",
                    params![log.card_id, log.reviewed_at, i64::from(log.rating)],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                skipped.review_logs += 1;
                continue;
            }
        }
        conn.execute(
            "INSERT INTO review_logs
               (card_id, rating, elapsed_days, scheduled_days, prev_stability, prev_difficulty,
                new_stability, new_difficulty, desired_retention, reviewed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                log.card_id,
                i64::from(log.rating),
                log.elapsed_days,
                log.scheduled_days,
                log.prev_stability,
                log.prev_difficulty,
                log.new_stability,
                log.new_difficulty,
                log.desired_retention,
                log.reviewed_at
            ],
        )?;
        applied.review_logs += 1;
    }

    Ok((applied, skipped))
}
