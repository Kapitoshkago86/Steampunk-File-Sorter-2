use crate::domain::entities::ConflictStrategy;
use crate::domain::error::SorterError;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// One entry in `logs/file_operations.jsonl` supporting atomic session undo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalRecord {
    pub timestamp: String,
    pub session_id: String,
    pub op: String,
    pub src: Option<String>,
    pub dst: Option<String>,
}

/// Checks if `dst` equals `src` or is nested inside `src` (which would cause recursive loops).
#[must_use]
pub fn is_forbidden_sort_nesting(src: &Path, dst: &Path) -> bool {
    let norm = |p: &Path| {
        p.canonicalize()
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase()
    };
    let s = norm(src);
    let d = norm(dst);
    if s.is_empty() || d.is_empty() {
        return false;
    }
    if s == d {
        return true;
    }
    d.starts_with(&format!("{s}\\")) || d.starts_with(&format!("{s}/"))
}

/// Returns `true` if `path` appears to be exclusively locked by another process.
#[must_use]
pub fn is_file_locked(path: &Path) -> bool {
    let readonly = std::fs::metadata(path)
        .map(|m| m.permissions().readonly())
        .unwrap_or(false);
    let open_res = if readonly {
        OpenOptions::new().read(true).open(path)
    } else {
        OpenOptions::new().read(true).write(true).open(path)
    };
    match open_res {
        Ok(_) => false,
        Err(err) => {
            #[cfg(windows)]
            {
                // ERROR_SHARING_VIOLATION (32) or ERROR_LOCK_VIOLATION (33)
                if matches!(err.raw_os_error(), Some(32 | 33)) {
                    return true;
                }
                // Fall back to read-only check so permission-restricted files aren't misclassified as locked
                OpenOptions::new().read(true).open(path).is_err()
            }
            #[cfg(not(windows))]
            {
                let _ = err;
                true
            }
        }
    }
}

/// Checks if a destination path is inside dangerous Windows system directories.
#[must_use]
pub fn is_system_protected_path(path: &Path) -> bool {
    let norm = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    for env_key in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Ok(val) = std::env::var(env_key) {
            let sys = val.trim_end_matches(['\\', '/']).to_ascii_lowercase();
            if !sys.is_empty()
                && (norm == sys
                    || norm.starts_with(&format!("{sys}\\"))
                    || norm.starts_with(&format!("{sys}/")))
            {
                return true;
            }
        }
    }
    false
}

/// Sanitizes a filename component by replacing Windows-illegal characters.
#[must_use]
pub fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

