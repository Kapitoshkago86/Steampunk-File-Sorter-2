use crate::domain::entities::{CategoryId, FileItem};
use crate::domain::error::SorterError;
use crate::infrastructure::fs_ops::copy_with_buffer;
use image::imageops::FilterType;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const MAX_HAMMING_DISTANCE: u32 = 6;

/// A group of visually similar images found via perceptual 8x8 dHash (`czkawka`-style).
#[derive(Debug, Clone)]
pub struct SimilarImageGroup {
    pub representative: FileItem,
    pub members: Vec<(FileItem, u32)>,
}

/// Files sharing the exact same filename (case-insensitive) yet differing in size or content.
#[derive(Debug, Clone)]
pub struct SameNameConflictGroup {
    pub name: String,
    pub files: Vec<FileItem>,
}

/// Potential duplicate/re-encoded videos sharing capture timestamp or normalized base name.
#[derive(Debug, Clone)]
pub struct SimilarVideoGroup {
    pub label: String,
    pub files: Vec<FileItem>,
}

/// A corrupted or unreadable image/archive/video detected during quality inspection.
#[derive(Debug, Clone)]
pub struct BrokenFileEntry {
    pub path: PathBuf,
    pub reason: String,
}

/// Read-only archive quality report produced by background inspection.
#[derive(Debug, Clone, Default)]
pub struct InspectionReport {
    pub similar_groups: Vec<SimilarImageGroup>,
    pub same_name_groups: Vec<SameNameConflictGroup>,
    pub similar_videos: Vec<SimilarVideoGroup>,
    pub broken_files: Vec<BrokenFileEntry>,
    pub checked_images: usize,
    pub checked_archives: usize,
    pub checked_videos: usize,
}

/// Ranks image quality (`RAW > lossless > lossy`, tie-broken by file size) so originals win.
#[must_use]
pub fn image_quality_score(item: &FileItem) -> (u8, u64) {
    let tier = match item.extension.as_str() {
        "cr2" | "cr3" | "crw" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "raf" | "raw" | "rw2"
        | "rwl" | "dng" | "orf" | "x3f" | "erf" | "pef" | "srw" => 3,
        "png" | "tiff" | "tif" | "bmp" | "heic" | "heif" | "jxl" | "qoi" => 2,
        _ => 1,
    };
    (tier, item.size)
}

/// Computes a 64-bit difference hash (dHash) over a 9x8 grayscale thumbnail.
#[must_use]
pub fn compute_dhash(path: &Path) -> Option<u64> {
    let img = image::open(path).ok()?;
    let gray = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut hash = 0_u64;
    let mut bit = 0_u32;

    for y in 0..8_u32 {
        for x in 0..8_u32 {
            let left = gray.get_pixel(x, y)[0];
            let right = gray.get_pixel(x + 1, y)[0];
            if left > right {
                hash |= 1_u64 << bit;
            }
            bit += 1;
        }
    }
    Some(hash)
}

/// Launches read-only perceptual image similarity, same-name conflict, and broken file check.
pub fn spawn_quality_inspection(
    files: Vec<FileItem>,
    thread_count: usize,
) -> mpsc::Receiver<InspectionReport> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let report = run_quality_inspection(&files, thread_count);
        let _ = tx.send(report);
    });
    rx
}

