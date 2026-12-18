use crate::domain::entities::CategoryId;
use crate::domain::error::SorterError;
use chrono::{DateTime, Local};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use xxhash_rust::xxh64::xxh64;

/// Cached file classification entry validated by `(mtime_secs, size)`.
#[derive(Debug, Clone)]
pub struct CachedFileEntry {
    pub path: PathBuf,
    pub mtime_secs: f64,
    pub size: u64,
    pub category: CategoryId,
    pub subcategory: String,
    pub date_taken: Option<DateTime<Local>>,
}

/// Per-folder SQLite scan cache in WAL mode matching Version 1's `file_cache` schema.
pub struct ScanCache {
    conn: Connection,
}

impl ScanCache {
    /// Opens (or creates) the SQLite cache DB for `source_root` inside `cache_root`.
    pub fn open_for_folder(cache_root: &Path, source_root: &Path) -> Result<Self, SorterError> {
        let key_bytes = source_root
            .to_string_lossy()
            .to_ascii_lowercase()
            .into_bytes();
        let folder_hash = format!("{:016x}", xxh64(&key_bytes, 0));
        let folder_dir = cache_root.join(&folder_hash[..12]);
        std::fs::create_dir_all(&folder_dir).map_err(|e| SorterError::io(&folder_dir, e))?;

        let db_path = folder_dir.join("scan_cache.db");
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=10000;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS file_cache (
                 path TEXT PRIMARY KEY,
                 mtime REAL NOT NULL,
                 size INTEGER NOT NULL,
                 category TEXT NOT NULL,
                 subcategory TEXT NOT NULL,
                 date_taken TEXT,
                 scan_time REAL NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_path_mtime ON file_cache(path, mtime);
             CREATE INDEX IF NOT EXISTS idx_scan_time ON file_cache(scan_time);
             CREATE TABLE IF NOT EXISTS file_hashes (
                 path TEXT NOT NULL,
                 algorithm TEXT NOT NULL,
                 mtime REAL NOT NULL,
                 size INTEGER NOT NULL,
                 hash_hex TEXT NOT NULL,
                 updated_at REAL NOT NULL,
                 PRIMARY KEY (path, algorithm)
             );
             CREATE INDEX IF NOT EXISTS idx_hash_updated ON file_hashes(updated_at);",
        )?;
        let cache = Self { conn };
        // Bump schema version whenever metadata/date parsing improves so stale `date_taken = NULL`
        // rows are automatically invalidated while preserving content hashes.
        const CACHE_SCHEMA_VERSION: i32 = 3;
        let current_ver: i32 = cache
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if current_ver < CACHE_SCHEMA_VERSION {
            let _ = cache.conn.execute("DELETE FROM file_cache", []);
            let _ = cache
                .conn
                .execute_batch(&format!("PRAGMA user_version={CACHE_SCHEMA_VERSION};"));
        }
        // Keep SQLite scan cache bounded by pruning entries older than 30 days.
        let _ = cache.prune_older_than(30.0 * 86_400.0);
        Ok(cache)
    }

    /// Looks up a cached entry if `mtime_secs` and `size` still match.
    pub fn get(&self, path: &Path, mtime_secs: f64, size: u64) -> Result<Option<CachedFileEntry>, SorterError> {
        let key = path.to_string_lossy();
        let mut stmt = self.conn.prepare_cached(
            "SELECT mtime, size, category, subcategory, date_taken FROM file_cache WHERE path = ?1",
        )?;

        let row: Option<(f64, i64, String, String, Option<String>)> = stmt
            .query_row(params![key.as_ref()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?;

        let Some((cached_mtime, cached_size, cat_str, subcat, date_str)) = row else {
            return Ok(None);
        };

        let cached_size_u64 = u64::try_from(cached_size).unwrap_or(0);
        if (cached_mtime - mtime_secs).abs() > 0.001 || cached_size_u64 != size {
            return Ok(None);
        }

        let category = CategoryId::from_name(&cat_str).unwrap_or(CategoryId::Other);
        let date_taken = date_str
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Local));

        Ok(Some(CachedFileEntry {
            path: path.to_path_buf(),
            mtime_secs: cached_mtime,
            size: cached_size_u64,
            category,
            subcategory: subcat,
            date_taken,
        }))
    }

