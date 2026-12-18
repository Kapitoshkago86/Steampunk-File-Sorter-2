use super::scan::{result_from_scanned, run_scan, summarize_items};
use super::{PipelineControl, PipelineEvent, ProgressSnapshot, RuntimePaths, emit_log, emit_progress};
use crate::domain::entities::{
    AppSettings, ConfirmedDuplicate, FileItem, LogLevel, PipelineStage, SortResult, format_bytes,
    format_duration_ru,
};
use crate::domain::error::SorterError;
use crate::infrastructure::fs_ops::{
    JournalRecord, append_journal_record, copy_with_buffer, log_deleted_duplicate,
    remove_duplicate_with_mode,
};
use crate::infrastructure::hasher::{DuplicateGroup, find_duplicates_with_progress};
use chrono::Local;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;
fn find_dupes_tracked(
    files: &[crate::domain::entities::FileItem],
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
    started: Instant,
) -> Vec<DuplicateGroup> {
    let should_stop = || control.wait_if_paused().is_err() || control.is_cancelled();
    let on_progress = |processed: usize, total: usize, bytes_hashed: u64, path: &Path| {
        let elapsed = started.elapsed().as_secs_f64().max(0.01);
        emit_progress(
            tx,
            ProgressSnapshot {
                stage: PipelineStage::Deduplicating,
                processed,
                total: total.max(1),
                current_path: path.to_string_lossy().into_owned(),
                bytes_processed: bytes_hashed,
                speed_mb_s: (bytes_hashed as f64 / (1024.0 * 1024.0)) / elapsed,
                moved: 0,
                dupes_found: 0,
                broken_found: 0,
                live_stats: None,
                live_photos: None,
                live_videos: None,
            },
        );
    };
    find_duplicates_with_progress(
        files,
        settings.duplicate_keep_strategy,
        settings.hash_algorithm,
        settings.io_buffer_size_kb,
        settings.thread_count,
        settings.protect_unknown_from_dedup,
        settings.enable_cache.then_some(paths.cache_dir.as_path()),
        Some(&should_stop),
        Some(&on_progress),
    )
}

pub fn run_find_duplicates(
    source_dirs: &[PathBuf],
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
    cached_scan: Option<Vec<FileItem>>,
) -> Result<SortResult, SorterError> {
    let mut result = match cached_scan {
        Some(items) if !items.is_empty() => {
            emit_log(
                tx,
                LogLevel::Info,
                format!("Использована готовая опись ({} файлов).", items.len()),
            );
            result_from_scanned(items)
        }
        _ => run_scan(source_dirs, settings, paths, control, tx)?,
    };

    control.wait_if_paused()?;
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Deduplicating));
    emit_log(
        tx,
        LogLevel::Info,
        format!("Поиск 100% копий ({})...", settings.hash_algorithm.label()),
    );

    let dedup_started = Instant::now();
    let groups = find_dupes_tracked(
        &result.scanned_files,
        settings,
        paths,
        control,
        tx,
        dedup_started,
    );
    if control.is_cancelled() {
        return Ok(SortResult {
            cancelled: true,
            ..Default::default()
        });
    }

    let mut pending = Vec::new();
    let mut total_bytes = 0_u64;
    for group in groups {
        for dupe in group.duplicates {
            total_bytes = total_bytes.saturating_add(dupe.size);
            pending.push(ConfirmedDuplicate {
                keep_path: group.keep.path.clone(),
                dupe_path: dupe.path,
                size: dupe.size,
                name: dupe.name,
            });
        }
    }

    result.duplicates_found = pending.len();
    result.duplicates_size_bytes = total_bytes;
    result.pending_duplicates = pending;
    result.duration_seconds += dedup_started.elapsed().as_secs_f64();

    emit_log(
        tx,
        LogLevel::Info,
        format!(
            "Найдено 100% копий: {} (ожидают подтверждения «Да, удалить копии»).",
            result.duplicates_found
        ),
    );
    Ok(result)
}

