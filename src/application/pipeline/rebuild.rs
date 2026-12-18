use super::dedup::dedup_items_inline;
use super::scan::{result_from_scanned, run_scan, verify_items_integrity};
use super::{PipelineControl, PipelineEvent, ProgressSnapshot, RuntimePaths, emit_log, emit_progress};
use crate::domain::categories::{
    CAMERA_SIDECAR_EXTS, TEMP_REBUILD_DIR_NAME, is_camera_sidecar_ext,
};
use crate::domain::categorizer::compute_target_path;
use crate::domain::entities::{
    AppSettings, ConflictStrategy, FileItem, LogLevel, PipelineStage, SortResult, format_bytes,
};
use crate::domain::error::SorterError;
use crate::infrastructure::fs_ops::{
    JournalRecord, JournalWriter, append_journal_record, apply_file_timestamps,
    copy_and_verify_blake3, is_file_locked, is_system_protected_path, move_file_safe,
    remove_empty_subdirectories, resolve_conflict, resolve_conflict_with_hint, shorten_target_path,
};
use crate::infrastructure::hardware::{PathHint, disk_space_info_for};
use crate::infrastructure::hasher::compute_blake3_hex;
use crate::infrastructure::report::{write_archive_chronicle_html, write_archive_report_txt};
use chrono::Local;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;
struct StagedFile {
    orig_src: PathBuf,
    staged_src: PathBuf,
    final_dst: PathBuf,
    date_taken: Option<chrono::DateTime<Local>>,
    sidecars: Vec<(PathBuf, PathBuf, PathBuf)>,
}