/// Runs perceptual dHash clustering, same-name/different-size grouping, and image/ZIP integrity checks.
#[must_use]
pub fn run_quality_inspection(files: &[FileItem], thread_count: usize) -> InspectionReport {
    enum ItemCheck {
        ImageOk(usize, u64),
        Broken(BrokenFileEntry),
        ArchiveOk,
        VideoOk,
        Skipped,
    }

    let check_fn = || {
        files
            .par_iter()
            .enumerate()
            .map(|(idx, item)| {
                let ext = item.extension.as_str();
                if matches!(
                    ext,
                    "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico"
                ) {
                    if let Some(h) = compute_dhash(&item.path) {
                        ItemCheck::ImageOk(idx, h)
                    } else {
                        ItemCheck::Broken(BrokenFileEntry {
                            path: item.path.clone(),
                            reason: "повреждённое или нечитаемое изображение".to_owned(),
                        })
                    }
                } else if matches!(ext, "mp4" | "m4v" | "mov" | "avi" | "mkv" | "mk3d" | "webm") {
                    match verify_video_header(&item.path, ext) {
                        Ok(()) => ItemCheck::VideoOk,
                        Err(reason) => ItemCheck::Broken(BrokenFileEntry {
                            path: item.path.clone(),
                            reason: reason.to_owned(),
                        }),
                    }
                } else if item.category == CategoryId::Archives
                    && matches!(ext, "zip" | "docx" | "xlsx" | "pptx" | "epub" | "apk" | "jar")
                {
                    match File::open(&item.path).ok().and_then(|f| zip::ZipArchive::new(f).ok()) {
                        Some(_) => ItemCheck::ArchiveOk,
                        None => ItemCheck::Broken(BrokenFileEntry {
                            path: item.path.clone(),
                            reason: "повреждённый ZIP-контейнер".to_owned(),
                        }),
                    }
                } else {
                    ItemCheck::Skipped
                }
            })
            .collect::<Vec<ItemCheck>>()
    };

    let results = match rayon::ThreadPoolBuilder::new()
        .num_threads(thread_count.clamp(1, 32))
        .build()
    {
        Ok(pool) => pool.install(check_fn),
        Err(_) => check_fn(),
    };

    let mut image_hashes: Vec<(&FileItem, u64)> = Vec::new();
    let mut broken_files = Vec::new();
    let mut checked_archives = 0_usize;
    let mut checked_videos = 0_usize;

    for res in results {
        match res {
            ItemCheck::ImageOk(idx, h) => image_hashes.push((&files[idx], h)),
            ItemCheck::Broken(entry) => broken_files.push(entry),
            ItemCheck::ArchiveOk => checked_archives += 1,
            ItemCheck::VideoOk => checked_videos += 1,
            ItemCheck::Skipped => {}
        }
    }

    let checked_images = image_hashes.len();
    let mut visited = vec![false; checked_images];
    let mut similar_groups = Vec::new();

    // Exact 7-band pigeonhole index: 64-bit dHash split into 7 disjoint bit-slices (6x9-bit + 1x10-bit).
    // Since MAX_HAMMING_DISTANCE == 6, any pair within distance <= 6 must match in at least 1 band.
    const BAND_SHIFTS: [(u32, u64); 7] = [
        (0, 0x1ff),
        (9, 0x1ff),
        (18, 0x1ff),
        (27, 0x1ff),
        (36, 0x1ff),
        (45, 0x1ff),
        (54, 0x3ff),
    ];
    let mut bands: [HashMap<u16, Vec<usize>>; 7] = std::array::from_fn(|_| HashMap::new());
    for (idx, &(_, h)) in image_hashes.iter().enumerate() {
        for (b, &(shift, mask)) in BAND_SHIFTS.iter().enumerate() {
            let key = ((h >> shift) & mask) as u16;
            bands[b].entry(key).or_default().push(idx);
        }
    }

    let mut candidates = Vec::new();
    for i in 0..checked_images {
        if visited[i] {
            continue;
        }
        let (rep, h_i) = image_hashes[i];
        candidates.clear();
        for (b, &(shift, mask)) in BAND_SHIFTS.iter().enumerate() {
            let key = ((h_i >> shift) & mask) as u16;
            if let Some(bucket) = bands[b].get(&key) {
                for &j in bucket {
                    if j > i && !visited[j] {
                        candidates.push(j);
                    }
                }
            }
        }
        candidates.sort_unstable();
        candidates.dedup();

        let mut members = Vec::new();
        for &j in &candidates {
            let (cand, h_j) = image_hashes[j];
            let dist = (h_i ^ h_j).count_ones();
            if dist <= MAX_HAMMING_DISTANCE {
                visited[j] = true;
                members.push((cand.clone(), dist));
            }
        }

        if !members.is_empty() {
            visited[i] = true;
            // Rank highest-quality original (RAW > lossless > larger JPEG) as representative
            let mut all_items: Vec<(FileItem, u32)> = Vec::with_capacity(members.len() + 1);
            all_items.push((rep.clone(), 0));
            all_items.extend(members);
            let best_idx = all_items
                .iter()
                .enumerate()
                .max_by_key(|(_, (item, _))| image_quality_score(item))
                .map_or(0, |(idx, _)| idx);
            let (best_rep, _) = all_items.swap_remove(best_idx);
            similar_groups.push(SimilarImageGroup {
                representative: best_rep,
                members: all_items,
            });
        }
    }

    // Detect same-filename conflicts with different file sizes (classic "same name, different video/photo")
    let mut by_name: HashMap<String, Vec<&FileItem>> = HashMap::new();
    for item in files {
        by_name
            .entry(item.name.to_ascii_lowercase())
            .or_default()
            .push(item);
    }
    let mut same_name_groups = Vec::new();
    for (_, list) in by_name {
        if list.len() < 2 {
            continue;
        }
        let first_size = list[0].size;
        if list.iter().any(|f| f.size != first_size) {
            same_name_groups.push(SameNameConflictGroup {
                name: list[0].name.clone(),
                files: list.into_iter().cloned().collect(),
            });
        }
    }

    let similar_videos = find_similar_videos(files);

    InspectionReport {
        similar_groups,
        same_name_groups,
        similar_videos,
        broken_files,
        checked_images,
        checked_archives,
        checked_videos,
    }
}

