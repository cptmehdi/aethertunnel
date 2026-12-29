//! Tunnel session: Aether core feeds a local SOCKS5 hop and sing-box carries
//! all system traffic through it with a game-tuned TUN interface.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{json, Value};

use crate::firefox;
use crate::settings::{Settings, VpnMode};
use crate::sys;

/// Aether serves its local SOCKS5 hop here. sing-box dials it for the TUN.
pub const SOCKS_PORT: u16 = 1819;
/// Old system-proxy port, kept only to clear proxy settings from older builds.
pub const HTTP_PORT: u16 = 1820;
/// Name of the system-wide tunnel adapter.
pub const TUN_NAME: &str = "AetherTun";
const TUN_ADDRESS: &str = "172.20.0.1/30";
/// Game tuning: tunnelling over TCP fragments badly at 1500.
const TUN_MTU: u32 = 1380;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(180);
/// The Firefox core may try Mozilla directly and then through Cloudflare WARP
/// (its connect window is three minutes), so leave it room to report itself.
const FIREFOX_STARTUP_TIMEOUT: Duration = Duration::from_secs(200);
const TUN_WAIT: Duration = Duration::from_secs(12);
const PROBE_URL: &str = "http://www.gstatic.com/generate_204";
/// TCP ports Mozilla's proxy carries; every other TCP port is a game port.
const MOZILLA_TCP_PORTS: [u16; 4] = [80, 443, 8080, 8443];
/// UDP ports Mozilla's proxy carries, plus the range 49152-65534.
const MOZILLA_UDP_PORTS: [u16; 5] = [80, 443, 3478, 8080, 8443];
const MOZILLA_UDP_RANGE: (u16, u16) = (49152, 65534);

#[derive(Clone, Debug)]
pub struct ConnectConfig {
    pub exe: PathBuf,
    pub config: PathBuf,
    pub log_path: PathBuf,
    pub data_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub settings: Settings,
    /// Loopback port of the embedded Firefox core's SOCKS5/HTTP proxy.
    pub firefox_socks_port: u16,
}

impl ConnectConfig {
    pub fn singbox_exe(&self) -> PathBuf {
        self.assets_dir.join("sing-box.exe")
    }

    pub fn wintun_dll(&self) -> PathBuf {
        self.assets_dir.join("wintun.dll")
    }

    pub fn is_firefox(&self) -> bool {
        self.settings.mode == VpnMode::Firefox
    }

    /// Data folder of the embedded Firefox core (its own config, accounts and logs).
    pub fn firefox_dir(&self) -> PathBuf {
        self.data_dir.join(crate::settings::FIREFOX_DIR)
    }

    /// The bundled Firefox VPN core executable.
    pub fn firefox_exe(&self) -> PathBuf {
        let nested = self
            .assets_dir
            .join(crate::settings::FIREFOX_DIR)
            .join(crate::settings::FIREFOX_CORE_EXE);
        if nested.is_file() {
            return nested;
        }
        let flat = self.assets_dir.join(crate::settings::FIREFOX_CORE_EXE);
        if flat.is_file() {
            return flat;
        }
        nested
    }

    /// The local SOCKS5 port sing-box dials for the selected VPN engine.
    pub fn effective_socks_port(&self) -> u16 {
        if self.is_firefox() {
            self.firefox_socks_port
        } else {
            SOCKS_PORT
        }
    }

    pub fn tun_config_path(&self) -> PathBuf {
        if self.is_firefox() {
            self.data_dir.join("singbox-firefox-tun.json")
        } else {
            self.data_dir.join("singbox-tun.json")
        }
    }

    pub fn singbox_log(&self) -> PathBuf {
        self.data_dir.join("singbox.log")
    }

    /// Build the Aether command line for the selected options.
    pub fn args(&self) -> Vec<String> {
        let s = &self.settings;
        let mut args: Vec<String> = Vec::new();

        args.push("--config".into());
        args.push(self.config.to_string_lossy().into_owned());
        args.push("--perf".into());
        args.push("low".into());
        args.push("--stats".into());
        args.push("--stats-secs".into());
        args.push("1".into());
        args.push("--bind".into());
        args.push(format!("127.0.0.1:{SOCKS_PORT}"));

        args.push(s.protocol.flag().into());
        args.push(s.ip.flag().into());
        args.push("--scan".into());
        args.push(s.scan.arg().into());
        if let Some(noize) = s.noize.arg() {
            args.push("--noize".into());
            args.push(noize.into());
        }
        args.push(if s.quick_reconnect {
            "--quick-reconnect".into()
        } else {
            "--no-quick-reconnect".into()
        });
        args
    }

