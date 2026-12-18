use crate::domain::categories::MIN_ARCHIVE_YEAR;
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, Timelike, TimeZone};
use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Seconds between Mac epoch (1904-01-01) and Unix epoch (1970-01-01).
const MAC_TO_UNIX_EPOCH_SECS: u64 = 2_082_844_800;

/// Audio technical and tag metadata for `PreviewDialog`.
#[derive(Debug, Clone, Default)]
pub struct AudioSummary {
    pub duration_secs: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub genre: Option<String>,
}

/// Reads the **earliest confirmed** internal capture/creation date for media files strictly from
/// the file's own embedded metadata/container headers (NEVER from the filename):
/// 1. EXIF (`DateTimeOriginal` / `DateTimeDigitized` / `DateTime`, with `SubSecTime*` milliseconds)
/// 2. Embedded XMP (`exif:DateTimeOriginal`, `photoshop:DateCreated`, `xmp:CreateDate`) & PNG `tEXt Creation Time`
/// 3. Container metadata (`MP4/MOV mvhd + QuickTime creationdate/©day`, `RIFF AVI IDIT`, `MKV/WebM DateUTC`, `WMV/ASF`, `.MOI`)
///
/// Rejects dead-battery camera default dates (`1970`, `1980-01-01`, `2000-01-01`, etc.) and picks
/// the **earliest** plausible internal timestamp so copies or renamed files never override the true original date.
#[must_use]
pub fn read_media_date(
    path: &Path,
    preserve_exif: bool,
    _mtime: DateTime<Local>,
    _created: DateTime<Local>,
) -> Option<DateTime<Local>> {
    let mut candidates: Vec<DateTime<Local>> = Vec::with_capacity(8);

    if preserve_exif {
        if let Some(dt) = read_exif_date(path) {
            candidates.push(dt);
        }
        if let Some(dt) = read_embedded_xmp_or_png_date(path) {
            candidates.push(dt);
        }
    }
    if let Some(dt) = read_mp4_creation_date(path) {
        candidates.push(dt);
    }
    if let Some(dt) = read_avi_idit_date(path) {
        candidates.push(dt);
    }
    if let Some(dt) = read_mkv_creation_date(path) {
        candidates.push(dt);
    }
    if let Some(dt) = read_asf_creation_date(path) {
        candidates.push(dt);
    }
    if let Some(dt) = read_moi_sidecar_date(path) {
        candidates.push(dt);
    }

    candidates
        .into_iter()
        .filter(|&d| !is_suspicious_camera_date(d))
        .min()
}

/// Resolves the best presumed date (`audio tag -> earliest(created, modified) -> now`)
/// without reading dates from the filename.
#[must_use]
pub fn resolve_presumed_date(
    path: &Path,
    mtime: DateTime<Local>,
    created: DateTime<Local>,
) -> DateTime<Local> {
    if let Some(dt) = read_audio_tag_date(path).filter(|&d| !is_suspicious_camera_date(d)) {
        return dt;
    }
    match (
        !is_suspicious_camera_date(created),
        !is_suspicious_camera_date(mtime),
    ) {
        (true, true) => created.min(mtime),
        (true, false) => created,
        (false, true) => mtime,
        (false, false) => Local::now(),
    }
}

/// Detects common dead-battery camera factory reset dates or out-of-range timestamps.
#[must_use]
pub fn is_suspicious_camera_date(dt: DateTime<Local>) -> bool {
    let year = dt.year();
    let max_year = Local::now().year() + 1;
    if !(MIN_ARCHIVE_YEAR..=max_year).contains(&year) {
        return true;
    }
    let is_midnight = dt.hour() == 0 && dt.minute() == 0 && dt.second() == 0;
    let is_jan1 = dt.month() == 1 && dt.day() == 1;
    // Classic dead-battery camera / DOS epoch defaults (1980-01-01 00:00:00, 1998..=2016 Jan 1 00:00:00, or 2000-01-01)
    (is_jan1 && year == 2000)
        || (is_jan1 && is_midnight && (year == 1980 || matches!(year, 1998..=2016)))
}

/// Returns up to 10 human-readable EXIF `(tag_name, value)` pairs for `PreviewDialog`.
#[must_use]
pub fn read_exif_summary(path: &Path) -> Vec<(String, String)> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut reader = BufReader::new(file);
    let Ok(exif_data) = exif::Reader::new().read_from_container(&mut reader) else {
        return Vec::new();
    };

    let priority_tags = [
        exif::Tag::DateTimeOriginal,
        exif::Tag::Make,
        exif::Tag::Model,
        exif::Tag::LensModel,
        exif::Tag::ExposureTime,
        exif::Tag::FNumber,
        exif::Tag::PhotographicSensitivity,
        exif::Tag::FocalLength,
        exif::Tag::PixelXDimension,
        exif::Tag::PixelYDimension,
    ];

    let mut out = Vec::new();
    for tag in priority_tags {
        if let Some(field) = exif_data.get_field(tag, exif::In::PRIMARY) {
            out.push((
                tag.to_string(),
                field.display_value().with_unit(&exif_data).to_string(),
            ));
        }
    }
    out
}