/// Fast industry-grade structural integrity check used during both scanning and sorting.
/// Returns `Some(reason)` when a file is definitively empty (0 bytes), unreadable,
/// all-zeroes, or has a corrupted/truncated photo or video container structure so it is
/// isolated into `⚠️ Битые файлы` instead of remaining in old folders or polluting year folders.
#[must_use]
pub fn detect_broken_file_reason(
    path: &Path,
    ext: &str,
    size: u64,
    is_media: bool,
) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    if size == 0 {
        return Some("пустой файл (0 байт)");
    }
    if !is_media {
        return None;
    }
    let ext_lower = ext.to_ascii_lowercase();
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return Some("не удалось открыть файл"),
    };
    let mut buf = [0_u8; 64];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return Some("ошибка чтения файла"),
    };
    if n == 0 {
        return Some("пустой файл (0 байт)");
    }
    let slice = &buf[..n];
    if slice.iter().all(|&b| b == 0) {
        return Some("файл заполнен нулями (повреждён)");
    }
    match ext_lower.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "heif"
        | "avif" => {
            // Browsers and messengers frequently save valid WebP/PNG/HEIC images under a `.jpg`/`.png` extension.
            // Accept ANY valid image container header; only flag as broken if the header is not a valid image at all.
            if !has_any_valid_image_magic(slice) {
                return Some("повреждённый заголовок изображения");
            }
            // Only enforce PNG `IEND` completeness when the file is actually a PNG container
            if slice.len() >= 16
                && slice[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
                && (!(&slice[12..16] == b"IHDR") || !tail_contains(&mut file, size, 64, b"IEND"))
            {
                return Some("обрезанный или повреждённый PNG (нет IHDR/IEND)");
            }
        }
        "mp4" | "m4v" | "mov" | "3gp" | "3g2" | "qt" => {
            return validate_isobmff_video(&mut file, size);
        }
        "avi" => {
            if n < 12 || &slice[..4] != b"RIFF" || &slice[8..12] != b"AVI " {
                return Some("повреждённый заголовок RIFF AVI");
            }
            if size >= 4096 && has_all_zero_tail(&mut file, size, 4096) {
                return Some("обрезанный AVI (нулевой хвост)");
            }
        }
        "mkv" | "mk3d" | "webm" => {
            if n < 4 || slice[..4] != [0x1A, 0x45, 0xDF, 0xA3] {
                return Some("повреждённый заголовок EBML (MKV/WebM)");
            }
            let _ = file.seek(SeekFrom::Start(0));
            let mut head = [0_u8; 4096];
            if let Ok(read_n) = file.read(&mut head)
                && !head[..read_n]
                    .windows(4)
                    .any(|w| w == [0x18, 0x53, 0x80, 0x67])
            {
                return Some("повреждённый контейнер MKV/WebM (нет Segment)");
            }
        }
        "wmv" | "asf" => {
            const ASF_HDR: [u8; 8] = [0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11];
            if n < 8 || slice[..8] != ASF_HDR {
                return Some("повреждённый заголовок WMV/ASF");
            }
        }
        "mts" | "m2ts" if n < 16 || (slice[0] != 0x47 && slice[4] != 0x47) => {
            return Some("повреждённый заголовок MTS/M2TS");
        }
        _ => {}
    }
    None
}

