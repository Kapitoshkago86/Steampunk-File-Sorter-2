use crate::infrastructure::fs_ops::apply_file_timestamps;
use crate::infrastructure::inspector::verify_video_header;
use crate::infrastructure::metadata::read_media_date;
use chrono::{DateTime, Local};
use jwalk::WalkDir;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Full list of non-MP4 video extensions eligible for automatic folder scanning & MP4 conversion.
pub const CONVERTIBLE_VIDEO_EXTS: &[&str] = &[
    "mov", "avi", "mkv", "wmv", "3gp", "3g2", "3gpp", "m4v", "mts", "m2ts", "mod", "tod", "mpg",
    "mpeg", "mpe", "mpv", "m2v", "flv", "f4v", "webm", "vob", "ts", "mxf", "asf", "rm", "rmvb",
    "ogv", "ogg", "divx", "xvid", "qt", "dv", "mp4v", "wtv", "hevc", "h264", "h265", "nut", "y4m",
    "insv", "lrv",
];

/// All video extensions including `.mp4` for manual individual file selection.
pub const ALL_PICKABLE_VIDEO_EXTS: &[&str] = &[
    "mp4", "mov", "avi", "mkv", "wmv", "3gp", "3g2", "3gpp", "m4v", "mts", "m2ts", "mod", "tod",
    "mpg", "mpeg", "mpe", "mpv", "m2v", "flv", "f4v", "webm", "vob", "ts", "mxf", "asf", "rm",
    "rmvb", "ogv", "ogg", "divx", "xvid", "qt", "dv", "mp4v", "wtv", "hevc", "h264", "h265", "nut",
    "y4m", "insv", "lrv",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mp4ConvertMode {
    /// Instant lossless remux (`-c copy`) for MP4-compatible codecs; falls back to max-quality CQ/CRF 18.
    #[default]
    RemuxCopy,
    /// NVIDIA GPU HEVC encoding (`hevc_nvenc`), constant quality CQ 18 with `-rc vbr -b:v 0`.
    HevcNvenc,
    /// NVIDIA GPU H.264 encoding (`h264_nvenc`), constant quality CQ 18 with `-rc vbr -b:v 0`.
    H264Nvenc,
    /// CPU H.264 encoding (`libx264`), visually lossless CRF 18.
    CpuX264,
}

impl Mp4ConvertMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RemuxCopy => {
                "Макс. качество: перепаковка 1-в-1 без потерь (редкие форматы → CQ/CRF 18)"
            }
            Self::HevcNvenc => "NVIDIA HEVC — макс. качество (CQ 18, 2K/4K, без лимита битрейта)",
            Self::H264Nvenc => "NVIDIA H.264 — макс. качество (CQ 18, 2K/4K, макс. совместимость)",
            Self::CpuX264 => "Процессор H.264 (libx264) — макс. качество (CRF 18, визуально 1-в-1)",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FfmpegCapabilities {
    pub ffmpeg_found: bool,
    pub ffmpeg_path: Option<PathBuf>,
    pub has_hevc_nvenc: bool,
    pub has_h264_nvenc: bool,
}

#[derive(Debug, Clone)]
pub struct VideoConvertCandidate {
    pub path: PathBuf,
    pub size: u64,
    pub modified: DateTime<Local>,
    pub created: DateTime<Local>,
}

#[derive(Debug, Clone, Default)]
pub struct VideoStreamInfo {
    pub codec_name: Option<String>,
    pub pix_fmt: Option<String>,
}

impl VideoStreamInfo {
    #[must_use]
    pub fn is_10bit(&self) -> bool {
        self.pix_fmt.as_deref().is_some_and(|p| {
            let lower = p.to_ascii_lowercase();
            lower.contains("10le") || lower.contains("10be") || lower.contains("p010")
        })
    }
}

/// Returns true only for video codecs that are universally playable inside `.mp4` on Windows, iOS, Android, and TVs.
#[must_use]
pub fn is_mp4_remux_safe_codec(codec: &str) -> bool {
    matches!(
        codec.trim().to_ascii_lowercase().as_str(),
        "h264" | "avc1" | "hevc" | "h265" | "hvc1" | "hev1" | "mpeg4"
    )
}

#[derive(Debug, Clone)]
pub enum ConvertEvent {
    Scanned {
        count: usize,
        total_bytes: u64,
    },
    FileStarted {
        idx: usize,
        total: usize,
        file_name: String,
        src_size: u64,
    },
    FileDone {
        src_path: PathBuf,
        dst_path: PathBuf,
        src_size: u64,
        dst_size: u64,
        note: Option<String>,
    },
    FileFailed {
        file_name: String,
        reason: String,
    },
    Finished {
        converted: usize,
        failed: usize,
        cancelled: bool,
        src_bytes_total: u64,
        dst_bytes_total: u64,
        elapsed_secs: f64,
    },
    FfmpegDownloadDone(Result<FfmpegCapabilities, String>),
}

/// Checks whether FFmpeg is available and probes real NVIDIA NVENC hardware support.
pub fn probe_ffmpeg_capabilities() -> FfmpegCapabilities {
    let candidate = resolve_ffmpeg_binary();
    let Some(bin) = candidate else {
        return FfmpegCapabilities::default();
    };

    let mut cmd = Command::new(&bin);
    cmd.args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else {
        return FfmpegCapabilities::default();
    };
    if !out.status.success() {
        return FfmpegCapabilities::default();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let listed_hevc = text.contains("hevc_nvenc");
    let listed_h264 = text.contains("h264_nvenc");
    FfmpegCapabilities {
        ffmpeg_found: true,
        ffmpeg_path: Some(bin.clone()),
        has_hevc_nvenc: listed_hevc && test_nvenc_encoder(&bin, "hevc_nvenc"),
        has_h264_nvenc: listed_h264 && test_nvenc_encoder(&bin, "h264_nvenc"),
    }
}

/// Runs a tiny 1-frame null encode with the exact production NVENC flags to verify hardware support.
fn test_nvenc_encoder(ffmpeg_bin: &Path, encoder: &str) -> bool {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:d=0.1",
        "-vframes",
        "1",
        "-c:v",
        encoder,
        "-preset",
        "p7",
        "-rc",
        "vbr",
        "-cq",
        "18",
        "-b:v",
        "0",
        "-spatial-aq",
        "1",
        "-temporal-aq",
        "1",
        "-f",
        "null",
        "-",
    ])
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.status().is_ok_and(|s| s.success())
}