/// Transfers one verified batch of staging files into `dest_dir` and cleans verified originals (Rule #1).
/// Promotes each verified staging file into `final_dst` BEFORE deleting `orig_src` so an error never loses data.
#[allow(clippy::too_many_arguments)]
fn finalize_verified_batch(
    staged_items: &[StagedFile],
    staging_root: &Path,
    settings: &AppSettings,
    paths: &RuntimePaths,
    session_id: &str,
    created_dirs: &mut HashSet<PathBuf>,
    original_map: &mut Vec<(String, String)>,
    result: &mut SortResult,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Result<(), SorterError> {
    for item in staged_items {
        let same_path = item.orig_src == item.final_dst;

        // Phase A: promote verified staging files into clean `{dest_dir}` FIRST.
        // If `orig_src == final_dst` (in-place rebuild), overwrite atomically from verified staging.
        promote_staged_file(&item.staged_src, &item.final_dst, settings, same_path, created_dirs)?;
        if let Some(dt) = item.date_taken {
            let _ = apply_file_timestamps(&item.final_dst, dt);
        }
        for (sc_src, sc_staged, sc_final) in &item.sidecars {
            let sc_same = sc_src == sc_final;
            promote_staged_file(sc_staged, sc_final, settings, sc_same, created_dirs)?;
            if let Some(dt) = item.date_taken {
                let _ = apply_file_timestamps(sc_final, dt);
            }
        }
        result.files_moved += 1;

        // Phase B: in move mode, delete originals ONLY AFTER promotion to `final_dst` succeeded.
        if !settings.copy_instead_of_move {
            if !same_path
                && let Err(err) = std::fs::remove_file(&item.orig_src)
            {
                emit_log(
                    tx,
                    LogLevel::Warning,
                    format!(
                        "Не удалось убрать старый оригинал {}: {err}",
                        item.orig_src.display()
                    ),
                );
            }
            for (sc_src, _, sc_final) in &item.sidecars {
                if sc_src != sc_final {
                    let _ = std::fs::remove_file(sc_src);
                }
            }
            if let Err(err) = append_journal_record(
                &paths.log_dir,
                &JournalRecord {
                    timestamp: Local::now().to_rfc3339(),
                    session_id: session_id.to_owned(),
                    op: "move".to_owned(),
                    src: Some(item.orig_src.to_string_lossy().into_owned()),
                    dst: Some(item.final_dst.to_string_lossy().into_owned()),
                },
            ) {
                emit_log(tx, LogLevel::Warning, format!("Сбой записи журнала: {err}"));
            }
        } else if !same_path
            && let Err(err) = append_journal_record(
                &paths.log_dir,
                &JournalRecord {
                    timestamp: Local::now().to_rfc3339(),
                    session_id: session_id.to_owned(),
                    op: "copy".to_owned(),
                    src: Some(item.orig_src.to_string_lossy().into_owned()),
                    dst: Some(item.final_dst.to_string_lossy().into_owned()),
                },
            )
        {
            emit_log(tx, LogLevel::Warning, format!("Сбой записи журнала: {err}"));
        }

        if settings.save_original_locations {
            original_map.push((
                item.orig_src.to_string_lossy().into_owned(),
                item.final_dst.to_string_lossy().into_owned(),
            ));
        }
    }

    let _ = remove_empty_subdirectories(staging_root);
    if staging_root.is_dir() && std::fs::read_dir(staging_root).is_ok_and(|mut d| d.next().is_none())
    {
        let _ = std::fs::remove_dir(staging_root);
    }
    Ok(())
}

fn is_same_volume(a: &Path, b: &Path) -> bool {
    let ra = a.to_string_lossy();
    let rb = b.to_string_lossy();
    match (
        ra.strip_prefix(r"\\?\").unwrap_or(&ra).chars().next(),
        rb.strip_prefix(r"\\?\").unwrap_or(&rb).chars().next(),
    ) {
        (Some(ca), Some(cb)) if ra.contains(':') && rb.contains(':') => {
            ca.eq_ignore_ascii_case(&cb)
        }
        _ => true,
    }
}

fn promote_staged_file(
    staged_src: &Path,
    final_dst: &Path,
    settings: &AppSettings,
    allow_replace_same: bool,
    created_dirs: &mut HashSet<PathBuf>,
) -> Result<(), SorterError> {
    if let Some(parent) = final_dst.parent() {
        if !parent.exists() && created_dirs.insert(parent.to_path_buf()) {
            // tracked lazily
        }
        std::fs::create_dir_all(parent).map_err(|e| SorterError::io(parent, e))?;
    }
    let overwrite = allow_replace_same || matches!(settings.conflict_strategy, ConflictStrategy::Overwrite);
    if final_dst.exists() {
        if overwrite {
            std::fs::remove_file(final_dst).map_err(|e| SorterError::io(final_dst, e))?;
        } else {
            return Err(SorterError::FileExists(final_dst.to_path_buf()));
        }
    }
    if std::fs::rename(staged_src, final_dst).is_err() {
        move_file_safe(
            staged_src,
            final_dst,
            overwrite,
            settings.io_buffer_size_kb,
        )?;
    }
    Ok(())
}

struct StagingCleanupGuard<'a>(&'a Path, bool);

impl Drop for StagingCleanupGuard<'_> {
    fn drop(&mut self) {
        if self.1 && self.0.exists() {
            let _ = std::fs::remove_dir_all(self.0);
        }
    }
}

/// Executes Rule #1 full archive rebuild:
/// 100% recursive scan -> earliest-date original selection -> isolated `_НОВАЯ_СОРТИРОВКА_TMP`
/// Copy + BLAKE3 Verify (or automatic >=20% Batch Rebuild if space is tight) -> clean promotion & cleanup.
pub fn run_full_sort(
    source_dirs: &[PathBuf],
    dest_dir: &Path,
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
    cached_scan: Option<Vec<FileItem>>,
) -> Result<SortResult, SorterError> {
    if is_system_protected_path(dest_dir) {
        return Err(SorterError::UnsafeDestination(dest_dir.to_path_buf()));
    }

    let started = Instant::now();
    let mut result = match cached_scan {
        Some(items) if !items.is_empty() => {
            emit_log(
                tx,
                LogLevel::Info,
                format!("Использован готовый анализ ({} файлов).", items.len()),
            );
            result_from_scanned(items)
        }
        _ => run_scan(source_dirs, settings, paths, control, tx)?,
    };
    if control.is_cancelled() {
        return Ok(SortResult {
            cancelled: true,
            ..Default::default()
        });
    }

    // Step 2 (always executed during both careful and fast sort): verify integrity & isolate broken files
    let _ = verify_items_integrity(&mut result.scanned_files, settings, control, tx);
    if control.is_cancelled() {
        return Ok(SortResult {
            cancelled: true,
            ..Default::default()
        });
    }

    let mut staged_dupes_in_folder: Vec<(PathBuf, u64)> = Vec::new();
    let dupes_dir = dest_dir.join("Дубликаты");

    // Step 3 (always executed during both careful and fast sort): find 100% duplicates
    if settings.remove_duplicates {
        dedup_items_inline(&mut result, settings, paths, control, tx)?;
    } else {
        // Still run the duplicate search pass so all 4 conveyor stages execute, without removing files
        let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Deduplicating));
        let dedup_res = super::dedup::run_find_duplicates(
            source_dirs,
            settings,
            paths,
            control,
            tx,
            Some(result.scanned_files.clone()),
        )?;
        if dedup_res.cancelled {
            return Ok(SortResult {
                cancelled: true,
                ..Default::default()
            });
        }
        result.duplicates_found = dedup_res.duplicates_found;
        result.duplicates_size_bytes = dedup_res.duplicates_size_bytes;
        result.pending_duplicates = dedup_res.pending_duplicates;
    }

    if settings.remove_duplicates {

        // Point 4: stage duplicates flat into `{dest_dir}\Дубликаты` during sorting,
        // and delete them ONLY at the very end after 100% verified completion.
        if !settings.preview_mode
            && !settings.read_only_mode
            && !settings.copy_instead_of_move
            && !result.pending_duplicates.is_empty()
        {
            let total_dupes_stage = result.pending_duplicates.len();
            emit_log(
                tx,
                LogLevel::Info,
                format!(
                    "Перенос {total_dupes_stage} дубликатов во временную папку «Дубликаты»..."
                ),
            );
            let stage_started = Instant::now();
            let mut moved_bytes = 0_u64;
            let mut dupe_reserved: HashSet<PathBuf> = HashSet::new();
            for (idx, dupe) in result.pending_duplicates.iter().enumerate() {
                if control.is_cancelled() {
                    result.cancelled = true;
                    return Ok(result);
                }
                control.wait_if_paused()?;
                if !dupe.dupe_path.exists() {
                    continue;
                }
                let desired = dupes_dir.join(&dupe.name);
                if let Ok(Some(target)) = resolve_conflict(
                    &desired,
                    crate::domain::entities::ConflictStrategy::Suffix,
                    &mut dupe_reserved,
                ) {
                    let move_res = if settings.fast_direct_move {
                        if let Some(parent) = target.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        std::fs::rename(&dupe.dupe_path, &target).or_else(|_| {
                            move_file_safe(&dupe.dupe_path, &target, false, settings.io_buffer_size_kb)
                        })
                    } else {
                        move_file_safe(&dupe.dupe_path, &target, false, settings.io_buffer_size_kb)
                    };
                    match move_res {
                        Ok(()) => {
                            staged_dupes_in_folder.push((target, dupe.size));
                            moved_bytes = moved_bytes.saturating_add(dupe.size);
                        }
                        Err(err) => emit_log(
                            tx,
                            LogLevel::Warning,
                            format!(
                                "Не удалось перенести дубликат в «Дубликаты» {}: {err}",
                                dupe.name
                            ),
                        ),
                    }
                }
                if (idx + 1).is_multiple_of(25) || idx + 1 == total_dupes_stage {
                    let elapsed = stage_started.elapsed().as_secs_f64().max(0.01);
                    emit_progress(
                        tx,
                        ProgressSnapshot {
                            stage: PipelineStage::Deduplicating,
                            processed: idx + 1,
                            total: total_dupes_stage.max(1),
                            current_path: dupe.dupe_path.to_string_lossy().into_owned(),
                            bytes_processed: moved_bytes,
                            speed_mb_s: (moved_bytes as f64 / (1024.0 * 1024.0)) / elapsed,
                            moved: 0,
                            dupes_found: total_dupes_stage,
                            broken_found: 0,
                            live_stats: None,
                            live_photos: None,
                            live_videos: None,
                        },
                    );
                }
            }
            if !staged_dupes_in_folder.is_empty() {
                emit_log(
                    tx,
                    LogLevel::Info,
                    format!(
                        "Дубликаты временно собраны в папку «Дубликаты» ({} файлов) до полной проверки сортировки.",
                        staged_dupes_in_folder.len()
                    ),
                );
            }
        }
    }

    // Point 4: support disks up to 90% full (10% free) by keeping safety reserve <= 5% (capped at 2 GB)
    let mut batch_mode = false;
    let mut reserve_bytes = settings.min_free_space_mb.saturating_mul(1024 * 1024);
    let mut batch_budget = u64::MAX;

    let all_same_volume = !source_dirs.is_empty()
        && source_dirs.iter().all(|src| is_same_volume(src, dest_dir));

    if !settings.preview_mode
        && !settings.read_only_mode
        && !(settings.fast_direct_move && !settings.copy_instead_of_move && all_same_volume)
    {
        let required_bytes = (result.total_size_bytes as f64 * 1.1) as u64
            + settings.min_free_space_mb.saturating_mul(1024 * 1024);
        if let Some((total_disk, avail)) =
            disk_space_info_for(&PathHint(dest_dir.to_string_lossy().into_owned()))
        {
            let reserve_5pct = if settings.min_free_space_mb > 0 {
                (total_disk / 20).min(2 * 1024 * 1024 * 1024)
            } else {
                0
            };
            reserve_bytes = reserve_bytes.max(reserve_5pct);

            if avail >= required_bytes
                && avail.saturating_sub(result.total_size_bytes) >= reserve_5pct
            {
                emit_log(
                    tx,
                    LogLevel::Info,
                    format!(
                        "✓ Свободного места достаточно (доступно {}, требуется {}). Включён режим полной безопасной пересборки.",
                        format_bytes(avail),
                        format_bytes(required_bytes),
                    ),
                );
            } else if settings.copy_instead_of_move {
                return Err(SorterError::InsufficientSpace {
                    required_mb: required_bytes as f64 / (1024.0 * 1024.0),
                    available_mb: avail as f64 / (1024.0 * 1024.0),
                });
            } else {
                let usable = avail.saturating_sub(reserve_bytes);
                if usable < 16 * 1024 * 1024 && result.total_size_bytes > usable {
                    return Err(SorterError::InsufficientSpace {
                        required_mb: reserve_bytes as f64 / (1024.0 * 1024.0),
                        available_mb: avail as f64 / (1024.0 * 1024.0),
                    });
                }
                batch_mode = true;
                result.batch_mode_used = true;
                batch_budget = usable.max(32 * 1024 * 1024);
                emit_log(
                    tx,
                    LogLevel::Warning,
                    format!(
                        "⚠ Места мало (свободно {}, резерв: {}). Включён пакетный режим пересборки для заполненного диска.",
                        format_bytes(avail),
                        format_bytes(reserve_bytes),
                    ),
                );
            }
        }
    }

    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Sorting));
    if settings.copy_instead_of_move {
        emit_log(
            tx,
            LogLevel::Info,
            "Включён режим «Безопасное копирование»: исходные файлы останутся нетронутыми.",
        );
    }

    let session_id = format!("sess_{}", Local::now().format("%Y%m%d_%H%M%S"));
    result.session_id = Some(session_id.clone());
    result.destination_path = Some(dest_dir.to_path_buf());

    let staging_root = dest_dir.join(TEMP_REBUILD_DIR_NAME);
    if staging_root.exists() {
        let _ = std::fs::remove_dir_all(&staging_root);
    }
    let mut staging_guard = StagingCleanupGuard(&staging_root, true);

    // Track hashes inside `📅 Проверить дату` so Rule #5 duplicates are NEVER added there.
    // Count sizes first so unique-size undated files skip full-file BLAKE3 reads.
    let mut undated_size_counts: HashMap<u64, usize> = HashMap::new();
    for f in &result.scanned_files {
        if f.category.is_media() && f.date_taken.is_none() {
            *undated_size_counts.entry(f.size).or_insert(0) += 1;
        }
    }
    let mut existing_undated_files: Vec<(PathBuf, u64)> = Vec::new();
    let check_date_dir = dest_dir.join("📅 Проверить дату");
    if check_date_dir.is_dir()
        && let Ok(rd) = std::fs::read_dir(&check_date_dir)
    {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file()
                && let Ok(m) = entry.metadata()
            {
                let len = m.len();
                *undated_size_counts.entry(len).or_insert(0) += 1;
                existing_undated_files.push((p, len));
            }
        }
    }
    let mut undated_hashes: HashSet<(u64, String)> = HashSet::new();
    for (p, len) in existing_undated_files {
        if undated_size_counts.get(&len).copied().unwrap_or(0) > 1
            && let Some(h) = compute_blake3_hex(&p, settings.io_buffer_size_kb)
        {
            undated_hashes.insert((len, h));
        }
    }

    // Identify standalone camera sidecars (.moi, .thm, .ctg, .xmp) whose main media file is in the scan
    let media_stems: HashSet<(PathBuf, String)> = result
        .scanned_files
        .iter()
        .filter(|f| f.category.is_media() && !is_camera_sidecar_ext(&f.extension))
        .filter_map(|f| {
            let parent = f.path.parent()?.to_path_buf();
            let stem = f.path.file_stem()?.to_str()?.to_ascii_lowercase();
            Some((parent, stem))
        })
        .collect();

    let scan_items = std::mem::take(&mut result.scanned_files);
    let total = scan_items.len();
    let mut reserved = HashSet::<PathBuf>::new();
    let mut suffix_hints = HashMap::<(PathBuf, String, String), usize>::new();
    let mut created_dirs = HashSet::<PathBuf>::new();
    let mut original_map = Vec::<(String, String)>::new();
    let mut staged_batch: Vec<StagedFile> = Vec::new();
    let mut current_batch_bytes = 0_u64;
    let mut moved_bytes = 0_u64;
    let mut broken_moved = 0_usize;
    let mut aborted_on_error = false;
    let sort_started = Instant::now();
    let mut win_started = Instant::now();
    let mut win_bytes = 0_u64;
    let mut live_speed_mb_s = 0.0_f64;
    let mut last_progress_emit = Instant::now();
    let mut journal_writer = JournalWriter::open(&paths.log_dir).ok();

    for (idx, item) in scan_items.iter().enumerate() {
        control.wait_if_paused()?;
        moved_bytes = moved_bytes.saturating_add(item.size);
        win_bytes = win_bytes.saturating_add(item.size);
        let win_dt = win_started.elapsed().as_secs_f64();
        if win_dt >= 1.0 {
            live_speed_mb_s = (win_bytes as f64 / (1024.0 * 1024.0)) / win_dt.max(0.01);
            win_started = Instant::now();
            win_bytes = 0;
        } else if live_speed_mb_s <= 0.01 {
            let elapsed = sort_started.elapsed().as_secs_f64().max(0.01);
            live_speed_mb_s = (moved_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
        }
        if idx == 0
            || idx + 1 == total
            || idx % 32 == 0
            || last_progress_emit.elapsed().as_millis() >= 30
        {
            last_progress_emit = Instant::now();
            emit_progress(
                tx,
                ProgressSnapshot {
                    stage: PipelineStage::Sorting,
                    processed: idx + 1,
                    total: total.max(1),
                    current_path: item.path.to_string_lossy().into_owned(),
                    bytes_processed: moved_bytes,
                    speed_mb_s: live_speed_mb_s,
                    moved: result.files_moved + staged_batch.len(),
                    dupes_found: result.duplicates_found,
                    broken_found: broken_moved,
                    live_stats: None,
                    live_photos: None,
                    live_videos: None,
                },
            );
        }

        if item.path.starts_with(&staging_root) {
            continue;
        }

        if is_camera_sidecar_ext(&item.extension)
            && let (Some(parent), Some(stem)) = (
                item.path.parent(),
                item.path.file_stem().and_then(|s| s.to_str()),
            )
            && media_stems.contains(&(parent.to_path_buf(), stem.to_ascii_lowercase()))
        {
            continue;
        }

        if settings.skip_locked_files
            && !settings.preview_mode
            && !settings.read_only_mode
            && is_file_locked(&item.path)
        {
            result.files_skipped += 1;
            emit_log(
                tx,
                LogLevel::Warning,
                format!("Пропущен занятый файл: {}", item.path.display()),
            );
            continue;
        }

        let is_broken = item.error.is_some();
        let is_undated_media = !is_broken && item.category.is_media() && item.date_taken.is_none();
        if is_undated_media
            && !settings.preview_mode
            && !settings.read_only_mode
            && undated_size_counts.get(&item.size).copied().unwrap_or(0) > 1
            && let Some(h) = compute_blake3_hex(&item.path, settings.io_buffer_size_kb.max(1024))
            && !undated_hashes.insert((item.size, h))
        {
            result.files_skipped += 1;
            result.duplicates_found += 1;
            emit_log(
                tx,
                LogLevel::Info,
                format!("Дубликат в «📅 Проверить дату» пропущен: {}", item.name),
            );
            continue;
        }

        let desired = compute_target_path(item, dest_dir, settings);
        let desired = if settings.auto_shorten_long_paths {
            shorten_target_path(&desired, settings.max_path_length)
        } else {
            desired
        };

        let final_target = if item.path == desired && !reserved.contains(&desired) {
            reserved.insert(desired.clone());
            Some(desired.clone())
        } else {
            resolve_conflict_with_hint(
                &desired,
                settings.conflict_strategy,
                &mut reserved,
                &mut suffix_hints,
            )?
        };

        let Some(target) = final_target else {
            result.files_skipped += 1;
            continue;
        };

        if is_broken {
            broken_moved += 1;
        } else if is_undated_media {
            result.undated_files += 1;
        }

        if settings.preview_mode || settings.read_only_mode {
            result.files_moved += 1;
            continue;
        }

        if settings.backup_before_processing && !settings.copy_instead_of_move {
            let backup_root = if settings.backup_folder.trim().is_empty() {
                dest_dir.join("_BACKUP")
            } else {
                PathBuf::from(settings.backup_folder.trim())
            };
            let backup_rel = source_dirs
                .iter()
                .find_map(|src| item.path.strip_prefix(src).ok())
                .unwrap_or_else(|| Path::new(&item.name));
            if let Err(err) = copy_and_verify_blake3(
                &item.path,
                &backup_root.join(backup_rel),
                settings.io_buffer_size_kb,
            ) {
                emit_log(
                    tx,
                    LogLevel::Warning,
                    format!("Сбой резервной копии {}: {err}", item.name),
                );
            }
        }

        if batch_mode
            && !staged_batch.is_empty()
            && current_batch_bytes.saturating_add(item.size) > batch_budget
        {
            finalize_verified_batch(
                &staged_batch,
                &staging_root,
                settings,
                paths,
                &session_id,
                &mut created_dirs,
                &mut original_map,
                &mut result,
                tx,
            )?;
            staged_batch.clear();
            current_batch_bytes = 0;

            if let Some((_, avail_now)) =
                disk_space_info_for(&PathHint(dest_dir.to_string_lossy().into_owned()))
            {
                let usable = avail_now.saturating_sub(reserve_bytes);
                if usable < item.size {
                    emit_log(
                        tx,
                        LogLevel::Error,
                        "Недостаточно свободного места на диске для следующей партии (резерв 5%). Работа остановлена без потери оригиналов.",
                    );
                    aborted_on_error = true;
                    break;
                }
                batch_budget = usable;
            }
        }

        let rel_target = target.strip_prefix(dest_dir).map_err(|_| {
            SorterError::InvalidPath(format!(
                "целевой путь {} выходит за пределы архива {}",
                target.display(),
                dest_dir.display()
            ))
        })?;
        let staging_target = staging_root.join(rel_target);

        // Fast direct move mode ("СМЕЛЫЙ · БЫСТРЫЙ"): instant same-volume rename without rewriting GBs
        if settings.fast_direct_move
            && !settings.copy_instead_of_move
            && is_same_volume(&item.path, &target)
        {
            let same_path = item.path == target;
            let overwrite = matches!(settings.conflict_strategy, ConflictStrategy::Overwrite);
            let move_res = if same_path {
                Ok(())
            } else {
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                    created_dirs.insert(parent.to_path_buf());
                }
                std::fs::rename(&item.path, &target).or_else(|_| {
                    move_file_safe(&item.path, &target, overwrite, settings.io_buffer_size_kb)
                })
            };
            match move_res {
                Ok(()) => {
                    if let Some(dt) = item.date_taken {
                        let _ = apply_file_timestamps(&target, dt);
                    }
                    if item.category.is_media() {
                        move_camera_sidecars_direct(
                            &item.path,
                            &target,
                            overwrite,
                            settings.io_buffer_size_kb,
                            item.date_taken,
                            tx,
                        );
                    }
                    result.files_moved += 1;
                    result.verified_files += 1;
                    if !same_path {
                        let rec = JournalRecord {
                            timestamp: Local::now().to_rfc3339(),
                            session_id: session_id.clone(),
                            op: "move".to_owned(),
                            src: Some(item.path.to_string_lossy().into_owned()),
                            dst: Some(target.to_string_lossy().into_owned()),
                        };
                        if let Some(jw) = journal_writer.as_mut() {
                            let _ = jw.write_record(&rec);
                        } else {
                            let _ = append_journal_record(&paths.log_dir, &rec);
                        }
                        if settings.save_original_locations {
                            original_map.push((
                                item.path.to_string_lossy().into_owned(),
                                target.to_string_lossy().into_owned(),
                            ));
                        }
                    }
                }
                Err(err) => {
                    result.errors_count += 1;
                    result
                        .error_files
                        .push(format!("{}: {err}", item.path.display()));
                    emit_log(
                        tx,
                        LogLevel::Error,
                        format!("Сбой быстрого переноса {}: {err}", item.path.display()),
                    );
                }
            }
            continue;
        }

        match copy_and_verify_blake3(&item.path, &staging_target, settings.io_buffer_size_kb) {
            Ok(_) => {
                result.verified_files += 1;
                current_batch_bytes = current_batch_bytes.saturating_add(item.size);
                let sidecars = if item.category.is_media() {
                    stage_verified_camera_sidecars(
                        &item.path,
                        &staging_target,
                        &target,
                        settings.io_buffer_size_kb,
                        tx,
                    )
                } else {
                    Vec::new()
                };
                staged_batch.push(StagedFile {
                    orig_src: item.path.clone(),
                    staged_src: staging_target,
                    final_dst: target,
                    date_taken: item.date_taken,
                    sidecars,
                });
            }
            Err(err) => {
                result.errors_count += 1;
                result
                    .error_files
                    .push(format!("{}: {err}", item.path.display()));
                emit_log(
                    tx,
                    LogLevel::Error,
                    format!("Сбой копирования/проверки BLAKE3 {}: {err}", item.path.display()),
                );
                if settings.rollback_on_error || matches!(err, SorterError::Io { .. }) {
                    aborted_on_error = true;
                    result.rolled_back = true;
                    emit_log(
                        tx,
                        LogLevel::Warning,
                        "Обнаружен сбой проверки/записи: незавершённый сборочный контур отменён, оригиналы полностью сохранены.",
                    );
                    break;
                }
            }
        }
    }
    if let Some(jw) = journal_writer.as_mut() {
        let _ = jw.flush();
    }
    result.scanned_files = scan_items;

    let all_same_volume = !source_dirs.is_empty()
        && source_dirs.iter().all(|src| is_same_volume(src, dest_dir));

    if !settings.preview_mode
        && !settings.read_only_mode
        && !(settings.fast_direct_move && !settings.copy_instead_of_move && all_same_volume)
    {
        if aborted_on_error || control.is_cancelled() {
            if staging_root.exists() {
                let _ = std::fs::remove_dir_all(&staging_root);
            }
            result.rolled_back = true;
        } else if !staged_batch.is_empty() {
            finalize_verified_batch(
                &staged_batch,
                &staging_root,
                settings,
                paths,
                &session_id,
                &mut created_dirs,
                &mut original_map,
                &mut result,
                tx,
            )?;
        }
    }
    staging_guard.1 = false;

    if broken_moved > 0 {
        emit_log(
            tx,
            LogLevel::Warning,
            format!(
                "Битые/пустые файлы изолированы в папку «{}»: {} шт.",
                crate::domain::categories::BROKEN_FILES_DIR_NAME,
                broken_moved
            ),
        );
    }

    result.folders_created = created_dirs.len();

    if settings.save_original_locations
        && !settings.preview_mode
        && !settings.read_only_mode
        && !result.rolled_back
        && !original_map.is_empty()
        && let Err(err) = write_original_locations(dest_dir, settings, &original_map)
    {
        emit_log(tx, LogLevel::Warning, format!("Сбой сохранения карты путей: {err}"));
    }

    // Point 4: safely delete staged duplicates ONLY after 100% verified sorting with 0 errors
    if !staged_dupes_in_folder.is_empty()
        && !settings.preview_mode
        && !settings.read_only_mode
        && !result.rolled_back
        && !aborted_on_error
        && !control.is_cancelled()
        && result.errors_count == 0
    {
        for (dupe_path, dupe_size) in &staged_dupes_in_folder {
            if dupe_path.exists() && std::fs::remove_file(dupe_path).is_ok() {
                result.duplicates_removed += 1;
                result.space_saved_bytes = result.space_saved_bytes.saturating_add(*dupe_size);
            }
        }
        result.pending_duplicates.clear();
        if dupes_dir.is_dir()
            && std::fs::read_dir(&dupes_dir).is_ok_and(|mut d| d.next().is_none())
        {
            let _ = std::fs::remove_dir(&dupes_dir);
        }
        if result.duplicates_removed > 0 {
            emit_log(
                tx,
                LogLevel::Success,
                format!(
                    "Папка «Дубликаты» безопасно очищена после проверки сортировки: удалено {} копий (освобождено {}).",
                    result.duplicates_removed,
                    format_bytes(result.space_saved_bytes)
                ),
            );
        }
    }

    if settings.remove_empty_dirs
        && !settings.copy_instead_of_move
        && !settings.preview_mode
        && !settings.read_only_mode
        && !result.rolled_back
    {
        let mut cleaned = 0_usize;
        for src in source_dirs {
            if src.is_dir() {
                cleaned += remove_empty_subdirectories(src);
                // If src is a user folder (not a drive root, not dest_dir) and is now completely empty, remove it too
                if src.as_path() != dest_dir
                    && src.parent().is_some()
                    && !is_system_protected_path(src)
                    && result.errors_count == 0
                    && std::fs::read_dir(src).is_ok_and(|mut d| d.next().is_none())
                    && std::fs::remove_dir(src).is_ok()
                {
                    cleaned += 1;
                }
            }
        }
        if dest_dir.is_dir() {
            cleaned += remove_empty_subdirectories(dest_dir);
        }
        result.old_sources_cleaned = cleaned;
        if cleaned > 0 {
            emit_log(
                tx,
                LogLevel::Info,
                format!("Очищено старых пустых подпапок: {cleaned}"),
            );
        }
    }

    result.duration_seconds = started.elapsed().as_secs_f64().max(0.001);
    result.average_speed_mb_per_sec =
        (result.total_size_bytes as f64 / (1024.0 * 1024.0)) / result.duration_seconds;

    if !settings.preview_mode
        && !settings.read_only_mode
        && !result.rolled_back
    {
        if let Ok(chronicle) = write_archive_chronicle_html(dest_dir, &result) {
            emit_log(
                tx,
                LogLevel::Info,
                format!("Создана «Летопись архива»: {}", chronicle.display()),
            );
        }
        if let Ok(txt_report) = write_archive_report_txt(dest_dir, &result) {
            emit_log(
                tx,
                LogLevel::Info,
                format!("Сохранён текстовый отчёт: {}", txt_report.display()),
            );
        }
    }

    emit_log(
        tx,
        LogLevel::Success,
        format!(
            "✓ Работа завершена. Все файлы разобраны. Обработано: {}, проверено BLAKE3: {}, без даты: {}, найдено дубликатов: {} (удалено: {}), пропущено: {}, сбоев: {} ({:.2} с)",
            result.files_moved,
            result.verified_files,
            result.undated_files,
            result.duplicates_found,
            result.duplicates_removed,
            result.files_skipped,
            result.errors_count,
            result.duration_seconds
        ),
    );
    Ok(result)
}

