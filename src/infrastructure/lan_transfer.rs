use crate::infrastructure::fs_ops::apply_file_timestamps;
use crate::infrastructure::hasher::compute_blake3_hex;
use chrono::{DateTime, Local, TimeZone};
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DISCOVERY_PORT: u16 = 45777;
pub const DEFAULT_HTTP_PORT: u16 = 45778;
pub const DEFAULT_PC_TCP_PORT: u16 = 45779;
const IO_BUF_SIZE: usize = 512 * 1024;
const FIREWALL_RULE_TCP: &str = "Steampunk File Sorter 2 (Wi-Fi TCP)";
const FIREWALL_RULE_UDP: &str = "Steampunk File Sorter 2 (Wi-Fi UDP)";

/// Checks whether inbound Windows Firewall rules for our Wi-Fi transfer ports are already present.
#[must_use]
pub fn is_firewall_configured() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("netsh")
            .args([
                "advfirewall",
                "firewall",
                "show",
                "rule",
                &format!("name={FIREWALL_RULE_TCP}"),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Triggers a standard Windows UAC prompt (`runas`) to add inbound Windows Firewall rules
/// for TCP ports `45778,45779` and UDP port `45777` (across both Private and Public profiles)
/// so phones and other PCs on the same Wi-Fi router can reach this computer.
pub fn request_open_windows_firewall() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let to_wide = |s: &str| -> Vec<u16> {
            std::ffi::OsStr::new(s)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        };
        let cmd = format!(
            "netsh advfirewall firewall delete rule name=\"{FIREWALL_RULE_TCP}\" >nul 2>&1 & \
             netsh advfirewall firewall delete rule name=\"{FIREWALL_RULE_UDP}\" >nul 2>&1 & \
             netsh advfirewall firewall add rule name=\"{FIREWALL_RULE_TCP}\" dir=in action=allow protocol=TCP localport={DEFAULT_HTTP_PORT},{DEFAULT_PC_TCP_PORT} profile=any & \
             netsh advfirewall firewall add rule name=\"{FIREWALL_RULE_UDP}\" dir=in action=allow protocol=UDP localport={DISCOVERY_PORT} profile=any"
        );
        let op = to_wide("runas");
        let file = to_wide("cmd.exe");
        let params = to_wide(&format!("/C {cmd}"));
        // SAFETY: all pointers are valid null-terminated UTF-16 strings for the duration of the call.
        let rc = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                0, // SW_HIDE
            )
        };
        if rc <= 32 {
            return Err("Не удалось открыть запрос прав администратора (UAC отменён).".to_owned());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub width: usize,
    pub modules: Vec<bool>,
}

/// Builds a square QR matrix (`true` = dark module) for rendering in egui.
pub fn build_qr_matrix(data: &str) -> Option<QrMatrix> {
    let code = QrCode::new(data.as_bytes()).ok()?;
    let width = code.width();
    let modules = code
        .to_colors()
        .into_iter()
        .map(|c| c == qrcode::Color::Dark)
        .collect();
    Some(QrMatrix { width, modules })
}

/// Formats a standard Wi-Fi connection QR payload (`WIFI:T:WPA;S:...;P:...;;`).
#[must_use]
pub fn format_wifi_qr_payload(ssid: &str, password: &str) -> String {
    let esc = |s: &str| {
        s.replace('\\', "\\\\")
            .replace(';', "\\;")
            .replace(',', "\\,")
            .replace(':', "\\:")
    };
    if password.is_empty() {
        format!("WIFI:T:nopass;S:{};;", esc(ssid))
    } else {
        format!("WIFI:T:WPA;S:{};P:{};;", esc(ssid), esc(password))
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredPeer {
    pub name: String,
    pub ip: String,
    pub tcp_port: u16,
    pub last_seen: Instant,
}

#[derive(Debug, Clone)]
pub enum LanEvent {
    ServerStarted {
        url: String,
        ip: String,
        port: u16,
    },
    IncomingStarted {
        source: String,
        file_name: String,
        total_bytes: u64,
    },
    IncomingProgress {
        file_name: String,
        received_bytes: u64,
        total_bytes: u64,
    },
    IncomingCompleted {
        source: String,
        saved_path: PathBuf,
        size: u64,
        verified_blake3: bool,
    },
    IncomingFailed {
        file_name: String,
        reason: String,
    },
    OutgoingProgress {
        file_name: String,
        sent_files: usize,
        total_files: usize,
    },
    OutgoingCompleted {
        peer_name: String,
        files_sent: usize,
        bytes_sent: u64,
        errors: usize,
    },
    PeerUpdated(DiscoveredPeer),
    Error(String),
}

pub struct PhoneHttpServerHandle {
    stop: Arc<AtomicBool>,
    dest_dir: Arc<Mutex<PathBuf>>,
    pub port: u16,
    pub token: String,
    pub url: String,
    pub qr: Option<QrMatrix>,
}

impl PhoneHttpServerHandle {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn set_dest_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.dest_dir.lock() {
            *guard = dir;
        }
    }

    pub fn switch_ip(&mut self, ip: &str) {
        self.url = format!("http://{ip}:{}/s/{}", self.port, self.token);
        self.qr = build_qr_matrix(&self.url);
    }
}

impl Drop for PhoneHttpServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct PcLanServiceHandle {
    stop: Arc<AtomicBool>,
    dest_dir: Arc<Mutex<PathBuf>>,
    pub tcp_port: u16,
    pub local_ip: String,
    pub machine_name: String,
}

impl PcLanServiceHandle {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn set_dest_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.dest_dir.lock() {
            *guard = dir;
        }
    }
}