/// Reads audio technical properties and ID3/Vorbis/MP4 tags via `lofty` for `PreviewDialog`.
#[must_use]
pub fn read_audio_summary(path: &Path) -> Option<AudioSummary> {
    let tagged = lofty::read_from_path(path).ok()?;
    let props = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

    Some(AudioSummary {
        duration_secs: props.duration().as_secs(),
        bitrate_kbps: props.audio_bitrate(),
        sample_rate_hz: props.sample_rate(),
        title: tag.and_then(|t| t.title().map(|s| s.into_owned())),
        artist: tag.and_then(|t| t.artist().map(|s| s.into_owned())),
        album: tag.and_then(|t| t.album().map(|s| s.into_owned())),
        year: tag.and_then(Accessor::year),
        genre: tag.and_then(|t| t.genre().map(|s| s.into_owned())),
    })
}

fn read_exif_date(path: &Path) -> Option<DateTime<Local>> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let exif_data = exif::Reader::new().read_from_container(&mut reader).ok()?;

    let subsec_ms = [
        exif::Tag::SubSecTimeOriginal,
        exif::Tag::SubSecTimeDigitized,
        exif::Tag::SubSecTime,
    ]
    .into_iter()
    .find_map(|tag| {
        exif_data
            .get_field(tag, exif::In::PRIMARY)
            .and_then(|f| parse_subsec_millis(&f.display_value().to_string()))
    });

    let mut earliest: Option<DateTime<Local>> = None;
    for tag in [
        exif::Tag::DateTimeOriginal,
        exif::Tag::DateTimeDigitized,
        exif::Tag::DateTime,
    ] {
        if let Some(field) = exif_data.get_field(tag, exif::In::PRIMARY) {
            let text = field.display_value().to_string();
            if let Some(mut dt) = parse_exif_datetime(&text)
                && !is_suspicious_camera_date(dt)
            {
                if let Some(ms) = subsec_ms
                    && let Some(with_ms) = dt.with_nanosecond(u32::from(ms) * 1_000_000)
                {
                    dt = with_ms;
                }
                earliest = Some(earliest.map_or(dt, |cur| cur.min(dt)));
            }
        }
    }
    earliest
}

fn parse_subsec_millis(raw: &str) -> Option<u16> {
    let digits: String = raw
        .trim()
        .trim_matches('"')
        .chars()
        .take_while(char::is_ascii_digit)
        .take(3)
        .collect();
    if digits.is_empty() {
        return None;
    }
    let padded = format!("{digits:0<3}");
    padded.parse::<u16>().ok().filter(|&ms| ms < 1000)
}

/// Reads `DateUTC` (EBML ID `0x4461`) from Matroska (`.mkv`) and `.webm` containers.
fn read_mkv_creation_date(path: &Path) -> Option<DateTime<Local>> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "mkv" | "mk3d" | "webm") {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0_u8; 65_536];
    let n = file.read(&mut buf).ok()?;
    let slice = &buf[..n];
    // EBML header magic `1A 45 DF A3`
    if slice.len() < 16 || slice[..4] != [0x1A, 0x45, 0xDF, 0xA3] {
        return None;
    }
    // `DateUTC` element: ID `0x44 0x61`, VINT size `0x88` (8 bytes), followed by big-endian i64 nanoseconds since 2001-01-01T00:00:00Z
    for pos in 4..slice.len().saturating_sub(11) {
        if slice[pos] == 0x44 && slice[pos + 1] == 0x61 && slice[pos + 2] == 0x88 {
            let raw = i64::from_be_bytes(slice[pos + 3..pos + 11].try_into().ok()?);
            let secs_since_2001 = raw.div_euclid(1_000_000_000);
            // 2001-01-01T00:00:00Z in Unix epoch = 978_307_200
            let unix_secs = 978_307_200_i64.checked_add(secs_since_2001)?;
            let utc = DateTime::from_timestamp(unix_secs, 0)?;
            return Some(utc.with_timezone(&Local));
        }
    }
    None
}

