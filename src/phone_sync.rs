//! Zero-dependency pure-Rust LAN notification receiver & UDP auto-discovery server
//! for the Dynamic Island Android Bridge companion app (and local AI Agent hooks).
//!
//! Endpoints (bound to `0.0.0.0:<port>`, private LAN IPs only, token authenticated):
//! - `GET  /v1/ping`   -> Health & pairing verification (`X-DI-Token` or `?token=`).
//! - `POST /v1/notify` -> Push phone notification or AI agent event JSON.
//! - `POST /v1/status` -> Sync Android battery & charging state.
//!
//! UDP discovery (`0.0.0.0:19421`): responds to `DISCOVER_DYNAMIC_ISLAND` from LAN peers
//! with host/IP/port JSON (never reveals the pairing token).

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::apps::{NotificationPriority, adapt_notification, adapt_phone_notification};
use crate::state::NotificationItem;
use crate::system::local_time_strings;

pub const DEFAULT_SYNC_PORT: u16 = 19420;
pub const DISCOVERY_UDP_PORT: u16 = 19421;
const REMOTE_ID_BASE: u32 = 0xE000_0001;
const REMOTE_ID_MAX: u32 = 0xEFFF_FFFE;
const MAX_HTTP_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone)]
pub struct PhoneStatus {
    pub device_name: String,
    pub battery_percent: u8,
    pub charging: bool,
    pub last_seen: Instant,
}

pub enum PhoneSyncEvent {
    Notification(NotificationItem),
    Status(PhoneStatus),
}

struct SyncShared {
    enabled: AtomicBool,
    token: Mutex<String>,
    port: u16,
    next_id: AtomicU32,
}

pub struct PhoneSyncWorker {
    pub rx_event: Receiver<PhoneSyncEvent>,
    shared: Arc<SyncShared>,
    shutdown: Arc<AtomicBool>,
}

impl PhoneSyncWorker {
    pub fn set_enabled(&self, enabled: bool) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_token(&self, token: String) {
        if let Ok(mut guard) = self.shared.token.lock() {
            *guard = token;
        }
    }

    pub fn pairing_summary(&self) -> String {
        let ip = detect_local_lan_ip();
        let token = self
            .shared
            .token
            .lock()
            .map(|t| t.clone())
            .unwrap_or_default();
        format!("IP: {ip}  端口: {}  配对码: {token}", self.shared.port)
    }
}

impl Drop for PhoneSyncWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }
}

pub fn spawn_phone_sync_worker(
    hwnd_raw: isize,
    notify_msg: u32,
    enabled: bool,
    token: String,
    port: u16,
) -> PhoneSyncWorker {
    let (tx, rx_event) = channel::<PhoneSyncEvent>();
    let shared = Arc::new(SyncShared {
        enabled: AtomicBool::new(enabled),
        token: Mutex::new(token),
        port,
        next_id: AtomicU32::new(REMOTE_ID_BASE),
    });
    let shutdown = Arc::new(AtomicBool::new(false));

    // UDP discovery thread (LAN only).
    {
        let shared_udp = Arc::clone(&shared);
        let shutdown_udp = Arc::clone(&shutdown);
        let _ = thread::Builder::new()
            .name("phone-discovery".to_string())
            .spawn(move || run_udp_discovery(shared_udp, shutdown_udp));
    }

    // HTTP LAN receiver thread.
    {
        let shared_http = Arc::clone(&shared);
        let shutdown_http = Arc::clone(&shutdown);
        let _ = thread::Builder::new()
            .name("phone-http".to_string())
            .spawn(move || {
                let bind_addr = SocketAddr::from(([0, 0, 0, 0], port));
                if let Ok(listener) = TcpListener::bind(bind_addr) {
                    run_http_loop(listener, shared_http, shutdown_http, tx, hwnd_raw, notify_msg);
                }
            });
    }

    PhoneSyncWorker {
        rx_event,
        shared,
        shutdown,
    }
}

