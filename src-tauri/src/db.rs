use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::models::{
    AppSettings, ContextPackRecord, ConvertedDocument, ConversionProfile, DashboardStats,
    DocumentFormat, HistoryRecord, TokenizerMode,
};

#[derive(Debug)]
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::Internal("Database mutex poisoned".to_string()))
    }

    fn init_schema(&self) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS documents (
                id TEXT PRIMARY KEY,
                source_path TEXT NOT NULL,
                filename TEXT NOT NULL,
                format TEXT NOT NULL,
                original_size_bytes INTEGER NOT NULL,
                markdown_size_bytes INTEGER NOT NULL,
                output_path TEXT,
                profile TEXT NOT NULL,
                engine_name TEXT NOT NULL,
                engine_version TEXT NOT NULL,
                tokenizer TEXT NOT NULL,
                original_tokens INTEGER NOT NULL,
                final_tokens INTEGER NOT NULL,
                warning_count INTEGER NOT NULL,
                status TEXT NOT NULL,
                error_message TEXT,
                doc_json TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS context_packs (
                id TEXT PRIMARY KEY,
                pack_name TEXT NOT NULL,
                folder_path TEXT,
                zip_path TEXT,
                document_count INTEGER NOT NULL,
                chunk_count INTEGER NOT NULL,
                total_tokens INTEGER NOT NULL,
                max_tokens_budget INTEGER NOT NULL,
                overlap_tokens INTEGER NOT NULL,
                tokenizer TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ocr_cache (
                cache_key TEXT PRIMARY KEY,
                text TEXT NOT NULL,
                confidence REAL,
                word_count INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_documents_created_at ON documents(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_packs_created_at ON context_packs(created_at DESC);
            ",
        )?;
        Ok(())
    }

    pub fn upsert_document(&self, doc: &ConvertedDocument) -> AppResult<()> {
        let doc_json = serde_json::to_string(doc)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO documents (
                id, source_path, filename, format, original_size_bytes, markdown_size_bytes,
                output_path, profile, engine_name, engine_version, tokenizer,
                original_tokens, final_tokens, warning_count, status, error_message,
                doc_json, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 'completed', NULL, ?15, ?16, ?17)
            ON CONFLICT(id) DO UPDATE SET
                markdown_size_bytes = excluded.markdown_size_bytes,
                output_path = excluded.output_path,
                tokenizer = excluded.tokenizer,
                original_tokens = excluded.original_tokens,
                final_tokens = excluded.final_tokens,
                warning_count = excluded.warning_count,
                doc_json = excluded.doc_json,
                updated_at = excluded.updated_at",
            params![
                doc.id,
                doc.source_path,
                doc.filename,
                doc.format.as_str(),
                doc.original_size_bytes as i64,
                doc.markdown_size_bytes as i64,
                doc.output_path,
                doc.profile.as_str(),
                doc.engine_name,
                doc.engine_version,
                doc.tokens.tokenizer,
                doc.tokens.original_tokens as i64,
                doc.tokens.final_tokens as i64,
                doc.warnings.len() as i64,
                doc_json,
                doc.created_at,
                doc.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn record_failure(
        &self,
        source_path: &str,
        filename: &str,
        format: DocumentFormat,
        profile: ConversionProfile,
        tokenizer: TokenizerMode,
        error_message: &str,
    ) -> AppResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO documents (
                id, source_path, filename, format, original_size_bytes, markdown_size_bytes,
                output_path, profile, engine_name, engine_version, tokenizer,
                original_tokens, final_tokens, warning_count, status, error_message,
                doc_json, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, 0, 0, NULL, ?5, 'none', '-', ?6, 0, 0, 0, 'failed', ?7, NULL, ?8, ?8)",
            params![
                uuid::Uuid::new_v4().to_string(),
                source_path,
                filename,
                format.as_str(),
                profile.as_str(),
                tokenizer.as_str(),
                error_message,
                now,
            ],
        )?;
        Ok(())
    }

    pub fn get_document(&self, id: &str) -> AppResult<ConvertedDocument> {
        let conn = self.lock()?;
        let json: Option<Option<String>> = conn
            .query_row(
                "SELECT doc_json FROM documents WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        match json.flatten() {
            Some(s) => Ok(serde_json::from_str(&s)?),
            None => Err(AppError::NotFound(format!("Document '{}' not found", id))),
        }
    }

    pub fn list_documents(&self, limit: usize) -> AppResult<Vec<HistoryRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, source_path, filename, format, original_size_bytes, markdown_size_bytes,
                    output_path, profile, engine_name, engine_version, tokenizer,
                    original_tokens, final_tokens, warning_count, status, error_message, created_at
             FROM documents
             ORDER BY created_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(HistoryRecord {
                id: row.get(0)?,
                source_path: row.get(1)?,
                filename: row.get(2)?,
                format: row.get(3)?,
                original_size_bytes: row.get::<_, i64>(4)?.max(0) as u64,
                markdown_size_bytes: row.get::<_, i64>(5)?.max(0) as usize,
                output_path: row.get(6)?,
                profile: row.get(7)?,
                engine_name: row.get(8)?,
                engine_version: row.get(9)?,
                tokenizer: row.get(10)?,
                original_tokens: row.get::<_, i64>(11)?.max(0) as usize,
                final_tokens: row.get::<_, i64>(12)?.max(0) as usize,
                warning_count: row.get::<_, i64>(13)?.max(0) as usize,
                status: row.get(14)?,
                error_message: row.get(15)?,
                created_at: row.get(16)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_document(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM documents WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_history(&self) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM documents", [])?;
        conn.execute("DELETE FROM context_packs", [])?;
        Ok(())
    }

    pub fn record_context_pack(&self, pack: &ContextPackRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO context_packs (
                id, pack_name, folder_path, zip_path, document_count, chunk_count,
                total_tokens, max_tokens_budget, overlap_tokens, tokenizer, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                pack.id,
                pack.pack_name,
                pack.folder_path,
                pack.zip_path,
                pack.document_count as i64,
                pack.chunk_count as i64,
                pack.total_tokens as i64,
                pack.max_tokens_budget as i64,
                pack.overlap_tokens as i64,
                pack.tokenizer,
                pack.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_context_packs(&self, limit: usize) -> AppResult<Vec<ContextPackRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, pack_name, folder_path, zip_path, document_count, chunk_count,
                    total_tokens, max_tokens_budget, overlap_tokens, tokenizer, created_at
             FROM context_packs
             ORDER BY created_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(ContextPackRecord {
                id: row.get(0)?,
                pack_name: row.get(1)?,
                folder_path: row.get(2)?,
                zip_path: row.get(3)?,
                document_count: row.get::<_, i64>(4)?.max(0) as usize,
                chunk_count: row.get::<_, i64>(5)?.max(0) as usize,
                total_tokens: row.get::<_, i64>(6)?.max(0) as usize,
                max_tokens_budget: row.get::<_, i64>(7)?.max(0) as usize,
                overlap_tokens: row.get::<_, i64>(8)?.max(0) as usize,
                tokenizer: row.get(9)?,
                created_at: row.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_context_pack(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM context_packs WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn load_settings(&self) -> AppResult<AppSettings> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let mut settings = match raw {
            Some(s) => serde_json::from_str::<AppSettings>(&s).unwrap_or_default(),
            None => AppSettings::default(),
        };
        if settings.default_output_dir.trim().is_empty() {
            settings.default_output_dir =
                crate::files::default_output_directory().to_string_lossy().to_string();
        }
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> AppResult<()> {
        let json = serde_json::to_string(settings)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn push_recent_output_dir(&self, dir: &str) -> AppResult<AppSettings> {
        let mut settings = self.load_settings()?;
        let normalized = dir.trim().to_string();
        if !normalized.is_empty() {
            settings
                .recent_output_dirs
                .retain(|d| !d.eq_ignore_ascii_case(&normalized));
            settings.recent_output_dirs.insert(0, normalized);
            settings.recent_output_dirs.truncate(8);
            self.save_settings(&settings)?;
        }
        Ok(settings)
    }

    pub fn clear_all_data(&self) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM documents", [])?;
        conn.execute("DELETE FROM context_packs", [])?;
        conn.execute("DELETE FROM settings", [])?;
        conn.execute("DELETE FROM ocr_cache", [])?;
        Ok(())
    }

    pub fn get_ocr_cache(&self, cache_key: &str) -> AppResult<Option<(String, Option<f32>, usize)>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT text, confidence, word_count FROM ocr_cache WHERE cache_key = ?1",
                params![cache_key],
                |r| {
                    let text: String = r.get(0)?;
                    let conf: Option<f64> = r.get(1)?;
                    let wc: i64 = r.get(2)?;
                    Ok((text, conf.map(|v| v as f32), wc.max(0) as usize))
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn put_ocr_cache(
        &self,
        cache_key: &str,
        text: &str,
        confidence: Option<f32>,
        word_count: usize,
    ) -> AppResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO ocr_cache (cache_key, text, confidence, word_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(cache_key) DO UPDATE SET
               text = excluded.text,
               confidence = excluded.confidence,
               word_count = excluded.word_count,
               created_at = excluded.created_at",
            params![
                cache_key,
                text,
                confidence.map(|c| c as f64),
                word_count as i64,
                now
            ],
        )?;
        Ok(())
    }

    pub fn clear_ocr_cache(&self) -> AppResult<usize> {
        let conn = self.lock()?;
        let deleted = conn.execute("DELETE FROM ocr_cache", [])?;
        Ok(deleted)
    }

    pub fn count_ocr_cache(&self) -> AppResult<usize> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM ocr_cache", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn dashboard_stats(&self) -> AppResult<DashboardStats> {
        let (total_documents, failed_count, total_output_tokens, total_orig_tokens) = {
            let conn = self.lock()?;
            let total_documents: i64 = conn.query_row(
                "SELECT COUNT(*) FROM documents WHERE status = 'completed'",
                [],
                |r| r.get(0),
            )?;
            let failed_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM documents WHERE status = 'failed'",
                [],
                |r| r.get(0),
            )?;
            let total_output_tokens: i64 = conn.query_row(
                "SELECT COALESCE(SUM(final_tokens), 0) FROM documents WHERE status = 'completed'",
                [],
                |r| r.get(0),
            )?;
            let total_orig_tokens: i64 = conn.query_row(
                "SELECT COALESCE(SUM(original_tokens), 0) FROM documents WHERE status = 'completed'",
                [],
                |r| r.get(0),
            )?;
            (total_documents, failed_count, total_output_tokens, total_orig_tokens)
        };

        let total_packs: i64 = {
            let conn = self.lock()?;
            conn.query_row("SELECT COUNT(*) FROM context_packs", [], |r| r.get(0))?
        };

        let recent_documents = self.list_documents(10)?;
        let recent_packs = self.list_context_packs(6)?;

        Ok(DashboardStats {
            total_documents: total_documents.max(0) as usize,
            total_packs: total_packs.max(0) as usize,
            total_output_tokens: total_output_tokens.max(0) as usize,
            total_tokens_saved: (total_orig_tokens - total_output_tokens) as isize,
            failed_count: failed_count.max(0) as usize,
            recent_documents,
            recent_packs,
        })
    }
}