    /// sing-box TUN config tuned for games: small MTU, gVisor stack, LAN
    /// bypassed, UDP carried through the local SOCKS5 hop (Aether's WireGuard
    /// tunnel, or Mozilla's proxy for Firefox), DNS hijacked and answered over
    /// DoH inside the tunnel. In Firefox mode, the ports Mozilla's proxy does
    /// not carry (games, voice chat) go direct: Cloudflare WARP is blocked or
    /// unstable on the networks Firefox mode is built for, so tunnelling game
    /// ports through it dropped every session.
    pub fn tun_config(&self) -> Value {
        let log_path = self.singbox_log().to_string_lossy().into_owned();
        let socks_port = self.effective_socks_port();
        let firefox = self.is_firefox();

        let mut dns_servers = vec![
            json!({"type": "https", "tag": "tun-dns-1", "server": "1.1.1.1",
                   "server_port": 443, "path": "/dns-query",
                   "tls": {"server_name": "cloudflare-dns.com"},
                   "detour": "tunnel-out"}),
            json!({"type": "https", "tag": "tun-dns-2", "server": "8.8.8.8",
                   "server_port": 443, "path": "/dns-query",
                   "tls": {"server_name": "dns.google"},
                   "detour": "tunnel-out"}),
        ];
        if !firefox {
            // Aether carries DoT on 853; Mozilla's proxy only carries TCP on
            // 80, 443, 8080 and 8443, so Firefox mode leaves it out.
            dns_servers.push(json!({"type": "tls", "tag": "tun-dot-1", "server": "1.1.1.1",
                   "server_port": 853, "detour": "tunnel-out"}));
        }

        // The engines' own connections must skip the TUN or they would loop
        // back into the local SOCKS hop they serve.
        let direct_processes: Vec<&str> = if firefox {
            vec!["arman-vpn-core.exe", "aether.exe", "sing-box.exe"]
        } else {
            vec!["aether.exe", "sing-box.exe"]
        };

        let mut outbounds = vec![json!({"type": "socks", "tag": "tunnel-out", "server": "127.0.0.1",
                 "server_port": socks_port, "version": "5",
                 "domain_resolver": "tun-dns-1"})];
        outbounds.push(json!({"type": "direct", "tag": "direct", "domain_resolver": "tun-dns-1"}));

        let mut rules = vec![
            json!({"action": "route", "outbound": "direct",
                 "process_name": direct_processes}),
            json!({"action": "sniff"}),
            json!({"protocol": "dns", "action": "hijack-dns"}),
        ];
        if firefox {
            // Mozilla's proxy carries TCP 80/443/8080/8443 and UDP
            // 80/443/3478/8080/8443/49152-65534 only. Every other port is a
            // game port: send it direct so games connect on any network.
            rules.push(json!({"action": "route", "outbound": "direct",
                 "network": ["tcp"],
                 "port_range": uncovered_port_ranges(mozilla_tcp_ranges())}));
            rules.push(json!({"action": "route", "outbound": "direct",
                 "network": ["udp"],
                 "port_range": uncovered_port_ranges(mozilla_udp_ranges())}));
        }

        json!({
            "log": {"level": "warn", "output": log_path, "timestamp": true},
            "dns": {
                "servers": dns_servers,
                "final": "tun-dns-1"
            },
            "inbounds": [{
                "type": "tun",
                "tag": "tun-in",
                "interface_name": TUN_NAME,
                "address": [TUN_ADDRESS],
                "mtu": TUN_MTU,
                "auto_route": true,
                "strict_route": false,
                "stack": "gvisor",
                "route_exclude_address": [
                    "127.0.0.0/8",
                    "192.168.0.0/16",
                    "10.0.0.0/8",
                    "172.16.0.0/12",
                    "169.254.0.0/16"
                ]
            }],
            "outbounds": outbounds,
            "route": {
                "auto_detect_interface": true,
                "default_domain_resolver": "tun-dns-1",
                "final": "tunnel-out",
                "rules": rules
            }
        })
    }
}

/// TCP ports Mozilla's proxy carries, as closed ranges.
fn mozilla_tcp_ranges() -> Vec<(u16, u16)> {
    MOZILLA_TCP_PORTS.iter().map(|port| (*port, *port)).collect()
}

/// UDP ports Mozilla's proxy carries, as closed ranges.
fn mozilla_udp_ranges() -> Vec<(u16, u16)> {
    let mut ranges: Vec<(u16, u16)> = MOZILLA_UDP_PORTS
        .iter()
        .map(|port| (*port, *port))
        .collect();
    ranges.push(MOZILLA_UDP_RANGE);
    ranges
}

/// Ports 1-65535 that the carried ranges do not cover, as sing-box
/// `first:last` port ranges.
fn uncovered_port_ranges(mut carried: Vec<(u16, u16)>) -> Vec<String> {
    carried.sort_unstable();
    let mut ranges = Vec::new();
    let mut next: u32 = 1;
    for (from, to) in carried {
        let from = from as u32;
        if from > next {
            ranges.push(format!("{}:{}", next, from - 1));
        }
        next = next.max(to as u32 + 1);
    }
    if next <= 65535 {
        ranges.push(format!("{next}:65535"));
    }
    ranges
}

#[derive(Clone, Debug)]
pub enum CoreEvent {
    Stage(String),
    Connected,
    #[allow(dead_code)]
    Stats {
        down_bps: f64,
        up_bps: f64,
        down_total: u64,
        up_total: u64,
        uptime: u64,
    },
    Stopped {
        error: Option<String>,
    },
}