fn post_wakeup(hwnd_raw: isize, notify_msg: u32) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_raw as _)), notify_msg, WPARAM(0), LPARAM(0));
    }
}

fn run_udp_discovery(shared: Arc<SyncShared>, shutdown: Arc<AtomicBool>) {
    let Ok(socket) = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], DISCOVERY_UDP_PORT))) else {
        return;
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
    let mut buf = [0u8; 256];

    while !shutdown.load(Ordering::Relaxed) {
        let Ok((len, peer)) = socket.recv_from(&mut buf) else {
            continue;
        };
        if !shared.enabled.load(Ordering::Relaxed) || !is_allowed_lan_ip(peer.ip()) {
            continue;
        }
        if buf[..len].starts_with(b"DISCOVER_DYNAMIC_ISLAND") {
            let host = local_host_name();
            let ip = detect_local_lan_ip();
            let reply = format!(
                "{{\"service\":\"dynamic-island\",\"version\":\"{}\",\"host\":\"{}\",\"ip\":\"{}\",\"port\":{}}}",
                env!("CARGO_PKG_VERSION"),
                escape_json(&host),
                escape_json(&ip),
                shared.port,
            );
            let _ = socket.send_to(reply.as_bytes(), peer);
        }
    }
}

fn run_http_loop(
    listener: TcpListener,
    shared: Arc<SyncShared>,
    shutdown: Arc<AtomicBool>,
    tx: Sender<PhoneSyncEvent>,
    hwnd_raw: isize,
    notify_msg: u32,
) {
    let _ = listener.set_nonblocking(true);
    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if !shared.enabled.load(Ordering::Relaxed) {
                    write_response(&mut stream, 503, "Service Unavailable", "{\"ok\":false,\"error\":\"disabled\"}");
                    continue;
                }
                if !is_allowed_lan_ip(peer.ip()) {
                    write_response(&mut stream, 403, "Forbidden", "{\"ok\":false,\"error\":\"lan_only\"}");
                    continue;
                }
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                handle_http_conn(&mut stream, &shared, &tx, hwnd_raw, notify_msg);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(80));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(120));
            }
        }
    }
}