/// Reads creation FILETIME from Windows Media (`.wmv`, `.asf`, `.wma`) File Properties Object.
fn read_asf_creation_date(path: &Path) -> Option<DateTime<Local>> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "wmv" | "asf") {
        return None;
    }
    // ASF File Properties Object GUID: 8CABDCA1-A947-11CF-8EE4-00C00C205365
    const FILE_PROPS_GUID: [u8; 16] = [
        0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11, 0x8E, 0xE4, 0x00, 0xC0, 0x0C, 0x20, 0x53,
        0x65,
    ];
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0_u8; 16_384];
    let n = file.read(&mut buf).ok()?;
    let slice = &buf[..n];
    // Creation Date is at offset 40..48 inside File Properties Object (after 16B GUID + 8B size + 16B File ID)
    let pos = slice.windows(16).position(|w| w == FILE_PROPS_GUID)?;
    let ft_start = pos.checked_add(40)?;
    let ft_bytes: [u8; 8] = slice.get(ft_start..ft_start + 8)?.try_into().ok()?;
    let filetime = u64::from_le_bytes(ft_bytes);
    // Windows FILETIME (100ns intervals since 1601-01-01) -> Unix epoch (11_644_473_600 secs later)
    let unix_secs = i64::try_from(filetime / 10_000_000).ok()?.checked_sub(11_644_473_600)?;
    let utc = DateTime::from_timestamp(unix_secs, 0)?;
    Some(utc.with_timezone(&Local))
}

fn local_from_naive(naive: NaiveDateTime) -> Option<DateTime<Local>> {
    Local.from_local_datetime(&naive).earliest()
}

fn parse_exif_datetime(raw: &str) -> Option<DateTime<Local>> {
    let cleaned = raw.trim().trim_matches('"');
    if let Ok(dt) = DateTime::parse_from_rfc3339(cleaned) {
        return Some(dt.with_timezone(&Local));
    }
    // Strip optional fractional seconds or timezone suffix if EXIF contains e.g. `2023:05:28 20:28:54+03:00`
    let base = cleaned.get(..19).unwrap_or(cleaned);
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y:%m:%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y:%m:%dT%H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(base, fmt)
            && let Some(local_dt) = local_from_naive(naive)
        {
            return Some(local_dt);
        }
    }
    None
}

/// Reads embedded XMP (`exif:DateTimeOriginal`, `photoshop:DateCreated`, `xmp:CreateDate`)
/// or PNG `tEXt Creation Time` from image headers when EXIF is absent or stripped.
pub fn read_embedded_xmp_or_png_date(path: &Path) -> Option<DateTime<Local>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    if !matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "heic" | "heif" | "dng" | "cr2" | "nef" | "arw"
    ) {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0_u8; 65_536];
    let n = file.read(&mut buf).ok()?;
    let slice = &buf[..n];
    let text = String::from_utf8_lossy(slice);
    let mut earliest: Option<DateTime<Local>> = None;

    for marker in [
        "exif:DateTimeOriginal>",
        "exif:DateTimeOriginal=\"",
        "photoshop:DateCreated>",
        "photoshop:DateCreated=\"",
        "xmp:CreateDate>",
        "xmp:CreateDate=\"",
        "Creation Time\0",
        "Creation time\0",
    ] {
        let mut search_from = 0;
        while let Some(rel) = text[search_from..].find(marker) {
            let start = search_from + rel + marker.len();
            search_from = start;
            let tail = &text[start..];
            let end = tail
                .find(['<', '"', '\0', '\r', '\n'])
                .unwrap_or_else(|| tail.len().min(32))
                .min(32);
            let candidate = tail[..end].trim();
            if let Some(dt) = parse_iso_or_xmp_datetime(candidate)
                && !is_suspicious_camera_date(dt)
            {
                earliest = Some(earliest.map_or(dt, |cur| cur.min(dt)));
            }
        }
    }
    earliest
}

fn parse_iso_or_xmp_datetime(raw: &str) -> Option<DateTime<Local>> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Local));
    }
    // Handle QuickTime / XMP offsets without colon like `+0300`
    if let Ok(dt) = DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%z") {
        return Some(dt.with_timezone(&Local));
    }
    if let Some(dt) = parse_exif_datetime(s) {
        return Some(dt);
    }
    if let Ok(date) = NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d")
        && let Some(naive) = date.and_hms_opt(0, 0, 0)
    {
        return local_from_naive(naive);
    }
    None
}

/// Reads `IDIT` digitization/capture date from vintage RIFF AVI files (Canon/Nikon/Casio/MiniDV).
pub fn read_avi_idit_date(path: &Path) -> Option<DateTime<Local>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    if ext != "avi" {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0_u8; 2 * 1024 * 1024];
    let n = file.read(&mut buf).ok()?;
    let slice = &buf[..n];
    if slice.len() < 12 || &slice[0..4] != b"RIFF" || &slice[8..12] != b"AVI " {
        return None;
    }

    let pos = slice.windows(4).position(|w| w == b"IDIT")?;
    if pos + 8 > slice.len() {
        return None;
    }
    let chunk_len = u32::from_le_bytes([
        slice[pos + 4],
        slice[pos + 5],
        slice[pos + 6],
        slice[pos + 7],
    ]) as usize;
    let end = (pos + 8 + chunk_len.min(64)).min(slice.len());
    let raw = std::str::from_utf8(&slice[pos + 8..end])
        .ok()?
        .trim_matches(['\0', ' ', '\r', '\n']);

    for fmt in [
        "%a %b %e %H:%M:%S %Y",
        "%a %b %d %H:%M:%S %Y",
        "%Y-%m-%d %H:%M:%S",
        "%Y/%m/%d %H:%M:%S",
        "%Y:%m:%d %H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(raw, fmt)
            && let Some(dt) = local_from_naive(naive)
        {
            return Some(dt);
        }
    }
    None
}

