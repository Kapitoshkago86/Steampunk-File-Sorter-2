use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_MIME_CACHE: usize = 1024;
static MIME_CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<String>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<PathBuf, Option<String>>> {
    MIME_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(256)))
}

/// Detects MIME type from file header magic bytes, ZIP inner containers
/// (DOCX/XLSX/PPTX/EPUB/ODF/APK/JAR), and `infer` fallback with a bounded cache.
#[must_use]
pub fn detect_mime(path: &Path) -> Option<String> {
    if let Ok(guard) = cache().lock()
        && let Some(cached) = guard.get(path)
    {
        return cached.clone();
    }

    let detected = detect_mime_uncached(path);

    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= MAX_MIME_CACHE {
            guard.clear();
        }
        guard.insert(path.to_path_buf(), detected.clone());
    }
    detected
}

fn detect_mime_uncached(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buf = [0_u8; 512];
    let n = file.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    let slice = &buf[..n];

    // Refine ZIP-based containers (DOCX/XLSX/PPTX/EPUB/ODF/APK/JAR)
    if slice.starts_with(&[0x50, 0x4B, 0x03, 0x04])
        && let Some(refined) = refine_zip_mime(path)
    {
        return Some(refined.to_owned());
    }

    if let Some(sig) = match_custom_signature(slice) {
        return Some(sig.to_owned());
    }

    infer::get(slice).map(|t| t.mime_type().to_owned())
}

/// Inspects up to 64 entries in a ZIP container to identify Office/EPUB/ODF/APK/JAR files.
fn refine_zip_mime(path: &Path) -> Option<&'static str> {
    let file = File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let limit = archive.len().min(64);
    let mut has_manifest = false;
    let mut has_class = false;

    for i in 0..limit {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        let name = entry.name().to_owned();
        match name.as_str() {
            "word/document.xml" => {
                return Some(
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                );
            }
            "xl/workbook.xml" => {
                return Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
            }
            "ppt/presentation.xml" => {
                return Some(
                    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                );
            }
            "AndroidManifest.xml" => return Some("application/vnd.android.package-archive"),
            "META-INF/MANIFEST.MF" => has_manifest = true,
            "mimetype" => {
                let mut content = String::new();
                if entry.read_to_string(&mut content).is_ok() {
                    let trimmed = content.trim();
                    if trimmed == "application/epub+zip" {
                        return Some("application/epub+zip");
                    }
                    if trimmed == "application/vnd.oasis.opendocument.text" {
                        return Some("application/vnd.oasis.opendocument.text");
                    }
                    if trimmed == "application/vnd.oasis.opendocument.spreadsheet" {
                        return Some("application/vnd.oasis.opendocument.spreadsheet");
                    }
                    if trimmed == "application/vnd.oasis.opendocument.presentation" {
                        return Some("application/vnd.oasis.opendocument.presentation");
                    }
                }
            }
            _ => {
                if name.ends_with(".class") {
                    has_class = true;
                }
            }
        }
    }

    if has_manifest && has_class {
        return Some("application/java-archive");
    }
    Some("application/zip")
}

/// Lists up to `max_entries` files inside a ZIP archive without extracting them (for `PreviewDialog`).
#[must_use]
pub fn list_zip_entries(path: &Path, max_entries: usize) -> Option<(usize, Vec<(String, u64)>)> {
    let file = File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let total = archive.len();
    let mut items = Vec::with_capacity(total.min(max_entries));
    for i in 0..total.min(max_entries) {
        if let Ok(entry) = archive.by_index(i) {
            items.push((entry.name().to_owned(), entry.size()));
        }
    }
    Some((total, items))
}

fn match_custom_signature(buf: &[u8]) -> Option<&'static str> {
    if buf.len() >= 12 && &buf[0..4] == b"RIFF" {
        return match &buf[8..12] {
            b"AVI " => Some("video/x-msvideo"),
            b"WAVE" => Some("audio/wav"),
            b"WEBP" => Some("image/webp"),
            _ => None,
        };
    }

    if buf.len() >= 12 && &buf[4..8] == b"ftyp" {
        return match &buf[8..12] {
            b"heic" | b"heix" | b"hevc" | b"mif1" => Some("image/heic"),
            b"avif" | b"avis" => Some("image/avif"),
            b"qt  " => Some("video/quicktime"),
            b"3gp4" | b"3gp5" | b"3gp6" => Some("video/3gpp"),
            b"M4A " | b"M4B " => Some("audio/mp4"),
            _ => Some("video/mp4"),
        };
    }

    if buf.starts_with(b"qoif") {
        return Some("image/qoi");
    }
    if buf.starts_with(b"AT&TFORM") {
        return Some("image/vnd.djvu");
    }
    if buf.starts_with(b"SQLite format 3\0") {
        return Some("application/x-sqlite3");
    }
    if buf.starts_with(b"BLENDER") {
        return Some("application/x-blender");
    }
    if buf.starts_with(b"glTF") {
        return Some("model/gltf-binary");
    }
    if buf.starts_with(b"d8:announce") || buf.starts_with(b"d13:announce-list") {
        return Some("application/x-bittorrent");
    }
    if buf.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        return Some("application/zstd");
    }
    if buf.starts_with(&[0x04, 0x22, 0x4D, 0x18]) {
        return Some("application/x-lz4");
    }
    // MPEG-2 Program Stream (e.g., vintage JVC/Panasonic/Canon .mod camcorder videos)
    if buf.starts_with(&[0x00, 0x00, 0x01, 0xBA]) {
        return Some("video/mpeg");
    }
    // MPEG-2 Transport Stream (188-byte packets starting with 0x47 sync byte)
    if buf.len() >= 189 && buf[0] == 0x47 && buf[188] == 0x47 {
        return Some("video/mpeg");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn refines_docx_inside_zip_container() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("mystery_doc");
        let file = File::create(&path).expect("create");
        let mut zw = zip::ZipWriter::new(file);
        zw.start_file("word/document.xml", zip::write::SimpleFileOptions::default())
            .expect("start");
        zw.write_all(b"<w:document/>").expect("write");
        zw.finish().expect("finish");

        let mime = detect_mime(&path);
        assert_eq!(
            mime.as_deref(),
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        );
    }
}