/// A running connection attempt. Dropping it requests cancellation.
pub struct Session {
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Session {
    pub fn start(
        cfg: ConnectConfig,
        tx: Sender<CoreEvent>,
        wake: egui::Context,
        gui_visible: Arc<AtomicBool>,
    ) -> Session {
        let cancel = Arc::new(AtomicBool::new(false));
        let thread_cancel = cancel.clone();
        let worker_tx = tx.clone();
        let join = thread::Builder::new()
            .name("aether-session".into())
            .spawn(move || {
                let error = run_session(&cfg, &worker_tx, &wake, &thread_cancel, &gui_visible);
                let _ = worker_tx.send(CoreEvent::Stopped { error });
                wake.request_repaint();
            })
            .ok();
        if join.is_none() {
            let _ = tx.send(CoreEvent::Stopped {
                error: Some("Could not start the Aether worker thread.".into()),
            });
        }
        Session { cancel, join }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn join(&mut self) {
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn run_session(
    cfg: &ConnectConfig,
    tx: &Sender<CoreEvent>,
    wake: &egui::Context,
    cancel: &Arc<AtomicBool>,
    gui_visible: &Arc<AtomicBool>,
) -> Option<String> {
    if cfg.is_firefox() {
        return run_firefox_session(cfg, tx, wake, cancel, gui_visible);
    }

    let emit = |event: CoreEvent| {
        let _ = tx.send(event);
        wake.request_repaint();
    };

    let mut last_stage = String::new();
    let mut stage = |text: &str| {
        if last_stage != text {
            last_stage.clear();
            last_stage.push_str(text);
                        let _ = tx.send(CoreEvent::Stage(text.to_string()));
            if gui_visible.load(Ordering::Relaxed) {
                wake.request_repaint();
            }
        }
    };

    let _ = std::fs::create_dir_all(&cfg.data_dir);
    let mut log = std::fs::File::create(&cfg.log_path).ok();
    let write_log = |file: &mut Option<std::fs::File>, line: &str| {
        if let Some(file) = file.as_mut() {
            let _ = writeln!(file, "{line}");
        }
    };

    stage("Starting Aether…");

    if !cfg.exe.is_file() {
        return Some("Aether core is missing from the assets folder.".into());
    }
    if !cfg.singbox_exe().is_file() || !cfg.wintun_dll().is_file() {
        return Some("Tunnel engine files are missing from the assets folder.".into());
    }
    if !sys::is_admin() {
        return Some("Tunnel mode needs administrator rights. Restart as administrator.".into());
    }

    if TcpListener::bind(("127.0.0.1", SOCKS_PORT)).is_err() {
        return Some(format!(
            "Port {SOCKS_PORT} is already in use. Close the other Aether session and try again."
        ));
    }

    let mut command = Command::new(&cfg.exe);
    command
        .args(cfg.args())
        .current_dir(&cfg.assets_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return Some(format!("Could not start Aether: {err}")),
    };

    let (line_tx, line_rx) = mpsc::channel::<String>();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    fn forward_lines<R: Read + Send + 'static>(pipe: R, tx: Sender<String>) {
        let _ = thread::Builder::new()
            .name("aether-log".into())
            .spawn(move || {
                let reader = BufReader::new(pipe);
                for line in reader.lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
    }
    if let Some(stdout) = stdout {
        forward_lines(stdout, line_tx.clone());
    }
    if let Some(stderr) = stderr {
        forward_lines(stderr, line_tx.clone());
    }
    drop(line_tx);

    let started = Instant::now();
    let mut socks_listening = false;
    let mut tunnel_ready = false;
    let mut next_probe = Instant::now() + Duration::from_millis(400);
    let mut last_error: Option<String> = None;
    let mut error: Option<String> = None;

    while !tunnel_ready {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if started.elapsed() >= STARTUP_TIMEOUT {
            error = Some("Aether did not connect in time. Try another scan mode or protocol.".into());
            break;
        }

        match line_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(raw) => {
                let clean = strip_ansi(&raw).trim().to_string();
                if !clean.is_empty() {
                    write_log(&mut log, &clean);
                    let lower = clean.to_lowercase();
                    if line_is_problem(&lower) {
                        last_error = Some(truncate(&clean_log_message(&clean), 150));
                    }
                    if let Some(text) = stage_for(&lower) {
                        stage(text);
                    }
                    if lower.contains("socks5 server listening") || lower.contains("serving socks5") {
                        socks_listening = true;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(Duration::from_millis(50));
            }
        }

        if socks_listening && Instant::now() >= next_probe && !cancel.load(Ordering::SeqCst) {
            if socks_probe(SOCKS_PORT) {
                tunnel_ready = true;
            } else {
                next_probe = Instant::now() + Duration::from_millis(900);
            }
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                if !cancel.load(Ordering::SeqCst) {
                    drain_errors(&line_rx, &mut last_error, &mut log, &write_log);
                    error = Some(exit_error(last_error.clone(), status.code(), false));
                }
                break;
            }
            Ok(None) => {}
            Err(err) => {
                if !cancel.load(Ordering::SeqCst) {
                    error = Some(format!("Could not check Aether: {err}"));
                }
                break;
            }
        }
    }

    let mut singbox: Option<Child> = None;
    let mut singbox_lines: Option<Arc<Mutex<Vec<String>>>> = None;
    let mut ready = false;

    if error.is_none() && tunnel_ready && !cancel.load(Ordering::SeqCst) {
        stage("Building the game tunnel…");
        match start_tun(cfg, cancel) {
            Ok((sb, lines)) => {
                singbox = Some(sb);
                singbox_lines = Some(lines);
                ready = true;
                stage("Securing your connection…");
                emit(CoreEvent::Connected);
            }
            Err(err) => {
                if !cancel.load(Ordering::SeqCst) {
                    error = Some(err);
                }
            }
        }
    }

    let mut last_stats: Option<(f64, f64, Instant)> = None;
    while ready {
        if cancel.load(Ordering::SeqCst) {
            break;
        }

        let recv_timeout = if gui_visible.load(Ordering::Relaxed) {
            Duration::from_millis(60)
        } else {
            Duration::from_millis(500)
        };
        match line_rx.recv_timeout(recv_timeout) {
            Ok(raw) => {
                let clean = strip_ansi(&raw).trim().to_string();
                if !clean.is_empty() {
                    write_log(&mut log, &clean);
                    let lower = clean.to_lowercase();
                    if line_is_problem(&lower) {
                        last_error = Some(truncate(&clean_log_message(&clean), 150));
                    }
                    if let Some(text) = stage_for(&lower) {
                        stage(text);
                    }
                    if let Some((up, down, uptime)) = parse_stats_line(&clean) {
                        let now = Instant::now();
                        let (down_bps, up_bps) = match last_stats {
                            Some((last_up, last_down, last_at)) => {
                                let dt = now.duration_since(last_at).as_secs_f64();
                                if dt > 0.2 && down >= last_down && up >= last_up {
                                    ((down - last_down) / dt, (up - last_up) / dt)
                                } else {
                                    (0.0, 0.0)
                                }
                            }
                            None => (0.0, 0.0),
                        };
                                                last_stats = Some((up, down, now));
                        let _ = tx.send(CoreEvent::Stats {
                            down_bps,
                            up_bps,
                            down_total: down.round() as u64,
                            up_total: up.round() as u64,
                            uptime,
                        });
                        // Stats update only the visible UI. Skip wakeups while hidden.
                        if gui_visible.load(Ordering::Relaxed) {
                            wake.request_repaint();
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(Duration::from_millis(60));
            }
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                if !cancel.load(Ordering::SeqCst) {
                    drain_errors(&line_rx, &mut last_error, &mut log, &write_log);
                    error = Some(exit_error(last_error.clone(), status.code(), true));
                }
                break;
            }
            Ok(None) => {}
            Err(err) => {
                if !cancel.load(Ordering::SeqCst) {
                    error = Some(format!("Could not check Aether: {err}"));
                }
                break;
            }
        }

        if let Some(sb) = singbox.as_mut() {
            match sb.try_wait() {
                Ok(Some(status)) => {
                    if !cancel.load(Ordering::SeqCst) {
                        let lines = singbox_lines
                            .as_ref()
                            .map(|slot| slot.lock().unwrap().clone())
                            .unwrap_or_default();
                        error = Some(tun_start_error(&lines, status.code(), true));
                    }
                    break;
                }
                Ok(None) => {}
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        error = Some(format!("Could not check the tunnel engine: {err}"));
                    }
                    break;
                }
            }
        }
    }

    // Take the TUN down first so no packet is left pointing at a dead hop.
    if let Some(mut sb) = singbox {
        let _ = sb.kill();
        let _ = sb.wait();
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(cfg.tun_config_path());

    if cancel.load(Ordering::SeqCst) {
        None
    } else {
        error.or_else(|| Some("Aether stopped before connecting.".into()))
    }
}

/// Write the TUN config, start sing-box, and wait for the adapter to come up.
fn start_tun(
    cfg: &ConnectConfig,
    cancel: &Arc<AtomicBool>,
) -> Result<(Child, Arc<Mutex<Vec<String>>>), String> {
    let config_path = cfg.tun_config_path();
    let text = serde_json::to_string_pretty(&cfg.tun_config())
        .map_err(|err| format!("Could not build the tunnel config: {err}"))?;
    std::fs::write(&config_path, text)
        .map_err(|err| format!("Could not write the tunnel config: {err}"))?;
    let _ = std::fs::remove_file(cfg.singbox_log());

    let mut command = Command::new(cfg.singbox_exe());
    command
        .arg("run")
        .arg("-c")
        .arg(&config_path)
        .current_dir(&cfg.assets_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut sb = command
        .spawn()
        .map_err(|err| format!("Could not start the tunnel engine: {err}"))?;

    let captured: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut readers: Vec<Box<dyn Read + Send>> = Vec::new();
    if let Some(out) = sb.stdout.take() {
        readers.push(Box::new(out));
    }
    if let Some(err) = sb.stderr.take() {
        readers.push(Box::new(err));
    }
    fn spawn_reader<R: Read + Send + 'static>(pipe: R, sink: Arc<Mutex<Vec<String>>>) {
        let _ = thread::Builder::new()
            .name("singbox-log".into())
            .spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    let line = line.trim().to_string();
                    if line.is_empty() {
                        continue;
                    }
                    let mut guard = sink.lock().unwrap();
                    guard.push(line);
                    if guard.len() > 60 {
                        guard.remove(0);
                    }
                }
            });
    }
    for reader in readers {
        spawn_reader(reader, captured.clone());
    }

    let deadline = Instant::now() + TUN_WAIT;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = sb.kill();
            let _ = sb.wait();
            return Err(String::new());
        }
        if tun_adapter_up() {
            return Ok((sb, captured));
        }
        if let Ok(Some(status)) = sb.try_wait() {
            let lines = captured.lock().unwrap().clone();
            return Err(tun_start_error(&lines, status.code(), false));
        }
        if Instant::now() >= deadline {
            // The engine is alive; accept it even if the adapter check missed.
            return Ok((sb, captured));
        }
        thread::sleep(Duration::from_millis(150));
    }
}

/// True once sing-box has put the TUN adapter up with its address.
fn tun_adapter_up() -> bool {
    let expected = TUN_ADDRESS.split('/').next().unwrap_or_default();
    run_hidden_output(
        "netsh",
        &["interface", "ipv4", "show", "addresses", TUN_NAME],
        Duration::from_secs(2),
    )
    .map(|text| text.contains(expected))
    .unwrap_or(false)
}

fn run_hidden_output(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let child = command.spawn().ok()?;
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("tun-check".into())
        .spawn(move || {
            let _ = tx.send(child.wait_with_output().ok());
        });
    let output = rx.recv_timeout(timeout).ok()??;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Some(text)
}

fn tun_start_error(lines: &[String], code: Option<i32>, was_ready: bool) -> String {
    let denied = lines.iter().any(|line| {
        let lower = line.to_lowercase();
        lower.contains("access is denied")
            || lower.contains("permission denied")
            || lower.contains("requires administrator")
            || lower.contains("privilege")
    });
    if denied {
        return "Tunnel mode needs administrator rights. Restart as administrator.".into();
    }
    if let Some(line) = lines.iter().rev().find(|line| !line.trim().is_empty()) {
        return truncate(&format!("The tunnel engine stopped: {}", clean_log_message(line)), 150);
    }
    if was_ready {
        return "The tunnel engine stopped unexpectedly.".into();
    }
    match code {
        Some(code) => format!("The tunnel engine stopped at startup (exit code {code})."),
        None => "The tunnel engine stopped at startup.".into(),
    }
}

/// Firefox VPN mode: drive the bundled Arman core through its loopback API,
/// then carry all system traffic (TCP and UDP) through the same sing-box TUN
/// used by Aether mode, pointed at the core's SOCKS5 proxy. The core itself is
/// kept running by the app (it serves the dashboard for account sign-in).
fn run_firefox_session(
    cfg: &ConnectConfig,
    tx: &Sender<CoreEvent>,
    wake: &egui::Context,
    cancel: &Arc<AtomicBool>,
    gui_visible: &Arc<AtomicBool>,
) -> Option<String> {
    let emit = |event: CoreEvent| {
        let _ = tx.send(event);
        wake.request_repaint();
    };

    let mut last_stage = String::new();
    let mut stage = |text: &str| {
        if last_stage != text {
            last_stage.clear();
            last_stage.push_str(text);
            let _ = tx.send(CoreEvent::Stage(text.to_string()));
            if gui_visible.load(Ordering::Relaxed) {
                wake.request_repaint();
            }
        }
    };

    let _ = std::fs::create_dir_all(&cfg.data_dir);
    let mut log = std::fs::File::create(&cfg.log_path).ok();
    let write_log = |file: &mut Option<std::fs::File>, line: &str| {
        if let Some(file) = file.as_mut() {
            let _ = writeln!(file, "{line}");
        }
    };

    stage("Starting Firefox VPN…");

    if !cfg.firefox_exe().is_file() {
        return Some("Firefox core is missing from the assets folder.".into());
    }
    if !cfg.singbox_exe().is_file() || !cfg.wintun_dll().is_file() {
        return Some("Tunnel engine files are missing from the assets folder.".into());
    }
    if !sys::is_admin() {
        return Some("Tunnel mode needs administrator rights. Restart as administrator.".into());
    }

    let fx_dir = cfg.firefox_dir();

    // The app runs the core as a local service; wait until its API answers.
    let started = Instant::now();
    let api = loop {
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        if started.elapsed() >= Duration::from_secs(25) {
            return Some("The Firefox engine did not start in time.".into());
        }
        if let Some(api) = firefox::FxApi::connect(&fx_dir) {
            if api.status().is_ok() {
                break api;
            }
        }
        thread::sleep(Duration::from_millis(120));
    };
    write_log(
        &mut log,
        &format!("firefox: core api on 127.0.0.1:{}", api.port),
    );

    // Without an account nothing can be carried: fail fast with a clear
    // message instead of waiting out the core's connect window.
    match api.accounts() {
        Ok(accounts) => {
            if accounts.is_empty() {
                return Some("Sign in to a Firefox account first.".into());
            }
            if !accounts.iter().any(|account| account.enabled) {
                return Some("No enabled Firefox account. Enable one in Firefox account.".into());
            }
        }
        Err(err) => return Some(truncate(&err, 150)),
    }

    stage("Connecting to Firefox VPN…");
    if let Err(err) = api.apply_settings(&cfg.settings) {
        write_log(&mut log, &format!("firefox: could not apply settings: {err}"));
    }
    let _ = api.retry();
    if let Err(err) = api.power(true) {
        return Some(truncate(&err, 150));
    }
    write_log(&mut log, "firefox: proxy power on requested");

    let mut tunnel_ready = false;
    let mut error: Option<String> = None;
    let mut next_probe = Instant::now();
    let mut next_status = Instant::now() + Duration::from_millis(300);

    while !tunnel_ready {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if started.elapsed() >= FIREFOX_STARTUP_TIMEOUT {
            error = Some(
                "Firefox VPN did not connect in time. Try another server or transport.".into(),
            );
            break;
        }
        if Instant::now() >= next_status {
            next_status = Instant::now() + Duration::from_millis(450);
            match api.status() {
                Ok(status) => {
                    if let Some(message) = firefox_connect_error(&status) {
                        error = Some(message);
                        break;
                    }
                }
                Err(_) if started.elapsed() > Duration::from_secs(4) => {
                    error = Some("The Firefox engine stopped unexpectedly.".into());
                    break;
                }
                Err(_) => {}
            }
        }
        if Instant::now() >= next_probe && !cancel.load(Ordering::SeqCst) {
            if socks_probe_with_timeout(cfg.firefox_socks_port, Duration::from_secs(12)) {
                tunnel_ready = true;
                break;
            }
            next_probe = Instant::now() + Duration::from_millis(500);
        } else {
            thread::sleep(Duration::from_millis(60));
        }
    }

    let mut singbox: Option<Child> = None;
    let mut singbox_lines: Option<Arc<Mutex<Vec<String>>>> = None;
    let mut ready = false;

    if error.is_none() && tunnel_ready && !cancel.load(Ordering::SeqCst) {
        // Game ports (the ones Mozilla's proxy does not carry) go direct in
        // the TUN config, so games connect without waiting on WARP.
        stage("Building the game tunnel…");
        match start_tun(cfg, cancel) {
            Ok((sb, lines)) => {
                singbox = Some(sb);
                singbox_lines = Some(lines);
                ready = true;
                stage("Securing your connection…");
                emit(CoreEvent::Connected);
            }
            Err(err) => {
                if !cancel.load(Ordering::SeqCst) {
                    error = Some(err);
                }
            }
        }
    }

    let connected_at = Instant::now();
    let mut next_stats = Instant::now();
    let mut status_failures = 0u32;
    while ready {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let pause = if gui_visible.load(Ordering::Relaxed) {
            Duration::from_millis(120)
        } else {
            Duration::from_millis(500)
        };
        thread::sleep(pause);

        if let Some(sb) = singbox.as_mut() {
            match sb.try_wait() {
                Ok(Some(status)) => {
                    if !cancel.load(Ordering::SeqCst) {
                        let lines = singbox_lines
                            .as_ref()
                            .map(|slot| slot.lock().unwrap().clone())
                            .unwrap_or_default();
                        error = Some(tun_start_error(&lines, status.code(), true));
                    }
                    break;
                }
                Ok(None) => {}
                Err(err) => {
                    if !cancel.load(Ordering::SeqCst) {
                        error = Some(format!("Could not check the tunnel engine: {err}"));
                    }
                    break;
                }
            }
        }

        if Instant::now() >= next_stats {
            next_stats = Instant::now() + Duration::from_millis(1000);
            match api.status() {
                Ok(status) => {
                    status_failures = 0;
                    if let Some(message) = firefox_connected_error(&status) {
                        error = Some(message);
                        break;
                    }
                    let traffic = &status["traffic"];
                    let down_bps = traffic["down_rate"].as_f64().unwrap_or(0.0);
                    let up_bps = traffic["up_rate"].as_f64().unwrap_or(0.0);
                    let down_total = traffic["down"].as_u64().unwrap_or(0);
                    let up_total = traffic["up"].as_u64().unwrap_or(0);
                    let _ = tx.send(CoreEvent::Stats {
                        down_bps,
                        up_bps,
                        down_total,
                        up_total,
                        uptime: connected_at.elapsed().as_secs(),
                    });
                    if gui_visible.load(Ordering::Relaxed) {
                        wake.request_repaint();
                    }
                }
                Err(_) => {
                    status_failures += 1;
                    if status_failures >= 5 {
                        if !cancel.load(Ordering::SeqCst) {
                            error = Some("The Firefox engine stopped unexpectedly.".into());
                        }
                        break;
                    }
                }
            }
        }
    }

    // Take the TUN down first, then hand the core's proxy back to off; the
    // core itself keeps running for the next connection and the dashboard.
    if let Some(mut sb) = singbox {
        let _ = sb.kill();
        let _ = sb.wait();
    }
    let _ = std::fs::remove_file(cfg.tun_config_path());
    let _ = api.power(false);

    if cancel.load(Ordering::SeqCst) {
        None
    } else {
        error.or_else(|| Some("Firefox VPN stopped before connecting.".into()))
    }
}

/// A problem the core's status reports while connecting (or has given up).
fn firefox_connect_error(status: &Value) -> Option<String> {
    let state = &status["state"];
    let code = state["code"].as_str().unwrap_or("");
    if code == "no_accounts" {
        return Some("Sign in to a Firefox account first.".into());
    }
    if code == "no_usable_account" {
        return Some("No usable Firefox account. Quota is used up or sign-in is needed.".into());
    }
    let phase = state["phase"].as_str().unwrap_or("");
    if phase == "error" {
        let message = state["message"].as_str().unwrap_or("").trim();
        return Some(if message.is_empty() {
            "The Firefox engine could not start.".into()
        } else {
            truncate(message, 150)
        });
    }
    let failure = status["connect_failure"].as_str().unwrap_or("");
    if !failure.is_empty() {
        let detail = status["proxy"]["wake_error"].as_str().unwrap_or("");
        return Some(firefox::failure_message(failure, detail));
    }
    None
}

/// A problem that ends an established Firefox session.
fn firefox_connected_error(status: &Value) -> Option<String> {
    if let Some(message) = firefox_connect_error(status) {
        return Some(message);
    }
    let phase = status["state"]["phase"].as_str().unwrap_or("");
    if phase != "running" {
        return Some("The Firefox VPN connection was lost.".into());
    }
    None
}

/// Confirm that the local SOCKS5 hop carries a real HTTP request.
fn socks_probe(port: u16) -> bool {
    socks_probe_with_timeout(port, Duration::from_secs(4))
}

fn socks_probe_with_timeout(port: u16, timeout: Duration) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(600)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    if stream.write_all(&[0x05, 0x01, 0x00]).is_err() {
        return false;
    }
    let mut greet = [0u8; 2];
    if stream.read_exact(&mut greet).is_err() || greet != [0x05, 0x00] {
        return false;
    }
    let host = b"www.gstatic.com";
    let mut request = vec![0x05, 0x01, 0x00, 0x03, host.len() as u8];
    request.extend_from_slice(host);
    request.extend_from_slice(&80u16.to_be_bytes());
    if stream.write_all(&request).is_err() {
        return false;
    }
    let mut head = [0u8; 4];
    if stream.read_exact(&mut head).is_err() || head[0] != 0x05 || head[1] != 0x00 {
        return false;
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            if stream.read_exact(&mut skip).is_err() {
                return false;
            }
        }
        0x03 => {
            let mut len = [0u8; 1];
            if stream.read_exact(&mut len).is_err() {
                return false;
            }
            let mut skip = vec![0u8; len[0] as usize + 2];
            if stream.read_exact(&mut skip).is_err() {
                return false;
            }
        }
        0x04 => {
            let mut skip = [0u8; 18];
            if stream.read_exact(&mut skip).is_err() {
                return false;
            }
        }
        _ => return false,
    }
    let get = format!(
        "GET {PROBE_URL} HTTP/1.1\r\nHost: www.gstatic.com\r\nUser-Agent: AetherVPN/0.1\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(get.as_bytes()).is_err() {
        return false;
    }
    let mut buffer = [0u8; 160];
    let Ok(count) = stream.read(&mut buffer) else {
        return false;
    };
    if count == 0 {
        return false;
    }
    let text = String::from_utf8_lossy(&buffer[..count]);
    let status = text.lines().next().unwrap_or("");
    status.starts_with("HTTP/1.") && (status.contains(" 204") || status.contains(" 200"))
}