/// Reads JVC/Panasonic/Canon camcorder `.MOI` date for a `.mod` (or `.moi`) file.
pub fn read_moi_sidecar_date(path: &Path) -> Option<DateTime<Local>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;

    let moi_path = if ext == "moi" {
        path.to_path_buf()
    } else if ext == "mod" {
        let upper = path.with_extension("MOI");
        let lower = path.with_extension("moi");
        if upper.exists() {
            upper
        } else if lower.exists() {
            lower
        } else {
            return None;
        }
    } else {
        return None;
    };

    let mut buf = [0_u8; 16];
    let mut file = File::open(&moi_path).ok()?;
    file.read_exact(&mut buf).ok()?;
    // MOI header: bytes 6..=7 = BE year, 8 = month, 9 = day, 10 = hour, 11 = min
    let year = i32::from(u16::from_be_bytes([buf[6], buf[7]]));
    let month = u32::from(buf[8]);
    let day = u32::from(buf[9]);
    let hour = u32::from(buf[10]);
    let min = u32::from(buf[11]);

    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let naive = date.and_hms_opt(hour.min(23), min.min(59), 0)?;
    local_from_naive(naive)
}

/// Extracts plausible dates from camera/smartphone/messenger filenames
/// (e.g. `IMG_20140715_183022.jpg`, `20090326220404.m2ts`, `VID-20160322-WA0001.mp4`,
/// `15.07.2014.jpg`, `2018-05-09 14.20.00.png`).
#[must_use]
pub fn parse_date_from_filename(path: &Path) -> Option<DateTime<Local>> {
    let stem = path.file_stem()?.to_str()?;
    // Never treat our own provisional `ПРЕДПОЛОЖИТЕЛЬНО` or synthetic `DD_MM_YYYY_00_00_00` fallback names as confirmed capture dates.
    if stem.to_uppercase().contains("ПРЕДПОЛОЖИТЕЛЬНО") || is_synthetic_midnight_fallback_stem(stem) {
        return None;
    }
    let bytes = stem.as_bytes();
    let max_year = Local::now().year() + 1;

    // Scan for every 4-digit year candidate (works for YYYY-MM-DD, YYYYMMDD, YYYYMMDDHHMMSS, and DD.MM.YYYY)
    for i in 0..bytes.len() {
        if i + 4 > bytes.len() {
            break;
        }
        // Avoid matching inside a longer digit run like a 13-digit Unix timestamp
        if i > 0 && bytes[i - 1].is_ascii_digit() {
            continue;
        }
        if !bytes[i..i + 4].iter().all(u8::is_ascii_digit) {
            continue;
        }
        let Ok(year) = stem[i..i + 4].parse::<i32>() else {
            continue;
        };
        if !(MIN_ARCHIVE_YEAR..=max_year).contains(&year) {
            continue;
        }

        // Pattern A: YYYY-MM-DD / YYYY_MM_DD / YYYY.MM.DD
        if i + 10 <= bytes.len()
            && matches!(bytes[i + 4], b'-' | b'_' | b'.')
            && bytes[i + 7] == bytes[i + 4]
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit)
            && (i + 10 == bytes.len() || !bytes[i + 10].is_ascii_digit())
            && let (Ok(m), Ok(d)) = (
                stem[i + 5..i + 7].parse::<u32>(),
                stem[i + 8..i + 10].parse::<u32>(),
            )
            && let Some(date) = NaiveDate::from_ymd_opt(year, m, d)
        {
            let (hh, mm, ss) = parse_optional_hms(stem, i + 10);
            if let Some(naive) = date.and_hms_opt(hh, mm, ss)
                && let Some(dt) = local_from_naive(naive)
            {
                return Some(dt);
            }
        }

        // Pattern B1: YYYYMMDDHHMMSS (14 contiguous digits, e.g. `20090326220404.m2ts`, `VID20230528202854.mp4`)
        if i + 14 <= bytes.len()
            && bytes[i + 4..i + 14].iter().all(u8::is_ascii_digit)
            && (i + 14 == bytes.len() || !bytes[i + 14].is_ascii_digit())
            && let (Ok(m), Ok(d), Ok(hh), Ok(mm), Ok(ss)) = (
                stem[i + 4..i + 6].parse::<u32>(),
                stem[i + 6..i + 8].parse::<u32>(),
                stem[i + 8..i + 10].parse::<u32>(),
                stem[i + 10..i + 12].parse::<u32>(),
                stem[i + 12..i + 14].parse::<u32>(),
            )
            && hh < 24
            && mm < 60
            && ss < 60
            && let Some(date) = NaiveDate::from_ymd_opt(year, m, d)
            && let Some(naive) = date.and_hms_opt(hh, mm, ss)
            && let Some(dt) = local_from_naive(naive)
        {
            return Some(dt);
        }

        // Pattern B2: YYYYMMDD (8 digits, not followed immediately by more digits)
        if i + 8 <= bytes.len()
            && bytes[i + 4..i + 8].iter().all(u8::is_ascii_digit)
            && (i + 8 == bytes.len() || !bytes[i + 8].is_ascii_digit())
            && let (Ok(m), Ok(d)) = (
                stem[i + 4..i + 6].parse::<u32>(),
                stem[i + 6..i + 8].parse::<u32>(),
            )
            && let Some(date) = NaiveDate::from_ymd_opt(year, m, d)
        {
            let (hh, mm, ss) = parse_optional_hms(stem, i + 8);
            if let Some(naive) = date.and_hms_opt(hh, mm, ss)
                && let Some(dt) = local_from_naive(naive)
            {
                return Some(dt);
            }
        }

        // Pattern C: DD.MM.YYYY / DD-MM-YYYY / DD_MM_YYYY
        if i >= 6
            && matches!(bytes[i - 4], b'.' | b'-' | b'_')
            && bytes[i - 1] == bytes[i - 4]
            && bytes[i - 6..i - 4].iter().all(u8::is_ascii_digit)
            && bytes[i - 3..i - 1].iter().all(u8::is_ascii_digit)
            && (i == 6 || !bytes[i - 7].is_ascii_digit())
            && (i + 4 == bytes.len() || !bytes[i + 4].is_ascii_digit())
            && let (Ok(d), Ok(m)) = (
                stem[i - 6..i - 4].parse::<u32>(),
                stem[i - 3..i - 1].parse::<u32>(),
            )
            && let Some(date) = NaiveDate::from_ymd_opt(year, m, d)
        {
            let (hh, mm, ss) = parse_optional_hms(stem, i + 4);
            if let Some(naive) = date.and_hms_opt(hh, mm, ss)
                && let Some(dt) = local_from_naive(naive)
            {
                return Some(dt);
            }
        }
    }
    None
}

