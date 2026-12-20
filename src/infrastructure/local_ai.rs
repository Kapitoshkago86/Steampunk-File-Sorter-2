use crate::domain::entities::{AppSettings, HardwareInfo, StorageKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::Duration;

const DEFAULT_OLLAMA_ENDPOINT: &str = "http://127.0.0.1:11434";
const DEFAULT_LMSTUDIO_ENDPOINT: &str = "http://127.0.0.1:1234";
const DEFAULT_LLAMA_SERVER_ENDPOINT: &str = "http://127.0.0.1:8080";
const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(1500);
const CHAT_TIMEOUT: Duration = Duration::from_secs(90);
const APP_BUTTONS_GUIDE: &str = include_str!("../../BUTTONS_GUIDE.md");

/// Protocol spoken by a discovered local LLM server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalAiKind {
    Ollama,
    OpenAiCompatible,
}

/// A local LLM model discovered on the user's PC.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredModel {
    pub kind: LocalAiKind,
    pub provider_label: String,
    pub endpoint: String,
    pub model_id: String,
    pub size_gb: Option<f64>,
}

impl DiscoveredModel {
    #[must_use]
    pub fn display_label(&self) -> String {
        if let Some(gb) = self.size_gb {
            format!("{} · {} ({gb:.1} ГБ)", self.provider_label, self.model_id)
        } else {
            format!("{} · {}", self.provider_label, self.model_id)
        }
    }
}

/// Single turn in the short Gnome AI conversation history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

/// Owned snapshot of live UI state sent to the background AI worker / offline advisor.
#[derive(Debug, Clone, Default)]
pub struct GnomeLiveSnapshot {
    pub src_path: String,
    pub dest_path: String,
    pub dest_valid: bool,
    pub has_scan: bool,
    pub scan_count: usize,
    pub operation_active: bool,
    pub paused: bool,
    pub current_mode: Option<String>,
    pub sort_completed: bool,
    pub last_error: String,
}