fn handle_http_conn(
    stream: &mut TcpStream,
    shared: &SyncShared,
    tx: &Sender<PhoneSyncEvent>,
    hwnd_raw: isize,
    notify_msg: u32,
) {
    let Some(req) = read_http_request(stream) else {
        write_response(stream, 400, "Bad Request", "{\"ok\":false,\"error\":\"bad_request\"}");
        return;
    };

    let (path, query) = match req.target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (req.target.as_str(), ""),
    };

    let expected_token = shared
        .token
        .lock()
        .map(|t| t.clone())
        .unwrap_or_default();

    let header_token = req.header_value("x-di-token").unwrap_or_default();
    let query_token = query_param(query, "token").unwrap_or_default();

    match (req.method.as_str(), path) {
        ("GET", "/v1/ping") => {
            let provided = if !header_token.is_empty() {
                header_token
            } else {
                query_token
            };
            if !constant_time_eq(provided, &expected_token) {
                write_response(stream, 401, "Unauthorized", "{\"ok\":false,\"error\":\"invalid_token\"}");
                return;
            }
            let body = format!(
                "{{\"ok\":true,\"host\":\"{}\",\"version\":\"{}\"}}",
                escape_json(&local_host_name()),
                env!("CARGO_PKG_VERSION"),
            );
            write_response(stream, 200, "OK", &body);
        }
        ("POST", "/v1/notify") => {
            let json = match std::str::from_utf8(&req.body) {
                Ok(s) => s,
                Err(_) => {
                    write_response(stream, 400, "Bad Request", "{\"ok\":false,\"error\":\"invalid_utf8\"}");
                    return;
                }
            };
            let body_token = json_get_string(json, "token").unwrap_or_default();
            let provided = if !header_token.is_empty() {
                header_token
            } else {
                body_token.as_str()
            };
            if !constant_time_eq(provided, &expected_token) {
                write_response(stream, 401, "Unauthorized", "{\"ok\":false,\"error\":\"invalid_token\"}");
                return;
            }

            let app_name = json_get_string(json, "app").unwrap_or_default();
            let pkg = json_get_string(json, "package").unwrap_or_default();
            let title = json_get_string(json, "title").unwrap_or_default();
            let body_text = json_get_string(json, "body").unwrap_or_default();
            let source = json_get_string(json, "source").unwrap_or_default();
            let priority_str = json_get_string(json, "priority").unwrap_or_default();
            let high = priority_str.eq_ignore_ascii_case("high");

            if let Some(battery) = json_get_u64(json, "battery") {
                let device = json_get_string(json, "device").unwrap_or_else(|| "Android".to_string());
                let charging = json_get_bool(json, "charging").unwrap_or(false);
                let _ = tx.send(PhoneSyncEvent::Status(PhoneStatus {
                    device_name: device,
                    battery_percent: battery.min(100) as u8,
                    charging,
                    last_seen: Instant::now(),
                }));
            }

            let mut adapted = if source.eq_ignore_ascii_case("agent") {
                let mut a = adapt_notification(&app_name, &app_name, &title, &body_text);
                if high {
                    a.priority = NotificationPriority::High;
                }
                a
            } else {
                adapt_phone_notification(&pkg, &app_name, &title, &body_text, high)
            };
            if adapted.title.is_empty() {
                adapted.title = adapted.app.display_name.clone();
            }

            let id = next_remote_id(&shared.next_id);
            let (time_label, _) = local_time_strings();
            let _ = tx.send(PhoneSyncEvent::Notification(NotificationItem {
                id,
                app: adapted.app,
                title: adapted.title,
                body: adapted.body,
                tag: adapted.tag,
                priority: adapted.priority,
                otp_code: adapted.otp_code,
                source_hwnd: None,
                source_aumid: None,
                time_label,
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: false,
                is_remote: true,
            }));
            post_wakeup(hwnd_raw, notify_msg);
            write_response(stream, 200, "OK", "{\"ok\":true}");
        }
        ("POST", "/v1/status") => {
            let json = match std::str::from_utf8(&req.body) {
                Ok(s) => s,
                Err(_) => {
                    write_response(stream, 400, "Bad Request", "{\"ok\":false,\"error\":\"invalid_utf8\"}");
                    return;
                }
            };
            let body_token = json_get_string(json, "token").unwrap_or_default();
            let provided = if !header_token.is_empty() {
                header_token
            } else {
                body_token.as_str()
            };
            if !constant_time_eq(provided, &expected_token) {
                write_response(stream, 401, "Unauthorized", "{\"ok\":false,\"error\":\"invalid_token\"}");
                return;
            }
            let Some(battery) = json_get_u64(json, "battery") else {
                write_response(stream, 400, "Bad Request", "{\"ok\":false,\"error\":\"missing_battery\"}");
                return;
            };
            let device = json_get_string(json, "device").unwrap_or_else(|| "Android".to_string());
            let charging = json_get_bool(json, "charging").unwrap_or(false);
            let _ = tx.send(PhoneSyncEvent::Status(PhoneStatus {
                device_name: device,
                battery_percent: battery.min(100) as u8,
                charging,
                last_seen: Instant::now(),
            }));
            post_wakeup(hwnd_raw, notify_msg);
            write_response(stream, 200, "OK", "{\"ok\":true}");
        }
        _ => {
            write_response(stream, 404, "Not Found", "{\"ok\":false,\"error\":\"not_found\"}");
        }
    }
}

fn next_remote_id(counter: &AtomicU32) -> u32 {
    let id = counter.fetch_add(1, Ordering::Relaxed);
    if id >= REMOTE_ID_MAX {
        counter.store(REMOTE_ID_BASE + 1, Ordering::Relaxed);
        REMOTE_ID_BASE
    } else {
        id
    }
}

