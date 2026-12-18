use super::{PipelineControl, PipelineEvent, ProgressSnapshot, emit_log, emit_progress};
use crate::domain::categories::{SKIP_DIRS, SKIP_FILES};
use crate::domain::categorizer::{Categorizer, compile_ignore_globs};
use crate::domain::entities::{
    AppSettings, CategoryId, CategoryStatsMap, FileItem, LogLevel, PipelineStage, RuntimePaths,
    SortResult,
};
use crate::domain::error::SorterError;
use crate::infrastructure::cache::{CachedFileEntry, ScanCache};
use crate::infrastructure::detector::detect_mime;
use crate::infrastructure::inspector::detect_broken_file_reason;
use crate::infrastructure::metadata::{read_media_date, resolve_presumed_date};
use chrono::{DateTime, Local};
use jwalk::WalkDir;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
pub fn run_scan(
    source_dirs: &[PathBuf],
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
) -> Result<SortResult, SorterError> {
    let valid_roots: Vec<PathBuf> = source_dirs
        .iter()
        .filter(|p| p.is_dir())
        .cloned()
        .collect();
    if valid_roots.is_empty() {
        let missing = source_dirs
            .first()
            .cloned()
            .unwrap_or_else(|| PathBuf::from("."));
        return Err(SorterError::PathNotFound(missing));
    }

    let started = Instant::now();
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Scanning));
    for root in &valid_roots {
        emit_log(tx, LogLevel::Info, format!("Начата опись склада: {}", root.display()));
    }

    let excluded: HashSet<String> = settings
        .excluded_extensions
        .split_whitespace()
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let max_bytes = if settings.max_file_size_mb > 0 {
        Some(settings.max_file_size_mb.saturating_mul(1024 * 1024))
    } else {
        None
    };

    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut raw_paths: Vec<RawScannedFile> = Vec::new();
    let skip_sys = settings.skip_system_files;

    let ignore_globs = compile_ignore_globs(&settings.ignore_glob_patterns)
        .ok()
        .flatten();
    for source_dir in &valid_roots {
        let mut walker = WalkDir::new(source_dir)
            .skip_hidden(false)
            .follow_links(false)
            .process_read_dir(move |_depth, _path, _state, children| {
                for entry in children.iter_mut().flatten() {
                    if entry.file_type.is_dir() {
                        let lower = entry.file_name.to_string_lossy().to_ascii_lowercase();
                        if SKIP_DIRS.contains(&lower.as_str())
                            || (skip_sys && lower.starts_with('.'))
                        {
                            entry.read_children_path = None;
                        }
                    }
                }
            });
        if settings.max_scan_depth > 0 {
            walker = walker.max_depth(settings.max_scan_depth);
        }

        for entry in walker.into_iter().flatten() {
            control.wait_if_paused()?;
            let path = entry.path();
            if entry.file_type().is_dir() {
                continue;
            }
            if is_skipped_path(source_dir, &path, settings.skip_system_files) {
                continue;
            }
            // Check excluded extensions BEFORE calling metadata()
            let ext = Categorizer::extract_extension(
                path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            );
            if !ext.is_empty() && excluded.contains(&ext) {
                continue;
            }
            if let Some(ref gs) = ignore_globs {
                let rel = path.strip_prefix(source_dir).unwrap_or(&path);
                let rel_norm = rel.to_string_lossy().replace('\\', "/");
                let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if gs.is_match(&rel_norm) || gs.is_match(fname) {
                    continue;
                }
            }
            if !seen_paths.insert(path.clone()) {
                continue;
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    emit_log(
                        tx,
                        LogLevel::Warning,
                        format!("Не удалось прочитать метаданные {}: {err}", path.display()),
                    );
                    continue;
                }
            };
            let size = meta.len();
            if let Some(limit) = max_bytes
                && size > limit
            {
                continue;
            }
            let modified_sys = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let created_sys = meta.created().unwrap_or(modified_sys);
            let mtime_secs = modified_sys
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            raw_paths.push(RawScannedFile {
                source_root: source_dir.clone(),
                path,
                size,
                modified: DateTime::<Local>::from(modified_sys),
                created: DateTime::<Local>::from(created_sys),
                mtime_secs,
            });
        }
    }

    let total = raw_paths.len();
    let categorizer = Categorizer::with_globs(
        &settings.custom_extension_rules,
        &settings.custom_glob_rules,
    );
    let cache_key_root = &valid_roots[0];
    let mut cache = if settings.enable_cache {
        ScanCache::open_for_folder(&paths.cache_dir, cache_key_root).ok()
    } else {
        None
    };

    let mut cached_items = Vec::with_capacity(total);
    let mut uncached = Vec::new();
    let mut live_stats: CategoryStatsMap = BTreeMap::new();
    let mut live_photos = (0_usize, 0_u64);
    let mut live_videos = (0_usize, 0_u64);
    let mut processed_bytes = 0_u64;

    for raw in raw_paths {
        if control.is_cancelled() {
            return Ok(SortResult {
                cancelled: true,
                ..Default::default()
            });
        }
        control.wait_if_paused()?;

        if let Some(c) = cache.as_ref()
            && let Ok(Some(hit)) = c.get(&raw.path, raw.mtime_secs, raw.size)
        {
            processed_bytes = processed_bytes.saturating_add(raw.size);
            let entry = live_stats.entry(hit.category).or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.saturating_add(raw.size);
            if hit.category == CategoryId::PhotoVideo {
                if hit.subcategory == "Видео" {
                    live_videos.0 += 1;
                    live_videos.1 = live_videos.1.saturating_add(raw.size);
                } else {
                    live_photos.0 += 1;
                    live_photos.1 = live_photos.1.saturating_add(raw.size);
                }
            }
            let current_path = raw.path.to_string_lossy().into_owned();
            cached_items.push(build_file_item(raw, hit.category, hit.subcategory, hit.date_taken));
            let done_now = cached_items.len();
            if done_now % 150 == 0 || done_now == total {
                let elapsed = started.elapsed().as_secs_f64().max(0.01);
                emit_progress(
                    tx,
                    ProgressSnapshot {
                        stage: PipelineStage::Scanning,
                        processed: done_now,
                        total: total.max(1),
                        current_path,
                        bytes_processed: processed_bytes,
                        speed_mb_s: (processed_bytes as f64 / (1024.0 * 1024.0)) / elapsed,
                        moved: 0,
                        dupes_found: 0,
                        broken_found: 0,
                        live_stats: Some(live_stats.clone()),
                        live_photos: Some(live_photos),
                        live_videos: Some(live_videos),
                    },
                );
            }
            continue;
        }
        uncached.push(raw);
    }

    if !uncached.is_empty() && cached_items.is_empty() {
        emit_progress(
            tx,
            ProgressSnapshot {
                stage: PipelineStage::Scanning,
                processed: 0,
                total: total.max(1),
                current_path: uncached[0].path.to_string_lossy().into_owned(),
                bytes_processed: 0,
                speed_mb_s: 0.0,
                moved: 0,
                dupes_found: 0,
                broken_found: 0,
                live_stats: Some(live_stats.clone()),
                live_photos: Some(live_photos),
                live_videos: Some(live_videos),
            },
        );
    }

    let par_done = AtomicUsize::new(cached_items.len());
    let par_bytes = AtomicU64::new(processed_bytes);
    let live_acc = Mutex::new((live_stats, live_photos, live_videos));
    let classify_started = Instant::now();

    let classify_par = || {
        uncached
            .into_par_iter()
            .filter_map(|raw| {
                if control.is_cancelled() {
                    return None;
                }
                if control.wait_if_paused().is_err() {
                    return None;
                }
                let is_mod = raw
                    .path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("mod"));
                let has_moi = is_mod
                    && (raw.path.with_extension("MOI").is_file()
                        || raw.path.with_extension("moi").is_file());
                let (cat, sub) = categorizer.categorize_with_hint(
                    &raw.path,
                    settings.deep_signature_detection,
                    has_moi,
                    detect_mime,
                );
                let date_taken = if cat.is_media() {
                    read_media_date(&raw.path, settings.preserve_exif, raw.modified, raw.created)
                } else {
                    Some(resolve_presumed_date(&raw.path, raw.modified, raw.created))
                };
                let mtime_secs = raw.mtime_secs;
                let current_path = raw.path.to_string_lossy().into_owned();
                let size = raw.size;
                let item = build_file_item(raw, cat, sub, date_taken);

                let (stats_snap, photos_snap, videos_snap) = {
                    let mut guard = live_acc.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = guard.0.entry(item.category).or_insert((0, 0));
                    entry.0 += 1;
                    entry.1 = entry.1.saturating_add(size);
                    if item.category == CategoryId::PhotoVideo {
                        if item.subcategory == "Видео" {
                            guard.2.0 += 1;
                            guard.2.1 = guard.2.1.saturating_add(size);
                        } else {
                            guard.1.0 += 1;
                            guard.1.1 = guard.1.1.saturating_add(size);
                        }
                    }
                    let done_now = par_done.fetch_add(1, Ordering::Relaxed) + 1;
                    if done_now % 50 == 0 || done_now == total {
                        (Some(guard.0.clone()), Some(guard.1), Some(guard.2))
                    } else {
                        (None, None, None)
                    }
                };
                let bytes_now = par_bytes.fetch_add(size, Ordering::Relaxed) + size;
                if let Some(stats_snap) = stats_snap {
                    let done_now = par_done.load(Ordering::Relaxed);
                    let elapsed = classify_started.elapsed().as_secs_f64().max(0.01);
                    emit_progress(
                        tx,
                        ProgressSnapshot {
                            stage: PipelineStage::Scanning,
                            processed: done_now.min(total),
                            total: total.max(1),
                            current_path,
                            bytes_processed: bytes_now,
                            speed_mb_s: (bytes_now as f64 / (1024.0 * 1024.0)) / elapsed,
                            moved: 0,
                            dupes_found: 0,
                            broken_found: 0,
                            live_stats: Some(stats_snap),
                            live_photos: photos_snap,
                            live_videos: videos_snap,
                        },
                    );
                }

                Some((item, mtime_secs))
            })
            .collect::<Vec<(FileItem, f64)>>()
    };

    let newly_classified = match rayon::ThreadPoolBuilder::new()
        .num_threads(settings.thread_count.clamp(1, 32))
        .build()
    {
        Ok(pool) => pool.install(classify_par),
        Err(_) => classify_par(),
    };

    if control.is_cancelled() {
        return Ok(SortResult {
            cancelled: true,
            ..Default::default()
        });
    }

    if let Some(c) = cache.as_mut() {
        let batch: Vec<CachedFileEntry> = newly_classified
            .iter()
            .map(|(item, mtime_secs)| CachedFileEntry {
                path: item.path.clone(),
                mtime_secs: *mtime_secs,
                size: item.size,
                category: item.category,
                subcategory: item.subcategory.clone(),
                date_taken: item.date_taken,
            })
            .collect();
        let _ = c.upsert_batch(&batch);
    }

    cached_items.extend(newly_classified.into_iter().map(|(item, _)| item));

    let (stats, total_size) = summarize_items(&cached_items);
    let duration = started.elapsed().as_secs_f64().max(0.001);
    let speed_mb = (total_size as f64 / (1024.0 * 1024.0)) / duration;

    pair_live_photos(&mut cached_items);
    let ((photos_count, photos_bytes), (videos_count, videos_bytes)) =
        count_photos_and_videos(&cached_items);

    emit_progress(
        tx,
        ProgressSnapshot {
            stage: PipelineStage::Scanning,
            processed: cached_items.len(),
            total: cached_items.len().max(1),
            current_path: String::new(),
            bytes_processed: total_size,
            speed_mb_s: speed_mb,
            moved: 0,
            dupes_found: 0,
            broken_found: 0,
            live_stats: Some(stats.clone()),
            live_photos: Some((photos_count, photos_bytes)),
            live_videos: Some((videos_count, videos_bytes)),
        },
    );

    emit_log(
        tx,
        LogLevel::Success,
        format!(
            "Анализ завершён: {} файлов ({:.2} МБ) за {:.2} с",
            cached_items.len(),
            total_size as f64 / (1024.0 * 1024.0),
            duration
        ),
    );

    Ok(SortResult {
        total_files: cached_items.len(),
        total_size_bytes: total_size,
        duration_seconds: duration,
        average_speed_mb_per_sec: speed_mb,
        category_stats: stats,
        scanned_files: cached_items,
        photos_count,
        photos_bytes,
        videos_count,
        videos_bytes,
        ..SortResult::default()
    })
}