fn drain_errors<F: Fn(&mut Option<std::fs::File>, &str)>(
    line_rx: &Receiver<String>,
    last_error: &mut Option<String>,
    log: &mut Option<std::fs::File>,
    write_log: &F,
) {
    while let Ok(raw) = line_rx.try_recv() {
        let clean = strip_ansi(&raw).trim().to_string();
        if clean.is_empty() {
            continue;
        }
        write_log(log, &clean);
        let lower = clean.to_lowercase();
        if line_is_problem(&lower) {
            *last_error = Some(truncate(&clean_log_message(&clean), 150));
        }
    }
}

fn line_is_problem(lower: &str) -> bool {
    [
        "error",
        "fail",
        "no endpoint",
        "deadline reached",
        "refused",
        "panic",
        "timed out",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn stage_for(lower: &str) -> Option<&'static str> {
    if lower.contains("hunting for a") || lower.contains("scan mode=") {
        Some("Scanning for a nearby edge…")
    } else if lower.contains("verifying cached") {
        Some("Checking the saved edge…")
    } else if lower.contains("using cloudflare edge")
        || (lower.contains("cached endpoint") && lower.contains("still works"))
    {
        Some("Edge found. Building the tunnel…")
    } else if lower.contains("validating") {
        Some("Building the secure tunnel…")
    } else if lower.contains("serving socks5") || lower.contains("socks5 server listening") {
        Some("Checking the connection…")
    } else if lower.contains("reconnecting") {
        Some("Reconnecting…")
    } else {
        None
    }
}

fn exit_error(last_error: Option<String>, code: Option<i32>, ready: bool) -> String {
    if let Some(message) = last_error.filter(|message| !message.is_empty()) {
        return truncate(&message, 150);
    }
    if ready {
        return "Connection lost. Aether stopped unexpectedly.".into();
    }
    match code {
        Some(code) => format!("Aether stopped before connecting (exit code {code})."),
        None => "Aether stopped before connecting.".into(),
    }
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else if ch == '\r' || ch == '\u{7}' || ch == '\u{8}' {
            continue;
        } else if !ch.is_control() || ch == '\t' {
            out.push(ch);
        }
    }
    out
}