/// Read-only unified analysis (Point 7): scans folder, counts photos/videos/duplicates,
/// and estimates full sort duration without modifying, moving, or deleting any files.
pub fn run_analyze(
    source_dirs: &[PathBuf],
    dest_dir: &Path,
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Result<SortResult, SorterError> {
    let mut result = run_scan(source_dirs, settings, paths, control, tx)?;
    control.wait_if_paused()?;
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Deduplicating));
    emit_log(
        tx,
        LogLevel::Info,
        format!(
            "Отдельный анализ (только чтение): поиск 100% дубликатов ({})...",
            settings.hash_algorithm.label()
        ),
    );

    let dedup_started = Instant::now();
    let groups = find_dupes_tracked(
        &result.scanned_files,
        settings,
        paths,
        control,
        tx,
        dedup_started,
    );
    if control.is_cancelled() {
        return Ok(SortResult {
            cancelled: true,
            ..Default::default()
        });
    }

    let mut pending = Vec::new();
    let mut total_dupe_bytes = 0_u64;
    for group in groups {
        for dupe in group.duplicates {
            total_dupe_bytes = total_dupe_bytes.saturating_add(dupe.size);
            pending.push(ConfirmedDuplicate {
                keep_path: group.keep.path.clone(),
                dupe_path: dupe.path,
                size: dupe.size,
                name: dupe.name,
            });
        }
    }
    let total_dupes = pending.len();
    result.duplicates_found = total_dupes;
    result.duplicates_size_bytes = total_dupe_bytes;
    result.pending_duplicates = pending;
    result.duration_seconds += dedup_started.elapsed().as_secs_f64();

    let same_volume = source_dirs.first().is_some_and(|src| {
        let s = src.to_string_lossy();
        let d = dest_dir.to_string_lossy();
        d.trim().is_empty()
            || s.chars().next().map(|c| c.to_ascii_lowercase())
                == d.chars().next().map(|c| c.to_ascii_lowercase())
    });
    let est_secs = estimate_sort_seconds(
        result.total_size_bytes.saturating_sub(total_dupe_bytes),
        result.total_files.saturating_sub(total_dupes),
        same_volume && !settings.copy_instead_of_move,
        settings.thread_count >= 6,
    );
    result.estimated_sort_seconds = Some(est_secs);

    emit_log(
        tx,
        LogLevel::Success,
        format!(
            "Анализ завершён (файлы не тронуты): всего {}, фото {}, видео {}, дубликатов {} ({}). Прогноз сортировки: ~{}.",
            result.total_files,
            result.photos_count,
            result.videos_count,
            result.duplicates_found,
            format_bytes(result.duplicates_size_bytes),
            format_duration_ru(est_secs)
        ),
    );
    Ok(result)
}

/// Estimates full sort duration in seconds from byte volume, file count, volume locality, and SSD/HDD tier.
#[must_use]
pub fn estimate_sort_seconds(
    bytes_to_process: u64,
    file_count: usize,
    same_volume_move: bool,
    fast_storage: bool,
) -> u64 {
    let mb = bytes_to_process as f64 / (1024.0 * 1024.0);
    let mb_per_sec = match (same_volume_move, fast_storage) {
        (true, true) => 180.0,
        (true, false) => 70.0,
        (false, true) => 120.0,
        (false, false) => 45.0,
    };
    let transfer_secs = mb / mb_per_sec;
    let per_file_secs = (file_count as f64) * 0.0015;
    ((transfer_secs + per_file_secs).ceil() as u64).max(1)
}

/// Step 2 of two-step dedup: deletes confirmed 100% duplicates after user clicked "Да, удалить копии".
pub fn run_delete_confirmed_duplicates(
    pending: &[ConfirmedDuplicate],
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Result<SortResult, SorterError> {
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Deduplicating));
    let started = Instant::now();
    let total = pending.len();
    let mut result = SortResult {
        duplicates_found: total,
        duplicates_size_bytes: pending.iter().map(|d| d.size).sum(),
        ..SortResult::default()
    };

    let session_id = format!("dedup_{}", Local::now().format("%Y%m%d_%H%M%S"));
    let quarantine_stamp = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();

    for (idx, dupe) in pending.iter().enumerate() {
        control.wait_if_paused()?;
        emit_progress(
            tx,
            ProgressSnapshot {
                stage: PipelineStage::Deduplicating,
                processed: idx + 1,
                total: total.max(1),
                current_path: dupe.dupe_path.to_string_lossy().into_owned(),
                bytes_processed: result.duplicates_size_bytes,
                speed_mb_s: 0.0,
                moved: 0,
                dupes_found: total,
                broken_found: 0,
                live_stats: None,
                live_photos: None,
                live_videos: None,
            },
        );

        if settings.read_only_mode || settings.preview_mode {
            continue;
        }
        if settings.backup_before_duplicate_removal {
            let backup_root = if settings.backup_folder.trim().is_empty() {
                dupe.dupe_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("_BACKUP_DUPES")
            } else {
                PathBuf::from(settings.backup_folder.trim()).join("_BACKUP_DUPES")
            };
            if let Err(err) = copy_with_buffer(
                &dupe.dupe_path,
                &backup_root.join(&dupe.name),
                settings.io_buffer_size_kb,
            ) {
                result.errors_count += 1;
                result.error_files.push(format!("{}: {err}", dupe.dupe_path.display()));
                emit_log(
                    tx,
                    LogLevel::Error,
                    format!(
                        "Сбой резервной копии дубликата {} ({err}) — удаление отменено.",
                        dupe.dupe_path.display()
                    ),
                );
                continue;
            }
        }

        let quarantine_dir = if settings.backup_folder.trim().is_empty() {
            dupe.dupe_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("_Карантин_дубликатов")
                .join(&quarantine_stamp)
        } else {
            PathBuf::from(settings.backup_folder.trim())
                .join("_Карантин_дубликатов")
                .join(&quarantine_stamp)
        };

        match remove_duplicate_with_mode(
            &dupe.dupe_path,
            settings.duplicate_delete_mode,
            settings.use_recycle_bin,
            &quarantine_dir,
            settings.io_buffer_size_kb,
        ) {
            Ok(quarantined_dst) => {
                result.duplicates_removed += 1;
                result.space_saved_bytes = result.space_saved_bytes.saturating_add(dupe.size);
                if let Some(ref q_dst) = quarantined_dst {
                    result.quarantined_dupes += 1;
                    result.quarantined_bytes = result.quarantined_bytes.saturating_add(dupe.size);
                    let _ = append_journal_record(
                        &paths.log_dir,
                        &JournalRecord {
                            timestamp: Local::now().to_rfc3339(),
                            session_id: session_id.clone(),
                            op: "quarantine".to_owned(),
                            src: Some(dupe.dupe_path.to_string_lossy().into_owned()),
                            dst: Some(q_dst.to_string_lossy().into_owned()),
                        },
                    );
                }
                let _ = log_deleted_duplicate(
                    &paths.log_dir,
                    &dupe.dupe_path,
                    &dupe.keep_path,
                    dupe.size,
                    quarantined_dst.is_none() && settings.use_recycle_bin,
                );
            }
            Err(err) => {
                result.errors_count += 1;
                result
                    .error_files
                    .push(format!("{}: {err}", dupe.dupe_path.display()));
            }
        }
    }

    result.duration_seconds = started.elapsed().as_secs_f64();
    emit_log(
        tx,
        LogLevel::Success,
        format!(
            "Удалено 100% копий: {} из {} (сбережено {:.2} МБ)",
            result.duplicates_removed,
            total,
            result.space_saved_bytes as f64 / (1024.0 * 1024.0)
        ),
    );
    Ok(result)
}