struct HttpRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpRequest {
    fn header_value(&self, name_lower: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name_lower))
            .map(|(_, v)| v.as_str())
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let header_end;

    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 8192 {
            return None;
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = header_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();

    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_length = val.parse::<usize>().ok()?;
            }
            headers.push((key, val));
        }
    }

    if content_length > MAX_HTTP_BYTES {
        return None;
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
        if body.len() > MAX_HTTP_BYTES {
            return None;
        }
    }
    body.truncate(content_length);

    Some(HttpRequest {
        method,
        target,
        headers,
        body,
    })
}

fn write_response(stream: &mut TcpStream, status: u16, reason: &str, json_body: &str) {
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
        json_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

pub fn is_allowed_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                // Tailscale / CGNAT range 100.64.0.0/10
                || (o[0] == 100 && (64..=127).contains(&o[1]))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_allowed_lan_ip(IpAddr::V4(v4));
            }
            let seg0 = v6.segments()[0];
            v6.is_loopback() || (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

pub fn detect_local_lan_ip() -> String {
    let probes: &[[u8; 4]] = &[
        [192, 168, 1, 1],
        [192, 168, 0, 1],
        [192, 168, 31, 1],
        [10, 0, 0, 1],
        [172, 16, 0, 1],
        [192, 0, 2, 1],
    ];
    let mut best: Option<(u8, Ipv4Addr)> = None;
    for target in probes {
        if let Ok(sock) = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], 0)))
            && sock.connect(SocketAddr::from((*target, 80))).is_ok()
            && let Ok(local) = sock.local_addr()
            && let IpAddr::V4(v4) = local.ip()
        {
            let o = v4.octets();
            // Skip unspecified, loopback, link-local, and RFC 2544 TUN fake-IP (198.18.0.0/15 e.g. Clash/Mihomo).
            if v4 == Ipv4Addr::UNSPECIFIED
                || v4.is_loopback()
                || v4.is_link_local()
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
            {
                continue;
            }
            let score = if o[0] == 192 && o[1] == 168 {
                3
            } else if o[0] == 10 {
                2
            } else if o[0] == 172 && (16..=31).contains(&o[1]) {
                1
            } else {
                0
            };
            if best.map(|(s, _)| score > s).unwrap_or(true) {
                best = Some((score, v4));
            }
            if score == 3 {
                break;
            }
        }
    }
    best.map(|(_, ip)| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn local_host_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-PC".to_string())
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn find_json_value_start<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut cursor = 0usize;
    while let Some(pos) = json[cursor..].find(&needle) {
        let after_key = cursor + pos + needle.len();
        let trimmed = json[after_key..].trim_start();
        if let Some(after_colon) = trimmed.strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        cursor = after_key;
    }
    None
}

pub fn json_get_string(json: &str, key: &str) -> Option<String> {
    let val = find_json_value_start(json, key)?;
    let quoted = val.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = quoted.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            return Some(out);
        }
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let esc = chars.next()?;
        match esc {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000C}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                let code = parse_hex4(&mut chars)?;
                if (0xD800..=0xDBFF).contains(&code)
                    && matches!(chars.peek(), Some('\\'))
                {
                    let mut look = chars.clone();
                    look.next();
                    if matches!(look.next(), Some('u'))
                        && let Some(low) = parse_hex4(&mut look)
                        && (0xDC00..=0xDFFF).contains(&low)
                    {
                        let combined = 0x10000
                            + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                        if let Some(c) = char::from_u32(combined) {
                            out.push(c);
                            chars = look;
                            continue;
                        }
                    }
                }
                if let Some(c) = char::from_u32(code as u32) {
                    out.push(c);
                }
            }
            other => out.push(other),
        }
    }
    None
}

fn parse_hex4<I: Iterator<Item = char>>(chars: &mut I) -> Option<u16> {
    let mut val = 0u16;
    for _ in 0..4 {
        let digit = chars.next()?.to_digit(16)? as u16;
        val = (val << 4) | digit;
    }
    Some(val)
}

