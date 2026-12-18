use crate::domain::categories::{
    BROKEN_FILES_DIR_NAME, MIN_ARCHIVE_YEAR, lookup_extension, lookup_mime,
    lookup_special_filename, month_folder_name,
};
use crate::domain::entities::{AppSettings, CategoryId, FileItem};
use chrono::{Datelike, Local};
use globset::{GlobBuilder, GlobMatcher, GlobSet, GlobSetBuilder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Classifies files following Version 1's 5-step priority order:
/// 0. Custom rules (`custom_extension_rules` & `custom_glob_rules`)
/// 1. Special filenames (`dockerfile`, `makefile`, `.gitignore`, etc.)
/// 2. Compound & single extension lookup
/// 3. Optional deep MIME/signature inspection
/// 4. Fallback `CategoryId::Other`
#[derive(Debug, Clone, Default)]
pub struct Categorizer {
    custom_rules: HashMap<String, CategoryId>,
    glob_rules: Vec<(GlobMatcher, CategoryId)>,
}

impl Categorizer {
    /// Builds a `Categorizer` parsing `custom_extension_rules` (e.g. `".xyz=Документы; .raw2=Фото и Видео"`).
    #[must_use]
    pub fn new(custom_rules_str: &str) -> Self {
        Self::with_globs(custom_rules_str, "")
    }

    /// Builds a `Categorizer` with both extension rules and `globset` pattern rules (e.g. `"*отчёт*.pdf=Документы"`).
    #[must_use]
    pub fn with_globs(custom_rules_str: &str, glob_rules_str: &str) -> Self {
        let mut custom_rules = HashMap::new();
        for chunk in custom_rules_str.split([';', ',', '\n']) {
            let trimmed = chunk.trim();
            if let Some((ext_part, cat_part)) = trimmed.split_once('=') {
                let ext = ext_part.trim().trim_start_matches('.').to_ascii_lowercase();
                if !ext.is_empty()
                    && let Some(cat) = CategoryId::from_name(cat_part)
                {
                    custom_rules.insert(ext, cat);
                }
            }
        }
        let glob_rules = parse_glob_rules(glob_rules_str).unwrap_or_default();
        Self {
            custom_rules,
            glob_rules,
        }
    }

    /// Extracts compound (`.tar.gz`, `.fb2.zip`, `.d.ts`) or single extension in lowercase without leading dot.
    #[must_use]
    pub fn extract_extension(file_name: &str) -> String {
        let lower = file_name.to_ascii_lowercase();
        for compound in ["tar.gz", "tar.bz2", "tar.xz", "tar.zst", "fb2.zip", "d.ts"] {
            if let Some(prefix) = lower.strip_suffix(compound)
                && prefix.ends_with('.')
                && prefix.len() > 1
            {
                return compound.to_owned();
            }
        }
        Path::new(&lower)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_owned()
    }

    /// Categorizes a file using name, extension, sidecar hint, and optional MIME detector callback.
    /// Pure domain logic: performs zero filesystem calls.
    pub fn categorize_with_hint<F>(
        &self,
        path: &Path,
        deep_signature: bool,
        has_moi_sidecar: bool,
        detect_mime: F,
    ) -> (CategoryId, String)
    where
        F: FnOnce(&Path) -> Option<String>,
    {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let lower_name = file_name.to_ascii_lowercase();
        let ext = Self::extract_extension(file_name);

        // 0. Custom user rules (extension, then glob pattern)
        if !ext.is_empty()
            && let Some(&cat) = self.custom_rules.get(&ext)
        {
            return (cat, "Пользовательские".to_owned());
        }
        if !self.glob_rules.is_empty() {
            let mut path_norm: Option<String> = None;
            for (matcher, cat) in &self.glob_rules {
                if matcher.is_match(file_name) {
                    return (*cat, "Правила масок".to_owned());
                }
                let norm = path_norm
                    .get_or_insert_with(|| path.to_string_lossy().replace('\\', "/"));
                if matcher.is_match(norm.as_str()) {
                    return (*cat, "Правила масок".to_owned());
                }
            }
        }

        // 1. Special filenames
        if let Some((cat, sub)) = lookup_special_filename(&lower_name) {
            return (cat, sub.to_owned());
        }

        // 2. Disambiguate `.mod` (Amiga tracker module vs JVC/Panasonic/Canon MPEG-2 camcorder video)
        if ext == "mod" {
            if has_moi_sidecar
                || (deep_signature
                    && detect_mime(path).is_some_and(|m| m.starts_with("video/")))
            {
                return (CategoryId::PhotoVideo, "Видео".to_owned());
            }
            return (CategoryId::Audio, "Звуковые проекты и плейлисты".to_owned());
        }

        // 3. Compound or single extension
        if !ext.is_empty() {
            if let Some((cat, sub)) = lookup_extension(&ext) {
                return (cat, sub.to_owned());
            }
            if let Some((_, tail)) = ext.rsplit_once('.')
                && let Some((cat, sub)) = lookup_extension(tail)
            {
                return (cat, sub.to_owned());
            }
        }

        // 4. Deep magic-byte / MIME detection
        if deep_signature
            && let Some(mime) = detect_mime(path)
            && let Some((cat, sub)) = lookup_mime(&mime)
        {
            return (cat, sub.to_owned());
        }

        // 5. Fallback
        (CategoryId::Other, "Прочее".to_owned())
    }

    /// Categorizes a file using name, extension, and optional MIME detector callback.
    pub fn categorize_with<F>(
        &self,
        path: &Path,
        deep_signature: bool,
        detect_mime: F,
    ) -> (CategoryId, String)
    where
        F: FnOnce(&Path) -> Option<String>,
    {
        self.categorize_with_hint(path, deep_signature, false, detect_mime)
    }
}

/// Sanitizes a filename component by replacing Windows-illegal characters.
#[must_use]
pub fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

/// Computes target archive path strictly enforcing the 8-point specification:
/// - Media (`Фото и Видео`): `{Архив}\{ГГГГ}\{ММ — Месяц}\{ДД}\{ДД}_{ММ}_{ГГГГ}_{ЧЧ}_{ММ}_{СС}[_{МММ}].{ext}`
/// - Non-media (`Документы`, `Программы`, `Аудио и Музыка`, `Архивы`, `Код`, `Прочее`):
///   `{Архив}\{Категория}\{исходное_имя}.{ext}` (directly in root alongside years, no renaming, no subfolders)
/// - Undated media (no EXIF / container / filename date):
///   `{Архив}\📅 Проверить дату\{ДД}_{ММ}_{ГГГГ}_00_00_00_ПРЕДПОЛОЖИТЕЛЬНО.{ext}`
#[must_use]
pub fn compute_target_path(item: &FileItem, dest_root: &Path, settings: &AppSettings) -> PathBuf {
    let safe_name = sanitize_name(&item.name);
    if item.error.is_some() {
        return dest_root.join(BROKEN_FILES_DIR_NAME).join(safe_name);
    }
    let now_year = Local::now().year();
    let ext = if item.extension.is_empty() {
        String::new()
    } else {
        format!(".{}", item.extension)
    };

    if item.category.is_media() {
        if let Some(dt) = item.date_taken
            && dt.year() >= MIN_ARCHIVE_YEAR
            && dt.year() <= now_year + 1
        {
            let year_dir = dest_root.join(format!("{:04}", dt.year()));
            let day_dir = year_dir
                .join(month_folder_name(dt.month()))
                .join(format!("{:02}", dt.day()));
            let file_name = if settings.rename_media {
                let ms = dt.timestamp_subsec_millis();
                if ms > 0 {
                    format!("{}_{ms:03}{ext}", dt.format("%d_%m_%Y_%H_%M_%S"))
                } else {
                    format!("{}{ext}", dt.format("%d_%m_%Y_%H_%M_%S"))
                }
            } else {
                safe_name
            };
            return day_dir.join(file_name);
        }

        // No confirmed capture date -> root `📅 Проверить дату` with presumed FS date + `_ПРЕДПОЛОЖИТЕЛЬНО`
        let presumed = pick_plausible_year_date(item.created_time, item.modified_time);
        let check_name = format!("{}_00_00_00_ПРЕДПОЛОЖИТЕЛЬНО{ext}", presumed.format("%d_%m_%Y"));
        return dest_root.join("📅 Проверить дату").join(check_name);
    }

    // Non-media categories (Программы, Документы, Аудио и Музыка, Архивы, Код, Прочее)
    // live directly in root alongside year folders, flat and without renaming.
    dest_root.join(item.category.as_str()).join(safe_name)
}

fn pick_plausible_year_date(
    created: chrono::DateTime<Local>,
    modified: chrono::DateTime<Local>,
) -> chrono::DateTime<Local> {
    let max_year = Local::now().year() + 1;
    let c_ok = (MIN_ARCHIVE_YEAR..=max_year).contains(&created.year());
    let m_ok = (MIN_ARCHIVE_YEAR..=max_year).contains(&modified.year());
    match (c_ok, m_ok) {
        (true, true) => created.min(modified),
        (true, false) => created,
        (false, true) => modified,
        (false, false) => Local::now(),
    }
}

/// Parses `pattern=Category` glob rules separated by `;` or newlines.
pub fn parse_glob_rules(rules_str: &str) -> Result<Vec<(GlobMatcher, CategoryId)>, String> {
    let mut out = Vec::new();
    for chunk in rules_str.split([';', '\n']) {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((pat, cat_name)) = trimmed.split_once('=') else {
            return Err(format!("Ожидается формат «маска=Категория»: «{trimmed}»"));
        };
        let pat = pat.trim();
        let cat = CategoryId::from_name(cat_name.trim())
            .ok_or_else(|| format!("Неизвестная категория: «{}»", cat_name.trim()))?;
        let glob = GlobBuilder::new(pat)
            .case_insensitive(true)
            .build()
            .map_err(|e| format!("Ошибка в маске «{pat}»: {e}"))?;
        out.push((glob.compile_matcher(), cat));
    }
    Ok(out)
}

/// Compiles ignore glob patterns (`*.tmp; **/cache/**`) into a fast `GlobSet`.
pub fn compile_ignore_globs(patterns_str: &str) -> Result<Option<GlobSet>, String> {
    let mut builder = GlobSetBuilder::new();
    let mut count = 0usize;
    for chunk in patterns_str.split([';', ',', '\n']) {
        let pat = chunk.trim();
        if pat.is_empty() {
            continue;
        }
        let glob = GlobBuilder::new(pat)
            .case_insensitive(true)
            .build()
            .map_err(|e| format!("Ошибка в маске «{pat}»: {e}"))?;
        builder.add(glob);
        count += 1;
    }
    if count == 0 {
        return Ok(None);
    }
    builder
        .build()
        .map(Some)
        .map_err(|e| format!("Не удалось скомпилировать маски: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorizes_compound_extensions_and_special_filenames() {
        let cat = Categorizer::new("");
        let (c1, s1) = cat.categorize_with(Path::new("backup.tar.gz"), false, |_| None);
        assert_eq!(c1, CategoryId::Archives);
        assert_eq!(s1, "Архивы");

        let (c2, _) = cat.categorize_with(Path::new("Dockerfile"), false, |_| None);
        assert_eq!(c2, CategoryId::Code);

        let (c3, s3) = cat.categorize_with(Path::new("book.fb2.zip"), false, |_| None);
        assert_eq!(c3, CategoryId::Documents);
        assert_eq!(s3, "Электронные книги");
    }

    #[test]
    fn custom_rule_overrides_default_mapping() {
        let cat = Categorizer::new(".xyz=Документы; .jpg=Код");
        let (c1, s1) = cat.categorize_with(Path::new("secret.xyz"), false, |_| None);
        assert_eq!(c1, CategoryId::Documents);
        assert_eq!(s1, "Пользовательские");

        let (c2, _) = cat.categorize_with(Path::new("photo.jpg"), false, |_| None);
        assert_eq!(c2, CategoryId::Code);
    }

    #[test]
    fn falls_back_to_mime_when_extension_unknown() {
        let cat = Categorizer::new("");
        let (c1, s1) = cat.categorize_with(Path::new("blob_no_ext"), true, |_| {
            Some("image/png".to_owned())
        });
        assert_eq!(c1, CategoryId::PhotoVideo);
        assert_eq!(s1, "Фотографии");
    }

    #[test]
    fn glob_rules_route_and_ignore_globs_match() {
        let cat = Categorizer::with_globs("", "*отчёт*.pdf=Документы; **/screenshots/**=Фото и Видео");
        let (c1, s1) = cat.categorize_with(Path::new("C:/docs/финал_отчёт_2026.pdf"), false, |_| None);
        assert_eq!(c1, CategoryId::Documents);
        assert_eq!(s1, "Правила масок");

        let (c2, _) = cat.categorize_with(Path::new("C:/games/screenshots/pic.bin"), false, |_| None);
        assert_eq!(c2, CategoryId::PhotoVideo);

        let ignore = compile_ignore_globs("*.tmp; **/cache/**").unwrap().unwrap();
        assert!(ignore.is_match("temp/cache/data.bin"));
        assert!(ignore.is_match("notes.tmp"));
        assert!(!ignore.is_match("photo.jpg"));
    }

    #[test]
    fn invalid_glob_syntax_reports_clear_error() {
        assert!(compile_ignore_globs("[unclosed").is_err());
        assert!(parse_glob_rules("broken_no_equals").is_err());
    }

    #[test]
    fn supports_40_year_archive_and_named_month_folders() {
        use chrono::TimeZone;
        let dt = Local.with_ymd_and_hms(1986, 5, 10, 9, 8, 7).unwrap();
        let item = FileItem {
            path: PathBuf::from("C:/old/scan.jpg"),
            name: "scan.jpg".to_owned(),
            size: 1024,
            extension: "jpg".to_owned(),
            modified_time: dt,
            created_time: dt,
            relative_parent: None,
            is_hidden: false,
            is_system: false,
            category: CategoryId::PhotoVideo,
            subcategory: "Фотографии".to_owned(),
            date_taken: Some(dt),
            error: None,
        };
        let target = compute_target_path(&item, Path::new("D:/Archive"), &AppSettings::default());
        assert_eq!(
            target,
            PathBuf::from("D:/Archive/1986/05 — Май/10/10_05_1986_09_08_07.jpg")
        );
    }

    #[test]
    fn includes_milliseconds_in_media_filename_when_present() {
        use chrono::{TimeZone, Timelike};
        let dt = Local
            .with_ymd_and_hms(2015, 12, 5, 14, 30, 22)
            .unwrap()
            .with_nanosecond(450_000_000)
            .unwrap();
        let item = FileItem {
            path: PathBuf::from("C:/dcim/IMG_001.jpg"),
            name: "IMG_001.jpg".to_owned(),
            size: 2048,
            extension: "jpg".to_owned(),
            modified_time: dt,
            created_time: dt,
            relative_parent: None,
            is_hidden: false,
            is_system: false,
            category: CategoryId::PhotoVideo,
            subcategory: "Фотографии".to_owned(),
            date_taken: Some(dt),
            error: None,
        };
        let target = compute_target_path(&item, Path::new("D:/Archive"), &AppSettings::default());
        assert_eq!(
            target,
            PathBuf::from("D:/Archive/2015/12 — Декабрь/05/05_12_2015_14_30_22_450.jpg")
        );
    }

    #[test]
    fn routes_non_media_flat_to_root_category_without_renaming() {
        use chrono::TimeZone;
        let dt = Local.with_ymd_and_hms(2019, 3, 14, 10, 0, 0).unwrap();
        let table = FileItem {
            path: PathBuf::from("C:/work/2019/budget/отчёт.xlsx"),
            name: "отчёт.xlsx".to_owned(),
            size: 4096,
            extension: "xlsx".to_owned(),
            modified_time: dt,
            created_time: dt,
            relative_parent: Some(PathBuf::from("2019/budget")),
            is_hidden: false,
            is_system: false,
            category: CategoryId::Documents,
            subcategory: "Таблицы".to_owned(),
            date_taken: Some(dt),
            error: None,
        };
        let setup = FileItem {
            path: PathBuf::from("C:/downloads/tools/installer.exe"),
            name: "installer.exe".to_owned(),
            size: 8192,
            extension: "exe".to_owned(),
            modified_time: dt,
            created_time: dt,
            relative_parent: Some(PathBuf::from("tools")),
            is_hidden: false,
            is_system: false,
            category: CategoryId::Programs,
            subcategory: "Исполняемые файлы".to_owned(),
            date_taken: Some(dt),
            error: None,
        };

        let settings = AppSettings::default();
        assert_eq!(
            compute_target_path(&table, Path::new("D:/Archive"), &settings),
            PathBuf::from("D:/Archive/Документы/отчёт.xlsx")
        );
        assert_eq!(
            compute_target_path(&setup, Path::new("D:/Archive"), &settings),
            PathBuf::from("D:/Archive/Программы/installer.exe")
        );
    }
}
