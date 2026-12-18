use crate::domain::entities::{CategoryId, FileItem, HashAlgorithm, KeepStrategy};
use crate::infrastructure::cache::ScanCache;
use md5::Md5;
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use xxhash_rust::xxh64::Xxh64;

const FAST_CHUNK_BYTES: usize = 8192;

/// Computes full streaming BLAKE3 hex digest for byte-for-byte copy verification.
pub fn compute_blake3_hex(path: &Path, buf_kb: usize) -> Option<String> {
    let buf_size = buf_kb.clamp(32, 4096) * 1024;
    hash_full(path, HashAlgorithm::Blake3, buf_size)
}

/// A group of duplicate files (`keep` + `duplicates` to remove).
#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub hash_hex: String,
    pub keep: FileItem,
    pub duplicates: Vec<FileItem>,
}

/// Finds duplicate file groups using `fclones`-style 3-stage funnel:
/// 1. Group by exact file size (skipping unique sizes and 0-byte files).
/// 2. Quick head + tail fingerprint (first 8 KB + last 8 KB) to eliminate large media/archive false positives.
/// 3. Parallel full hashing (`xxh64`, `blake3`, `sha256`, or `md5`) bounded by `thread_count`.
#[must_use]
pub fn find_duplicates(
    files: &[FileItem],
    strategy: KeepStrategy,
    algorithm: HashAlgorithm,
    buffer_kb: usize,
    thread_count: usize,
    protect_unknown: bool,
) -> Vec<DuplicateGroup> {
    find_duplicates_with_cache(
        files,
        strategy,
        algorithm,
        buffer_kb,
        thread_count,
        protect_unknown,
        None,
    )
}

/// Finds duplicate file groups using `fclones`-style 3-stage funnel and optional SQLite hash cache.
#[must_use]
pub fn find_duplicates_with_cache(
    files: &[FileItem],
    strategy: KeepStrategy,
    algorithm: HashAlgorithm,
    buffer_kb: usize,
    thread_count: usize,
    protect_unknown: bool,
    cache_dir: Option<&Path>,
) -> Vec<DuplicateGroup> {
    find_duplicates_with_progress(
        files,
        strategy,
        algorithm,
        buffer_kb,
        thread_count,
        protect_unknown,
        cache_dir,
        None,
        None,
    )
}

pub type DedupProgressCb<'a> = &'a (dyn Fn(usize, usize, u64, &Path) + Sync);