/// Shortens filename stem if the total path exceeds `max_len`.
#[must_use]
pub fn shorten_target_path(target: &Path, max_len: usize) -> PathBuf {
    let s = target.to_string_lossy();
    if s.chars().count() <= max_len || max_len < 40 {
        return target.to_path_buf();
    }
    let Some(parent) = target.parent() else {
        return target.to_path_buf();
    };
    let stem = target
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("file");
    let ext = target
        .extension()
        .and_then(|v| v.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();

    let parent_len = parent.to_string_lossy().chars().count() + 1;
    let ext_len = ext.chars().count();
    let budget = max_len.saturating_sub(parent_len + ext_len).max(8);
    let truncated: String = stem.chars().take(budget).collect();
    parent.join(format!("{truncated}{ext}"))
}

/// Resolves destination path conflicts (`Suffix`, `Overwrite`, `Skip`) while tracking
/// reserved paths across concurrent worker threads.
pub fn resolve_conflict(
    desired: &Path,
    strategy: ConflictStrategy,
    reserved: &mut HashSet<PathBuf>,
) -> Result<Option<PathBuf>, SorterError> {
    resolve_conflict_impl(desired, strategy, reserved, None)
}

/// Resolves destination path conflicts in `O(1)` amortized time using per-name suffix hints.
pub fn resolve_conflict_with_hint(
    desired: &Path,
    strategy: ConflictStrategy,
    reserved: &mut HashSet<PathBuf>,
    suffix_hints: &mut HashMap<(PathBuf, String, String), usize>,
) -> Result<Option<PathBuf>, SorterError> {
    resolve_conflict_impl(desired, strategy, reserved, Some(suffix_hints))
}

fn resolve_conflict_impl(
    desired: &Path,
    strategy: ConflictStrategy,
    reserved: &mut HashSet<PathBuf>,
    suffix_hints: Option<&mut HashMap<(PathBuf, String, String), usize>>,
) -> Result<Option<PathBuf>, SorterError> {
    let exists = desired.exists() || reserved.contains(desired);
    if !exists {
        reserved.insert(desired.to_path_buf());
        return Ok(Some(desired.to_path_buf()));
    }

    match strategy {
        ConflictStrategy::Skip => Ok(None),
        ConflictStrategy::Overwrite => {
            reserved.insert(desired.to_path_buf());
            Ok(Some(desired.to_path_buf()))
        }
        ConflictStrategy::Suffix => {
            let parent = desired.parent().unwrap_or_else(|| Path::new("."));
            let stem = desired
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("file");
            let ext = desired
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_default();
            let key = (parent.to_path_buf(), stem.to_owned(), ext.clone());
            let start_idx = suffix_hints
                .as_ref()
                .and_then(|m| m.get(&key).copied())
                .unwrap_or(1)
                .max(1);

            for i in start_idx..100_000 {
                let candidate = parent.join(format!("{stem}_{i}{ext}"));
                if !reserved.contains(&candidate) && !candidate.exists() {
                    reserved.insert(candidate.clone());
                    if let Some(hints) = suffix_hints {
                        hints.insert(key, i + 1);
                    }
                    return Ok(Some(candidate));
                }
            }
            Err(SorterError::FileExists(desired.to_path_buf()))
        }
    }
}

/// Copies `src` to `dst` using a bounded streaming buffer while computing `BLAKE3(src)` on the fly,
/// then re-reads `dst` from disk to verify both exact byte length and `BLAKE3(dst) == BLAKE3(src)`.
/// Creates parent directories lazily and removes a broken partial `dst` on any error.
pub fn copy_and_verify_blake3(src: &Path, dst: &Path, buffer_kb: usize) -> Result<String, SorterError> {
    let src_meta = std::fs::metadata(src).map_err(|e| SorterError::io(src, e))?;
    let expected_size = src_meta.len();
    let parent_existed = dst.parent().is_some_and(Path::exists);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| SorterError::io(parent, e))?;
    }

    let copy_res = (|| -> Result<String, SorterError> {
        let buf_len = buffer_kb.clamp(32, 4096) * 1024;
        let mut reader = BufReader::with_capacity(
            buf_len,
            File::open(src).map_err(|e| SorterError::io(src, e))?,
        );
        let mut writer = std::io::BufWriter::with_capacity(
            buf_len,
            File::create(dst).map_err(|e| SorterError::io(dst, e))?,
        );
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0_u8; buf_len];
        let mut copied = 0_u64;
        loop {
            let n = std::io::Read::read(&mut reader, &mut buf).map_err(|e| SorterError::io(src, e))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            writer.write_all(&buf[..n]).map_err(|e| SorterError::io(dst, e))?;
            copied = copied.saturating_add(n as u64);
        }
        writer.flush().map_err(|e| SorterError::io(dst, e))?;
        let file = writer.into_inner().map_err(|e| SorterError::io(dst, e.into_error()))?;
        let _ = file.sync_data();

        if copied != expected_size {
            return Err(SorterError::SizeMismatch {
                path: dst.to_path_buf(),
                expected: expected_size,
                actual: copied,
            });
        }
        let expected_hex = hasher.finalize().to_hex().to_string();

        // Re-read destination file from disk to verify written bytes match BLAKE3
        let dst_meta = std::fs::metadata(dst).map_err(|e| SorterError::io(dst, e))?;
        if dst_meta.len() != expected_size {
            return Err(SorterError::SizeMismatch {
                path: dst.to_path_buf(),
                expected: expected_size,
                actual: dst_meta.len(),
            });
        }
        let mut verify_reader = BufReader::with_capacity(
            buf_len,
            File::open(dst).map_err(|e| SorterError::io(dst, e))?,
        );
        let mut verify_hasher = blake3::Hasher::new();
        loop {
            let n = std::io::Read::read(&mut verify_reader, &mut buf)
                .map_err(|e| SorterError::io(dst, e))?;
            if n == 0 {
                break;
            }
            verify_hasher.update(&buf[..n]);
        }
        let actual_hex = verify_hasher.finalize().to_hex().to_string();
        if actual_hex != expected_hex {
            return Err(SorterError::HashMismatch {
                path: dst.to_path_buf(),
                expected: expected_hex,
                actual: actual_hex,
            });
        }
        Ok(expected_hex)
    })();

    if copy_res.is_err() {
        let _ = std::fs::remove_file(dst);
        if !parent_existed && let Some(parent) = dst.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
    copy_res
}

