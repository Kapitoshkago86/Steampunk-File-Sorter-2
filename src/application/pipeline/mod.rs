mod dedup;
mod rebuild;
mod scan;
mod undo;

pub use dedup::{run_analyze, run_delete_confirmed_duplicates, run_find_duplicates};
pub use rebuild::run_full_sort;
pub use scan::{run_scan, run_verify_broken};
pub use undo::run_undo;
pub use crate::domain::categorizer::compute_target_path;
pub use crate::domain::entities::RuntimePaths;

use crate::domain::entities::{
    AppSettings, CategoryStatsMap, ConfirmedDuplicate, FileItem, LogLevel, PipelineStage, SortResult,
};
use crate::domain::error::SorterError;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;
/// Live telemetry payload emitted periodically to the GUI thread during execution.
#[derive(Debug, Clone)]
pub struct ProgressSnapshot {
    pub stage: PipelineStage,
    pub processed: usize,
    pub total: usize,
    pub current_path: String,
    pub bytes_processed: u64,
    pub speed_mb_s: f64,
    pub moved: usize,
    pub dupes_found: usize,
    pub broken_found: usize,
    pub live_stats: Option<CategoryStatsMap>,
    pub live_photos: Option<(usize, u64)>,
    pub live_videos: Option<(usize, u64)>,
}

/// Events emitted by background pipeline tasks to the GUI thread.
#[derive(Debug, Clone)]
pub enum PipelineEvent {
    StageChanged(PipelineStage),
    Progress(Box<ProgressSnapshot>),
    Log {
        level: LogLevel,
        message: String,
    },
    Finished {
        operation: PipelineOperationKind,
        result: Result<Box<SortResult>, String>,
    },
}

/// Lightweight operation tag reported in `PipelineEvent::Finished`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineOperationKind {
    Scan,
    VerifyBroken,
    Analyze,
    FindDuplicates,
    DeleteDuplicates,
    Sort,
    Undo,
}

/// Operation payload passed to `spawn_pipeline`.
#[derive(Debug, Clone)]
pub enum PipelineOperation {
    Scan,
    VerifyBroken,
    Analyze,
    FindDuplicates,
    DeleteDuplicates(Vec<ConfirmedDuplicate>),
    Sort,
    Undo,
}

impl PipelineOperation {
    #[must_use]
    const fn kind(&self) -> PipelineOperationKind {
        match self {
            Self::Scan => PipelineOperationKind::Scan,
            Self::VerifyBroken => PipelineOperationKind::VerifyBroken,
            Self::Analyze => PipelineOperationKind::Analyze,
            Self::FindDuplicates => PipelineOperationKind::FindDuplicates,
            Self::DeleteDuplicates(_) => PipelineOperationKind::DeleteDuplicates,
            Self::Sort => PipelineOperationKind::Sort,
            Self::Undo => PipelineOperationKind::Undo,
        }
    }
}

/// Thread-safe pause/cancel controls shared between UI and worker thread.
#[derive(Debug, Clone, Default)]
pub struct PipelineControl {
    pub cancelled: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub system_busy: Arc<AtomicBool>,
}

impl PipelineControl {
    pub fn reset(&self) {
        self.cancelled.store(false, Ordering::Relaxed);
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn toggle_pause(&self) -> bool {
        let next = !self.paused.load(Ordering::Relaxed);
        self.paused.store(next, Ordering::Relaxed);
        next
    }

    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn wait_if_paused(&self) -> Result<(), SorterError> {
        while self.paused.load(Ordering::Relaxed) {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(SorterError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(SorterError::Cancelled);
        }
        if self.system_busy.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(6));
        }
        Ok(())
    }
}

// RuntimePaths is re-exported at top of module (`crate::domain::entities::RuntimePaths`).

/// Launches a background pipeline operation across one or more `source_dirs`.
pub fn spawn_pipeline(
    operation: PipelineOperation,
    source_dirs: Vec<PathBuf>,
    dest_dir: PathBuf,
    settings: AppSettings,
    paths: RuntimePaths,
    control: PipelineControl,
    cached_scan: Option<Vec<FileItem>>,
) -> mpsc::Receiver<PipelineEvent> {
    let (tx, rx) = mpsc::channel();
    control.reset();
    let kind = operation.kind();

    std::thread::spawn(move || {
        let outcome = match operation {
            PipelineOperation::Scan => run_scan(&source_dirs, &settings, &paths, &control, &tx),
            PipelineOperation::VerifyBroken => {
                run_verify_broken(&source_dirs, &settings, &paths, &control, &tx, cached_scan)
            }
            PipelineOperation::Analyze => {
                run_analyze(&source_dirs, &dest_dir, &settings, &paths, &control, &tx)
            }
            PipelineOperation::FindDuplicates => {
                run_find_duplicates(&source_dirs, &settings, &paths, &control, &tx, cached_scan)
            }
            PipelineOperation::DeleteDuplicates(pending) => {
                run_delete_confirmed_duplicates(&pending, &settings, &paths, &control, &tx)
            }
            PipelineOperation::Sort => run_full_sort(
                &source_dirs,
                &dest_dir,
                &settings,
                &paths,
                &control,
                &tx,
                cached_scan,
            ),
            PipelineOperation::Undo => run_undo(&paths, &control, &tx),
        };

        let result_for_ui = match outcome {
            Ok(res) => Ok(Box::new(res)),
            Err(SorterError::Cancelled) => Ok(Box::new(SortResult {
                cancelled: true,
                ..SortResult::default()
            })),
            Err(err) => Err(err.to_string()),
        };

        let _ = tx.send(PipelineEvent::Finished {
            operation: kind,
            result: result_for_ui,
        });
    });

    rx
}