fn is_synthetic_midnight_fallback_stem(stem: &str) -> bool {
    let b = stem.as_bytes();
    // Matches `DD_MM_YYYY_00_00_00` or `DD_MM_YYYY_00_00_00_<digits>`
    if b.len() < 19 {
        return false;
    }
    let prefix_ok = b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2] == b'_'
        && b[3].is_ascii_digit()
        && b[4].is_ascii_digit()
        && b[5] == b'_'
        && b[6..10].iter().all(u8::is_ascii_digit)
        && &b[10..19] == b"_00_00_00";
    if !prefix_ok {
        return false;
    }
    b.len() == 19 || (b[19] == b'_' && b[20..].iter().all(u8::is_ascii_digit))
}

fn parse_optional_hms(stem: &str, start: usize) -> (u32, u32, u32) {
    let bytes = stem.as_bytes();
    if start + 7 <= bytes.len()
        && matches!(bytes[start], b'_' | b'-' | b' ' | b'T' | b't')
        && bytes[start + 1..start + 7].iter().all(u8::is_ascii_digit)
        && let (Ok(h), Ok(m), Ok(s)) = (
            stem[start + 1..start + 3].parse::<u32>(),
            stem[start + 3..start + 5].parse::<u32>(),
            stem[start + 5..start + 7].parse::<u32>(),
        )
        && h < 24
        && m < 60
        && s < 60
    {
        return (h, m, s);
    }
    if start + 9 <= bytes.len()
        && matches!(bytes[start], b'_' | b'-' | b' ' | b'T' | b't')
        && matches!(bytes[start + 3], b'.' | b'-' | b'_')
        && bytes[start + 6] == bytes[start + 3]
        && bytes[start + 1..start + 3].iter().all(u8::is_ascii_digit)
        && bytes[start + 4..start + 6].iter().all(u8::is_ascii_digit)
        && bytes[start + 7..start + 9].iter().all(u8::is_ascii_digit)
        && let (Ok(h), Ok(m), Ok(s)) = (
            stem[start + 1..start + 3].parse::<u32>(),
            stem[start + 4..start + 6].parse::<u32>(),
            stem[start + 7..start + 9].parse::<u32>(),
        )
        && h < 24
        && m < 60
        && s < 60
    {
        return (h, m, s);
    }
    (0, 0, 0)
}