/// Strictly three-phase move (Rule #1 / Rule 2):
/// Copy -> Verify (byte size + BLAKE3) -> Delete original.
/// Never renames blindly or deletes original before 100% copy verification succeeds.
pub fn move_file_safe(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    buffer_kb: usize,
) -> Result<(), SorterError> {
    if dst.exists() && !overwrite {
        return Err(SorterError::FileExists(dst.to_path_buf()));
    }
    if overwrite && dst.exists() {
        // Stage to a temporary sibling path first so an error never loses existing dst
        let tmp_dst = dst.with_extension(format!(
            "{}.tmp_verify",
            dst.extension().and_then(|e| e.to_str()).unwrap_or("part")
        ));
        copy_and_verify_blake3(src, &tmp_dst, buffer_kb)?;
        std::fs::rename(&tmp_dst, dst).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_dst);
            SorterError::io(dst, e)
        })?;
    } else {
        copy_and_verify_blake3(src, dst, buffer_kb)?;
    }
    std::fs::remove_file(src).map_err(|e| SorterError::io(src, e))?;
    Ok(())
}

/// Buffered file copy used for backups and verified safe-copy mode.
pub fn copy_with_buffer(src: &Path, dst: &Path, buffer_kb: usize) -> Result<(), SorterError> {
    let _ = copy_and_verify_blake3(src, dst, buffer_kb)?;
    Ok(())
}

/// Removes a file either to the OS Recycle Bin or permanently.
pub fn remove_file_safe(path: &Path, use_recycle_bin: bool) -> Result<(), SorterError> {
    if use_recycle_bin {
        trash::delete(path).map_err(|e| SorterError::InvalidPath(format!("trash delete failed: {e}")))
    } else {
        std::fs::remove_file(path).map_err(|e| SorterError::io(path, e))
    }
}

/// Moves a confirmed duplicate into a local quarantine directory with collision-safe naming.
pub fn quarantine_duplicate_file(
    src: &Path,
    quarantine_dir: &Path,
    buffer_kb: usize,
) -> Result<PathBuf, SorterError> {
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("duplicate.bin");
    let raw_dst = quarantine_dir.join(file_name);
    let mut reserved = HashSet::new();
    let dst = resolve_conflict(&raw_dst, ConflictStrategy::Suffix, &mut reserved)?
        .ok_or_else(|| SorterError::InvalidPath("quarantine conflict resolution skipped".into()))?;
    move_file_safe(src, &dst, false, buffer_kb)?;
    Ok(dst)
}

