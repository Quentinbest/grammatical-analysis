use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Storage, StorageError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDictRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub mdx_path: String,
    pub mdd_path: Option<String>,
    pub idx_path: String,
    pub entry_count: u64,
    pub enabled: bool,
    pub sort_order: i64,
    pub created_at: i64,
}

fn row_to_imported_dict(row: &rusqlite::Row<'_>) -> rusqlite::Result<ImportedDictRecord> {
    Ok(ImportedDictRecord {
        id: row.get(0)?,
        kind: row.get(1)?,
        title: row.get(2)?,
        mdx_path: row.get(3)?,
        mdd_path: row.get(4)?,
        idx_path: row.get(5)?,
        entry_count: row.get::<_, i64>(6)?.max(0) as u64,
        enabled: row.get::<_, i64>(7)? != 0,
        sort_order: row.get(8)?,
        created_at: row.get(9)?,
    })
}

impl Storage {
    pub fn upsert_imported_dictionary(&self, rec: &ImportedDictRecord) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO imported_dictionaries (
                id, kind, title, mdx_path, mdd_path, idx_path, entry_count, enabled, sort_order, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                mdx_path = excluded.mdx_path,
                mdd_path = excluded.mdd_path,
                idx_path = excluded.idx_path,
                entry_count = excluded.entry_count,
                enabled = excluded.enabled,
                sort_order = excluded.sort_order",
            params![
                rec.id,
                rec.kind,
                rec.title,
                rec.mdx_path,
                rec.mdd_path,
                rec.idx_path,
                rec.entry_count as i64,
                if rec.enabled { 1i64 } else { 0i64 },
                rec.sort_order,
                rec.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_imported_dictionaries(&self) -> Result<Vec<ImportedDictRecord>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT id, kind, title, mdx_path, mdd_path, idx_path, entry_count, enabled, sort_order, created_at
             FROM imported_dictionaries
             ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], row_to_imported_dict)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_imported_dictionary(
        &self,
        id: &str,
    ) -> Result<Option<ImportedDictRecord>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let existing = conn
            .query_row(
                "SELECT id, kind, title, mdx_path, mdd_path, idx_path, entry_count, enabled, sort_order, created_at
                 FROM imported_dictionaries WHERE id = ?1",
                params![id],
                row_to_imported_dict,
            )
            .optional()?;
        if existing.is_some() {
            conn.execute("DELETE FROM imported_dictionaries WHERE id = ?1", params![id])?;
        }
        Ok(existing)
    }

    pub fn set_imported_dictionary_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> Result<bool, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let affected = conn.execute(
            "UPDATE imported_dictionaries SET enabled = ?2 WHERE id = ?1",
            params![id, if enabled { 1i64 } else { 0i64 }],
        )?;
        Ok(affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_dictionaries_crud_and_toggle_round_trip() {
        let storage = Storage::open_in_memory().expect("open storage");

        let rec = ImportedDictRecord {
            id: "dict-1".into(),
            kind: "mdict".into(),
            title: "Oxford".into(),
            mdx_path: "/tmp/oxford.mdx".into(),
            mdd_path: Some("/tmp/oxford.mdd".into()),
            idx_path: "/tmp/oxford.idx".into(),
            entry_count: 1200,
            enabled: true,
            sort_order: 1,
            created_at: 1_700_000_000,
        };
        storage.upsert_imported_dictionary(&rec).expect("upsert dict");
        assert_eq!(storage.list_imported_dictionaries().expect("list"), vec![rec.clone()]);

        assert!(storage.set_imported_dictionary_enabled("dict-1", false).expect("disable"));
        let listed = storage.list_imported_dictionaries().expect("list after disable");
        assert!(!listed[0].enabled);

        let deleted = storage.delete_imported_dictionary("dict-1").expect("delete");
        assert!(deleted.is_some());
        assert!(storage.list_imported_dictionaries().expect("list after delete").is_empty());
    }
}