#[allow(clippy::too_many_arguments)]
pub fn find_duplicates_with_progress(
    files: &[FileItem],
    strategy: KeepStrategy,
    algorithm: HashAlgorithm,
    buffer_kb: usize,
    thread_count: usize,
    protect_unknown: bool,
    cache_dir: Option<&Path>,
    should_stop: Option<&(dyn Fn() -> bool + Sync)>,
    on_progress: Option<DedupProgressCb<'_>>,
) -> Vec<DuplicateGroup> {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    let mut by_size: HashMap<u64, Vec<&FileItem>> = HashMap::new();
    for item in files {
        if item.size == 0 {
            continue;
        }
        if protect_unknown && item.category == CategoryId::Other {
            continue;
        }
        by_size.entry(item.size).or_default().push(item);
    }

    let size_candidates: Vec<Vec<&FileItem>> = by_size
        .into_values()
        .filter(|group| group.len() > 1)
        .collect();

    // Stage 2: parallel quick head + tail fingerprint (fclones/Czkawka style)
    let stage2_items: Vec<&FileItem> = size_candidates.into_iter().flatten().collect();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(thread_count.clamp(1, 32))
        .build()
        .ok();

    let s2_total = stage2_items.len().max(1);
    let s2_done = AtomicUsize::new(0);
    let run_stage2 = || {
        stage2_items
            .par_iter()
            .filter_map(|&item| {
                if should_stop.is_some_and(|f| f()) {
                    return None;
                }
                let res = hash_head_and_tail(&item.path, item.size).map(|h| ((item.size, h), item));
                let done = s2_done.fetch_add(1, Ordering::Relaxed) + 1;
                if let Some(cb) = on_progress
                    && (done.is_multiple_of(25) || done == s2_total)
                {
                    cb(done, s2_total, (done as u64).saturating_mul(131_072), &item.path);
                }
                res
            })
            .collect::<Vec<((u64, u64), &FileItem)>>()
    };
    let sampled = match &pool {
        Some(p) => p.install(run_stage2),
        None => run_stage2(),
    };

    if should_stop.is_some_and(|f| f()) {
        return Vec::new();
    }

    let mut by_sample: HashMap<(u64, u64), Vec<&FileItem>> = HashMap::new();
    for (key, item) in sampled {
        by_sample.entry(key).or_default().push(item);
    }

    // Stage 3: size-ascending (fast 99% small files first, heavy videos last), then path-sorted
    let buf_bytes = buffer_kb.clamp(32, 4096) * 1024;
    let mut items_to_hash: Vec<&FileItem> = by_sample
        .into_values()
        .filter(|sub| sub.len() > 1)
        .flatten()
        .collect();
    items_to_hash.sort_unstable_by(|a, b| a.size.cmp(&b.size).then_with(|| a.path.cmp(&b.path)));

    let algo_key = match algorithm {
        HashAlgorithm::XxHash64 => "xxh64",
        HashAlgorithm::Blake3 => "blake3",
        HashAlgorithm::Sha256 => "sha256",
        HashAlgorithm::Md5 => "md5",
    };

    let mut hash_cache = cache_dir.and_then(|dir| ScanCache::open_hash_cache(dir).ok());
    let mut cached_hits: Vec<(String, &FileItem)> = Vec::new();
    let mut cache_misses: Vec<&FileItem> = Vec::new();

    if let Some(cache) = &hash_cache {
        for &item in &items_to_hash {
            let mtime_secs = item.modified_time.timestamp() as f64
                + f64::from(item.modified_time.timestamp_subsec_nanos()) / 1e9;
            if let Ok(Some(h)) = cache.get_hash(&item.path, algo_key, mtime_secs, item.size) {
                cached_hits.push((h, item));
            } else {
                cache_misses.push(item);
            }
        }
    } else {
        cache_misses = items_to_hash;
    }

    let s3_total = cache_misses.len().max(1);
    let s3_done = AtomicUsize::new(0);
    let s3_bytes = AtomicU64::new(0);
    let run_par = || {
        cache_misses
            .par_iter()
            .filter_map(|&item| {
                if should_stop.is_some_and(|f| f()) {
                    return None;
                }
                let res = hash_full(&item.path, algorithm, buf_bytes).map(|h| (h, item));
                let done = s3_done.fetch_add(1, Ordering::Relaxed) + 1;
                let bytes = s3_bytes.fetch_add(item.size, Ordering::Relaxed) + item.size;
                if let Some(cb) = on_progress
                    && (done.is_multiple_of(16) || item.size >= 4 * 1024 * 1024 || done == s3_total)
                {
                    cb(done, s3_total, bytes, &item.path);
                }
                res
            })
            .collect::<Vec<(String, &FileItem)>>()
    };

    let newly_hashed = match &pool {
        Some(p) => p.install(run_par),
        None => run_par(),
    };

    if should_stop.is_some_and(|f| f()) {
        return Vec::new();
    }

    if let Some(cache) = &mut hash_cache
        && !newly_hashed.is_empty()
    {
        let batch: Vec<(std::path::PathBuf, f64, u64, String)> = newly_hashed
            .iter()
            .map(|(h, item)| {
                let mtime_secs = item.modified_time.timestamp() as f64
                    + f64::from(item.modified_time.timestamp_subsec_nanos()) / 1e9;
                (item.path.clone(), mtime_secs, item.size, h.clone())
            })
            .collect();
        let _ = cache.upsert_hashes_batch(algo_key, &batch);
    }

    let mut hashed = cached_hits;
    hashed.extend(newly_hashed);

    let mut by_full: HashMap<(u64, String), Vec<FileItem>> = HashMap::new();
    for (h, item) in hashed {
        by_full.entry((item.size, h)).or_default().push(item.clone());
    }

    let mut groups = Vec::new();
    for ((_, hash_hex), mut group) in by_full {
        if group.len() < 2 {
            continue;
        }
        let keep_idx = select_keep_index(&group, strategy);
        let keep = group.swap_remove(keep_idx);
        groups.push(DuplicateGroup {
            hash_hex,
            keep,
            duplicates: group,
        });
    }
    groups
}