/// Detects 100% byte-identical duplicates before archive rebuild and excludes them from staging,
/// queuing them into `result.pending_duplicates` for explicit `«Да, удалить копии»` confirmation.
/// Rule #1: never deletes duplicate files silently without user confirmation.
pub(super) fn dedup_items_inline(
    result: &mut SortResult,
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Result<(), SorterError> {
    control.wait_if_paused()?;
    let started = Instant::now();
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Deduplicating));
    emit_log(
        tx,
        LogLevel::Info,
        format!("Отсев 100% двойников ({})...", settings.hash_algorithm.label()),
    );

    let dedup_started = Instant::now();
    let groups = find_dupes_tracked(
        &result.scanned_files,
        settings,
        paths,
        control,
        tx,
        dedup_started,
    );
    let total_dupes: usize = groups.iter().map(|g| g.duplicates.len()).sum();
    if control.is_cancelled() {
        result.cancelled = true;
        return Ok(());
    }
    result.duplicates_found = total_dupes;
    result.duplicates_size_bytes = groups
        .iter()
        .flat_map(|g| g.duplicates.iter())
        .map(|d| d.size)
        .sum();
    result.pending_duplicates.clear();

    let mut excluded_dupes = HashSet::new();
    let mut processed = 0_usize;
    let mut processed_bytes = 0_u64;

    for group in &groups {
        for dupe in &group.duplicates {
            control.wait_if_paused()?;
            processed += 1;
            processed_bytes = processed_bytes.saturating_add(dupe.size);
            let elapsed = started.elapsed().as_secs_f64().max(0.01);
            emit_progress(
                tx,
                ProgressSnapshot {
                    stage: PipelineStage::Deduplicating,
                    processed,
                    total: total_dupes.max(1),
                    current_path: dupe.path.to_string_lossy().into_owned(),
                    bytes_processed: processed_bytes,
                    speed_mb_s: (processed_bytes as f64 / (1024.0 * 1024.0)) / elapsed,
                    moved: 0,
                    dupes_found: total_dupes,
                    broken_found: 0,
                    live_stats: None,
                    live_photos: None,
                    live_videos: None,
                },
            );

            result.pending_duplicates.push(ConfirmedDuplicate {
                keep_path: group.keep.path.clone(),
                dupe_path: dupe.path.clone(),
                size: dupe.size,
                name: dupe.name.clone(),
            });
            // Keep duplicates out of the newly rebuilt archive; user decides deletion explicitly!
            excluded_dupes.insert(dupe.path.clone());
        }
    }

    if total_dupes > 0 {
        emit_log(
            tx,
            LogLevel::Warning,
            format!(
                "Выявлено 100% дубликатов: {total_dupes} ({}). Оригиналы с самой ранней датой сохранены и попадут в новый архив; копии будут временно собраны в папку «Дубликаты» и автоматически удалены после полной проверки сортировки.",
                format_bytes(result.duplicates_size_bytes)
            ),
        );
    }

    if !excluded_dupes.is_empty() {
        result
            .scanned_files
            .retain(|f| !excluded_dupes.contains(&f.path));
        let (stats, bytes) = summarize_items(&result.scanned_files);
        result.category_stats = stats;
        result.total_files = result.scanned_files.len();
        result.total_size_bytes = bytes;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_duration_and_estimates_sort_time() {
        assert_eq!(format_duration_ru(45), "45 сек");
        assert_eq!(format_duration_ru(8100), "2 ч 15 мин");
        assert_eq!(format_duration_ru(3600), "1 ч");
        let secs = estimate_sort_seconds(180 * 1024 * 1024 * 10, 1000, true, true);
        assert!(secs >= 10);
    }
}