fn emit_log(tx: &mpsc::Sender<PipelineEvent>, level: LogLevel, message: impl Into<String>) {
    let _ = tx.send(PipelineEvent::Log {
        level,
        message: message.into(),
    });
}

fn emit_progress(tx: &mpsc::Sender<PipelineEvent>, snap: ProgressSnapshot) {
    let _ = tx.send(PipelineEvent::Progress(Box::new(snap)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::categories::TEMP_REBUILD_DIR_NAME;
    use crate::infrastructure::fs_ops::is_forbidden_sort_nesting;
    use chrono::{Datelike, Local};
    use std::path::Path;
    use tempfile::TempDir;

    fn test_paths(root: &Path) -> RuntimePaths {
        RuntimePaths {
            cache_dir: root.join("cache"),
            log_dir: root.join("logs"),
            settings_path: root.join("settings.json"),
            presets_dir: root.join("presets"),
            window_state_path: root.join("window_state.json"),
        }
    }

    #[test]
    fn rule_1_must_remain_locked_in_readme() {
        let readme = include_str!("../../../README.md");
        assert!(
            readme.contains("LOCKED_RULE_1_START") && readme.contains("LOCKED_RULE_1_END"),
            "Правило №1 должно быть защищено маркерами в README.md!"
        );
        assert!(readme.contains("_НОВАЯ_СОРТИРОВКА_TMP"));
        assert!(readme.contains("BLAKE3"));
    }

    #[test]
    fn sort_and_undo_roundtrip_works() {
        let root = TempDir::new().expect("tempdir");
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        std::fs::create_dir_all(&src).expect("mkdir src");
        std::fs::create_dir_all(&dst).expect("mkdir dst");

        let f1 = src.join("report.pdf");
        let f2 = src.join("main.rs");
        std::fs::write(&f1, b"%PDF-1.4 sample").expect("write f1");
        std::fs::write(&f2, b"fn main() {}").expect("write f2");

        let year = format!("{:04}", Local::now().year());
        let settings = AppSettings {
            remove_duplicates: false,
            save_original_locations: false,
            min_free_space_mb: 0,
            ..AppSettings::default()
        };

        let paths = test_paths(root.path());
        let control = PipelineControl::default();
        let (tx, _rx) = mpsc::channel();

        let sort_res = run_full_sort(
            &[src],
            &dst,
            &settings,
            &paths,
            &control,
            &tx,
            None,
        )
        .expect("sort");
        assert_eq!(sort_res.files_moved, 2);
        assert_eq!(sort_res.verified_files, 2);
        assert!(!f1.exists());
        assert!(!f2.exists());
        assert!(dst.join("Документы").join("report.pdf").exists());
        assert!(dst.join("Код").join("main.rs").exists());
        let _ = year;
        assert!(dst.join("_Летопись_архива.html").exists());
        assert!(!dst.join(TEMP_REBUILD_DIR_NAME).exists());

        let undo_res = run_undo(&paths, &control, &tx).expect("undo");
        assert_eq!(undo_res.files_moved, 2);
        assert!(f1.exists());
        assert!(f2.exists());
    }

    #[test]
    fn rejects_nested_destination_inside_source() {
        let root = TempDir::new().expect("tempdir");
        let src = root.path().join("warehouse");
        let nested = src.join("sorted");
        std::fs::create_dir_all(&nested).expect("mkdir");
        assert!(is_forbidden_sort_nesting(&src, &src));
        assert!(is_forbidden_sort_nesting(&src, &nested));
        assert!(!is_forbidden_sort_nesting(&src, &root.path().join("other")));
    }

    #[test]
    fn early_pruning_skips_node_modules_and_git_dirs() {
        let root = TempDir::new().expect("tempdir");
        let src = root.path().join("project");
        let nm = src.join("node_modules").join("pkg");
        let git = src.join(".git").join("objects");
        std::fs::create_dir_all(&nm).expect("mkdir nm");
        std::fs::create_dir_all(&git).expect("mkdir git");
        std::fs::write(src.join("notes.txt"), b"hello").expect("write notes");
        std::fs::write(nm.join("index.js"), b"module.exports = 1").expect("write nm");
        std::fs::write(git.join("blob"), b"gitdata").expect("write git");

        let settings = AppSettings {
            enable_cache: false,
            ..AppSettings::default()
        };
        let (tx, _rx) = mpsc::channel();
        let res = run_scan(
            &[src],
            &settings,
            &test_paths(root.path()),
            &PipelineControl::default(),
            &tx,
        )
        .expect("scan");
        assert_eq!(res.total_files, 1);
        assert_eq!(res.scanned_files[0].name, "notes.txt");
    }

    #[test]
    fn copy_instead_of_move_preserves_sources() {
        let root = TempDir::new().expect("tempdir");
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        std::fs::create_dir_all(&src).expect("mkdir");
        let f = src.join("keep_me.txt");
        std::fs::write(&f, b"important family text").expect("write");
        let year = format!("{:04}", Local::now().year());

        let settings = AppSettings {
            copy_instead_of_move: true,
            remove_duplicates: false,
            save_original_locations: false,
            min_free_space_mb: 0,
            ..AppSettings::default()
        };
        let paths = test_paths(root.path());
        let (tx, _rx) = mpsc::channel();
        let res = run_full_sort(
            &[src],
            &dst,
            &settings,
            &paths,
            &PipelineControl::default(),
            &tx,
            None,
        )
        .expect("copy sort");
        assert_eq!(res.files_moved, 1);
        assert!(f.exists());
        let _ = year;
        let copied = dst.join("Документы").join("keep_me.txt");
        assert!(copied.exists());

        // Undo of a Safe Copy session removes the copy in `dst` while keeping `src` intact.
        let undone = run_undo(&paths, &PipelineControl::default(), &tx).expect("undo copy");
        assert_eq!(undone.files_moved, 1);
        assert!(f.exists());
        assert!(!copied.exists());
    }

    #[test]
    fn scans_and_deduplicates_across_multiple_sources() {
        let root = TempDir::new().expect("tempdir");
        let s1 = root.path().join("disk_c");
        let s2 = root.path().join("disk_d");
        std::fs::create_dir_all(&s1).expect("mkdir s1");
        std::fs::create_dir_all(&s2).expect("mkdir s2");
        std::fs::write(s1.join("doc_orig.txt"), b"identical-cross-drive-data").expect("w1");
        std::fs::write(s2.join("doc_orig (1).txt"), b"identical-cross-drive-data").expect("w2");

        let settings = AppSettings {
            enable_cache: false,
            ..AppSettings::default()
        };
        let (tx, _rx) = mpsc::channel();
        let res = run_find_duplicates(
            &[s1, s2],
            &settings,
            &test_paths(root.path()),
            &PipelineControl::default(),
            &tx,
            None,
        )
        .expect("find dupes");
        assert_eq!(res.total_files, 2);
        assert_eq!(res.duplicates_found, 1);
        assert_eq!(res.pending_duplicates.len(), 1);
    }

    #[test]
    fn transfers_moi_sidecar_alongside_mod_video() {
        let root = TempDir::new().expect("tempdir");
        let src = root.path().join("cam");
        let dst = root.path().join("archive");
        std::fs::create_dir_all(&src).expect("mkdir");
        let mod_file = src.join("MOV001.MOD");
        let moi_file = src.join("MOV001.MOI");
        // MPEG-2 Program Stream header so detector classifies .MOD as video
        std::fs::write(&mod_file, [0x00, 0x00, 0x01, 0xBA, 0x21, 0x00, 0x01, 0x00]).expect("mod");
        let mut moi = [0_u8; 16];
        let yr = 2009_u16.to_be_bytes();
        moi[6] = yr[0];
        moi[7] = yr[1];
        moi[8] = 6;
        moi[9] = 15;
        moi[10] = 11;
        moi[11] = 22;
        std::fs::write(&moi_file, moi).expect("moi");

        let settings = AppSettings {
            remove_duplicates: false,
            save_original_locations: false,
            rename_media: true,
            enable_cache: false,
            min_free_space_mb: 0,
            ..AppSettings::default()
        };
        let (tx, _rx) = mpsc::channel();
        run_full_sort(
            &[src],
            &dst,
            &settings,
            &test_paths(root.path()),
            &PipelineControl::default(),
            &tx,
            None,
        )
        .expect("sort cam");

        let target_dir = dst
            .join("2009")
            .join("06 — Июнь")
            .join("15");
        assert!(target_dir.join("15_06_2009_11_22_00.MOD").exists());
        assert!(target_dir.join("15_06_2009_11_22_00.MOI").exists());
    }

    #[test]
    fn rebuild_inplace_routes_undated_media_and_preserves_pending_dupes() {
        let root = TempDir::new().expect("tempdir");
        let archive = root.path().join("archive");
        let old_messy = archive.join("old_folder").join("sub");
        std::fs::create_dir_all(&old_messy).expect("mkdir");

        // Dated photo by embedded internal metadata + duplicate copy + undated image without metadata
        let dated = old_messy.join("IMG_20201205_143022.jpg");
        let dup_copy = old_messy.join("IMG_20201205_143022 copy.jpg");
        let undated1 = old_messy.join("random_pic_a.jpg");
        let undated2 = old_messy.join("random_pic_b.jpg");
        let dated_bytes = b"\xFF\xD8\xFF\xE1<x:xmpmeta><exif:DateTimeOriginal>2020-12-05T14:30:22</exif:DateTimeOriginal></x:xmpmeta>dated-photo-bytes-unique";
        std::fs::write(&dated, dated_bytes).expect("w dated");
        std::fs::write(&dup_copy, dated_bytes).expect("w dup");
        std::fs::write(&undated1, b"\xFF\xD8\xFF\xE0undated-same-content").expect("w u1");
        std::fs::write(&undated2, b"\xFF\xD8\xFF\xE0undated-same-content").expect("w u2");

        let settings = AppSettings {
            remove_duplicates: true,
            save_original_locations: false,
            enable_cache: false,
            min_free_space_mb: 0,
            ..AppSettings::default()
        };
        let (tx, rx) = mpsc::channel();
        let res = run_full_sort(
            std::slice::from_ref(&archive),
            &archive,
            &settings,
            &test_paths(root.path()),
            &PipelineControl::default(),
            &tx,
            None,
        )
        .expect("rebuild");

        assert_eq!(res.duplicates_found, 2);
        assert_eq!(
            res.duplicates_removed, 2,
            "Point 4: duplicates staged in Дубликаты must be deleted at the very end after verified sort!"
        );
        assert!(res.pending_duplicates.is_empty());
        assert!(!archive.join("Дубликаты").exists());
        assert!(archive.join("2020").join("12 — Декабрь").join("05").join("05_12_2020_14_30_22.jpg").exists());

        let today = Local::now().format("%d_%m_%Y").to_string();
        assert!(
            archive
                .join("📅 Проверить дату")
                .join(format!("{today}_00_00_00_ПРЕДПОЛОЖИТЕЛЬНО.jpg"))
                .exists()
        );
        // Second identical undated file must not be duplicated into `📅 Проверить дату`
        assert!(
            !archive
                .join("📅 Проверить дату")
                .join(format!("{today}_00_00_00_ПРЕДПОЛОЖИТЕЛЬНО_1.jpg"))
                .exists()
        );

        let logs: Vec<String> = rx
            .try_iter()
            .filter_map(|e| match e {
                PipelineEvent::Log { message, .. } => Some(message),
                _ => None,
            })
            .collect();
        assert!(logs.iter().any(|m| m.contains("✓ Работа завершена. Все файлы разобраны.")));
    }

    #[test]
    fn routes_broken_zero_byte_and_corrupt_media_to_broken_folder() {
        let root = TempDir::new().expect("tempdir");
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        std::fs::create_dir_all(&src).expect("mkdir");

        let empty_jpg = src.join("empty.jpg");
        let empty_jpg2 = src.join("empty2.jpg");
        let corrupt_mp4 = src.join("corrupt.mp4");
        std::fs::write(&empty_jpg, b"").expect("w empty1");
        std::fs::write(&empty_jpg2, b"").expect("w empty2");
        std::fs::write(&corrupt_mp4, b"not_a_real_mp4_header_at_all_12345").expect("w mp4");

        let settings = AppSettings {
            remove_duplicates: false,
            save_original_locations: false,
            enable_cache: false,
            min_free_space_mb: 0,
            fast_direct_move: true,
            ..AppSettings::default()
        };
        let (tx, _rx) = mpsc::channel();
        let res = run_full_sort(
            &[src],
            &dst,
            &settings,
            &test_paths(root.path()),
            &PipelineControl::default(),
            &tx,
            None,
        )
        .expect("sort broken");

        assert_eq!(res.files_moved, 3);
        let broken_dir = dst.join(crate::domain::categories::BROKEN_FILES_DIR_NAME);
        assert!(broken_dir.join("empty.jpg").exists());
        assert!(broken_dir.join("empty2.jpg").exists());
        assert!(broken_dir.join("corrupt.mp4").exists());
        assert!(!empty_jpg.exists());
        assert!(!empty_jpg2.exists());
        assert!(!corrupt_mp4.exists());
    }
}