/// Stage 2: Dedicated parallel structural integrity verification (empty 0-byte, unreadable,
/// corrupted photo headers, truncated MP4/MOV without `moov`, broken AVI/MKV/PNG).
/// Updates `item.error` in place and returns the number of broken files found.
pub(super) fn verify_items_integrity(
    items: &mut [FileItem],
    settings: &AppSettings,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
) -> usize {
    let _ = tx.send(PipelineEvent::StageChanged(PipelineStage::Verifying));
    let verify_total = items.len();
    let total_size: u64 = items.iter().map(|i| i.size).sum();
    emit_log(
        tx,
        LogLevel::Info,
        format!(
            "Проверка целостности {verify_total} файлов (выявление битых, пустых и повреждённых)..."
        ),
    );
    let verify_started = Instant::now();
    let verify_done = AtomicUsize::new(0);
    let verify_broken = AtomicUsize::new(0);
    let verify_bytes = AtomicU64::new(0);
    let mut run_verify = || {
        items.par_iter_mut().for_each(|item| {
            if control.is_cancelled() || control.wait_if_paused().is_err() {
                return;
            }
            item.error = detect_broken_file_reason(
                &item.path,
                &item.extension,
                item.size,
                item.category.is_media(),
            )
            .map(str::to_owned);
            if item.error.is_some() {
                verify_broken.fetch_add(1, Ordering::Relaxed);
            }
            let done_now = verify_done.fetch_add(1, Ordering::Relaxed) + 1;
            let bytes_now = verify_bytes.fetch_add(item.size, Ordering::Relaxed) + item.size;
            if done_now == 1 || done_now.is_multiple_of(64) || done_now == verify_total {
                let elapsed = verify_started.elapsed().as_secs_f64().max(0.01);
                emit_progress(
                    tx,
                    ProgressSnapshot {
                        stage: PipelineStage::Verifying,
                        processed: done_now,
                        total: verify_total.max(1),
                        current_path: item.path.to_string_lossy().into_owned(),
                        bytes_processed: bytes_now,
                        speed_mb_s: (bytes_now as f64 / (1024.0 * 1024.0)) / elapsed,
                        moved: 0,
                        dupes_found: 0,
                        broken_found: verify_broken.load(Ordering::Relaxed),
                        live_stats: None,
                        live_photos: None,
                        live_videos: None,
                    },
                );
            }
        });
    };
    match rayon::ThreadPoolBuilder::new()
        .num_threads(settings.thread_count.clamp(1, 32))
        .build()
    {
        Ok(pool) => pool.install(run_verify),
        Err(_) => run_verify(),
    }
    let broken_count = verify_broken.load(Ordering::Relaxed);
    let verify_dur = verify_started.elapsed().as_secs_f64().max(0.001);
    emit_progress(
        tx,
        ProgressSnapshot {
            stage: PipelineStage::Verifying,
            processed: verify_total,
            total: verify_total.max(1),
            current_path: String::new(),
            bytes_processed: total_size,
            speed_mb_s: (total_size as f64 / (1024.0 * 1024.0)) / verify_dur,
            moved: 0,
            dupes_found: 0,
            broken_found: broken_count,
            live_stats: None,
            live_photos: None,
            live_videos: None,
        },
    );
    emit_log(
        tx,
        if broken_count > 0 {
            LogLevel::Warning
        } else {
            LogLevel::Success
        },
        format!(
            "Проверка битых файлов завершена: проверено {verify_total}, битых/пустых: {broken_count} (за {verify_dur:.2} с)"
        ),
    );
    broken_count
}