    /// Bulk-inserts or replaces cached entries inside a single transaction.
    pub fn upsert_batch(&mut self, entries: &[CachedFileEntry]) -> Result<(), SorterError> {
        if entries.is_empty() {
            return Ok(());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);

        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO file_cache
                 (path, mtime, size, category, subcategory, date_taken, scan_time)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for entry in entries {
                let path_str = entry.path.to_string_lossy();
                let date_str = entry.date_taken.map(|d| d.to_rfc3339());
                let size_i64 = i64::try_from(entry.size).unwrap_or(i64::MAX);
                stmt.execute(params![
                    path_str.as_ref(),
                    entry.mtime_secs,
                    size_i64,
                    entry.category.as_str(),
                    entry.subcategory,
                    date_str,
                    now
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Removes cache entries older than `max_age_secs`.
    pub fn prune_older_than(&self, max_age_secs: f64) -> Result<usize, SorterError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let cutoff = now - max_age_secs;
        let deleted = self
            .conn
            .execute("DELETE FROM file_cache WHERE scan_time < ?1", params![cutoff])?;
        let _ = self
            .conn
            .execute("DELETE FROM file_hashes WHERE updated_at < ?1", params![cutoff]);
        Ok(deleted)
    }

    /// Opens the shared SQLite hash cache (`hash_cache.db`) for multi-folder deduplication.
    pub fn open_hash_cache(cache_root: &Path) -> Result<Self, SorterError> {
        std::fs::create_dir_all(cache_root).map_err(|e| SorterError::io(cache_root, e))?;
        let db_path = cache_root.join("hash_cache.db");
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=10000;
             CREATE TABLE IF NOT EXISTS file_hashes (
                 path TEXT NOT NULL,
                 algorithm TEXT NOT NULL,
                 mtime REAL NOT NULL,
                 size INTEGER NOT NULL,
                 hash_hex TEXT NOT NULL,
                 updated_at REAL NOT NULL,
                 PRIMARY KEY (path, algorithm)
             );
             CREATE INDEX IF NOT EXISTS idx_hash_updated ON file_hashes(updated_at);",
        )?;
        let cache = Self { conn };
        let _ = cache.prune_older_than(30.0 * 86_400.0);
        Ok(cache)
    }

    /// Looks up a cached content hash if `(mtime_secs, size)` still match.
    pub fn get_hash(
        &self,
        path: &Path,
        algorithm: &str,
        mtime_secs: f64,
        size: u64,
    ) -> Result<Option<String>, SorterError> {
        let key = path.to_string_lossy();
        let mut stmt = self.conn.prepare_cached(
            "SELECT mtime, size, hash_hex FROM file_hashes WHERE path = ?1 AND algorithm = ?2",
        )?;
        let row: Option<(f64, i64, String)> = stmt
            .query_row(params![key.as_ref(), algorithm], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((cached_mtime, cached_size, hash_hex)) = row else {
            return Ok(None);
        };
        let cached_size_u64 = u64::try_from(cached_size).unwrap_or(0);
        if (cached_mtime - mtime_secs).abs() > 0.001 || cached_size_u64 != size {
            return Ok(None);
        }
        Ok(Some(hash_hex))
    }

    /// Bulk-inserts or updates `(path, mtime_secs, size, hash_hex)` for `algorithm`.
    pub fn upsert_hashes_batch(
        &mut self,
        algorithm: &str,
        entries: &[(PathBuf, f64, u64, String)],
    ) -> Result<(), SorterError> {
        if entries.is_empty() {
            return Ok(());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO file_hashes
                 (path, algorithm, mtime, size, hash_hex, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (path, mtime, size, hash_hex) in entries {
                let path_str = path.to_string_lossy();
                let size_i64 = i64::try_from(*size).unwrap_or(i64::MAX);
                stmt.execute(params![
                    path_str.as_ref(),
                    algorithm,
                    *mtime,
                    size_i64,
                    hash_hex.as_str(),
                    now
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sqlite_cache_roundtrip_works() {
        let dir = TempDir::new().expect("tempdir");
        let src = dir.path().join("src_folder");
        let mut cache = ScanCache::open_for_folder(dir.path(), &src).expect("open cache");
        let sample = dir.path().join("sample.jpg");

        let entry = CachedFileEntry {
            path: sample.clone(),
            mtime_secs: 1_700_000_000.5,
            size: 4096,
            category: CategoryId::PhotoVideo,
            subcategory: "Фотографии".to_owned(),
            date_taken: Some(Local::now()),
        };

        cache.upsert_batch(&[entry]).expect("upsert");
        let hit = cache
            .get(&sample, 1_700_000_000.5, 4096)
            .expect("query")
            .expect("cache hit");
        assert_eq!(hit.category, CategoryId::PhotoVideo);
        assert_eq!(hit.size, 4096);

        let miss = cache.get(&sample, 1_700_000_000.5, 9999).expect("query");
        assert!(miss.is_none());
    }

    #[test]
    fn sqlite_hash_cache_roundtrip_works() {
        let dir = TempDir::new().expect("tempdir");
        let mut cache = ScanCache::open_hash_cache(dir.path()).expect("open hash cache");
        let sample = dir.path().join("video.mp4");
        cache
            .upsert_hashes_batch("blake3", &[(sample.clone(), 1234.5, 8192, "deadbeef".to_owned())])
            .expect("upsert hash");

        assert_eq!(
            cache.get_hash(&sample, "blake3", 1234.5, 8192).expect("get"),
            Some("deadbeef".to_owned())
        );
        assert_eq!(
            cache.get_hash(&sample, "blake3", 1234.5, 9999).expect("miss size"),
            None
        );
    }
}