/// Returns `true` for embedding/reranker models that should not appear as chat assistants.
#[must_use]
pub fn is_embedding_model(model_id: &str) -> bool {
    let lower = model_id.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "embed",
        "bge-m3",
        "bge-large",
        "bge-small",
        "bge-base",
        "minilm",
        "e5-",
        "gte-",
        "rerank",
        "nomic-embed",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

fn normalize_endpoint(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix("/v1").unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix("/api").unwrap_or(trimmed);
    trimmed.trim_end_matches('/').to_owned()
}

fn make_agent(timeout: Duration) -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn http_get_json(agent: &ureq::Agent, url: &str) -> Option<Value> {
    let mut resp = agent.get(url).call().ok()?;
    let body = resp.body_mut().read_to_string().ok()?;
    serde_json::from_str(&body).ok()
}

fn parse_ollama_tags(endpoint: &str, json: &Value) -> Vec<DiscoveredModel> {
    let mut out = Vec::new();
    let Some(arr) = json.get("models").and_then(Value::as_array) else {
        return out;
    };
    for item in arr {
        let Some(id) = item.get("name").or_else(|| item.get("model")).and_then(Value::as_str) else {
            continue;
        };
        let id = id.trim();
        if id.is_empty() || is_embedding_model(id) {
            continue;
        }
        let size_gb = item
            .get("size")
            .and_then(Value::as_u64)
            .filter(|&b| b > 0)
            .map(|b| (b as f64) / (1024.0 * 1024.0 * 1024.0));
        out.push(DiscoveredModel {
            kind: LocalAiKind::Ollama,
            provider_label: "Ollama".to_owned(),
            endpoint: endpoint.to_owned(),
            model_id: id.to_owned(),
            size_gb,
        });
    }
    out
}

fn parse_openai_models(endpoint: &str, json: &Value) -> Vec<DiscoveredModel> {
    let mut out = Vec::new();
    let Some(arr) = json.get("data").and_then(Value::as_array) else {
        return out;
    };
    let label = if endpoint.contains(":1234") {
        "LM Studio"
    } else if endpoint.contains(":11434") {
        "Ollama"
    } else {
        "Local AI"
    };
    for item in arr {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let id = id.trim();
        if id.is_empty() || is_embedding_model(id) {
            continue;
        }
        out.push(DiscoveredModel {
            kind: LocalAiKind::OpenAiCompatible,
            provider_label: label.to_owned(),
            endpoint: endpoint.to_owned(),
            model_id: id.to_owned(),
            size_gb: None,
        });
    }
    out
}

/// Probes common local LLM endpoints (Ollama, LM Studio, llama-server) and returns chat-capable models.
#[must_use]
pub fn discover_local_models(preferred_endpoint: &str) -> Vec<DiscoveredModel> {
    let agent = make_agent(DISCOVERY_TIMEOUT);
    let mut candidates = Vec::new();
    let pref = normalize_endpoint(preferred_endpoint);
    if !pref.is_empty() {
        candidates.push(pref);
    }
    for ep in [
        DEFAULT_OLLAMA_ENDPOINT,
        DEFAULT_LMSTUDIO_ENDPOINT,
        DEFAULT_LLAMA_SERVER_ENDPOINT,
    ] {
        let ep = ep.to_owned();
        if !candidates.contains(&ep) {
            candidates.push(ep);
        }
    }

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut discovered = Vec::new();

    for endpoint in candidates {
        let ollama_url = format!("{endpoint}/api/tags");
        let mut found = Vec::new();
        if let Some(json) = http_get_json(&agent, &ollama_url) {
            found = parse_ollama_tags(&endpoint, &json);
        }
        if found.is_empty() {
            let openai_url = format!("{endpoint}/v1/models");
            if let Some(json) = http_get_json(&agent, &openai_url) {
                found = parse_openai_models(&endpoint, &json);
            }
        }
        for model in found {
            let key = (model.endpoint.clone(), model.model_id.clone());
            if seen.insert(key) {
                discovered.push(model);
            }
        }
    }

    discovered
}

/// Picks the best fast all-round local assistant model from the discovered list.
#[must_use]
pub fn pick_recommended_model(models: &[DiscoveredModel]) -> Option<&DiscoveredModel> {
    if models.is_empty() {
        return None;
    }
    const PREFERRED: &[&str] = &["gemma4:12b", "qwen3.5:9b", "ministral-3:8b"];
    for target in PREFERRED {
        if let Some(m) = models
            .iter()
            .find(|m| m.model_id.eq_ignore_ascii_case(target))
        {
            return Some(m);
        }
    }
    // Prefer a compact gemma4 / qwen3 / llama model that fits comfortably on a 12 GB GPU
    if let Some(m) = models.iter().find(|m| {
        let lower = m.model_id.to_ascii_lowercase();
        let family_ok = lower.contains("gemma4") || lower.contains("qwen3") || lower.contains("llama");
        let size_ok = m.size_gb.is_none_or(|gb| gb <= 10.5);
        family_ok && size_ok
    }) {
        return Some(m);
    }
    models.first()
}

/// Strips `<think>...</think>` blocks emitted by some reasoning models over OpenAI-compatible APIs.
#[must_use]
pub fn strip_think_blocks(raw: &str) -> String {
    let mut s = raw.to_owned();
    while let Some(start) = s.find("<think>") {
        if let Some(rel_end) = s[start..].find("</think>") {
            let end = start + rel_end + "</think>".len();
            s.replace_range(start..end, "");
        } else {
            s.truncate(start);
            break;
        }
    }
    s.trim().to_owned()
}

/// Strips `<think>...</think>` blocks and common Markdown tokens so answers read cleanly in egui plain text.
#[must_use]
pub fn clean_markdown_for_plain_ui(raw: &str) -> String {
    let stripped = strip_think_blocks(raw);
    let mut lines = Vec::new();
    for line in stripped.lines() {
        let trimmed_start = line.trim_start();
        let without_heading = if let Some(rest) = trimmed_start.strip_prefix('#') {
            rest.trim_start_matches('#').trim_start()
        } else {
            trimmed_start
        };
        let normalized_bullet = if let Some(rest) = without_heading.strip_prefix("* ") {
            format!("• {rest}")
        } else if let Some(rest) = without_heading.strip_prefix("- ") {
            format!("• {rest}")
        } else {
            without_heading.to_owned()
        };
        let clean_line = normalized_bullet
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        lines.push(clean_line);
    }
    lines.join("\n").trim().to_owned()
}

fn parse_ollama_chat_response(json: &Value) -> Result<String, String> {
    let message = json.get("message");
    let content = message
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let cleaned = clean_markdown_for_plain_ui(content);
    if !cleaned.is_empty() {
        return Ok(cleaned);
    }
    let thinking = message
        .and_then(|m| m.get("thinking"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !thinking.trim().is_empty() {
        return Err(
            "Модель потратила лимит вывода на внутренние размышления. Повтори вопрос или выбери gemma4:12b / qwen3.5:9b."
                .to_owned(),
        );
    }
    if let Some(err) = json.get("error").and_then(Value::as_str) {
        return Err(err.to_owned());
    }
    Err("Модель вернула пустой ответ.".to_owned())
}

fn parse_openai_chat_response(json: &Value) -> Result<String, String> {
    let content = json
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let cleaned = clean_markdown_for_plain_ui(content);
    if !cleaned.is_empty() {
        return Ok(cleaned);
    }
    if let Some(err) = json
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(err.to_owned());
    }
    Err("Модель вернула пустой ответ.".to_owned())
}

/// Sends a chat request to the selected local LLM server (Ollama or OpenAI-compatible).
pub fn query_local_ai(
    target: &DiscoveredModel,
    system_prompt: &str,
    history: &[ChatMessage],
    user_prompt: &str,
) -> Result<String, String> {
    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(json!({ "role": "system", "content": system_prompt }));
    for msg in history {
        messages.push(json!({ "role": msg.role, "content": msg.content }));
    }
    messages.push(json!({ "role": "user", "content": user_prompt }));

    let (url, payload) = match target.kind {
        LocalAiKind::Ollama => (
            format!("{}/api/chat", target.endpoint.trim_end_matches('/')),
            json!({
                "model": target.model_id,
                "messages": messages,
                "stream": false,
                "think": false,
                "options": {
                    "num_ctx": 12288,
                    "num_predict": 1024,
                    "temperature": 0.35
                }
            }),
        ),
        LocalAiKind::OpenAiCompatible => (
            format!(
                "{}/v1/chat/completions",
                target.endpoint.trim_end_matches('/')
            ),
            json!({
                "model": target.model_id,
                "messages": messages,
                "stream": false,
                "max_tokens": 1024,
                "temperature": 0.35
            }),
        ),
    };

    let agent = make_agent(CHAT_TIMEOUT);
    let body_bytes = serde_json::to_vec(&payload).map_err(|e| format!("Ошибка JSON: {e}"))?;
    let mut resp = agent
        .post(&url)
        .header("Content-Type", "application/json")
        .send(body_bytes.as_slice())
        .map_err(|e| format!("Не удалось связаться с {}: {e}", target.provider_label))?;

    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Ошибка чтения ответа: {e}"))?;
    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("Некорректный JSON-ответ: {e}"))?;

    match target.kind {
        LocalAiKind::Ollama => parse_ollama_chat_response(&json),
        LocalAiKind::OpenAiCompatible => parse_openai_chat_response(&json),
    }
}

/// Builds a concise Russian system prompt containing live PC telemetry, settings, and UI state.
#[must_use]
pub fn build_system_prompt(
    hw: &HardwareInfo,
    settings: &AppSettings,
    snap: &GnomeLiveSnapshot,
) -> String {
    let mut disks_str = String::new();
    for d in &hw.disks {
        let label_part = if d.label.trim().is_empty() {
            String::new()
        } else {
            format!(" «{}»", d.label.trim())
        };
        disks_str.push_str(&format!(
            "- {} [{}] {}{}: свободно {:.1} из {:.1} ГБ ({:.0}% занято)\n",
            d.mount_point,
            d.storage_kind.label(),
            d.fs_type,
            label_part,
            d.free_gb,
            d.total_gb,
            d.used_percent
        ));
    }
    if disks_str.is_empty() {
        disks_str.push_str("- (данные о дисках ещё обновляются)\n");
    }

    let mut temps_str = String::new();
    for t in hw.temperatures.iter().take(4) {
        temps_str.push_str(&format!("- {}: {:.0}°C\n", t.label, t.temp_c));
    }

    let mut procs_str = String::new();
    for p in hw.top_processes.iter().take(5) {
        procs_str.push_str(&format!(
            "- {} (CPU {:.1}%, RAM {:.0} МБ)\n",
            p.name, p.cpu_usage, p.memory_mb
        ));
    }

    let src = if snap.src_path.is_empty() {
        "не выбрана"
    } else {
        snap.src_path.as_str()
    };
    let dst = if snap.dest_path.is_empty() {
        "авто (рядом с источником)"
    } else {
        snap.dest_path.as_str()
    };
    let err = if snap.last_error.is_empty() {
        "нет"
    } else {
        snap.last_error.as_str()
    };

    format!(
        "Ты — Гном-машинист, встроенный помощник программы «Steampunk File Sorter 2» (написана на Rust + egui).\n\
         Ты ЗНАЕШЬ об этой программе всё, что указано в официальном справочнике ниже. Отвечай уверенно, точно, называя реальные кнопки и горячие клавиши.\n\
         Правила ответа:\n\
         - Всегда отвечай по-русски, кратко, тепло и по делу (формат прямой ответ на вопрос пользователя).\n\
         - Пиши ЧИСТЫМ текстом БЕЗ Markdown (не используй **, __, #, ##, ### и обратные кавычки). Для списков используй символ • и короткие абзацы.\n\
         - Опирайся на реальные данные ПК, текущие настройки программы и полный справочник ниже.\n\n\
         [ТЕХНИЧЕСКАЯ КАРТОЧКА ПРОГРАММЫ]\n\
         - 7 категорий файлов: Фото и Видео (Дагеротипы и Кино), Документы (Манускрипты), Аудио и Музыка (Фонограф), Архивы (Сундуки), Программы (Механизмы), Код (Чертежи), Прочее (Разная кладь).\n\
         - Внутренние даты съёмки: EXIF, QuickTime mvhd/meta, XMP, AVI IDIT, MOI sidecar (игнорирует даты в именах файлов, отсекает сброшенные даты камеры).\n\
         - Поддержка пар Live Photo (HEIC + MOV с одинаковым именем).\n\
         - SQLite-кэш результатов сканирования и хэшей для ускорения повторных проходов.\n\
         - 3-ступенчатый поиск дубликатов (размер → частичный хэш head/tail → полный хэш BLAKE3 / xxHash64 / SHA-256 / MD5).\n\
         - Удаление дубликатов: Корзина Windows или Карантин внутри архива с полным откатом Ctrl+Z.\n\
         - Поддержка собственных правил (glob/расширения), исключений и пресетов настроек.\n\n\
         [ПОЛНЫЙ СПРАВОЧНИК ПРОГРАММЫ STEAMPUNK FILE SORTER 2]\n\
         {}\n\n\
         [ПАСПОРТ ПК]\n\
         Класс: {}\n\
         ОС: {} {}\n\
         CPU: {} ({} физ. / {} лог. потоков, загрузка {:.0}%)\n\
         RAM: {:.1} / {:.1} ГБ занято (свободно {:.1} ГБ)\n\
         GPU: {} (VRAM {:.1} / {:.1} ГБ)\n\
         Диски:\n{}\
         Температуры:\n{}\
         Топ процессов:\n{}\n\
         [ТЕКУЩИЕ НАСТРОЙКИ ПРОГРАММЫ]\n\
         auto_hardware_tuning={}\n\
         thread_count={} (рекомендуется {})\n\
         io_buffer_size_kb={} (рекомендуется {})\n\
         hash_algorithm={}\n\
         use_gpu={}\n\
         copy_instead_of_move={}\n\
         remove_duplicates={}\n\
         fast_direct_move={}\n\
         preview_mode={}\n\
         read_only_mode={}\n\
         background_priority={}\n\
         enable_cache={}\n\n\
         [СОСТОЯНИЕ ОКНА]\n\
         Источник: {}\n\
         Назначение: {} (валидно: {})\n\
         Сканирование: {} ({} файлов)\n\
         Операция активна: {} (пауза: {}, режим: {:?})\n\
         Последняя ошибка: {}\n\n\
         Если даёшь советы по настройке — называй конкретные значения (потоки, буфер, алгоритм хэша, безопасное копирование, GPU для видео) и учитывай HDD/SSD/NVMe/USB и свободное место на выбранных дисках.",
        APP_BUTTONS_GUIDE.trim(),
        hw.tier.label(),
        hw.os_name,
        hw.os_version,
        hw.cpu_brand,
        hw.physical_cores,
        hw.logical_cores,
        hw.cpu_usage_percent,
        hw.ram_used_gb,
        hw.ram_total_gb,
        hw.ram_available_gb,
        hw.gpu_name,
        hw.gpu_vram_used_gb,
        hw.gpu_vram_total_gb,
        disks_str,
        if temps_str.is_empty() { "- нет данных\n" } else { &temps_str },
        if procs_str.is_empty() { "- нет данных\n" } else { &procs_str },
        settings.auto_hardware_tuning,
        settings.thread_count,
        hw.recommended_threads,
        settings.io_buffer_size_kb,
        hw.recommended_buffer_kb,
        settings.hash_algorithm.label(),
        settings.use_gpu,
        settings.copy_instead_of_move,
        settings.remove_duplicates,
        settings.fast_direct_move,
        settings.preview_mode,
        settings.read_only_mode,
        settings.background_priority,
        settings.enable_cache,
        src,
        dst,
        snap.dest_valid,
        snap.has_scan,
        snap.scan_count,
        snap.operation_active,
        snap.paused,
        snap.current_mode,
        err,
    )
}

fn find_disk_for_path<'a>(
    hw: &'a HardwareInfo,
    path: &str,
) -> Option<&'a crate::domain::entities::DiskInfo> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    hw.disks
        .iter()
        .filter(|d| !d.mount_point.is_empty() && lower.starts_with(&d.mount_point.to_ascii_lowercase()))
        .max_by_key(|d| d.mount_point.len())
}