impl Drop for PcLanServiceHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone)]
pub struct LanInterfaceOption {
    pub name: String,
    pub ip: String,
}

/// Lists usable LAN IPv4 addresses sorted by home-Wi-Fi priority (`192.168.*` > `10.*` > `172.16..31.*`),
/// filtering out loopback, link-local (`169.254.*`), and common virtual/VPN adapters.
#[must_use]
pub fn list_lan_ipv4_candidates() -> Vec<LanInterfaceOption> {
    let mut candidates: Vec<(u8, LanInterfaceOption)> = Vec::new();
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (name, ip) in ifaces {
            let std::net::IpAddr::V4(v4) = ip else {
                continue;
            };
            if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let is_virtual = [
                "vethernet",
                "virtualbox",
                "vmware",
                "hyper-v",
                "wireguard",
                "zerotier",
                "radmin",
                "hamachi",
                "tailscale",
                "wsl",
                "docker",
                "loopback",
                "isatap",
                "teredo",
                "tap",
                "tun",
                "vpn",
                "openvpn",
                "clash",
                "sing-box",
                "amnezia",
                "outline",
                "nord",
                "proton",
                "v2ray",
                "nekoray",
                "virtual",
                "npcap",
                "bridge",
                "bluetooth",
                "ndis",
            ]
            .iter()
            .any(|kw| lower.contains(kw));
            let oct = v4.octets();
            let is_virtual_subnet = (oct[0] == 192 && oct[1] == 168 && (oct[2] == 56 || oct[2] == 137))
                || (oct[0] == 100 && (64..=127).contains(&oct[1]));
            let prio = if is_virtual || is_virtual_subnet {
                4
            } else if oct[0] == 192 && oct[1] == 168 {
                0
            } else if oct[0] == 10 {
                1
            } else if oct[0] == 172 && (16..=31).contains(&oct[1]) {
                2
            } else {
                3
            };
            candidates.push((
                prio,
                LanInterfaceOption {
                    name,
                    ip: v4.to_string(),
                },
            ));
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.ip.cmp(&b.1.ip)));
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .map(|(_, opt)| opt)
        .filter(|opt| seen.insert(opt.ip.clone()))
        .collect()
}

fn detect_lan_ip() -> String {
    if let Some(best) = list_lan_ipv4_candidates().into_iter().next() {
        return best.ip;
    }
    local_ip_address::local_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_owned())
}

fn generate_session_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pid = u128::from(std::process::id());
    let mixed = nanos ^ (pid << 17) ^ 0x9e37_79b9_7f4a_7c15;
    format!("{:08x}", (mixed & 0xffff_ffff) as u32)
}