/// Disposes of a duplicate according to `DuplicateDeleteMode`.
/// Returns `Ok(Some(quarantined_path))` if moved to quarantine, or `Ok(None)` if deleted/recycled.
pub fn remove_duplicate_with_mode(
    src: &Path,
    mode: crate::domain::entities::DuplicateDeleteMode,
    use_recycle_bin: bool,
    quarantine_dir: &Path,
    buffer_kb: usize,
) -> Result<Option<PathBuf>, SorterError> {
    use crate::domain::entities::DuplicateDeleteMode;
    match mode {
        DuplicateDeleteMode::RecycleBin => {
            remove_file_safe(src, use_recycle_bin)?;
            Ok(None)
        }
        DuplicateDeleteMode::Quarantine => {
            let dst = quarantine_duplicate_file(src, quarantine_dir, buffer_kb)?;
            Ok(Some(dst))
        }
        DuplicateDeleteMode::QuarantineFallback => {
            if use_recycle_bin && trash::delete(src).is_ok() {
                return Ok(None);
            }
            let dst = quarantine_duplicate_file(src, quarantine_dir, buffer_kb)?;
            Ok(Some(dst))
        }
    }
}

/// Appends a record to `logs/file_operations.jsonl`.
/// Buffered append-only writer for `logs/file_operations.jsonl` to avoid opening/closing
/// the journal file tens of thousands of times during large same-volume sorts.
pub struct JournalWriter {
    writer: std::io::BufWriter<File>,
    path: PathBuf,
}

impl JournalWriter {
    pub fn open(log_dir: &Path) -> Result<Self, SorterError> {
        std::fs::create_dir_all(log_dir).map_err(|e| SorterError::io(log_dir, e))?;
        let path = log_dir.join("file_operations.jsonl");
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| SorterError::io(&path, e))?;
        Ok(Self {
            writer: std::io::BufWriter::with_capacity(64 * 1024, file),
            path,
        })
    }

    pub fn write_record(&mut self, record: &JournalRecord) -> Result<(), SorterError> {
        let line = serde_json::to_string(record)?;
        writeln!(self.writer, "{line}").map_err(|e| SorterError::io(&self.path, e))
    }

    pub fn flush(&mut self) -> Result<(), SorterError> {
        self.writer.flush().map_err(|e| SorterError::io(&self.path, e))
    }
}

pub fn append_journal_record(log_dir: &Path, record: &JournalRecord) -> Result<(), SorterError> {
    let mut writer = JournalWriter::open(log_dir)?;
    writer.write_record(record)?;
    writer.flush()
}

/// Reads the moves from the most recent non-undone session in `file_operations.jsonl`.
/// `(op, src, dst)` entry from the transaction journal.
pub type UndoJournalEntry = (String, PathBuf, PathBuf);

/// Reads the last undoable session from `file_operations.jsonl` including operation type (`move`/`quarantine`/`copy`).
pub fn read_last_undoable_entries(
    log_dir: &Path,
) -> Result<(String, Vec<UndoJournalEntry>), SorterError> {
    let path = log_dir.join("file_operations.jsonl");
    if !path.exists() {
        return Err(SorterError::NothingToUndo);
    }
    let file = File::open(&path).map_err(|e| SorterError::io(&path, e))?;
    let reader = BufReader::new(file);

    let mut records = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        if let Ok(rec) = serde_json::from_str::<JournalRecord>(&line) {
            records.push(rec);
        }
    }

    let undone: HashSet<String> = records
        .iter()
        .filter(|r| r.op == "undo")
        .map(|r| r.session_id.clone())
        .collect();

    let last_session = records
        .iter()
        .rev()
        .find(|r| {
            matches!(r.op.as_str(), "move" | "quarantine" | "copy")
                && !undone.contains(&r.session_id)
        })
        .map(|r| r.session_id.clone())
        .ok_or(SorterError::NothingToUndo)?;

    let entries: Vec<(String, PathBuf, PathBuf)> = records
        .into_iter()
        .filter(|r| {
            r.session_id == last_session
                && matches!(r.op.as_str(), "move" | "quarantine" | "copy")
        })
        .filter_map(|r| Some((r.op, PathBuf::from(r.src?), PathBuf::from(r.dst?))))
        .collect();

    if entries.is_empty() {
        return Err(SorterError::NothingToUndo);
    }

    Ok((last_session, entries))
}