/// Standalone Step 2 operation ("2. ПРОВЕРКА БИТЫХ"): checks only structural integrity
/// of files without moving, renaming, or deleting anything.
pub fn run_verify_broken(
    source_dirs: &[PathBuf],
    settings: &AppSettings,
    paths: &RuntimePaths,
    control: &PipelineControl,
    tx: &mpsc::Sender<PipelineEvent>,
    cached_scan: Option<Vec<FileItem>>,
) -> Result<SortResult, SorterError> {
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
    let broken_count = verify_items_integrity(&mut result.scanned_files, settings, control, tx);
    if control.is_cancelled() {
        return Ok(SortResult {
            cancelled: true,
            ..Default::default()
        });
    }
    let mut logged = 0_usize;
    for item in &result.scanned_files {
        if let Some(reason) = &item.error {
            result
                .error_files
                .push(format!("{} — {reason}", item.path.display()));
            if logged < 20 {
                emit_log(
                    tx,
                    LogLevel::Warning,
                    format!("Битый файл: {} ({reason})", item.path.display()),
                );
                logged += 1;
            }
        }
    }
    if broken_count > logged {
        emit_log(
            tx,
            LogLevel::Warning,
            format!("...и ещё {} битых файлов.", broken_count - logged),
        );
    }
    result.duration_seconds = started.elapsed().as_secs_f64();
    result.average_speed_mb_per_sec = (result.total_size_bytes as f64 / (1024.0 * 1024.0))
        / result.duration_seconds.max(0.001);
    Ok(result)
}