/// Computes a fast `xxh64` over the first 8 KB and (when larger than 16 KB) the last 8 KB.
fn hash_head_and_tail(path: &Path, file_size: u64) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Xxh64::new(0);
    let mut buf = [0_u8; FAST_CHUNK_BYTES];

    let n_head = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n_head]);

    if file_size > (FAST_CHUNK_BYTES as u64) * 2 {
        let tail_offset = file_size.saturating_sub(FAST_CHUNK_BYTES as u64);
        if file.seek(SeekFrom::Start(tail_offset)).is_ok()
            && let Ok(n_tail) = file.read(&mut buf)
        {
            hasher.update(&buf[..n_tail]);
        }
    }
    Some(hasher.digest())
}

fn hash_full(path: &Path, algorithm: HashAlgorithm, buf_size: usize) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(buf_size, file);
    let mut buf = vec![0_u8; buf_size];

    match algorithm {
        HashAlgorithm::XxHash64 => {
            let mut hasher = Xxh64::new(0);
            loop {
                let n = reader.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Some(format!("{:016x}", hasher.digest()))
        }
        HashAlgorithm::Blake3 => {
            let mut hasher = blake3::Hasher::new();
            loop {
                let n = reader.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Some(hasher.finalize().to_hex().to_string())
        }
        HashAlgorithm::Sha256 => {
            let mut hasher = Sha256::new();
            loop {
                let n = reader.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Some(bytes_to_hex(&hasher.finalize()))
        }
        HashAlgorithm::Md5 => {
            let mut hasher = Md5::new();
            loop {
                let n = reader.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Some(bytes_to_hex(&hasher.finalize()))
        }
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Selects the index of the file to keep using Version 1's exact rules.
#[must_use]
pub fn select_keep_index(group: &[FileItem], strategy: KeepStrategy) -> usize {
    if group.is_empty() {
        return 0;
    }
    match strategy {
        KeepStrategy::First => 0,
        KeepStrategy::Newest => group
            .iter()
            .enumerate()
            .max_by_key(|(_, f)| f.modified_time)
            .map_or(0, |(i, _)| i),
        KeepStrategy::Oldest => group
            .iter()
            .enumerate()
            .min_by_key(|(_, f)| (f.modified_time, f.path.as_os_str().len()))
            .map_or(0, |(i, _)| i),
        KeepStrategy::Largest => group
            .iter()
            .enumerate()
            .max_by_key(|(_, f)| f.size)
            .map_or(0, |(i, _)| i),
        KeepStrategy::BestQuality => {
            group
                .iter()
                .enumerate()
                .max_by_key(|(_, f)| {
                    // Rule #1 & Rule 3: preserve the version with the earliest authentic timestamp
                    // across ALL categories (`EXIF/container/filename -> created -> modified`).
                    let ts = f.date_taken.unwrap_or(f.created_time);
                    (
                        std::cmp::Reverse(ts.timestamp()),
                        score_filename_quality(&f.name),
                        std::cmp::Reverse(f.path.as_os_str().len()),
                    )
                })
                .map_or(0, |(i, _)| i)
        }
    }
}

/// Filename quality tie-breaker when timestamps are identical.
#[must_use]
fn score_filename_quality(name: &str) -> i32 {
    let lower = name.to_ascii_lowercase();
    let mut score = 100_i32;
    if lower.contains(" копия") || lower.contains(" copy") {
        score -= 50;
    }
    if lower.contains('(') && lower.contains(')') {
        score -= 40;
    }
    if lower.starts_with('~')
        || lower.starts_with('.')
        || lower.ends_with(".tmp")
        || lower.ends_with(".temp")
    {
        score -= 30;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn make_item(path: PathBuf, name: &str, size: u64) -> FileItem {
        let now = Local::now();
        FileItem {
            path,
            name: name.to_owned(),
            size,
            extension: "txt".to_owned(),
            modified_time: now,
            created_time: now,
            relative_parent: None,
            is_hidden: false,
            is_system: false,
            category: CategoryId::Documents,
            subcategory: "Текстовые документы".to_owned(),
            date_taken: None,
            error: None,
        }
    }

    #[test]
    fn best_quality_and_all_hash_algorithms_detect_duplicates() {
        let dir = TempDir::new().expect("tempdir");
        let p1 = dir.path().join("photo (1).jpg");
        let p2 = dir.path().join("vacation_sunset.jpg");
        std::fs::write(&p1, b"identical-payload-12345").expect("write");
        std::fs::write(&p2, b"identical-payload-12345").expect("write");

        let items = vec![
            make_item(p1, "photo (1).jpg", 23),
            make_item(p2.clone(), "vacation_sunset.jpg", 23),
        ];
        for algo in [
            HashAlgorithm::XxHash64,
            HashAlgorithm::Blake3,
            HashAlgorithm::Sha256,
            HashAlgorithm::Md5,
        ] {
            let groups = find_duplicates(&items, KeepStrategy::BestQuality, algo, 64, 2, false);
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].keep.path, p2);
            assert_eq!(groups[0].duplicates.len(), 1);
        }
    }

    #[test]
    fn head_and_tail_distinguishes_same_header_different_tail() {
        let dir = TempDir::new().expect("tempdir");
        let p1 = dir.path().join("vid1.mp4");
        let p2 = dir.path().join("vid2.mp4");
        let mut a = vec![0xAA_u8; 32 * 1024];
        let mut b = vec![0xAA_u8; 32 * 1024];
        a[32 * 1024 - 1] = 1;
        b[32 * 1024 - 1] = 2;
        std::fs::write(&p1, &a).expect("write a");
        std::fs::write(&p2, &b).expect("write b");

        let items = vec![
            make_item(p1, "vid1.mp4", a.len() as u64),
            make_item(p2, "vid2.mp4", b.len() as u64),
        ];
        let groups =
            find_duplicates(&items, KeepStrategy::First, HashAlgorithm::Blake3, 64, 2, false);
        assert!(groups.is_empty());
    }

    #[test]
    fn best_quality_preserves_earliest_media_original() {
        use chrono::{Duration, TimeZone};
        let dir = TempDir::new().expect("tempdir");
        let old_p = dir.path().join("IMG_2012.jpg");
        let new_p = dir.path().join("clean_name.jpg");
        std::fs::write(&old_p, b"same-photo-bytes-12345").expect("write old");
        std::fs::write(&new_p, b"same-photo-bytes-12345").expect("write new");

        let dt_2012 = Local.with_ymd_and_hms(2012, 5, 10, 14, 0, 0).single().expect("dt");
        let dt_2022 = dt_2012 + Duration::days(3650);

        let mut i1 = make_item(old_p.clone(), "IMG_2012.jpg", 22);
        i1.category = CategoryId::PhotoVideo;
        i1.date_taken = Some(dt_2012);

        let mut i2 = make_item(new_p, "clean_name.jpg", 22);
        i2.category = CategoryId::PhotoVideo;
        i2.date_taken = Some(dt_2022);

        let groups = find_duplicates(
            &[i2, i1],
            KeepStrategy::BestQuality,
            HashAlgorithm::Blake3,
            64,
            2,
            false,
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].keep.path, old_p);
    }
}