fn resolve_ffmpeg_binary() -> Option<PathBuf> {
    let sidecar = ffmpeg_sidecar::paths::ffmpeg_path();
    if sidecar.is_file() {
        return Some(sidecar);
    }
    let mut cmd = Command::new("ffmpeg");
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    if cmd.status().is_ok_and(|s| s.success()) {
        return Some(PathBuf::from("ffmpeg"));
    }
    None
}

fn resolve_ffprobe_binary(ffmpeg_bin: &Path) -> PathBuf {
    if let Some(parent) = ffmpeg_bin.parent()
        && !parent.as_os_str().is_empty()
    {
        #[cfg(windows)]
        let sib = parent.join("ffprobe.exe");
        #[cfg(not(windows))]
        let sib = parent.join("ffprobe");
        if sib.is_file() {
            return sib;
        }
    }
    PathBuf::from("ffprobe")
}

/// Probes the primary video stream's codec and pixel format using `ffprobe` (best-effort).
fn probe_video_stream_info(ffmpeg_bin: &Path, src: &Path) -> VideoStreamInfo {
    let ffprobe = resolve_ffprobe_binary(ffmpeg_bin);
    let mut cmd = Command::new(ffprobe);
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "V:0",
        "-show_entries",
        "stream=codec_name,pix_fmt",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(src)
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else {
        return VideoStreamInfo::default();
    };
    if !out.status.success() {
        return VideoStreamInfo::default();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let codec_name = lines.next().map(ToOwned::to_owned);
    let pix_fmt = lines.next().map(ToOwned::to_owned);
    VideoStreamInfo {
        codec_name,
        pix_fmt,
    }
}

/// Downloads portable FFmpeg using `ffmpeg-sidecar` when the user requests it.
pub fn download_ffmpeg_and_probe() -> Result<FfmpegCapabilities, String> {
    ffmpeg_sidecar::download::auto_download()
        .map_err(|e| format!("Ошибка загрузки FFmpeg: {e}"))?;
    let caps = probe_ffmpeg_capabilities();
    if caps.ffmpeg_found {
        Ok(caps)
    } else {
        Err("FFmpeg скачан, но не запускается.".to_owned())
    }
}

/// Scans a folder recursively for non-MP4 video files eligible for MP4 conversion.
pub fn scan_convertible_videos(root: &Path) -> Vec<VideoConvertCandidate> {
    if !root.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(root).skip_hidden(true).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !CONVERTIBLE_VIDEO_EXTS
            .iter()
            .any(|cand| cand.eq_ignore_ascii_case(ext))
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified_sys = meta.modified().unwrap_or_else(|_| SystemTime::now());
        let created_sys = meta.created().unwrap_or(modified_sys);
        out.push(VideoConvertCandidate {
            path,
            size: meta.len(),
            modified: DateTime::<Local>::from(modified_sys),
            created: DateTime::<Local>::from(created_sys),
        });
    }
    out.sort_unstable_by_key(|a| std::cmp::Reverse(a.size));
    out
}