fn json_get_u64(json: &str, key: &str) -> Option<u64> {
    let val = find_json_value_start(json, key)?;
    let digits: String = val.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

fn json_get_bool(json: &str, key: &str) -> Option<bool> {
    let val = find_json_value_start(json, key)?;
    if val.starts_with("true") {
        Some(true)
    } else if val.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::AppKind;

    #[test]
    fn lan_ip_guard_blocks_public_ips() {
        assert!(is_allowed_lan_ip("127.0.0.1".parse().unwrap()));
        assert!(is_allowed_lan_ip("192.168.1.25".parse().unwrap()));
        assert!(is_allowed_lan_ip("10.0.0.5".parse().unwrap()));
        assert!(is_allowed_lan_ip("172.16.12.3".parse().unwrap()));
        assert!(is_allowed_lan_ip("100.88.1.2".parse().unwrap()));
        assert!(!is_allowed_lan_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_allowed_lan_ip("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn json_parser_decodes_utf8_and_unicode_escapes() {
        let raw = r#"{"app":"短信","body":"\u9a8c\u8bc1\u7801 482913 \uD83D\uDCF1","battery":87,"charging":true}"#;
        assert_eq!(json_get_string(raw, "app").as_deref(), Some("短信"));
        assert_eq!(
            json_get_string(raw, "body").as_deref(),
            Some("验证码 482913 📱")
        );
        assert_eq!(json_get_u64(raw, "battery"), Some(87));
        assert_eq!(json_get_bool(raw, "charging"), Some(true));
    }

    #[test]
    fn http_endpoints_handle_auth_ping_notify_and_status() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = channel();
        let shared = Arc::new(SyncShared {
            enabled: AtomicBool::new(true),
            token: Mutex::new("123456".to_string()),
            port: addr.port(),
            next_id: AtomicU32::new(REMOTE_ID_BASE),
        });
        let shutdown = Arc::new(AtomicBool::new(false));
        let sh2 = Arc::clone(&shared);
        let sd2 = Arc::clone(&shutdown);
        let handle = thread::spawn(move || run_http_loop(listener, sh2, sd2, tx, 0, 0));

        let send = |raw: &str| -> String {
            let mut s = TcpStream::connect(addr).expect("connect");
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            s.write_all(raw.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };

        // 1. Wrong token -> 401
        let r1 = send("GET /v1/ping HTTP/1.1\r\nHost: x\r\nX-DI-Token: 000000\r\n\r\n");
        assert!(r1.starts_with("HTTP/1.1 401"), "got {r1}");

        // 2. Valid ping -> 200
        let r2 = send("GET /v1/ping?token=123456 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(r2.starts_with("HTTP/1.1 200"), "got {r2}");

        // 3. Valid notify with Chinese OTP + battery
        let body = r#"{"package":"com.android.mms","app":"短信","title":"招商银行","body":"验证码 618293","device":"Pixel 9","battery":82,"charging":true}"#;
        let req3 = format!(
            "POST /v1/notify HTTP/1.1\r\nHost: x\r\nX-DI-Token: 123456\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let r3 = send(&req3);
        assert!(r3.starts_with("HTTP/1.1 200"), "got {r3}");

        let ev1 = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let ev2 = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let (status, notif) = match (ev1, ev2) {
            (PhoneSyncEvent::Status(s), PhoneSyncEvent::Notification(n)) => (s, n),
            (PhoneSyncEvent::Notification(n), PhoneSyncEvent::Status(s)) => (s, n),
            _ => panic!("expected both status and notification"),
        };
        assert_eq!(status.device_name, "Pixel 9");
        assert_eq!(status.battery_percent, 82);
        assert!(status.charging);
        assert_eq!(notif.app.kind, AppKind::Phone);
        assert_eq!(notif.otp_code.as_deref(), Some("618293"));
        assert!(notif.is_remote);

        shutdown.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }
}