/// Built-in zero-dependency hardware advisor used in Offline mode or as a fallback when no local AI is running.
#[must_use]
pub fn build_offline_hardware_advice(
    hw: &HardwareInfo,
    settings: &AppSettings,
    snap: &GnomeLiveSnapshot,
) -> (String, String) {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "Железо: {} ({} физ. / {} лог. потоков, {:.1} ГБ RAM, GPU: {}).",
        hw.cpu_brand, hw.physical_cores, hw.logical_cores, hw.ram_total_gb, hw.gpu_name
    ));
    lines.push(format!(
        "Класс машины: {}. Рекомендация ядра: {} потоков, буфер {} КБ.",
        hw.tier.label(),
        hw.recommended_threads,
        hw.recommended_buffer_kb
    ));

    if settings.thread_count != hw.recommended_threads || settings.io_buffer_size_kb != hw.recommended_buffer_kb {
        lines.push(format!(
            "• Потоки и буфер: сейчас {} потоков / {} КБ. Включи «Автоподстройка» в «Настройки» или нажми «Применить» в «Паспорт ПК» ({} / {} КБ).",
            settings.thread_count,
            settings.io_buffer_size_kb,
            hw.recommended_threads,
            hw.recommended_buffer_kb
        ));
    }

    if let Some(src_disk) = find_disk_for_path(hw, &snap.src_path) {
        match src_disk.storage_kind {
            StorageKind::Hdd => lines.push(format!(
                "• Диск-источник {} — это HDD (винчестер). Не ставь слишком много потоков, чтобы головка диска не тратила время на перескоки.",
                src_disk.mount_point
            )),
            StorageKind::Usb => lines.push(format!(
                "• Диск-источник {} — USB / сменный носитель. Для безопасности оставь «Копировать вместо перемещения» (не переносить до проверки).",
                src_disk.mount_point
            )),
            StorageKind::Nvme => lines.push(format!(
                "• Диск-источник {} — быстрый NVMe. Можно смело использовать BLAKE3 или xxHash64 для молниеносного поиска дубликатов.",
                src_disk.mount_point
            )),
            StorageKind::SataSsd => lines.push(format!(
                "• Диск-источник {} — SATA SSD. Оптимальный режим: баланс скорости и бережной проверки BLAKE3.",
                src_disk.mount_point
            )),
        }
    }

    for disk in &hw.disks {
        if disk.used_percent >= 88.0 || disk.free_gb < 15.0 {
            lines.push(format!(
                "• Мало места на {} ({}): свободно {:.1} ГБ ({:.0}% занято). Не складывай туда крупные копии!",
                disk.mount_point,
                disk.storage_kind.label(),
                disk.free_gb,
                disk.used_percent
            ));
        }
    }

    let gpu_lower = hw.gpu_name.to_ascii_lowercase();
    if gpu_lower.contains("nvidia") || gpu_lower.contains("rtx") || gpu_lower.contains("gtx") {
        lines.push("• Обнаружена видеокарта NVIDIA — в «Конвертация видео в MP4» лучше использовать аппаратное ускорение (NVENC).".to_owned());
    }

    if hw.ram_used_percent >= 80.0 {
        lines.push(format!(
            "• Память сейчас загружена на {:.0}% — лучше уменьшить буфер чтения или закрыть лишние тяжёлые программы.",
            hw.ram_used_percent
        ));
    }

    if lines.len() == 2 {
        lines.push("• Текущие настройки отлично подходят под твой компьютер — можно начинать разбор!".to_owned());
    }

    (
        "Анализ ПК (встроенный оффлайн-советник)".to_owned(),
        lines.join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::{DiskInfo, HardwareTier};

    #[test]
    fn filters_embedding_models() {
        assert!(is_embedding_model("nomic-embed-text:latest"));
        assert!(is_embedding_model("bge-m3:latest"));
        assert!(is_embedding_model("all-MiniLM-L6-v2"));
        assert!(!is_embedding_model("gemma4:12b"));
        assert!(!is_embedding_model("qwen3-coder:30b"));
    }

    #[test]
    fn picks_recommended_model_priority() {
        let models = vec![
            DiscoveredModel {
                kind: LocalAiKind::Ollama,
                provider_label: "Ollama".to_owned(),
                endpoint: DEFAULT_OLLAMA_ENDPOINT.to_owned(),
                model_id: "qwen3-coder:30b".to_owned(),
                size_gb: Some(18.0),
            },
            DiscoveredModel {
                kind: LocalAiKind::Ollama,
                provider_label: "Ollama".to_owned(),
                endpoint: DEFAULT_OLLAMA_ENDPOINT.to_owned(),
                model_id: "qwen3.5:9b".to_owned(),
                size_gb: Some(6.6),
            },
            DiscoveredModel {
                kind: LocalAiKind::Ollama,
                provider_label: "Ollama".to_owned(),
                endpoint: DEFAULT_OLLAMA_ENDPOINT.to_owned(),
                model_id: "gemma4:12b".to_owned(),
                size_gb: Some(8.0),
            },
        ];
        assert_eq!(
            pick_recommended_model(&models).map(|m| m.model_id.as_str()),
            Some("gemma4:12b")
        );
    }

    #[test]
    fn parses_ollama_and_openai_responses_and_strips_think() {
        let ollama = json!({
            "message": { "role": "assistant", "content": "<think>hmm</think>\nСовет: поставь 8 потоков." }
        });
        assert_eq!(
            parse_ollama_chat_response(&ollama).expect("ollama ok"),
            "Совет: поставь 8 потоков."
        );

        let openai = json!({
            "choices": [{ "message": { "content": "<think>secret</think>Готово!" } }]
        });
        assert_eq!(
            parse_openai_chat_response(&openai).expect("openai ok"),
            "Готово!"
        );
    }

    #[test]
    fn offline_advisor_warns_about_hdd_and_low_space() {
        let hw = HardwareInfo {
            tier: HardwareTier::Powerful,
            cpu_brand: "Ryzen 7".to_owned(),
            physical_cores: 8,
            logical_cores: 16,
            ram_total_gb: 32.0,
            gpu_name: "NVIDIA GeForce RTX 5070".to_owned(),
            recommended_threads: 8,
            recommended_buffer_kb: 256,
            disks: vec![DiskInfo {
                mount_point: "D:\\".to_owned(),
                label: "HDD".to_owned(),
                fs_type: "NTFS".to_owned(),
                disk_kind: "HDD".to_owned(),
                storage_kind: StorageKind::Hdd,
                total_gb: 1000.0,
                used_gb: 940.0,
                free_gb: 60.0,
                used_percent: 94.0,
                is_removable: false,
            }],
            ..HardwareInfo::default()
        };
        let settings = AppSettings {
            thread_count: 16,
            io_buffer_size_kb: 128,
            ..AppSettings::default()
        };
        let snap = GnomeLiveSnapshot {
            src_path: "D:\\Photos".to_owned(),
            ..GnomeLiveSnapshot::default()
        };
        let (_, body) = build_offline_hardware_advice(&hw, &settings, &snap);
        assert!(body.contains("HDD"));
        assert!(body.contains("Мало места"));
        assert!(body.contains("NVIDIA"));
    }

    #[test]
    fn handles_thinking_only_ollama_response_gracefully() {
        let resp = json!({
            "message": { "role": "assistant", "content": "", "thinking": "Long internal chain of thought..." }
        });
        let err = parse_ollama_chat_response(&resp).expect_err("should explain thinking-only cutoff");
        assert!(err.contains("внутренние размышления"));
    }

    #[test]
    fn system_prompt_formats_disks_cleanly() {
        let hw = HardwareInfo {
            disks: vec![
                DiskInfo {
                    mount_point: "C:\\".to_owned(),
                    label: String::new(),
                    fs_type: "NTFS".to_owned(),
                    disk_kind: "SSD".to_owned(),
                    storage_kind: StorageKind::Nvme,
                    total_gb: 500.0,
                    used_gb: 200.0,
                    free_gb: 300.0,
                    used_percent: 40.0,
                    is_removable: false,
                },
                DiskInfo {
                    mount_point: "D:\\".to_owned(),
                    label: "Архив".to_owned(),
                    fs_type: "NTFS".to_owned(),
                    disk_kind: "HDD".to_owned(),
                    storage_kind: StorageKind::Hdd,
                    total_gb: 2000.0,
                    used_gb: 1000.0,
                    free_gb: 1000.0,
                    used_percent: 50.0,
                    is_removable: false,
                },
            ],
            ..HardwareInfo::default()
        };
        let prompt = build_system_prompt(&hw, &AppSettings::default(), &GnomeLiveSnapshot::default());
        assert!(prompt.contains("- C:\\ [NVMe] NTFS: свободно"));
        assert!(prompt.contains("- D:\\ [HDD (Винчестер)] NTFS «Архив»: свободно"));
        assert!(!prompt.contains("\"NTFS\""));
    }

    #[test]
    fn cleans_markdown_for_plain_ui() {
        let raw = "<think>draft</think>\n### Заголовок\n* **Пункт 1**: используй `Ctrl+Z`\n- Пункт 2";
        let clean = clean_markdown_for_plain_ui(raw);
        assert!(!clean.contains("<think>"));
        assert!(!clean.contains("###"));
        assert!(!clean.contains("**"));
        assert!(!clean.contains('`'));
        assert!(clean.contains("Заголовок"));
        assert!(clean.contains("• Пункт 1: используй Ctrl+Z"));
        assert!(clean.contains("• Пункт 2"));
    }

    #[test]
    fn system_prompt_contains_full_program_guide() {
        let prompt = build_system_prompt(
            &HardwareInfo::default(),
            &AppSettings::default(),
            &GnomeLiveSnapshot::default(),
        );
        assert!(prompt.contains("WI-FI ПЕРЕДАЧА"));
        assert!(prompt.contains("КОНВЕРТАЦИЯ ВИДЕО В MP4"));
        assert!(prompt.contains("БЕРЕЖНАЯ СОРТИРОВКА"));
        assert!(prompt.contains("Ctrl+Z"));
        assert!(prompt.contains("SQLite"));
    }

    #[test]
    #[ignore = "requires a live local Ollama server with gemma4:12b"]
    fn live_ollama_discovery_and_chat_smoke() {
        let models = discover_local_models(DEFAULT_OLLAMA_ENDPOINT);
        let ids: Vec<&str> = models.iter().map(|m| m.model_id.as_str()).collect();
        println!("DISCOVERED: {ids:?}");
        assert!(ids.contains(&"gemma4:12b"), "gemma4:12b not found in {ids:?}");
        assert!(!ids.iter().any(|id| is_embedding_model(id)), "embedding leaked: {ids:?}");

        let target = models
            .iter()
            .find(|m| m.model_id == "gemma4:12b")
            .expect("gemma4:12b present");
        let hw = HardwareInfo {
            cpu_brand: "Test CPU".to_owned(),
            physical_cores: 8,
            logical_cores: 16,
            ram_total_gb: 32.0,
            ..HardwareInfo::default()
        };
        let sys = build_system_prompt(&hw, &AppSettings::default(), &GnomeLiveSnapshot::default());
        let reply = query_local_ai(target, &sys, &[], "Ответь одним словом: ОК")
            .expect("live ollama reply ok");
        println!("LIVE_REPLY: {reply}");
        assert!(!reply.trim().is_empty());
    }
}