pub(super) fn pair_live_photos(items: &mut [FileItem]) {
    let mut still_dates: std::collections::HashMap<(PathBuf, String), DateTime<Local>> =
        std::collections::HashMap::new();
    for item in items.iter() {
        let ext = item.extension.as_str();
        if matches!(
            ext,
            "heic" | "heif" | "jpg" | "jpeg" | "dng" | "cr2" | "nef" | "arw"
        ) && let Some(dt) = item.date_taken
            && let Some(parent) = item.path.parent()
            && let Some(stem) = item.path.file_stem().and_then(|s| s.to_str())
        {
            let key = (parent.to_path_buf(), stem.to_ascii_lowercase());
            still_dates
                .entry(key)
                .and_modify(|cur| *cur = (*cur).min(dt))
                .or_insert(dt);
        }
    }
    if still_dates.is_empty() {
        return;
    }
    for item in items.iter_mut() {
        if item.extension == "mov"
            && let Some(parent) = item.path.parent()
            && let Some(stem) = item.path.file_stem().and_then(|s| s.to_str())
            && let Some(&photo_dt) = still_dates.get(&(parent.to_path_buf(), stem.to_ascii_lowercase()))
        {
            let should_sync = match item.date_taken {
                None => true,
                Some(vid_dt) => (vid_dt - photo_dt).num_hours().abs() <= 24,
            };
            if should_sync {
                item.date_taken = Some(photo_dt);
            }
        }
    }
}