/// Walks top-level ISO-BMFF (MP4/MOV/M4V/3GP) boxes via `seek` (< 128 bytes read even on multi-GB files)
/// to catch both headerless/corrupt files and truncated videos missing the required `moov` index atom.
fn validate_isobmff_video(file: &mut File, file_len: u64) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    if file_len < 16 {
        return Some("обрезанный или пустой видеофайл");
    }
    let mut pos = 0_u64;
    let mut has_known_atom = false;
    let mut has_moov = false;
    let mut steps = 0_usize;

    while pos + 8 <= file_len && steps < 4096 {
        if file.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let mut hdr = [0_u8; 8];
        if file.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut box_size = u64::from(u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]));
        let atom = &hdr[4..8];
        let mut header_len = 8_u64;
        if box_size == 1 && pos + 16 <= file_len {
            let mut ext_sz = [0_u8; 8];
            if file.read_exact(&mut ext_sz).is_err() {
                break;
            }
            box_size = u64::from_be_bytes(ext_sz);
            header_len = 16;
        } else if box_size == 0 {
            box_size = file_len.saturating_sub(pos);
        }
        if box_size < header_len {
            break;
        }
        if matches!(
            atom,
            b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide" | b"uuid" | b"meta" | b"moof"
        ) {
            has_known_atom = true;
        }
        if atom == b"moov" {
            if pos.saturating_add(box_size) > file_len.saturating_add(64) {
                return Some("обрезанный индекс moov в MP4/MOV");
            }
            has_moov = true;
            break;
        }
        if pos.saturating_add(box_size) > file_len.saturating_add(64) {
            break;
        }
        pos = pos.saturating_add(box_size);
        steps += 1;
    }

    if !has_known_atom {
        return Some("повреждённый заголовок MP4/MOV (нет атома ftyp/moov)");
    }
    if !has_moov {
        return Some("битый MP4/MOV (отсутствует индекс moov — видео не воспроизводится)");
    }
    None
}

fn has_any_valid_image_magic(slice: &[u8]) -> bool {
    let n = slice.len();
    // JPEG (`FF D8 FF`)
    (n >= 3 && slice[0] == 0xFF && slice[1] == 0xD8 && slice[2] == 0xFF)
        // PNG (`89 50 4E 47 0D 0A 1A 0A`)
        || (n >= 8 && slice[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        // WebP (`RIFF....WEBP`)
        || (n >= 12 && &slice[..4] == b"RIFF" && &slice[8..12] == b"WEBP")
        // GIF (`GIF87a` / `GIF89a`)
        || (n >= 6 && (&slice[..6] == b"GIF87a" || &slice[..6] == b"GIF89a"))
        // BMP (`BM`)
        || (n >= 26 && &slice[..2] == b"BM")
        // TIFF (`II*\0` / `MM\0*`)
        || (n >= 4 && (&slice[..4] == b"II*\0" || &slice[..4] == b"MM\0*"))
        // HEIC / HEIF / AVIF (`....ftyp`)
        || (n >= 12 && &slice[4..8] == b"ftyp")
}

fn has_all_zero_tail(file: &mut File, file_len: u64, tail_len: usize) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let read_len = (file_len as usize).min(tail_len);
    if read_len == 0 {
        return false;
    }
    let start = file_len.saturating_sub(read_len as u64);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut buf = vec![0_u8; read_len];
    if file.read_exact(&mut buf).is_err() {
        return false;
    }
    buf.iter().all(|&b| b == 0)
}

fn tail_contains(file: &mut File, file_len: u64, tail_len: usize, needle: &[u8]) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let read_len = (file_len as usize).min(tail_len);
    if read_len < needle.len() {
        return false;
    }
    let start = file_len.saturating_sub(read_len as u64);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut buf = vec![0_u8; read_len];
    if file.read_exact(&mut buf).is_err() {
        return false;
    }
    buf.windows(needle.len()).any(|w| w == needle)
}

/// Fast container-header integrity check for MP4/MOV, AVI, and MKV/WebM videos.
pub fn verify_video_header(path: &Path, ext: &str) -> Result<(), &'static str> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if let Some(reason) = detect_broken_file_reason(path, ext, size, true) {
        return Err(reason);
    }
    Ok(())
}