fn sanitize_filename(raw: &str) -> String {
    let decoded = percent_decode(raw);
    let base = Path::new(&decoded)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upload.bin");
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches('.').trim();
    if trimmed.is_empty() {
        "upload.bin".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn unique_target_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let mut idx = 1usize;
    loop {
        let name = if ext.is_empty() {
            format!("{stem}_{idx}")
        } else {
            format!("{stem}_{idx}.{ext}")
        };
        let next = dir.join(name);
        if !next.exists() {
            return next;
        }
        idx += 1;
    }
}

/// Starts the temporary HTTP chunked-upload server for receiving photos/videos from phones via QR code.
pub fn start_phone_http_server(
    dest_dir: PathBuf,
    preferred_ip: Option<&str>,
    tx: mpsc::Sender<LanEvent>,
) -> Result<PhoneHttpServerHandle, String> {
    fs::create_dir_all(&dest_dir).map_err(|e| format!("Не удалось создать папку приёма: {e}"))?;
    let server = tiny_http::Server::http(format!("0.0.0.0:{DEFAULT_HTTP_PORT}"))
        .or_else(|_| tiny_http::Server::http("0.0.0.0:0"))
        .map_err(|e| format!("Не удалось запустить HTTP-сервер приёма: {e}"))?;

    let port = server
        .server_addr()
        .to_ip()
        .map_or(DEFAULT_HTTP_PORT, |a| a.port());
    let ip = preferred_ip
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(detect_lan_ip, ToOwned::to_owned);
    let token = generate_session_token();
    let url = format!("http://{ip}:{port}/s/{token}");
    let qr = build_qr_matrix(&url);

    let _ = tx.send(LanEvent::ServerStarted {
        url: url.clone(),
        ip,
        port,
    });

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let shared_dest = Arc::new(Mutex::new(dest_dir));
    let dest_bg = Arc::clone(&shared_dest);
    let session_prefix = format!("/s/{token}");
    let chunk_path = format!("/s/{token}/chunk");

    thread::spawn(move || {
        let active_parts: Mutex<HashMap<String, (PathBuf, u64)>> = Mutex::new(HashMap::new());
        while !stop_bg.load(Ordering::Relaxed) {
            let mut req = match server.recv_timeout(Duration::from_millis(250)) {
                Ok(Some(r)) => r,
                Ok(None) => continue,
                Err(_) => break,
            };

            let req_url = req.url().split('?').next().unwrap_or("").to_owned();
            if req.method() == &tiny_http::Method::Options {
                let resp = tiny_http::Response::from_string("")
                    .with_header(cors_header())
                    .with_header(allow_headers_header());
                let _ = req.respond(resp);
                continue;
            }

            if req.method() == &tiny_http::Method::Get
                && (req_url == "/" || req_url == session_prefix || req_url == format!("{session_prefix}/"))
            {
                let html = mobile_upload_html(&chunk_path);
                let mut resp = tiny_http::Response::from_string(html).with_header(cors_header());
                if let Ok(ct) =
                    tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                {
                    resp.add_header(ct);
                }
                let _ = req.respond(resp);
                continue;
            }

            if req.method() == &tiny_http::Method::Post && req_url == chunk_path {
                let header_val = |name: &str| -> Option<String> {
                    req.headers()
                        .iter()
                        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
                        .map(|h| h.value.as_str().to_owned())
                };

                let raw_name = header_val("X-File-Name").unwrap_or_else(|| "upload.bin".to_owned());
                let safe_name = sanitize_filename(&raw_name);
                let total_size: u64 = header_val("X-File-Size")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let offset: u64 = header_val("X-Chunk-Offset")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let raw_upload_id = header_val("X-Upload-Id").unwrap_or_else(|| safe_name.clone());
                let upload_id: String = raw_upload_id
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                    .take(64)
                    .collect();
                let upload_id = if upload_id.is_empty() {
                    "upload".to_owned()
                } else {
                    upload_id
                };
                let last_mod_ms: Option<i64> =
                    header_val("X-Last-Modified").and_then(|s| s.parse().ok());

                if offset == 0 {
                    let _ = tx.send(LanEvent::IncomingStarted {
                        source: "Телефон (Wi-Fi)".to_owned(),
                        file_name: safe_name.clone(),
                        total_bytes: total_size,
                    });
                }

                let cur_dest = dest_bg
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|e| e.into_inner().clone());
                let _ = fs::create_dir_all(&cur_dest);

                let part_path = {
                    let mut map = active_parts.lock().unwrap_or_else(|e| e.into_inner());
                    map.entry(upload_id.clone())
                        .or_insert_with(|| {
                            (
                                cur_dest.join(format!("{safe_name}.{upload_id}.part_wifi")),
                                0,
                            )
                        })
                        .0
                        .clone()
                };

                let write_res: Result<u64, String> = (|| {
                    let mut file = OpenOptions::new()
                        .create(true)
                        .truncate(false)
                        .write(true)
                        .read(true)
                        .open(&part_path)
                        .map_err(|e| e.to_string())?;
                    file.seek(SeekFrom::Start(offset))
                        .map_err(|e| e.to_string())?;
                    let reader = req.as_reader();
                    let mut buf = vec![0u8; 256 * 1024];
                    let mut chunk_written = 0u64;
                    loop {
                        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                        if n == 0 {
                            break;
                        }
                        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                        chunk_written += n as u64;
                    }
                    file.flush().map_err(|e| e.to_string())?;
                    Ok(offset + chunk_written)
                })();

                match write_res {
                    Ok(written_total) => {
                        let _ = tx.send(LanEvent::IncomingProgress {
                            file_name: safe_name.clone(),
                            received_bytes: written_total,
                            total_bytes: total_size,
                        });

                        let is_done = total_size == 0 || written_total >= total_size;
                        if is_done {
                            let actual_len = fs::metadata(&part_path).map_or(0, |m| m.len());
                            if total_size > 0 && actual_len != total_size {
                                let _ = fs::remove_file(&part_path);
                                {
                                    let mut map =
                                        active_parts.lock().unwrap_or_else(|e| e.into_inner());
                                    map.remove(&upload_id);
                                }
                                let _ = tx.send(LanEvent::IncomingFailed {
                                    file_name: safe_name,
                                    reason: format!(
                                        "Размер не совпал: получено {actual_len} из {total_size} байт"
                                    ),
                                });
                                let resp = tiny_http::Response::from_string("SIZE_MISMATCH")
                                    .with_status_code(400)
                                    .with_header(cors_header());
                                let _ = req.respond(resp);
                                continue;
                            }

                            let final_path = unique_target_path(&cur_dest, &safe_name);
                            if let Err(err) = fs::rename(&part_path, &final_path) {
                                let _ = tx.send(LanEvent::IncomingFailed {
                                    file_name: safe_name,
                                    reason: err.to_string(),
                                });
                                let resp = tiny_http::Response::from_string("RENAME_ERROR")
                                    .with_status_code(500)
                                    .with_header(cors_header());
                                let _ = req.respond(resp);
                                continue;
                            }

                            if let Some(ms) = last_mod_ms
                                && let Some(dt) = Local.timestamp_millis_opt(ms).earliest()
                            {
                                let _ = apply_file_timestamps(&final_path, dt);
                            }

                            {
                                let mut map =
                                    active_parts.lock().unwrap_or_else(|e| e.into_inner());
                                map.remove(&upload_id);
                            }
                            let _ = tx.send(LanEvent::IncomingCompleted {
                                source: "Телефон (Wi-Fi)".to_owned(),
                                saved_path: final_path,
                                size: actual_len,
                                verified_blake3: false,
                            });
                        }

                        let resp = tiny_http::Response::from_string("OK")
                            .with_status_code(200)
                            .with_header(cors_header());
                        let _ = req.respond(resp);
                    }
                    Err(err) => {
                        let _ = fs::remove_file(&part_path);
                        {
                            let mut map = active_parts.lock().unwrap_or_else(|e| e.into_inner());
                            map.remove(&upload_id);
                        }
                        let _ = tx.send(LanEvent::IncomingFailed {
                            file_name: safe_name,
                            reason: err.clone(),
                        });
                        let resp = tiny_http::Response::from_string(err)
                            .with_status_code(500)
                            .with_header(cors_header());
                        let _ = req.respond(resp);
                    }
                }
                continue;
            }

            let resp = tiny_http::Response::from_string("Not found")
                .with_status_code(404)
                .with_header(cors_header());
            let _ = req.respond(resp);
        }
    });

    Ok(PhoneHttpServerHandle {
        stop,
        dest_dir: shared_dest,
        port,
        token,
        url,
        qr,
    })
}