/// Builds conversion candidates from an explicit list of user-picked video files.
#[must_use]
pub fn candidates_from_files(paths: &[PathBuf]) -> Vec<VideoConvertCandidate> {
    let mut out = Vec::new();
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let modified_sys = meta.modified().unwrap_or_else(|_| SystemTime::now());
        let created_sys = meta.created().unwrap_or(modified_sys);
        out.push(VideoConvertCandidate {
            path: path.clone(),
            size: meta.len(),
            modified: DateTime::<Local>::from(modified_sys),
            created: DateTime::<Local>::from(created_sys),
        });
    }
    out.sort_unstable_by_key(|a| std::cmp::Reverse(a.size));
    out
}

fn unique_mp4_target(src: &Path, out_dir: Option<&Path>) -> PathBuf {
    let parent = out_dir.unwrap_or_else(|| src.parent().unwrap_or_else(|| Path::new(".")));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let first = parent.join(format!("{stem}.mp4"));
    if !first.exists() {
        return first;
    }
    let mut i = 1usize;
    loop {
        let cand = parent.join(format!("{stem}_mp4_{i}.mp4"));
        if !cand.exists() {
            return cand;
        }
        i += 1;
    }
}

/// Builds the FFmpeg argument vector for a given conversion mode while preserving metadata,
/// timestamps, primary video stream (skipping `attached_pic` thumbnails), and 2K/4K resolution.
#[must_use]
pub fn build_ffmpeg_args(src: &Path, tmp_dst: &Path, mode: Mp4ConvertMode) -> Vec<String> {
    build_ffmpeg_args_with_options(src, tmp_dst, mode, false, false)
}

