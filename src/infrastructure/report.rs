use crate::domain::entities::{CategoryId, SortResult, format_bytes, format_duration_ru};
use crate::domain::error::SorterError;
use chrono::{Datelike, Local};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Generates a steampunk-styled HTML archive summary `_Летопись_архива.html` in `dest_root`.
pub fn write_archive_chronicle_html(
    dest_root: &Path,
    result: &SortResult,
) -> Result<PathBuf, SorterError> {
    std::fs::create_dir_all(dest_root).map_err(|e| SorterError::io(dest_root, e))?;
    let report_path = dest_root.join("_Летопись_архива.html");

    let mut by_year: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for item in &result.scanned_files {
        if !item.category.is_media() {
            continue;
        }
        let year_key = item.date_taken.map_or_else(
            || "Проверить дату".to_owned(),
            |dt| format!("{:04}", dt.year()),
        );
        let entry = by_year.entry(year_key).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = entry.1.saturating_add(item.size);
    }

    let mut year_rows = String::new();
    for (year, (count, bytes)) in &by_year {
        year_rows.push_str(&format!(
            "<tr><td>{year}</td><td>{count}</td><td>{}</td></tr>\n",
            format_bytes(*bytes)
        ));
    }
    if year_rows.is_empty() {
        year_rows.push_str("<tr><td colspan='3'>Медиафайлы по годам не обнаружены</td></tr>\n");
    }

    let mut cat_rows = String::new();
    for cat in CategoryId::ALL {
        let (count, bytes) = result.category_stats.get(&cat).copied().unwrap_or((0, 0));
        if count > 0 {
            cat_rows.push_str(&format!(
                "<tr><td>{} ({})</td><td>{count}</td><td>{}</td></tr>\n",
                cat.as_str(),
                cat.steampunk_label(),
                format_bytes(bytes)
            ));
        }
    }

    let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>Летопись архива — Steampunk File Sorter 2</title>
<style>
  body {{ background:#150c04; color:#e8c878; font-family:Georgia, serif; margin:28px; }}
  h1, h2 {{ color:#f5e060; border-bottom:1px solid #7a5010; padding-bottom:6px; }}
  .grid {{ display:flex; gap:16px; flex-wrap:wrap; margin-bottom:20px; }}
  .card {{ background:#1e1006; border:1px solid #c89020; border-radius:6px; padding:12px 18px; min-width:170px; }}
  .val {{ font-family:'Courier New', monospace; font-size:20px; color:#80e820; font-weight:bold; }}
  table {{ width:100%; border-collapse:collapse; margin-top:10px; margin-bottom:24px; background:#1e1006; }}
  th, td {{ border:1px solid #4a3008; padding:8px 12px; text-align:left; }}
  th {{ background:#38180a; color:#f5e060; }}
</style>
</head>
<body>
<h1>⚙ Летопись архива — Steampunk File Sorter 2 (Сортировщик Файлов 2)</h1>
<p>Сформировано: <b>{now_str}</b></p>
<div class="grid">
  <div class="card"><div>Всего файлов</div><div class="val">{}</div></div>
  <div class="card"><div>Общий объём</div><div class="val">{}</div></div>
  <div class="card"><div>Уложено в архив</div><div class="val">{}</div></div>
  <div class="card"><div>Удалено 100% копий</div><div class="val">{}</div></div>
  <div class="card"><div>Сбережено места</div><div class="val">{}</div></div>
  <div class="card"><div>Ошибок</div><div class="val">{}</div></div>
</div>
<h2>📅 Хронология Фото и Видео по годам</h2>
<table>
  <tr><th>Год</th><th>Файлов</th><th>Объём</th></tr>
  {year_rows}
</table>
<h2>📦 Разбивка по отсекам</h2>
<table>
  <tr><th>Категория</th><th>Файлов</th><th>Объём</th></tr>
  {cat_rows}
</table>
</body>
</html>
"#,
        result.total_files,
        format_bytes(result.total_size_bytes),
        result.files_moved,
        result.duplicates_removed,
        format_bytes(result.space_saved_bytes),
        result.errors_count
    );

    std::fs::write(&report_path, html).map_err(|e| SorterError::io(&report_path, e))?;
    Ok(report_path)
}

/// Formats a clear, human-readable Russian text report of the completed sort/analysis.
#[must_use]
pub fn format_archive_report_txt(result: &SortResult) -> String {
    let generated_at = Local::now().format("%d.%m.%Y %H:%M:%S");
    let dest_str = result
        .destination_path
        .as_ref()
        .map_or_else(|| "не указан".to_owned(), |p| p.display().to_string());
    let duration_str = format_duration_ru(result.duration_seconds.ceil() as u64);

    let mut out = String::new();
    out.push_str("============================================================\r\n");
    out.push_str("  STEAMPUNK FILE SORTER 2 — ОТЧЁТ О ПРОДЕЛАННОЙ РАБОТЕ\r\n");
    out.push_str("============================================================\r\n");
    out.push_str(&format!("Дата отчёта:           {generated_at}\r\n"));
    out.push_str(&format!("Папка назначения:      {dest_str}\r\n\r\n"));
    out.push_str("--- ОБЩИЕ ИТОГИ ---\r\n");
    out.push_str(&format!(
        "Всего отсканировано:   {} файлов ({})\r\n",
        result.total_files,
        format_bytes(result.total_size_bytes)
    ));
    out.push_str(&format!(
        "  • Фотографий:        {} ({})\r\n",
        result.photos_count,
        format_bytes(result.photos_bytes)
    ));
    out.push_str(&format!(
        "  • Видео:             {} ({})\r\n",
        result.videos_count,
        format_bytes(result.videos_bytes)
    ));
    out.push_str(&format!(
        "Найдено дубликатов:    {} ({})\r\n",
        result.duplicates_found,
        format_bytes(result.duplicates_size_bytes)
    ));
    out.push_str(&format!(
        "Удалено дубликатов:    {} (освобождено {})\r\n",
        result.duplicates_removed,
        format_bytes(result.space_saved_bytes)
    ));
    out.push_str(&format!("Отсортировано/уложено: {}\r\n", result.files_moved));
    out.push_str(&format!("Проверено BLAKE3:      {}\r\n", result.verified_files));
    out.push_str(&format!("В «Проверить дату»:    {}\r\n", result.undated_files));
    out.push_str(&format!("Пропущено:             {}\r\n", result.files_skipped));
    out.push_str(&format!("Ошибок / сбоев:        {}\r\n", result.errors_count));
    out.push_str(&format!(
        "Затраченное время:     {:.2} сек ({duration_str})\r\n",
        result.duration_seconds
    ));
    out.push_str(&format!(
        "Средняя скорость:      {:.1} МБ/с\r\n\r\n",
        result.average_speed_mb_per_sec
    ));

    out.push_str("--- ПО КАТЕГОРИЯМ ---\r\n");
    for cat in CategoryId::ALL {
        let (count, bytes) = result.category_stats.get(&cat).copied().unwrap_or((0, 0));
        if count > 0 {
            out.push_str(&format!(
                "  • {:<20} {:>7} шт.  ({})\r\n",
                cat.as_str(),
                count,
                format_bytes(bytes)
            ));
        }
    }
    if !result.error_files.is_empty() {
        out.push_str("\r\n--- СБОИ И ОШИБКИ ---\r\n");
        for err in &result.error_files {
            out.push_str(&format!("  ! {err}\r\n"));
        }
    }
    out.push_str("============================================================\r\n");
    out
}

/// Writes `_Отчёт_сортировки.txt` inside `dest_root`.
pub fn write_archive_report_txt(
    dest_root: &Path,
    result: &SortResult,
) -> Result<PathBuf, SorterError> {
    std::fs::create_dir_all(dest_root).map_err(|e| SorterError::io(dest_root, e))?;
    let report_path = dest_root.join("_Отчёт_сортировки.txt");
    let text = format_archive_report_txt(result);
    std::fs::write(&report_path, text).map_err(|e| SorterError::io(&report_path, e))?;
    Ok(report_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::FileItem;
    use chrono::TimeZone;
    use tempfile::TempDir;

    #[test]
    fn generates_archive_chronicle_html() {
        let dir = TempDir::new().expect("tempdir");
        let now = Local::now();
        let dt_2014 = Local.with_ymd_and_hms(2014, 7, 15, 12, 0, 0).single().expect("dt");

        let mut res = SortResult {
            total_files: 1,
            total_size_bytes: 2048,
            files_moved: 1,
            scanned_files: vec![FileItem {
                path: dir.path().join("img.jpg"),
                name: "img.jpg".to_owned(),
                size: 2048,
                extension: "jpg".to_owned(),
                modified_time: now,
                created_time: now,
                relative_parent: None,
                is_hidden: false,
                is_system: false,
                category: CategoryId::PhotoVideo,
                subcategory: "Фотографии".to_owned(),
                date_taken: Some(dt_2014),
                error: None,
            }],
            ..SortResult::default()
        };
        res.category_stats.insert(CategoryId::PhotoVideo, (1, 2048));

        let out = write_archive_chronicle_html(dir.path(), &res).expect("write html");
        let text = std::fs::read_to_string(out).expect("read html");
        assert!(text.contains("2014"));
        assert!(text.contains("Летопись архива"));

        let txt_path = write_archive_report_txt(dir.path(), &res).expect("write txt");
        let txt = std::fs::read_to_string(txt_path).expect("read txt");
        assert!(txt.contains("ОТЧЁТ О ПРОДЕЛАННОЙ РАБОТЕ"));
        assert!(txt.contains("Всего отсканировано:   1"));
    }
}