/// Groups potentially duplicate/re-encoded videos sharing capture timestamp (±2s) or base stem across formats.
fn find_similar_videos(files: &[FileItem]) -> Vec<SimilarVideoGroup> {
    let mut by_key: HashMap<String, Vec<FileItem>> = HashMap::new();
    for item in files {
        if item.subcategory != "Видео" {
            continue;
        }
        let key = if let Some(dt) = item.date_taken {
            format!("ts:{}", dt.timestamp() / 2)
        } else {
            let stem = item
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&item.name)
                .to_ascii_lowercase();
            format!("stem:{stem}")
        };
        by_key.entry(key).or_default().push(item.clone());
    }
    let mut out = Vec::new();
    for (_, mut list) in by_key {
        if list.len() < 2 {
            continue;
        }
        let distinct_sizes: std::collections::HashSet<u64> = list.iter().map(|f| f.size).collect();
        let distinct_exts: std::collections::HashSet<&str> =
            list.iter().map(|f| f.extension.as_str()).collect();
        if distinct_sizes.len() > 1 || distinct_exts.len() > 1 {
            list.sort_by_key(|a| std::cmp::Reverse(a.size));
            let label = list
                .first()
                .map_or_else(|| "Видео".to_owned(), |f| f.name.clone());
            out.push(SimilarVideoGroup { label, files: list });
        }
    }
    out
}

