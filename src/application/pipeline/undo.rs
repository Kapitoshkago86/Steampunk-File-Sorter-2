use super::{PipelineControl, PipelineEvent, ProgressSnapshot, RuntimePaths, emit_log, emit_progress};
use crate::domain::entities::{LogLevel, PipelineStage, SortResult};
use crate::domain::error::SorterError;
use crate::infrastructure::fs_ops::{
    JournalRecord, append_journal_record, move_file_safe, read_last_undoable_entries,
};
use chrono::Local;
use std::sync::mpsc;
use std::time::Instant;
pub fn run_undo(
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Result<SortResult, SorterError> {
    let started = Instant::now();
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Undoing));
    let (session_id, moves) = read_last_undoable_entries(&paths.log_dir)?;
    let total = moves.len();
    let mut result = SortResult {
        total_files: total,
        rolled_back: true,
        session_id: Some(session_id.clone()),
        ..SortResult::default()
    };

    for (idx, (op, src, dst)) in moves.into_iter().rev().enumerate() {
        control.wait_if_paused()?;
        emit_progress(
            tx,
            ProgressSnapshot {
                stage: PipelineStage::Undoing,
                processed: idx + 1,
                total: total.max(1),
                current_path: dst.to_string_lossy().into_owned(),
                bytes_processed: 0,
                speed_mb_s: 0.0,
                moved: result.files_moved,
                dupes_found: 0,
                broken_found: 0,
                live_stats: None,
                live_photos: None,
                live_videos: None,
            },
        );
        if !dst.exists() {
            result.files_skipped += 1;
            continue;
        }
        let op_res = if op == "copy" {
            if src.exists() {
                std::fs::remove_file(&dst).map_err(|e| SorterError::io(&dst, e))
            } else {
                result.files_skipped += 1;
                continue;
            }
        } else if !src.exists() {
            if let Some(parent) = src.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::rename(&dst, &src)
                .or_else(|_| move_file_safe(&dst, &src, false, 128).map_err(std::io::Error::other))
                .map_err(|e| SorterError::io(&src, e))
        } else {
            move_file_safe(&dst, &src, false, 128)
        };
        match op_res {
            Ok(()) => result.files_moved += 1,
            Err(err) => {
                result.errors_count += 1;
                result
                    .error_files
                    .push(format!("{}: {err}", dst.display()));
            }
        }
    }

    let _ = append_journal_record(
        &paths.log_dir,
        &JournalRecord {
            timestamp: Local::now().to_rfc3339(),
            session_id,
            op: "undo".to_owned(),
            src: None,
            dst: None,
        },
    );

    result.duration_seconds = started.elapsed().as_secs_f64();
    emit_log(
        tx,
        LogLevel::Success,
        format!("Реверс выполнен: возвращено {} файлов.", result.files_moved),
    );
    Ok(result)
}

// `compute_target_path` is re-exported at top of module.