pub fn read_last_undoable_session(
    log_dir: &Path,
) -> Result<(String, Vec<(PathBuf, PathBuf)>), SorterError> {
    let (session_id, entries) = read_last_undoable_entries(log_dir)?;
    let moves = entries.into_iter().map(|(_, src, dst)| (src, dst)).collect();
    Ok((session_id, moves))
}

/// Bottom-up cleanup of empty subdirectories inside `root`, never removing `root` itself.
pub fn remove_empty_subdirectories(root: &Path) -> usize {
    let mut dirs: Vec<PathBuf> = jwalk::WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_dir() && e.path() != root)
        .map(|e| e.path())
        .collect();

    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));

    let mut removed = 0_usize;
    for dir in dirs {
        if std::fs::remove_dir(&dir).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Logs deleted duplicate paths to `logs/deleted_duplicates.log`.
pub fn log_deleted_duplicate(
    log_dir: &Path,
    removed: &Path,
    kept: &Path,
    size: u64,
    recycled: bool,
) -> Result<(), SorterError> {
    std::fs::create_dir_all(log_dir).map_err(|e| SorterError::io(log_dir, e))?;
    let path = log_dir.join("deleted_duplicates.log");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| SorterError::io(&path, e))?;
    let payload = serde_json::json!({
        "timestamp": Local::now().to_rfc3339(),
        "removed": removed.to_string_lossy(),
        "kept": kept.to_string_lossy(),
        "size": size,
        "recycled": recycled,
    });
    writeln!(file, "{payload}").map_err(|e| SorterError::io(&path, e))?;
    Ok(())
}

/// Restores filesystem `modified` and (on Windows) `created` timestamps to `dt`
/// so Windows Explorer shows the true capture date even after cross-drive transfers.
pub fn apply_file_timestamps(path: &Path, dt: chrono::DateTime<chrono::Local>) -> std::io::Result<()> {
    use std::fs::FileTimes;
    use std::time::{Duration, UNIX_EPOCH};

    let secs = dt.timestamp();
    let nanos = dt.timestamp_subsec_nanos();
    let sys_time = if secs >= 0 {
        UNIX_EPOCH + Duration::new(secs as u64, nanos)
    } else {
        UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
    };

    let times = FileTimes::new().set_modified(sys_time);
    #[cfg(windows)]
    let times = {
        use std::os::windows::fs::FileTimesExt;
        times.set_created(sys_time)
    };

    let file = OpenOptions::new().write(true).open(path)?;
    file.set_times(times)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone};
    use tempfile::TempDir;

    #[test]
    fn restores_created_and_modified_timestamps_on_file() {
        let dir = TempDir::new().expect("tempdir");
        let file_path = dir.path().join("photo.jpg");
        std::fs::write(&file_path, b"jpg").expect("write");

        let target_dt = chrono::Local.with_ymd_and_hms(2014, 6, 15, 12, 30, 0).unwrap();
        apply_file_timestamps(&file_path, target_dt).expect("set_times");

        let meta = std::fs::metadata(&file_path).expect("meta");
        let mod_dt: chrono::DateTime<chrono::Local> = meta.modified().expect("modified").into();
        assert_eq!((mod_dt.year(), mod_dt.month(), mod_dt.day()), (2014, 6, 15));
        #[cfg(windows)]
        {
            let cre_dt: chrono::DateTime<chrono::Local> = meta.created().expect("created").into();
            assert_eq!((cre_dt.year(), cre_dt.month(), cre_dt.day()), (2014, 6, 15));
        }
    }
}