pub(super) fn count_photos_and_videos(items: &[FileItem]) -> ((usize, u64), (usize, u64)) {
    let mut photos = 0_usize;
    let mut photos_bytes = 0_u64;
    let mut videos = 0_usize;
    let mut videos_bytes = 0_u64;
    for item in items {
        if item.category == CategoryId::PhotoVideo {
            if item.subcategory == "Видео" {
                videos += 1;
                videos_bytes = videos_bytes.saturating_add(item.size);
            } else {
                photos += 1;
                photos_bytes = photos_bytes.saturating_add(item.size);
            }
        }
    }
    ((photos, photos_bytes), (videos, videos_bytes))
}

pub(super) fn summarize_items(items: &[FileItem]) -> (CategoryStatsMap, u64) {
    let mut stats: CategoryStatsMap = BTreeMap::new();
    let mut total_size = 0_u64;
    for item in items {
        total_size = total_size.saturating_add(item.size);
        let entry = stats.entry(item.category).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = entry.1.saturating_add(item.size);
    }
    (stats, total_size)
}

pub(super) fn result_from_scanned(items: Vec<FileItem>) -> SortResult {
    let (stats, total_size) = summarize_items(&items);
    let ((photos_count, photos_bytes), (videos_count, videos_bytes)) =
        count_photos_and_videos(&items);
    SortResult {
        total_files: items.len(),
        total_size_bytes: total_size,
        category_stats: stats,
        scanned_files: items,
        photos_count,
        photos_bytes,
        videos_count,
        videos_bytes,
        ..SortResult::default()
    }
}