#[must_use]
pub fn build_ffmpeg_args_with_options(
    src: &Path,
    tmp_dst: &Path,
    mode: Mp4ConvertMode,
    preserve_10bit_hevc: bool,
    normalize_audio_safe: bool,
) -> Vec<String> {
    let mut args = vec![
        "-y".to_owned(),
        "-hide_banner".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
        // Generate missing PTS on raw/MPEG-TS/VOB/AVI inputs to prevent non-monotonic DTS errors.
        "-fflags".to_owned(),
        "+genpts".to_owned(),
        "-i".to_owned(),
        src.to_string_lossy().into_owned(),
    ];

    // Uppercase `V:0` selects only the real primary video stream (ignores embedded cover-art `attached_pic`).
    args.extend([
        "-map".to_owned(),
        "0:V:0".to_owned(),
        "-map".to_owned(),
        if normalize_audio_safe {
            "0:a:0?".to_owned()
        } else {
            "0:a?".to_owned()
        },
        "-sn".to_owned(),
    ]);

    match mode {
        Mp4ConvertMode::RemuxCopy => {
            args.extend(["-c".to_owned(), "copy".to_owned()]);
        }
        Mp4ConvertMode::HevcNvenc => {
            args.extend([
                "-vf".to_owned(),
                "scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos".to_owned(),
                "-c:v".to_owned(),
                "hevc_nvenc".to_owned(),
                "-preset".to_owned(),
                "p7".to_owned(),
                "-rc".to_owned(),
                "vbr".to_owned(),
                "-cq".to_owned(),
                "18".to_owned(),
                "-b:v".to_owned(),
                "0".to_owned(),
                "-spatial-aq".to_owned(),
                "1".to_owned(),
                "-temporal-aq".to_owned(),
                "1".to_owned(),
                "-tag:v".to_owned(),
                "hvc1".to_owned(),
            ]);
            if preserve_10bit_hevc {
                args.extend([
                    "-profile:v".to_owned(),
                    "main10".to_owned(),
                    "-pix_fmt".to_owned(),
                    "p010le".to_owned(),
                ]);
            } else {
                args.extend(["-pix_fmt".to_owned(), "yuv420p".to_owned()]);
            }
            push_aac_audio_args(&mut args, normalize_audio_safe);
        }
        Mp4ConvertMode::H264Nvenc => {
            args.extend([
                "-vf".to_owned(),
                "scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos".to_owned(),
                "-pix_fmt".to_owned(),
                "yuv420p".to_owned(),
                "-c:v".to_owned(),
                "h264_nvenc".to_owned(),
                "-preset".to_owned(),
                "p7".to_owned(),
                "-rc".to_owned(),
                "vbr".to_owned(),
                "-cq".to_owned(),
                "18".to_owned(),
                "-b:v".to_owned(),
                "0".to_owned(),
                "-spatial-aq".to_owned(),
                "1".to_owned(),
                "-temporal-aq".to_owned(),
                "1".to_owned(),
            ]);
            push_aac_audio_args(&mut args, normalize_audio_safe);
        }
        Mp4ConvertMode::CpuX264 => {
            args.extend([
                "-vf".to_owned(),
                "scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos".to_owned(),
                "-pix_fmt".to_owned(),
                "yuv420p".to_owned(),
                "-c:v".to_owned(),
                "libx264".to_owned(),
                "-preset".to_owned(),
                "medium".to_owned(),
                "-crf".to_owned(),
                "18".to_owned(),
            ]);
            push_aac_audio_args(&mut args, normalize_audio_safe);
        }
    }

    args.extend([
        "-avoid_negative_ts".to_owned(),
        "make_zero".to_owned(),
        "-max_muxing_queue_size".to_owned(),
        "4096".to_owned(),
        "-map_metadata".to_owned(),
        "0".to_owned(),
        "-movflags".to_owned(),
        "+use_metadata_tags+faststart".to_owned(),
        "-f".to_owned(),
        "mp4".to_owned(),
        tmp_dst.to_string_lossy().into_owned(),
    ]);
    args
}

fn push_aac_audio_args(args: &mut Vec<String>, normalize_audio_safe: bool) {
    args.extend([
        "-c:a".to_owned(),
        "aac".to_owned(),
        "-b:a".to_owned(),
        "256k".to_owned(),
    ]);
    if normalize_audio_safe {
        args.extend([
            "-ac".to_owned(),
            "2".to_owned(),
            "-ar".to_owned(),
            "48000".to_owned(),
        ]);
    }
}

/// Runs FFmpeg with immediate cancellation support and non-blocking `stderr` drain (prevents pipe deadlocks).
fn run_ffmpeg_args_cancellable(
    ffmpeg_bin: &Path,
    args: &[String],
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить FFmpeg: {e}"))?;

    // Drain stderr on a tiny helper thread so the OS pipe buffer can never fill up and deadlock FFmpeg.
    let stderr_handle = child.stderr.take().map(|mut err_pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err_pipe.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).trim().to_owned()
        })
    });

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = stderr_handle {
                let _ = h.join();
            }
            return Err("Отменено пользователем".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let err_txt = stderr_handle
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                if status.success() {
                    return Ok(());
                }
                return Err(if err_txt.is_empty() {
                    format!("FFmpeg завершился с кодом {:?}", status.code())
                } else {
                    err_txt
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(120)),
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Ошибка ожидания FFmpeg: {e}"));
            }
        }
    }
}