/// Safely COPIES (never deletes) doubtful similar photos and same-name conflicting files
/// into `<dest_root>/Сомнительные файлы/` for manual visual inspection.
pub fn export_doubtful_files(
    report: &InspectionReport,
    dest_root: &Path,
    buffer_kb: usize,
) -> Result<usize, SorterError> {
    let base = dest_root.join("Сомнительные файлы");
    let mut copied = 0_usize;

    for (idx, group) in report.similar_groups.iter().enumerate() {
        let dir = base.join("Похожие_фото").join(format!("Группа_{:03}", idx + 1));
        let mut items = vec![&group.representative];
        for (m, _) in &group.members {
            items.push(m);
        }
        for (n, item) in items.into_iter().enumerate() {
            if item.path.exists() {
                let dst = dir.join(format!("{:02}_{}", n + 1, item.name));
                copy_with_buffer(&item.path, &dst, buffer_kb)?;
                copied += 1;
            }
        }
    }

    for (idx, group) in report.same_name_groups.iter().enumerate() {
        let dir = base
            .join("Одинаковые_имена")
            .join(format!("Группа_{:03}", idx + 1));
        for (n, item) in group.files.iter().enumerate() {
            if item.path.exists() {
                let dst = dir.join(format!("{:02}_{}", n + 1, item.name));
                copy_with_buffer(&item.path, &dst, buffer_kb)?;
                copied += 1;
            }
        }
    }

    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;
    use image::{Rgb, RgbImage};
    use tempfile::TempDir;

    fn make_item(path: PathBuf, name: &str, ext: &str, size: u64, cat: CategoryId) -> FileItem {
        let now = Local::now();
        FileItem {
            path,
            name: name.to_owned(),
            size,
            extension: ext.to_owned(),
            modified_time: now,
            created_time: now,
            relative_parent: None,
            is_hidden: false,
            is_system: false,
            category: cat,
            subcategory: String::new(),
            date_taken: None,
            error: None,
        }
    }

    #[test]
    fn finds_similar_resized_images_broken_zip_and_exports_doubtful_files() {
        let dir = TempDir::new().expect("tempdir");
        let p1 = dir.path().join("pic1.png");
        let p2 = dir.path().join("pic2.png");
        let bad_zip = dir.path().join("corrupt.zip");
        let dup_a = dir.path().join("a").join("clip.mp4");
        let dup_b = dir.path().join("b").join("clip.mp4");
        std::fs::create_dir_all(dup_a.parent().expect("p")).expect("mkdir");
        std::fs::create_dir_all(dup_b.parent().expect("p")).expect("mkdir");

        let mut img = RgbImage::new(32, 32);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = Rgb([(x * 7) as u8, (y * 7) as u8, ((x + y) * 3) as u8]);
        }
        img.save(&p1).expect("save p1");
        let resized =
            image::DynamicImage::ImageRgb8(img).resize_exact(16, 16, FilterType::Triangle);
        resized.save(&p2).expect("save p2");
        std::fs::write(&bad_zip, b"not-a-valid-zip").expect("write bad zip");
        std::fs::write(&dup_a, b"\x00\x00\x00\x10ftypisom\x00\x00\x02\x00\x00\x00\x00\x08moov").expect("write dup_a");
        std::fs::write(&dup_b, b"\x00\x00\x00\x10ftypisom\x00\x00\x02\x00\x00\x00\x00\x0cmoov1234").expect("write dup_b");

        let items = vec![
            make_item(p1, "pic1.png", "png", 100, CategoryId::PhotoVideo),
            make_item(p2, "pic2.png", "png", 90, CategoryId::PhotoVideo),
            make_item(bad_zip, "corrupt.zip", "zip", 15, CategoryId::Archives),
            make_item(dup_a, "clip.mp4", "mp4", 21, CategoryId::PhotoVideo),
            make_item(dup_b, "clip.mp4", "mp4", 28, CategoryId::PhotoVideo),
        ];

        let report = run_quality_inspection(&items, 2);
        assert_eq!(report.checked_images, 2);
        assert_eq!(report.similar_groups.len(), 1);
        assert_eq!(report.same_name_groups.len(), 1);
        assert_eq!(report.broken_files.len(), 1);

        let dest = dir.path().join("archive_out");
        let copied = export_doubtful_files(&report, &dest, 64).expect("export");
        assert_eq!(copied, 4);
        assert!(dest.join("Сомнительные файлы").join("Похожие_фото").join("Группа_001").exists());
        assert!(dest.join("Сомнительные файлы").join("Одинаковые_имена").join("Группа_001").exists());
    }

    #[test]
    fn ranks_raw_and_larger_files_higher_in_quality() {
        let dir = TempDir::new().expect("tempdir");
        let raw = make_item(dir.path().join("a.cr2"), "a.cr2", "cr2", 5_000, CategoryId::PhotoVideo);
        let png = make_item(dir.path().join("b.png"), "b.png", "png", 8_000, CategoryId::PhotoVideo);
        let jpg_big = make_item(dir.path().join("c.jpg"), "c.jpg", "jpg", 4_000, CategoryId::PhotoVideo);
        let jpg_small = make_item(dir.path().join("d.jpg"), "d.jpg", "jpg", 500, CategoryId::PhotoVideo);
        assert!(image_quality_score(&raw) > image_quality_score(&png));
        assert!(image_quality_score(&png) > image_quality_score(&jpg_big));
        assert!(image_quality_score(&jpg_big) > image_quality_score(&jpg_small));
    }

    #[test]
    fn detects_broken_video_headers() {
        let dir = TempDir::new().expect("tempdir");
        let bad_mp4 = dir.path().join("broken.mp4");
        std::fs::write(&bad_mp4, b"garbage-bytes-not-mp4-container").expect("write");
        let item = make_item(bad_mp4, "broken.mp4", "mp4", 31, CategoryId::PhotoVideo);
        let report = run_quality_inspection(&[item], 2);
        assert_eq!(report.broken_files.len(), 1);

        // Truncated MP4 with valid `ftyp` + `mdat` but missing `moov` index must be flagged as broken
        let trunc_mp4 = dir.path().join("truncated_no_moov.mp4");
        let mut trunc = Vec::new();
        trunc.extend_from_slice(&20_u32.to_be_bytes());
        trunc.extend_from_slice(b"ftypisom\0\0\0\0");
        trunc.extend_from_slice(&32_u32.to_be_bytes());
        trunc.extend_from_slice(b"mdat");
        trunc.extend_from_slice(&[0xAA_u8; 24]);
        std::fs::write(&trunc_mp4, &trunc).expect("write trunc mp4");
        assert!(detect_broken_file_reason(&trunc_mp4, "mp4", trunc.len() as u64, true).is_some());

        // Valid MP4 with `ftyp` + `moov` passes
        let good_mp4 = dir.path().join("valid.mp4");
        let mut good = Vec::new();
        good.extend_from_slice(&16_u32.to_be_bytes());
        good.extend_from_slice(b"ftypisom\0\0\0\0");
        good.extend_from_slice(&16_u32.to_be_bytes());
        good.extend_from_slice(b"moov\0\0\0\0\0\0\0\0");
        std::fs::write(&good_mp4, &good).expect("write good mp4");
        assert!(detect_broken_file_reason(&good_mp4, "mp4", good.len() as u64, true).is_none());

        // Truncated PNG missing IEND must be flagged as broken
        let bad_png = dir.path().join("trunc.png");
        std::fs::write(&bad_png, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01").expect("write png");
        assert!(detect_broken_file_reason(&bad_png, "png", 24, true).is_some());

        // Valid WebP saved with a `.jpg` extension (common from messengers/browsers) must NOT be flagged as broken
        let webp_as_jpg = dir.path().join("telegram_photo.jpg");
        std::fs::write(&webp_as_jpg, b"RIFF\x20\x00\x00\x00WEBPVP8 \x14\x00\x00\x00").expect("write webp");
        assert!(detect_broken_file_reason(&webp_as_jpg, "jpg", 20, true).is_none());
    }
}