fn clean_log_message(line: &str) -> String {
    let text = line.trim();
    if let Some(pos) = text.find("] ") {
        let rest = text[pos + 2..].trim();
        if !rest.is_empty() {
            return rest.to_string();
        }
    }
    text.to_string()
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", collected.trim_end())
    } else {
        collected
    }
}

/// Parse an Aether stats line: `[=] up 1.4 KiB down 2.9 MiB uptime 00:00:41`.
pub fn parse_stats_line(line: &str) -> Option<(f64, f64, u64)> {
    let rest = line.split("[=] up ").nth(1)?;
    let (up_text, rest) = rest.split_once(" down ")?;
    let (down_text, rest) = rest.split_once(" uptime ")?;
    let uptime_text = rest.split_whitespace().next()?;
    Some((
        parse_size(up_text)?,
        parse_size(down_text)?,
        parse_uptime(uptime_text)?,
    ))
}

fn parse_size(text: &str) -> Option<f64> {
    let mut parts = text.trim().split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next()?;
    let multiplier = match unit {
        "B" => 1.0,
        "KiB" | "KB" => 1024.0,
        "MiB" | "MB" => 1024.0 * 1024.0,
        "GiB" | "GB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" | "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(value * multiplier)
}

fn parse_uptime(text: &str) -> Option<u64> {
    let mut parts = text.trim().split(':');
    let hours: u64 = parts.next()?.parse().ok()?;
    let minutes: u64 = parts.next()?.parse().ok()?;
    let seconds: u64 = parts.next()?.parse().ok()?;
    Some(hours * 3600 + minutes * 60 + seconds)
}

pub fn format_uptime(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

/// Split a rate into a large number and a small unit for the hero display.
pub fn rate_parts(bytes_per_sec: f64) -> (String, &'static str) {
    let value = bytes_per_sec.max(0.0);
    if value >= 1_000_000_000.0 {
        (format!("{:.2}", value / 1_000_000_000.0), "GB/s")
    } else if value >= 1_000_000.0 {
        let mb = value / 1_000_000.0;
        let number = if mb < 100.0 {
            format!("{mb:.1}")
        } else {
            format!("{mb:.0}")
        };
        (number, "MB/s")
    } else {
        let kb = value / 1_000.0;
        let number = if kb < 100.0 {
            format!("{kb:.1}")
        } else {
            format!("{kb:.0}")
        };
        (number, "KB/s")
    }
}

#[allow(dead_code)]
pub fn format_total(bytes: u64) -> String {
    let value = bytes as f64;
    if value >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GiB", value / (1024.0 * 1024.0 * 1024.0))
    } else if value >= 1024.0 * 1024.0 {
        format!("{:.1} MiB", value / (1024.0 * 1024.0))
    } else if value >= 1024.0 {
        format!("{:.1} KiB", value / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> ConnectConfig {
        ConnectConfig {
            exe: PathBuf::from("aether.exe"),
            config: PathBuf::from("aether.toml"),
            log_path: PathBuf::from("aether.log"),
            data_dir: PathBuf::from("data"),
            assets_dir: PathBuf::from("assets"),
            settings: Settings::default(),
            firefox_socks_port: firefox::DEFAULT_SOCKS_PORT,
        }
    }

    #[test]
    fn parses_aether_stats() {
        let line = "2026-12-21T22:03:07.044Z INFO aether::stats [=] up 1.4 KiB down 2.9 MiB uptime 00:00:28";
        let (up, down, uptime) = parse_stats_line(line).expect("stats");
        assert!((up - 1.4 * 1024.0).abs() < 0.01);
        assert!((down - 2.9 * 1024.0 * 1024.0).abs() < 0.1);
        assert_eq!(uptime, 28);
    }

    #[test]
    fn parses_zero_stats_with_ansi() {
        let line = "\u{1b}[90m[\u{1b}[m INFO aether::stats [=] up 0 B down 0 B uptime 00:00:01";
        let clean = strip_ansi(line);
        let (up, down, uptime) = parse_stats_line(&clean).expect("stats");
        assert_eq!(up, 0.0);
        assert_eq!(down, 0.0);
        assert_eq!(uptime, 1);
    }

    #[test]
    fn formats_rates_for_the_hero() {
        assert_eq!(rate_parts(0.0), ("0.0".into(), "KB/s"));
        assert_eq!(rate_parts(512_000.0), ("512".into(), "KB/s"));
        assert_eq!(rate_parts(3_200_000.0), ("3.2".into(), "MB/s"));
    }

    #[test]
    fn builds_the_expected_aether_command_line() {
        let args = test_config().args();
        for expected in [
            "--config",
            "--perf",
            "low",
            "--stats",
            "--stats-secs",
            "1",
            "--bind",
            "127.0.0.1:1819",
            "--wg",
            "-4",
            "--scan",
            "balanced",
            "--quick-reconnect",
        ] {
            assert!(args.iter().any(|arg| arg == expected), "missing {expected}");
        }
        assert!(!args.iter().any(|arg| arg == "--http-proxy"));
    }

    #[test]
    fn tun_config_is_game_tuned_and_udp_capable() {
        let cfg = test_config().tun_config();
        let tun = &cfg["inbounds"][0];
        assert_eq!(tun["type"], "tun");
        assert_eq!(tun["stack"], "gvisor");
        assert_eq!(tun["mtu"], 1380);
        assert_eq!(tun["auto_route"], true);
        assert_eq!(cfg["route"]["final"], "tunnel-out");
        let out = &cfg["outbounds"][0];
        assert_eq!(out["type"], "socks");
        assert_eq!(out["server_port"], SOCKS_PORT);
        let rules = cfg["route"]["rules"].as_array().expect("rules");
        assert!(rules
            .iter()
            .any(|rule| rule["action"] == "hijack-dns"));
        let processes: Vec<&str> = rules[0]["process_name"]
            .as_array()
            .expect("process names")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(processes, vec!["aether.exe", "sing-box.exe"]);
    }

    #[test]
    fn firefox_tun_routes_through_the_arman_socks_and_bypasses_its_processes() {
        let mut cfg = test_config();
        cfg.settings.mode = VpnMode::Firefox;
        cfg.firefox_socks_port = 10819;
        let value = cfg.tun_config();
        let tun = &value["inbounds"][0];
        assert_eq!(tun["type"], "tun");
        assert_eq!(tun["stack"], "gvisor");
        assert_eq!(tun["mtu"], 1380);
        assert_eq!(tun["auto_route"], true);
        assert_eq!(value["route"]["final"], "tunnel-out");
        let out = &value["outbounds"][0];
        assert_eq!(out["type"], "socks");
        assert_eq!(out["server"], "127.0.0.1");
        assert_eq!(out["server_port"], 10819);
        assert_eq!(out["version"], "5");
        let tags: Vec<&str> = value["outbounds"]
            .as_array()
            .expect("outbounds")
            .iter()
            .filter_map(|out| out["tag"].as_str())
            .collect();
        assert_eq!(tags, vec!["tunnel-out", "direct"]);
        let rules = value["route"]["rules"].as_array().expect("rules");
        let processes: Vec<&str> = rules[0]["process_name"]
            .as_array()
            .expect("process names")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(
            processes,
            vec!["arman-vpn-core.exe", "aether.exe", "sing-box.exe"]
        );
        // Game ports (not carried by Mozilla) go direct, never through WARP.
        let game_rules: Vec<&Value> = rules
            .iter()
            .filter(|rule| rule["outbound"] == "direct" && rule["port_range"].is_array())
            .collect();
        assert_eq!(game_rules.len(), 2);
        assert_eq!(game_rules[0]["network"], json!(["tcp"]));
        assert_eq!(game_rules[1]["network"], json!(["udp"]));
        assert!(!rules.iter().any(|rule| rule.to_string().contains("warp")));
        // Mozilla's proxy carries TCP 80/443/8080/8443 only: no DoT server.
        let dns = value["dns"]["servers"].as_array().expect("dns servers");
        assert!(!dns.iter().any(|server| server["type"] == "tls"));
        assert!(dns.iter().all(|server| server["detour"] == "tunnel-out"));
        assert_eq!(cfg.effective_socks_port(), 10819);
    }

    #[test]
    fn game_port_rules_cover_exactly_the_ports_mozilla_does_not_carry() {
        let tcp = uncovered_port_ranges(mozilla_tcp_ranges());
        for port in 1..=u16::MAX {
            let carried = MOZILLA_TCP_PORTS.contains(&port);
            assert_eq!(port_in_ranges(&tcp, port), !carried, "tcp port {port}");
        }
        let udp = uncovered_port_ranges(mozilla_udp_ranges());
        for port in 1..=u16::MAX {
            let carried = MOZILLA_UDP_PORTS.contains(&port)
                || (port >= MOZILLA_UDP_RANGE.0 && port <= MOZILLA_UDP_RANGE.1);
            assert_eq!(port_in_ranges(&udp, port), !carried, "udp port {port}");
        }
        for port in [27015u16, 27036, 7777, 19132, 34197] {
            assert!(port_in_ranges(&tcp, port), "tcp game port {port}");
            assert!(port_in_ranges(&udp, port), "udp game port {port}");
        }
        assert_eq!(
            tcp,
            vec!["1:79", "81:442", "444:8079", "8081:8442", "8444:65535"]
        );
        assert_eq!(
            udp,
            vec![
                "1:79",
                "81:442",
                "444:3477",
                "3479:8079",
                "8081:8442",
                "8444:49151",
                "65535:65535"
            ]
        );
    }

    fn port_in_ranges(ranges: &[String], port: u16) -> bool {
        ranges.iter().any(|range| {
            let (from, to) = range.split_once(':').expect("range");
            let from: u16 = from.parse().expect("range start");
            let to: u16 = to.parse().expect("range end");
            port >= from && port <= to
        })
    }
}