fn cors_header() -> tiny_http::Header {
    tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap()
}

fn allow_headers_header() -> tiny_http::Header {
    tiny_http::Header::from_bytes(
        &b"Access-Control-Allow-Headers"[..],
        &b"X-File-Name, X-File-Size, X-Chunk-Offset, X-Upload-Id, X-Last-Modified, Content-Type"[..],
    )
    .unwrap()
}

fn mobile_upload_html(chunk_endpoint: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1">
<title>Steampunk File Sorter 2 — Передача по Wi-Fi</title>
<style>
  body {{ font-family: system-ui, -apple-system, sans-serif; background:#14100c; color:#f4e6c8; margin:0; padding:18px; }}
  .card {{ max-width:520px; margin:0 auto; background:#211912; border:2px solid #b58938; border-radius:14px; padding:20px; box-shadow:0 8px 28px rgba(0,0,0,0.6); }}
  h1 {{ font-size:20px; margin:0 0 8px; color:#f3c669; }}
  p {{ font-size:14px; color:#d7c7a7; margin:0 0 14px; }}
  .btn {{ display:block; width:100%; box-sizing:border-box; text-align:center; background:#c98a2c; color:#181109; font-weight:700; font-size:16px; padding:14px; border:none; border-radius:10px; cursor:pointer; margin-top:10px; }}
  .btn:disabled {{ opacity:0.5; }}
  .bar-wrap {{ background:#110d09; border:1px solid #6e5225; border-radius:8px; height:18px; overflow:hidden; margin-top:14px; display:none; }}
  .bar {{ background:linear-gradient(90deg, #d49b35, #4fd1a5); height:100%; width:0%; transition:width 0.15s; }}
  .status {{ font-size:13px; margin-top:10px; line-height:1.45; color:#cde8d5; white-space:pre-line; }}
</style>
</head>
<body>
<div class="card">
  <h1>📡 Отправка фото и видео на ПК</h1>
  <p>Файлы передаются напрямую по домашнему Wi-Fi <b>без сжатия (1-в-1)</b> с сохранением даты.</p>
  <input id="picker" type="file" multiple accept="image/*,video/*" style="display:none">
  <input id="pickerAny" type="file" multiple style="display:none">
  <button class="btn" id="pickBtn" type="button">Выбрать фото и видео</button>
  <button class="btn" id="pickAnyBtn" type="button" style="background:#5a4326;color:#f4e6c8;font-size:14px;padding:11px;">Выбрать любые файлы (без сжатия iOS/Android)</button>
  <button class="btn" id="sendBtn" type="button" style="display:none;background:#45b88a;">Отправить на компьютер</button>
  <div class="bar-wrap" id="barWrap"><div class="bar" id="bar"></div></div>
  <div class="status" id="status">Нажмите «Выбрать фото и видео». Экран останется активным во время передачи.</div>
</div>
<script>
const ENDPOINT = "{chunk_endpoint}";
const CHUNK_SIZE = 4 * 1024 * 1024;
const picker = document.getElementById('picker');
const pickerAny = document.getElementById('pickerAny');
const pickBtn = document.getElementById('pickBtn');
const pickAnyBtn = document.getElementById('pickAnyBtn');
const sendBtn = document.getElementById('sendBtn');
const barWrap = document.getElementById('barWrap');
const bar = document.getElementById('bar');
const statusEl = document.getElementById('status');
let selectedFiles = [];
let wakeLock = null;

async function acquireWakeLock() {{
  try {{
    if ('wakeLock' in navigator) {{
      wakeLock = await navigator.wakeLock.request('screen');
    }}
  }} catch (_) {{}}
}}
function releaseWakeLock() {{
  try {{ if (wakeLock) {{ wakeLock.release(); wakeLock = null; }} }} catch (_) {{}}
}}

pickBtn.onclick = () => picker.click();
pickAnyBtn.onclick = () => pickerAny.click();
function handlePicked(files) {{
  selectedFiles = Array.from(files || []);
  if (!selectedFiles.length) return;
  const totalMb = (selectedFiles.reduce((s, f) => s + f.size, 0) / (1024 * 1024)).toFixed(1);
  statusEl.textContent = `Выбрано файлов: ${{selectedFiles.length}} (${{totalMb}} МБ)`;
  sendBtn.style.display = 'block';
}}
picker.onchange = () => handlePicked(picker.files);
pickerAny.onchange = () => handlePicked(pickerAny.files);

sendBtn.onclick = async () => {{
  if (!selectedFiles.length) return;
  pickBtn.disabled = true;
  sendBtn.disabled = true;
  barWrap.style.display = 'block';
  await acquireWakeLock();
  const totalBytes = selectedFiles.reduce((s, f) => s + f.size, 0);
  let sentTotal = 0;
  let doneCount = 0;

  try {{
    for (const file of selectedFiles) {{
      const uid = Date.now().toString(36) + '_' + Math.random().toString(36).slice(2, 8);
      let offset = 0;
      if (file.size === 0) {{
        const res = await fetch(ENDPOINT, {{
          method: 'POST',
          headers: {{
            'X-File-Name': encodeURIComponent(file.name),
            'X-File-Size': '0',
            'X-Chunk-Offset': '0',
            'X-Upload-Id': uid,
            'X-Last-Modified': String(file.lastModified || Date.now())
          }},
          body: new Uint8Array(0)
        }});
        if (!res.ok) throw new Error('Ошибка сервера при передаче ' + file.name);
      }} else {{
        while (offset < file.size) {{
          const end = Math.min(offset + CHUNK_SIZE, file.size);
          const slice = file.slice(offset, end);
          let ok = false;
          for (let attempt = 0; attempt < 3 && !ok; attempt++) {{
            try {{
              const res = await fetch(ENDPOINT, {{
                method: 'POST',
                headers: {{
                  'X-File-Name': encodeURIComponent(file.name),
                  'X-File-Size': String(file.size),
                  'X-Chunk-Offset': String(offset),
                  'X-Upload-Id': uid,
                  'X-Last-Modified': String(file.lastModified || Date.now())
                }},
                body: slice
              }});
              if (res.ok) ok = true;
            }} catch (_) {{}}
            if (!ok) await new Promise(r => setTimeout(r, 700));
          }}
          if (!ok) throw new Error('Обрыв связи при отправке ' + file.name);
          sentTotal += (end - offset);
          offset = end;
          const pct = Math.min(100, (sentTotal / Math.max(1, totalBytes)) * 100);
          bar.style.width = pct.toFixed(1) + '%';
          statusEl.textContent = `Отправка (${{doneCount + 1}}/${{selectedFiles.length}}): ${{file.name}}\n${{pct.toFixed(1)}}%`;
        }}
      }}
      doneCount++;
    }}
    bar.style.width = '100%';
    statusEl.textContent = `✓ Готово! Передано без сжатия: ${{doneCount}} файлов.`;
  }} catch (err) {{
    statusEl.textContent = '⚠ ' + err.message;
  }} finally {{
    releaseWakeLock();
    pickBtn.disabled = false;
    sendBtn.disabled = false;
  }}
}};
</script>
</body>
</html>"#
    )
}

#[derive(Debug, Serialize, Deserialize)]
struct PeerBeacon {
    name: String,
    tcp_port: u16,
}

#[derive(Debug, Serialize, Deserialize)]
struct TcpFileHeader {
    rel_path: String,
    size: u64,
    blake3_hex: String,
    created_unix: i64,
    modified_unix: i64,
}

fn system_time_to_unix(t: Option<SystemTime>) -> i64 {
    t.and_then(|st| st.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return Err("Недопустимый относительный путь".to_owned()),
        }
    }
    if out == root {
        return Err("Пустое имя файла".to_owned());
    }
    Ok(out)
}

/// Starts PC-to-PC TCP receiver + UDP LAN discovery while the Wi-Fi Transfer window is open.
pub fn start_pc_lan_service(
    dest_dir: PathBuf,
    tx: mpsc::Sender<LanEvent>,
) -> Result<PcLanServiceHandle, String> {
    fs::create_dir_all(&dest_dir).map_err(|e| format!("Не удалось создать папку приёма: {e}"))?;
    let listener = TcpListener::bind(format!("0.0.0.0:{DEFAULT_PC_TCP_PORT}"))
        .or_else(|_| TcpListener::bind("0.0.0.0:0"))
        .map_err(|e| format!("Не удалось открыть TCP-порт приёма: {e}"))?;
    let _ = listener.set_nonblocking(true);
    let tcp_port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let local_ip = detect_lan_ip();
    let machine_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Steampunk-PC".to_owned());

    let stop = Arc::new(AtomicBool::new(false));
    let shared_dest = Arc::new(Mutex::new(dest_dir));

    // 1. TCP receiver thread
    {
        let stop_rx = Arc::clone(&stop);
        let tx_rx = tx.clone();
        let dst_rx = Arc::clone(&shared_dest);
        thread::spawn(move || {
            while !stop_rx.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, addr)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
                        let src_label = format!("ПК {}", addr.ip());
                        while !stop_rx.load(Ordering::Relaxed) {
                            let cur_dest = dst_rx
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_else(|e| e.into_inner().clone());
                            match recv_file_exact(&mut stream, &cur_dest) {
                                Ok(Some((saved_path, size))) => {
                                    let _ = tx_rx.send(LanEvent::IncomingCompleted {
                                        source: src_label.clone(),
                                        saved_path,
                                        size,
                                        verified_blake3: true,
                                    });
                                }
                                Ok(None) => break, // clean EOF
                                Err(err) => {
                                    let _ = tx_rx.send(LanEvent::IncomingFailed {
                                        file_name: src_label.clone(),
                                        reason: err,
                                    });
                                    break;
                                }
                            }
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(120));
                    }
                    Err(_) => break,
                }
            }
        });
    }

    // 2. UDP discovery broadcaster & listener
    {
        let stop_disc = Arc::clone(&stop);
        let my_name = machine_name.clone();
        let my_ip = local_ip.clone();
        thread::spawn(move || {
            let Ok(sock) = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], DISCOVERY_PORT)))
                .or_else(|_| UdpSocket::bind("0.0.0.0:0"))
            else {
                return;
            };
            let _ = sock.set_broadcast(true);
            let _ = sock.set_read_timeout(Some(Duration::from_millis(350)));
            let beacon_json = serde_json::to_vec(&PeerBeacon {
                name: my_name,
                tcp_port,
            })
            .unwrap_or_default();

            let mut last_bcast = Instant::now() - Duration::from_secs(5);
            let mut buf = [0u8; 1024];
            while !stop_disc.load(Ordering::Relaxed) {
                if last_bcast.elapsed() >= Duration::from_secs(2) {
                    let _ = sock.send_to(
                        &beacon_json,
                        SocketAddr::from(([255, 255, 255, 255], DISCOVERY_PORT)),
                    );
                    last_bcast = Instant::now();
                }
                if let Ok((n, src)) = sock.recv_from(&mut buf)
                    && let Ok(peer) = serde_json::from_slice::<PeerBeacon>(&buf[..n])
                {
                    let peer_ip = src.ip().to_string();
                    if !(peer_ip == my_ip && peer.tcp_port == tcp_port) {
                        let _ = tx.send(LanEvent::PeerUpdated(DiscoveredPeer {
                            name: peer.name,
                            ip: peer_ip,
                            tcp_port: peer.tcp_port,
                            last_seen: Instant::now(),
                        }));
                    }
                }
            }
        });
    }

    Ok(PcLanServiceHandle {
        stop,
        dest_dir: shared_dest,
        tcp_port,
        local_ip,
        machine_name,
    })
}

/// Sends a list of files 1-to-1 to a peer PC with BLAKE3 verification and timestamp preservation.
pub fn send_files_to_peer(
    peer: &DiscoveredPeer,
    files: &[(PathBuf, String)],
    tx: &mpsc::Sender<LanEvent>,
) {
    let addr = format!("{}:{}", peer.ip, peer.tcp_port);
    let mut stream = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(err) => {
            let _ = tx.send(LanEvent::Error(format!("Не удалось подключиться к {}: {err}", peer.name)));
            return;
        }
    };
    let total = files.len();
    let mut sent = 0usize;
    let mut bytes_sent = 0u64;
    let mut errors = 0usize;

    for (idx, (path, rel)) in files.iter().enumerate() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let _ = tx.send(LanEvent::OutgoingProgress {
            file_name: name,
            sent_files: idx + 1,
            total_files: total,
        });
        match send_file_exact(&mut stream, path, rel) {
            Ok(sz) => {
                sent += 1;
                bytes_sent = bytes_sent.saturating_add(sz);
            }
            Err(err) => {
                errors += 1;
                let _ = tx.send(LanEvent::Error(format!("Ошибка отправки {rel}: {err}")));
            }
        }
    }
    let _ = tx.send(LanEvent::OutgoingCompleted {
        peer_name: peer.name.clone(),
        files_sent: sent,
        bytes_sent,
        errors,
    });
}

/// Sends one file over TCP with exact size, BLAKE3 hash, and ACK confirmation.
pub fn send_file_exact(stream: &mut TcpStream, src: &Path, rel_path: &str) -> Result<u64, String> {
    let meta = fs::metadata(src).map_err(|e| e.to_string())?;
    let size = meta.len();
    let expected_hash = compute_blake3_hex(src, 512)
        .ok_or_else(|| format!("Не удалось посчитать BLAKE3 для {}", src.display()))?;

    let header = TcpFileHeader {
        rel_path: rel_path.to_owned(),
        size,
        blake3_hex: expected_hash,
        created_unix: system_time_to_unix(meta.created().ok()),
        modified_unix: system_time_to_unix(meta.modified().ok()),
    };
    let hdr_bytes = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
    stream
        .write_all(&(hdr_bytes.len() as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    stream.write_all(&hdr_bytes).map_err(|e| e.to_string())?;

    let mut reader = BufReader::with_capacity(IO_BUF_SIZE, File::open(src).map_err(|e| e.to_string())?);
    std::io::copy(&mut reader, stream).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut ack = [0u8; 1];
    stream.read_exact(&mut ack).map_err(|e| e.to_string())?;
    if ack[0] != 1 {
        return Err("Получатель отклонил файл (ошибка BLAKE3)".to_owned());
    }
    Ok(size)
}

/// Receives one file over TCP into `.part_lan`, verifies exact byte count + BLAKE3, and sends ACK.
pub fn recv_file_exact(
    stream: &mut TcpStream,
    dest_root: &Path,
) -> Result<Option<(PathBuf, u64)>, String> {
    let mut len_buf = [0u8; 4];
    match stream.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(ref e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.to_string()),
    }
    let hdr_len = u32::from_le_bytes(len_buf) as usize;
    if hdr_len == 0 || hdr_len > 64 * 1024 {
        return Err("Некорректная длина заголовка".to_owned());
    }
    let mut hdr_buf = vec![0u8; hdr_len];
    stream.read_exact(&mut hdr_buf).map_err(|e| e.to_string())?;
    let hdr: TcpFileHeader = serde_json::from_slice(&hdr_buf).map_err(|e| e.to_string())?;

    let mut final_path = safe_join(dest_root, &hdr.rel_path)?;
    if final_path.exists()
        && let Some(parent) = final_path.parent()
        && let Some(name) = final_path.file_name().and_then(|n| n.to_str())
    {
        final_path = unique_target_path(parent, name);
    }
    if let Some(parent) = final_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let part_path = PathBuf::from(format!("{}.part_lan", final_path.display()));
    let mut hasher = blake3::Hasher::new();
    let mut limited = stream.take(hdr.size);
    let mut writer = BufWriter::with_capacity(
        IO_BUF_SIZE,
        File::create(&part_path).map_err(|e| e.to_string())?,
    );
    let mut buf = vec![0u8; IO_BUF_SIZE];
    let mut received = 0u64;

    loop {
        let n = limited.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        received += n as u64;
    }
    writer.flush().map_err(|e| e.to_string())?;
    drop(writer);

    let actual_hash = hasher.finalize().to_hex().to_string();
    if received != hdr.size || actual_hash != hdr.blake3_hex {
        let _ = fs::remove_file(&part_path);
        let _ = stream.write_all(&[0u8]);
        return Err(format!(
            "Ошибка целостности {}: получено {received}/{} байт",
            hdr.rel_path, hdr.size
        ));
    }

    fs::rename(&part_path, &final_path).map_err(|e| e.to_string())?;
    let ts_unix = if hdr.created_unix > 0 {
        hdr.created_unix
    } else {
        hdr.modified_unix
    };
    if ts_unix > 0
        && let Some(dt) = DateTime::from_timestamp(ts_unix, 0).map(|u| u.with_timezone(&Local))
    {
        let _ = apply_file_timestamps(&final_path, dt);
    }
    stream.write_all(&[1u8]).map_err(|e| e.to_string())?;
    Ok(Some((final_path, received)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_matrix_and_wifi_payload_are_valid() {
        let qr = build_qr_matrix("http://192.168.1.50:45778/s/abc12345").expect("qr");
        assert!(qr.width >= 21);
        assert_eq!(qr.modules.len(), qr.width * qr.width);

        let wifi = format_wifi_qr_payload("HomeNet", "pass;word");
        assert_eq!(wifi, "WIFI:T:WPA;S:HomeNet;P:pass\\;word;;");
    }

    #[test]
    fn tcp_transfer_preserves_exact_bytes_and_blake3() {
        let tmp = tempfile::tempdir().unwrap();
        let src_dir = tmp.path().join("src");
        let dst_dir = tmp.path().join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let src_file = src_dir.join("photo_01.jpg");
        let payload = vec![0xABu8; 300_000];
        fs::write(&src_file, &payload).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let dst_clone = dst_dir.clone();

        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            recv_file_exact(&mut s, &dst_clone).unwrap().unwrap()
        });

        let mut client = TcpStream::connect(addr).unwrap();
        let sent_size = send_file_exact(&mut client, &src_file, "2024/photo_01.jpg").unwrap();
        assert_eq!(sent_size, payload.len() as u64);

        let (saved_path, recv_size) = server.join().unwrap();
        assert_eq!(recv_size, payload.len() as u64);
        assert_eq!(fs::read(&saved_path).unwrap(), payload);
    }

    #[test]
    fn phone_http_server_serves_page_and_receives_exact_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (tx, _rx) = mpsc::channel();
        let mut srv = start_phone_http_server(tmp.path().to_path_buf(), Some("127.0.0.1"), tx)
            .expect("start http");
        assert!(srv.qr.is_some());

        // 1. Verify GET / returns 200 OK with Russian mobile upload HTML
        let mut s1 = TcpStream::connect(format!("127.0.0.1:{}", srv.port)).unwrap();
        s1.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s1.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut resp1 = String::new();
        s1.read_to_string(&mut resp1).unwrap();
        assert!(resp1.contains("200 OK"), "unexpected GET /: {resp1}");
        assert!(resp1.contains("Выбрать фото и видео"));

        // 2. Verify POST /s/<token>/chunk saves exact bytes 1-to-1
        let body = b"hello-phone-photo-bytes-1234567890";
        let mut s2 = TcpStream::connect(format!("127.0.0.1:{}", srv.port)).unwrap();
        s2.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let req = format!(
            "POST /s/{}/chunk HTTP/1.1\r\n\
             Host: localhost\r\n\
             X-File-Name: phone_test.jpg\r\n\
             X-File-Size: {}\r\n\
             X-Chunk-Offset: 0\r\n\
             X-Upload-Id: test_uid_1\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n",
            srv.token,
            body.len(),
            body.len()
        );
        s2.write_all(req.as_bytes()).unwrap();
        s2.write_all(body).unwrap();
        let mut resp2 = String::new();
        s2.read_to_string(&mut resp2).unwrap();
        assert!(resp2.contains("200 OK"), "unexpected POST chunk: {resp2}");

        let saved = tmp.path().join("phone_test.jpg");
        assert_eq!(fs::read(&saved).unwrap(), body);
        srv.stop();
    }
}