/// Finds camera sidecar files (`CAMERA_SIDECAR_EXTS`) in `O(1)` via direct path probes
/// instead of scanning the entire parent directory on every media file.
fn find_matching_camera_sidecars(src_media: &Path) -> Vec<(PathBuf, String)> {
    let Some(src_parent) = src_media.parent() else {
        return Vec::new();
    };
    let Some(src_stem) = src_media.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for ext in CAMERA_SIDECAR_EXTS {
        let lower = src_parent.join(format!("{src_stem}.{ext}"));
        if lower.is_file() {
            found.push((lower, (*ext).to_owned()));
            continue;
        }
        #[cfg(not(windows))]
        {
            let upper_ext = ext.to_ascii_uppercase();
            let upper = src_parent.join(format!("{src_stem}.{upper_ext}"));
            if upper.is_file() {
                found.push((upper, upper_ext));
            }
        }
    }
    found
}

fn move_camera_sidecars_direct(
    src_media: &Path,
    final_dst_media: &Path,
    overwrite: bool,
    buffer_kb: usize,
    date_taken: Option<chrono::DateTime<Local>>,
    tx: &mpsc::Sender<PipelineEvent>,
) {
    let Some(final_parent) = final_dst_media.parent() else {
        return;
    };
    let Some(dst_stem) = final_dst_media.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    for (p, ext) in find_matching_camera_sidecars(src_media) {
        let final_sc = final_parent.join(format!("{dst_stem}.{ext}"));
        if p == final_sc {
            continue;
        }
        let res = std::fs::rename(&p, &final_sc)
            .or_else(|_| move_file_safe(&p, &final_sc, overwrite, buffer_kb).map_err(std::io::Error::other));
        match res {
            Ok(()) => {
                if let Some(dt) = date_taken {
                    let _ = apply_file_timestamps(&final_sc, dt);
                }
            }
            Err(err) => emit_log(
                tx,
                LogLevel::Warning,
                format!("Сбой переноса сайдкара {}: {err}", p.display()),
            ),
        }
    }
}