/// Pure-Rust ISO-BMFF (MP4/MOV/M4V/3GP/3G2/F4V) `moov -> mvhd` creation_time reader.
fn read_mp4_creation_date(path: &Path) -> Option<DateTime<Local>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)?;
    if !matches!(
        ext.as_str(),
        "mp4" | "mov" | "m4v" | "m4b" | "3gp" | "3g2" | "3gpp" | "f4v" | "mp4v" | "qt"
    ) {
        return None;
    }

    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let mut pos = 0_u64;

    while pos + 8 <= file_len {
        file.seek(SeekFrom::Start(pos)).ok()?;
        let mut hdr = [0_u8; 8];
        file.read_exact(&mut hdr).ok()?;
        let mut size = u64::from(u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]));
        let atom = &hdr[4..8];
        let mut header_len = 8_u64;

        if size == 1 && pos + 16 <= file_len {
            let mut ext_sz = [0_u8; 8];
            file.read_exact(&mut ext_sz).ok()?;
            size = u64::from_be_bytes(ext_sz);
            header_len = 16;
        } else if size == 0 {
            size = file_len.saturating_sub(pos);
        }
        if size < header_len {
            break;
        }

        if atom == b"moov" {
            let moov_end = (pos + size).min(file_len);
            return find_mvhd_creation(&mut file, pos + header_len, moov_end);
        }
        pos = pos.saturating_add(size);
    }
    None
}

fn find_mvhd_creation(file: &mut File, mut pos: u64, end: u64) -> Option<DateTime<Local>> {
    let mut best: Option<DateTime<Local>> = None;
    while pos + 8 <= end {
        file.seek(SeekFrom::Start(pos)).ok()?;
        let mut hdr = [0_u8; 8];
        file.read_exact(&mut hdr).ok()?;
        let mut size = u64::from(u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]));
        let atom = &hdr[4..8];
        let mut header_len = 8_u64;
        if size == 1 && pos + 16 <= end {
            let mut ext_sz = [0_u8; 8];
            file.read_exact(&mut ext_sz).ok()?;
            size = u64::from_be_bytes(ext_sz);
            header_len = 16;
        } else if size == 0 {
            size = end.saturating_sub(pos);
        }
        if size < header_len {
            break;
        }
        let atom_end = pos.saturating_add(size).min(end);
        if atom == b"mvhd" && atom_end.saturating_sub(pos + header_len) >= 20 {
            let mut payload = [0_u8; 20];
            if file.read_exact(&mut payload).is_ok() {
                let version = payload[0];
                let mac_secs = if version == 1 {
                    u64::from_be_bytes([
                        payload[4], payload[5], payload[6], payload[7], payload[8], payload[9],
                        payload[10], payload[11],
                    ])
                } else {
                    u64::from(u32::from_be_bytes([
                        payload[4], payload[5], payload[6], payload[7],
                    ]))
                };
                if mac_secs > MAC_TO_UNIX_EPOCH_SECS
                    && let Ok(unix_secs) = i64::try_from(mac_secs - MAC_TO_UNIX_EPOCH_SECS)
                    && let Some(dt) = Local.timestamp_opt(unix_secs, 0).earliest()
                    && !is_suspicious_camera_date(dt)
                {
                    best = Some(best.map_or(dt, |cur| cur.min(dt)));
                }
            }
        } else if matches!(atom, b"meta" | b"udta") {
            let payload_len = atom_end.saturating_sub(pos + header_len).min(131_072) as usize;
            if payload_len >= 16 {
                let mut buf = vec![0_u8; payload_len];
                if file.read_exact(&mut buf).is_ok()
                    && let Some(dt) = scan_quicktime_iso_date(&buf)
                    && !is_suspicious_camera_date(dt)
                {
                    best = Some(best.map_or(dt, |cur| cur.min(dt)));
                }
            }
        }
        pos = atom_end;
    }
    best
}