fn run_ffmpeg_single(
    ffmpeg_bin: &Path,
    src: &Path,
    tmp_dst: &Path,
    mode: Mp4ConvertMode,
    preserve_10bit_hevc: bool,
    normalize_audio_safe: bool,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let args = build_ffmpeg_args_with_options(
        src,
        tmp_dst,
        mode,
        preserve_10bit_hevc,
        normalize_audio_safe,
    );
    run_ffmpeg_args_cancellable(ffmpeg_bin, &args, cancel)
}

/// Converts all scanned videos in `candidates` to `.mp4` with metadata & timestamp preservation.
#[allow(clippy::too_many_arguments)]
pub fn run_video_conversion_batch(
    ffmpeg_bin: PathBuf,
    candidates: Vec<VideoConvertCandidate>,
    out_dir: Option<PathBuf>,
    mode: Mp4ConvertMode,
    has_h264_nvenc: bool,
    delete_source_after_verify: bool,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<ConvertEvent>,
) {
    let started = Instant::now();
    let total = candidates.len();
    let mut converted = 0usize;
    let mut failed = 0usize;
    let mut src_bytes_total = 0u64;
    let mut dst_bytes_total = 0u64;

    if let Some(dir) = &out_dir {
        let _ = fs::create_dir_all(dir);
    }

    for (idx, cand) in candidates.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(ConvertEvent::Finished {
                converted,
                failed,
                cancelled: true,
                src_bytes_total,
                dst_bytes_total,
                elapsed_secs: started.elapsed().as_secs_f64(),
            });
            return;
        }

        let name = cand
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("video")
            .to_owned();
        let _ = tx.send(ConvertEvent::FileStarted {
            idx: idx + 1,
            total,
            file_name: name.clone(),
            src_size: cand.size,
        });

        let final_dst = unique_mp4_target(&cand.path, out_dir.as_deref());
        let tmp_dst = final_dst.with_extension("tmp_mp4");
        let _ = fs::remove_file(&tmp_dst);

        let orig_date = read_media_date(&cand.path, true, cand.modified, cand.created);
        let stream_info = probe_video_stream_info(&ffmpeg_bin, &cand.path);
        let preserve_10bit = mode == Mp4ConvertMode::HevcNvenc && stream_info.is_10bit();

        let remux_codec_ok = stream_info
            .codec_name
            .as_deref()
            .is_none_or(is_mp4_remux_safe_codec);

        let mut fallback_note: Option<String> = None;
        let mut res = if mode == Mp4ConvertMode::RemuxCopy && !remux_codec_ok {
            // Skip remux when codec (e.g. WMV3, ProRes, VP9, MPEG2, FLV1) is not universally playable in MP4.
            Err("Кодек требует перекодирования для MP4".to_owned())
        } else {
            run_ffmpeg_single(
                &ffmpeg_bin,
                &cand.path,
                &tmp_dst,
                mode,
                preserve_10bit,
                false,
                &cancel,
            )
        };

        // 1) If RemuxCopy failed due to audio codec incompatibility in MP4 container (and video codec is safe),
        // keep video 1-to-1 lossless (`-c:v copy`) and transcode only audio to AAC 256k.
        if res.is_err()
            && !cancel.load(Ordering::Relaxed)
            && mode == Mp4ConvertMode::RemuxCopy
            && remux_codec_ok
        {
            let _ = fs::remove_file(&tmp_dst);
            let audio_remux_args = vec![
                "-y".to_owned(),
                "-hide_banner".to_owned(),
                "-loglevel".to_owned(),
                "error".to_owned(),
                "-fflags".to_owned(),
                "+genpts".to_owned(),
                "-i".to_owned(),
                cand.path.to_string_lossy().into_owned(),
                "-map".to_owned(),
                "0:V:0".to_owned(),
                "-map".to_owned(),
                "0:a?".to_owned(),
                "-sn".to_owned(),
                "-c:v".to_owned(),
                "copy".to_owned(),
                "-c:a".to_owned(),
                "aac".to_owned(),
                "-b:a".to_owned(),
                "256k".to_owned(),
                "-avoid_negative_ts".to_owned(),
                "make_zero".to_owned(),
                "-max_muxing_queue_size".to_owned(),
                "4096".to_owned(),
                "-map_metadata".to_owned(),
                "0".to_owned(),
                "-movflags".to_owned(),
                "+use_metadata_tags+faststart".to_owned(),
                "-f".to_owned(),
                "mp4".to_owned(),
                tmp_dst.to_string_lossy().into_owned(),
            ];
            if run_ffmpeg_args_cancellable(&ffmpeg_bin, &audio_remux_args, &cancel).is_ok() {
                res = Ok(());
                fallback_note = Some("видео 1-в-1, звук → AAC 256k".to_owned());
            }
        }

        // 2) If RemuxCopy wasn't possible, prefer fast max-quality NVIDIA H.264 NVENC (CQ 18) when available.
        if res.is_err()
            && !cancel.load(Ordering::Relaxed)
            && mode == Mp4ConvertMode::RemuxCopy
            && has_h264_nvenc
        {
            let _ = fs::remove_file(&tmp_dst);
            if run_ffmpeg_single(
                &ffmpeg_bin,
                &cand.path,
                &tmp_dst,
                Mp4ConvertMode::H264Nvenc,
                false,
                false,
                &cancel,
            )
            .is_ok()
            {
                res = Ok(());
                fallback_note = Some("NVIDIA H.264 CQ 18".to_owned());
            }
        }

        // 3) Universal safety fallback: CPU libx264 (CRF 18 — visually lossless).
        if res.is_err() && !cancel.load(Ordering::Relaxed) && mode != Mp4ConvertMode::CpuX264 {
            let _ = fs::remove_file(&tmp_dst);
            if run_ffmpeg_single(
                &ffmpeg_bin,
                &cand.path,
                &tmp_dst,
                Mp4ConvertMode::CpuX264,
                false,
                false,
                &cancel,
            )
            .is_ok()
            {
                res = Ok(());
                fallback_note = Some("CPU H.264 CRF 18".to_owned());
            }
        }

        // 4) Last-resort audio-normalized fallback for exotic old 3GP/AMR/multi-channel audio tracks.
        if res.is_err() && !cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&tmp_dst);
            if run_ffmpeg_single(
                &ffmpeg_bin,
                &cand.path,
                &tmp_dst,
                Mp4ConvertMode::CpuX264,
                false,
                true,
                &cancel,
            )
            .is_ok()
            {
                res = Ok(());
                fallback_note = Some("CPU H.264 CRF 18 + звук 48кГц".to_owned());
            }
        }

        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&tmp_dst);
            let _ = tx.send(ConvertEvent::Finished {
                converted,
                failed,
                cancelled: true,
                src_bytes_total,
                dst_bytes_total,
                elapsed_secs: started.elapsed().as_secs_f64(),
            });
            return;
        }

        match res {
            Ok(()) => {
                let dst_len = fs::metadata(&tmp_dst).map_or(0, |m| m.len());
                if dst_len == 0 || verify_video_header(&tmp_dst, "mp4").is_err() {
                    let _ = fs::remove_file(&tmp_dst);
                    failed += 1;
                    let _ = tx.send(ConvertEvent::FileFailed {
                        file_name: name,
                        reason: "Итоговый MP4 не прошёл проверку заголовка".to_owned(),
                    });
                    continue;
                }
                if let Err(err) = fs::rename(&tmp_dst, &final_dst) {
                    let _ = fs::remove_file(&tmp_dst);
                    failed += 1;
                    let _ = tx.send(ConvertEvent::FileFailed {
                        file_name: name,
                        reason: err.to_string(),
                    });
                    continue;
                }
                if let Some(dt) = orig_date {
                    let _ = apply_file_timestamps(&final_dst, dt);
                }
                if delete_source_after_verify && final_dst.is_file() {
                    let _ = fs::remove_file(&cand.path);
                }
                converted += 1;
                src_bytes_total = src_bytes_total.saturating_add(cand.size);
                dst_bytes_total = dst_bytes_total.saturating_add(dst_len);
                let _ = tx.send(ConvertEvent::FileDone {
                    src_path: cand.path.clone(),
                    dst_path: final_dst,
                    src_size: cand.size,
                    dst_size: dst_len,
                    note: fallback_note,
                });
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp_dst);
                failed += 1;
                let _ = tx.send(ConvertEvent::FileFailed {
                    file_name: name,
                    reason: err,
                });
            }
        }
    }

    let _ = tx.send(ConvertEvent::Finished {
        converted,
        failed,
        cancelled: false,
        src_bytes_total,
        dst_bytes_total,
        elapsed_secs: started.elapsed().as_secs_f64(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_args_preserve_metadata_and_use_faststart() {
        let args = build_ffmpeg_args(
            Path::new("clip.mov"),
            Path::new("clip.tmp_mp4"),
            Mp4ConvertMode::HevcNvenc,
        );
        assert!(args.windows(2).any(|w| w == ["-fflags", "+genpts"]));
        assert!(args.windows(2).any(|w| w == ["-map", "0:V:0"]));
        assert!(args.windows(2).any(|w| w == ["-c:v", "hevc_nvenc"]));
        assert!(args.windows(2).any(|w| w == ["-rc", "vbr"]));
        assert!(args.windows(2).any(|w| w == ["-cq", "18"]));
        assert!(args.windows(2).any(|w| w == ["-b:v", "0"]));
        assert!(args.windows(2).any(|w| w == ["-spatial-aq", "1"]));
        assert!(args.windows(2).any(|w| w == ["-b:a", "256k"]));
        assert!(args.windows(2).any(|w| w == ["-avoid_negative_ts", "make_zero"]));
        assert!(args.windows(2).any(|w| w == ["-map_metadata", "0"]));
        assert!(args.iter().any(|a| a.contains("+use_metadata_tags+faststart")));
    }

    #[test]
    fn hevc_preserves_10bit_hdr_when_requested() {
        let args = build_ffmpeg_args_with_options(
            Path::new("hdr.mov"),
            Path::new("hdr.tmp_mp4"),
            Mp4ConvertMode::HevcNvenc,
            true,
            false,
        );
        assert!(args.windows(2).any(|w| w == ["-profile:v", "main10"]));
        assert!(args.windows(2).any(|w| w == ["-pix_fmt", "p010le"]));
    }

    #[test]
    fn mp4_remux_codec_whitelist_blocks_non_mp4_codecs() {
        assert!(is_mp4_remux_safe_codec("h264"));
        assert!(is_mp4_remux_safe_codec("HEVC"));
        assert!(!is_mp4_remux_safe_codec("wmv3"));
        assert!(!is_mp4_remux_safe_codec("prores"));
        assert!(!is_mp4_remux_safe_codec("vp9"));
        assert!(!is_mp4_remux_safe_codec("mpeg2video"));
    }

    #[test]
    fn scans_only_convertible_non_mp4_videos() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.mov"), b"mov").unwrap();
        fs::write(tmp.path().join("b.AVI"), b"avi").unwrap();
        fs::write(tmp.path().join("w.webm"), b"webm").unwrap();
        fs::write(tmp.path().join("old.3g2"), b"3g2").unwrap();
        fs::write(tmp.path().join("cam.tod"), b"tod").unwrap();
        fs::write(tmp.path().join("c.mp4"), b"mp4").unwrap();
        fs::write(tmp.path().join("d.jpg"), b"jpg").unwrap();

        let found = scan_convertible_videos(tmp.path());
        assert_eq!(found.len(), 5);
    }

    #[test]
    fn transcode_args_enforce_even_dimensions_and_yuv420p() {
        let args = build_ffmpeg_args(
            Path::new("clip.3gp"),
            Path::new("clip.tmp_mp4"),
            Mp4ConvertMode::CpuX264,
        );
        assert!(args.windows(2).any(|w| w == ["-pix_fmt", "yuv420p"]));
        assert!(args.iter().any(|a| a.contains("trunc(iw/2)*2")));
        assert!(args.windows(2).any(|w| w == ["-map", "0:a?"]));
        assert!(args.windows(2).any(|w| w == ["-crf", "18"]));
    }
}