fn stage_verified_camera_sidecars(
    src_media: &Path,
    staging_dst_media: &Path,
    final_dst_media: &Path,
    buffer_kb: usize,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Vec<(PathBuf, PathBuf, PathBuf)> {
    let mut out = Vec::new();
    let Some(staging_parent) = staging_dst_media.parent() else {
        return out;
    };
    let Some(final_parent) = final_dst_media.parent() else {
        return out;
    };
    let Some(dst_stem) = final_dst_media.file_stem().and_then(|s| s.to_str()) else {
        return out;
    };
    for (p, ext) in find_matching_camera_sidecars(src_media) {
        let staged_sc = staging_parent.join(format!("{dst_stem}.{ext}"));
        let final_sc = final_parent.join(format!("{dst_stem}.{ext}"));
        match copy_and_verify_blake3(&p, &staged_sc, buffer_kb) {
            Ok(_) => out.push((p, staged_sc, final_sc)),
            Err(err) => emit_log(
                tx,
                LogLevel::Warning,
                format!("Сбой проверки сайдкара {}: {err}", p.display()),
            ),
        }
    }
    out
}

fn write_original_locations(
    dest_dir: &Path,
    settings: &AppSettings,
    pairs: &[(String, String)],
) -> Result<(), SorterError> {
    std::fs::create_dir_all(dest_dir).map_err(|e| SorterError::io(dest_dir, e))?;
    match settings.original_location_format {
        crate::domain::entities::OriginalLocationFormat::JSON => {
            let path = dest_dir.join("_original_locations.json");
            let json = serde_json::to_string_pretty(pairs)?;
            std::fs::write(&path, json).map_err(|e| SorterError::io(&path, e))?;
        }
        crate::domain::entities::OriginalLocationFormat::CSV => {
            let path = dest_dir.join("_original_locations.csv");
            let mut out = String::from("source,destination\n");
            for (src, dst) in pairs {
                out.push_str(&format!(
                    "\"{}\",\"{}\"\n",
                    src.replace('"', "\"\""),
                    dst.replace('"', "\"\"")
                ));
            }
            std::fs::write(&path, out).map_err(|e| SorterError::io(&path, e))?;
        }
    }
    Ok(())
}