/// Scans QuickTime `meta`/`udta` atoms (`com.apple.quicktime.creationdate`, `©day`) for ISO-8601 dates.
fn scan_quicktime_iso_date(buf: &[u8]) -> Option<DateTime<Local>> {
    let mut earliest: Option<DateTime<Local>> = None;
    for i in 0..buf.len().saturating_sub(18) {
        // Match `YYYY-MM-DDTHH:MM:SS` (19+ bytes)
        if buf[i + 4] == b'-'
            && buf[i + 7] == b'-'
            && matches!(buf[i + 10], b'T' | b' ')
            && buf[i + 13] == b':'
            && buf[i + 16] == b':'
            && buf[i..i + 4].iter().all(u8::is_ascii_digit)
            && buf[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && buf[i + 8..i + 10].iter().all(u8::is_ascii_digit)
            && buf[i + 11..i + 13].iter().all(u8::is_ascii_digit)
            && buf[i + 14..i + 16].iter().all(u8::is_ascii_digit)
            && buf[i + 17..i + 19].iter().all(u8::is_ascii_digit)
        {
            let max_end = (i + 25).min(buf.len());
            let end = buf[i + 19..max_end]
                .iter()
                .position(|&b| !matches!(b, b'0'..=b'9' | b'+' | b'-' | b':' | b'Z' | b'.'))
                .map_or(max_end, |off| i + 19 + off);
            if let Ok(s) = std::str::from_utf8(&buf[i..end])
                && let Some(dt) = parse_iso_or_xmp_datetime(s)
            {
                earliest = Some(earliest.map_or(dt, |cur| cur.min(dt)));
            }
        }
    }
    earliest
}

fn read_audio_tag_date(path: &Path) -> Option<DateTime<Local>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let year = tag.year()?;
    if !(u32::try_from(MIN_ARCHIVE_YEAR).unwrap_or(1980)..=2100).contains(&year) {
        return None;
    }
    let naive = NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, 6, 15)?.and_hms_opt(0, 0, 0)?;
    Local.from_local_datetime(&naive).single()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_mp4_mvhd_creation_date() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("clip.mp4");
        let unix_secs: u64 = 1_718_452_800;
        let mac_secs = (unix_secs + MAC_TO_UNIX_EPOCH_SECS) as u32;
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&28_u32.to_be_bytes());
        mvhd.extend_from_slice(b"mvhd");
        mvhd.extend_from_slice(&[0, 0, 0, 0]);
        mvhd.extend_from_slice(&mac_secs.to_be_bytes());
        mvhd.extend_from_slice(&[0_u8; 12]);

        let mut moov = Vec::new();
        moov.extend_from_slice(&((8 + mvhd.len()) as u32).to_be_bytes());
        moov.extend_from_slice(b"moov");
        moov.extend_from_slice(&mvhd);
        std::fs::write(&path, &moov).expect("write mp4");

        let dt = read_mp4_creation_date(&path).expect("parsed date");
        assert_eq!(dt.year(), 2024);
        assert_eq!(dt.month(), 6);
    }

    #[test]
    fn parses_avi_idit_chunk_date() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("canon_old.avi");
        let date_bytes = b"Tue Jul 15 18:30:22 2014\0";
        let mut payload = Vec::new();
        payload.extend_from_slice(b"RIFF");
        payload.extend_from_slice(&100_u32.to_le_bytes());
        payload.extend_from_slice(b"AVI ");
        payload.extend_from_slice(b"IDIT");
        payload.extend_from_slice(&(date_bytes.len() as u32).to_le_bytes());
        payload.extend_from_slice(date_bytes);
        std::fs::write(&path, &payload).expect("write avi");

        let dt = read_avi_idit_date(&path).expect("avi idit date");
        assert_eq!(dt.year(), 2014);
        assert_eq!(dt.month(), 7);
        assert_eq!(dt.day(), 15);
    }

    #[test]
    fn parses_moi_sidecar_date() {
        let dir = TempDir::new().expect("tempdir");
        let mod_path = dir.path().join("MOV001.MOD");
        let moi_path = dir.path().join("MOV001.MOI");
        std::fs::write(&mod_path, b"video").expect("write mod");
        let mut moi = [0_u8; 16];
        let yr = 2008_u16.to_be_bytes();
        moi[6] = yr[0];
        moi[7] = yr[1];
        moi[8] = 8;
        moi[9] = 24;
        moi[10] = 15;
        moi[11] = 42;
        std::fs::write(&moi_path, moi).expect("write moi");

        let dt = read_moi_sidecar_date(&mod_path).expect("moi date");
        assert_eq!(dt.year(), 2008);
        assert_eq!(dt.month(), 8);
        assert_eq!(dt.day(), 24);
    }

    #[test]
    fn parses_date_from_filename_patterns() {
        let d1 = parse_date_from_filename(Path::new("IMG_20140715_183022.jpg")).expect("img");
        assert_eq!((d1.year(), d1.month(), d1.day(), d1.hour()), (2014, 7, 15, 18));

        let d2 = parse_date_from_filename(Path::new("WhatsApp Video 2020-12-05.mp4")).expect("wa");
        assert_eq!((d2.year(), d2.month(), d2.day()), (2020, 12, 5));

        let d3 = parse_date_from_filename(Path::new("20090326220404.m2ts")).expect("14-digit");
        assert_eq!(
            (d3.year(), d3.month(), d3.day(), d3.hour(), d3.minute(), d3.second()),
            (2009, 3, 26, 22, 4, 4)
        );

        let d4 = parse_date_from_filename(Path::new("15.07.2014.jpg")).expect("dd.mm.yyyy");
        assert_eq!((d4.year(), d4.month(), d4.day()), (2014, 7, 15));

        let d5 = parse_date_from_filename(Path::new("photo-01-12-2023-4.jpg")).expect("dd-mm-yyyy");
        assert_eq!((d5.year(), d5.month(), d5.day()), (2023, 12, 1));

        // Cyrillic text immediately after a 4-digit year must never panic on UTF-8 char boundaries
        assert!(parse_date_from_filename(Path::new("2024_фото.jpg")).is_none());
        assert!(parse_date_from_filename(Path::new("2024_Я_Б.jpg")).is_none());
        // Provisional fallback names must never be treated as confirmed dates
        assert!(
            parse_date_from_filename(Path::new("18_12_2026_00_00_00_ПРЕДПОЛОЖИТЕЛЬНО_5.jpg"))
                .is_none()
        );
        assert!(parse_date_from_filename(Path::new("18_12_2026_00_00_00_42.jpg")).is_none());
        assert!(parse_date_from_filename(Path::new("vacation_photo.jpg")).is_none());
    }

    #[test]
    fn reads_embedded_xmp_and_quicktime_meta_dates() {
        let dir = TempDir::new().expect("tempdir");
        let jpg = dir.path().join("edited.jpg");
        std::fs::write(
            &jpg,
            b"\xFF\xD8\xFF\xE1<x:xmpmeta><exif:DateTimeOriginal>2017-08-19T14:25:00+03:00</exif:DateTimeOriginal></x:xmpmeta>",
        )
        .expect("write xmp jpg");
        let dt = read_embedded_xmp_or_png_date(&jpg).expect("xmp date");
        assert_eq!((dt.year(), dt.month(), dt.day()), (2017, 8, 19));

        let qt = scan_quicktime_iso_date(
            b"com.apple.quicktime.creationdate\0\x002022-09-11T16:40:12+0300\0",
        )
            .expect("qt date");
        assert_eq!((qt.year(), qt.month(), qt.day()), (2022, 9, 11));
    }

    #[test]
    fn read_media_date_ignores_filename_dates_and_uses_only_internal_metadata() {
        let dir = TempDir::new().expect("tempdir");
        let now = Local::now();

        // File whose name looks like a date, but has NO internal EXIF/XMP/container date -> must be None
        let fake_named = dir.path().join("IMG_20250510_143000.jpg");
        std::fs::write(&fake_named, b"\xFF\xD8\xFF\xE0not_exif_data").expect("write");
        assert!(read_media_date(&fake_named, true, now, now).is_none());

        // File named with 2026 date, but internal XMP says 2017-08-19 -> must use 2017-08-19
        let real_xmp = dir.path().join("18_12_2026_12_00_00.jpg");
        std::fs::write(
            &real_xmp,
            b"\xFF\xD8\xFF\xE1<x:xmpmeta><exif:DateTimeOriginal>2017-08-19T14:25:00+03:00</exif:DateTimeOriginal></x:xmpmeta>",
        )
        .expect("write");
        let dt = read_media_date(&real_xmp, true, now, now).expect("internal date");
        assert_eq!((dt.year(), dt.month(), dt.day()), (2017, 8, 19));
    }

    #[test]
    fn rejects_dead_battery_camera_dates() {
        let reset_2000 = Local
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(2000, 1, 1)
                    .expect("d")
                    .and_hms_opt(0, 0, 0)
                    .expect("t"),
            )
            .single()
            .expect("dt");
        assert!(is_suspicious_camera_date(reset_2000));

        let valid = Local
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(2003, 5, 19)
                    .expect("d")
                    .and_hms_opt(14, 22, 10)
                    .expect("t"),
            )
            .single()
            .expect("dt");
        assert!(!is_suspicious_camera_date(valid));
    }

    #[test]
    fn parses_subsec_millis_and_picks_earliest_fs_date() {
        assert_eq!(parse_subsec_millis("5"), Some(500));
        assert_eq!(parse_subsec_millis("07"), Some(70));
        assert_eq!(parse_subsec_millis("1234"), Some(123));
        assert_eq!(parse_subsec_millis(""), None);

        let older_mtime = Local
            .from_local_datetime(&NaiveDate::from_ymd_opt(2015, 12, 5).unwrap().and_hms_opt(10, 0, 0).unwrap())
            .single()
            .unwrap();
        let newer_created = Local
            .from_local_datetime(&NaiveDate::from_ymd_opt(2025, 1, 10).unwrap().and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap();
        let picked = resolve_presumed_date(Path::new("no_date_here.jpg"), older_mtime, newer_created);
        assert_eq!(picked, older_mtime);
    }
}