struct RawScannedFile {
    source_root: PathBuf,
    path: PathBuf,
    size: u64,
    modified: DateTime<Local>,
    created: DateTime<Local>,
    mtime_secs: f64,
}

fn build_file_item(
    raw: RawScannedFile,
    category: CategoryId,
    subcategory: String,
    date_taken: Option<DateTime<Local>>,
) -> FileItem {
    let name = raw
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_owned();
    let extension = Categorizer::extract_extension(&name);
    let relative_parent = raw
        .path
        .parent()
        .and_then(|p| p.strip_prefix(&raw.source_root).ok())
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf);

    FileItem {
        path: raw.path,
        name,
        size: raw.size,
        extension,
        modified_time: raw.modified,
        created_time: raw.created,
        relative_parent,
        is_hidden: false,
        is_system: false,
        category,
        subcategory,
        date_taken,
        error: None,
    }
}

fn is_skipped_path(source_root: &Path, path: &Path, skip_system: bool) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if SKIP_FILES.contains(&name.as_str()) {
        return true;
    }
    if skip_system && name.starts_with('.') {
        return true;
    }
    if let Ok(rel) = path.strip_prefix(source_root) {
        for comp in rel.components() {
            let s = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
            if SKIP_DIRS.contains(&s.as_str()) {
                return true;
            }
            if skip_system && s.starts_with('.') {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn pairs_live_photo_heic_and_mov_with_matching_stem() {
        let dt_photo = Local.with_ymd_and_hms(2023, 7, 15, 18, 30, 5).unwrap();
        let mut items = vec![
            FileItem {
                path: PathBuf::from("C:/DCIM/IMG_1001.HEIC"),
                name: "IMG_1001.HEIC".to_owned(),
                size: 2048,
                extension: "heic".to_owned(),
                modified_time: dt_photo,
                created_time: dt_photo,
                relative_parent: None,
                is_hidden: false,
                is_system: false,
                category: CategoryId::PhotoVideo,
                subcategory: "Фотографии".to_owned(),
                date_taken: Some(dt_photo),
                error: None,
            },
            FileItem {
                path: PathBuf::from("C:/DCIM/IMG_1001.MOV"),
                name: "IMG_1001.MOV".to_owned(),
                size: 4096,
                extension: "mov".to_owned(),
                modified_time: dt_photo,
                created_time: dt_photo,
                relative_parent: None,
                is_hidden: false,
                is_system: false,
                category: CategoryId::PhotoVideo,
                subcategory: "Видео".to_owned(),
                date_taken: None,
                error: None,
            },
        ];
        pair_live_photos(&mut items);
        assert_eq!(items[1].date_taken, Some(dt_photo));
    }
}
